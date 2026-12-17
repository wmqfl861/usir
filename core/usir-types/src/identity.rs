// SPDX-License-Identifier: AGPL-3.0-only

//! Key identities, the identities of contacts, and encrypted records.
//!
//! Defined by WP4; the formats are C7 (`contracts/formats/identity.md`,
//! `account-id.md`, `sealed-record.md`). The real implementation goes into
//! `usir-security`; the fake is `usir_testkit::identity::FakeIdentity`.
//!
//! The interface has four parts:
//!
//! - this device's key identity: creating one for a registration, restoring
//!   it from its mnemonic, signing key logins and second verifications, and
//!   publishing the identity declaration once cross-signing is set up. WP3
//!   builds the key-identity part of `AuthApi` and of the command-line client
//!   on it;
//! - the identity of a contact: [`IdentityProvider::check_contact`] checks an
//!   account's identity declaration against the master key it actually uses,
//!   and compares its rotation chain with the longest chain remembered for
//!   its root ID. WP5 and WP6 use the result;
//! - the record key and the sealing of encrypted records (`usir-sealed-v1`),
//!   which WP5 uses for the peer record of every direct chat
//!   (`org.usir.dm.peer`);
//! - [`IdentityEvent`]s when a contact's identity or devices change.
//!
//! Keys and seeds never leave the implementation, except the mnemonic of a
//! new key identity, which the user has to see once. The record key is 32
//! random bytes, kept in the local archive and, as `org.usir.record_key`, in
//! Matrix secret storage.
//!
//! Still to add by WP4: key files (`usir-identity-v1`), rotating the key and
//! the `org.usir.identity.rotated` notice. Restoring a key that was rotated
//! needs the account ID as well (see [`IdentityProvider::restore_key_identity`]).

use std::fmt;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::ids::string_id;
use crate::{MasterKey, Result, RoomId, UserId};

/// Client error codes of this interface (`USIR_SECURITY_*`).
pub mod codes {
    /// This device holds no key identity (`NotFound`).
    pub const NO_KEY_IDENTITY: &str = "USIR_SECURITY_NO_KEY_IDENTITY";
    /// This device already holds another key identity (`Conflict`).
    pub const KEY_IDENTITY_EXISTS: &str = "USIR_SECURITY_KEY_IDENTITY_EXISTS";
    /// The mnemonic does not have 12 words (`InvalidInput`).
    pub const MNEMONIC_WORD_COUNT: &str = "USIR_SECURITY_MNEMONIC_WORD_COUNT";
    /// A word of the mnemonic is in neither word list, or the words come from
    /// both (`InvalidInput`).
    pub const MNEMONIC_UNKNOWN_WORD: &str = "USIR_SECURITY_MNEMONIC_UNKNOWN_WORD";
    /// The checksum of the mnemonic does not match: a word is wrong or the
    /// order is (`InvalidInput`).
    pub const MNEMONIC_CHECKSUM: &str = "USIR_SECURITY_MNEMONIC_CHECKSUM";
    /// The logged-in account has no cross-signing identity yet, so there is
    /// nothing to declare (`Conflict`).
    pub const NO_CROSS_SIGNING: &str = "USIR_SECURITY_NO_CROSS_SIGNING";
    /// This device does not have the record key (yet): it comes with the
    /// recovery key, the recovery password or the identity backup, or from
    /// the old device after verification (`NotFound`).
    pub const RECORD_KEY_MISSING: &str = "USIR_SECURITY_RECORD_KEY_MISSING";
}

string_id!(
    /// A public key of a key identity: 32 bytes of Ed25519 in unpadded
    /// base64url (`identity.md`). It is public: it may be shown, compared and
    /// stored.
    IdentityPublicKey
);

/// The word list of a mnemonic (`identity.md`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MnemonicLanguage {
    /// The BIP-39 English word list.
    English,
    /// The BIP-39 simplified Chinese word list.
    ChineseSimplified,
}

/// The 12 words that stand for the seed of a key identity.
///
/// Whoever has them has the account, so the words are wiped from memory when
/// dropped and `Debug` never shows them.
#[derive(Clone, PartialEq, Eq)]
pub struct Mnemonic {
    language: MnemonicLanguage,
    text: Zeroizing<String>,
}

impl Mnemonic {
    /// Takes ownership of `text`, the words separated by single spaces.
    pub fn new(language: MnemonicLanguage, text: String) -> Self {
        Self {
            language,
            text: Zeroizing::new(text),
        }
    }

    /// The word list the words come from.
    pub fn language(&self) -> MnemonicLanguage {
        self.language
    }

    /// The words, separated by single spaces. Show them to the user once;
    /// never log, store or send them.
    pub fn expose(&self) -> &str {
        &self.text
    }
}

impl fmt::Debug for Mnemonic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Mnemonic({:?}, {} words)",
            self.language,
            self.text.split(' ').count()
        )
    }
}

/// The key identity that this device holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnKeyIdentity {
    /// The account, `@k<root ID>:<server name>` (`account-id.md`).
    pub user_id: UserId,
    /// The root public key; the root ID in `user_id` derives from it.
    pub root_key: IdentityPublicKey,
    /// The current key, the last one of the rotation chain: the root key
    /// until the first rotation. Key logins are signed with it.
    pub current_key: IdentityPublicKey,
    /// The number of rotations so far; 0 until the first one.
    pub rotations: u32,
}

/// A key identity just created, with the mnemonic to show once.
#[derive(Debug)]
pub struct NewKeyIdentity {
    /// The identity, as [`IdentityProvider::own_key_identity`] returns it from
    /// now on.
    pub identity: OwnKeyIdentity,
    /// The mnemonic of its seed.
    pub mnemonic: Mnemonic,
}

/// The end of a rotation chain, as the peer record `org.usir.dm.peer` keeps
/// it in `chain_end`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChainEnd {
    /// The number of rotations: 0 is the root key alone.
    pub length: u32,
    /// The last key of the chain.
    pub key: IdentityPublicKey,
}

/// How the rotation chain of a valid declaration compares with the longest
/// chain remembered for its root ID (`identity.md`, "更换链的记忆").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainComparison {
    /// Nothing was remembered for the root ID; now this chain is.
    New,
    /// The remembered chain.
    Same,
    /// The remembered chain and more: the contact rotated its key. The
    /// longer chain is remembered now; tell the user.
    Extended,
    /// The start of the remembered chain: signed by a key the contact has
    /// rotated away. Warn; it is not the contact.
    Shorter,
    /// Neither chain starts the other. Warn; it is not the contact.
    Forked,
}

impl ChainComparison {
    /// The result code of `identity.md` and the test vectors.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Same => "same",
            Self::Extended => "extended",
            Self::Shorter => "shorter",
            Self::Forked => "forked",
        }
    }

    /// Whether the declaration counts as the contact's own: `New`, `Same`
    /// and `Extended`.
    pub fn is_trusted(self) -> bool {
        matches!(self, Self::New | Self::Same | Self::Extended)
    }
}

/// What the identity declaration of a key identity's profile shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeclarationStatus {
    /// The profile has no declaration (`org.usir.identity`), for example
    /// because the account has not set up cross-signing yet. Nothing binds
    /// its master key to the key identity.
    Missing,
    /// The declaration fails a check. `reason` is the reason code of
    /// `identity.md`, for example `master_key_mismatch` when it binds
    /// another master key than the one the account uses.
    Invalid {
        /// The reason code.
        reason: String,
    },
    /// The declaration passes all checks.
    Valid {
        /// Its chain compared with the one remembered before this check.
        chain: ChainComparison,
        /// The end of its chain.
        presented: ChainEnd,
        /// Its master key compared with the one accepted for the root ID.
        master_key: MasterKeyBinding,
    },
}

/// How the master key that a valid declaration binds compares with the one
/// accepted for its root ID (`identity.md`, "更换链的记忆"): the first one
/// seen, or the last one the user confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MasterKeyBinding {
    /// The accepted master key, or nothing was accepted yet.
    Accepted,
    /// Another master key, with a longer chain or in a newer declaration:
    /// the contact rotated its key or reset its encryption identity. Ask the
    /// user to confirm.
    Changed,
    /// Another master key in a declaration with the same chain that is not
    /// newer than the accepted one: an old declaration shown again. Warn.
    Replayed,
}

/// The key-identity part of an [`IdentityCheck`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyIdentityCheck {
    /// What the declaration shows.
    pub declaration: DeclarationStatus,
    /// The end of the chain remembered for the root ID after this check, if
    /// any. WP5 keeps it in the peer record. After a `Shorter` or `Forked`
    /// declaration, or one shown by another account, it is still the earlier
    /// chain.
    pub remembered: Option<ChainEnd>,
    /// The account the remembered chain came from, its original account.
    /// When it is not the account checked, the same root ID shows up on
    /// another account, for example after a move to another server: that is
    /// only recognised and shown, never taken over without the user.
    pub remembered_from: Option<UserId>,
}

/// How much an [`IdentityCheck`] supports the account's identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IdentityVerdict {
    /// Nothing contradicts it: a regular account, or a key identity whose
    /// valid declaration has a new, the same or an extended chain and binds
    /// the accepted master key, on the original account.
    Consistent,
    /// A key identity without a declaration and with no chain remembered:
    /// its master key is bound to nothing yet, so only the server vouches
    /// for it, as for any first contact. Show it apart from a bound one; it
    /// is never marked as checked by its account ID.
    Unbound,
    /// The declaration is valid but asks the user: it binds another master
    /// key (the contact rotated its key or reset its encryption identity),
    /// or another account shows the remembered root ID. Until the user
    /// confirms, treat it like a changed identity.
    Changed,
    /// Warn the user and do not treat the key identity as the account's: the
    /// declaration fails, its chain is shorter or forked, it shows an old
    /// declaration again, or it disappeared although a chain is remembered.
    Warning,
}

/// What checking the identity of an account found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityCheck {
    /// The account.
    pub user_id: UserId,
    /// The master cross-signing key the account uses now; `None` when it has
    /// no cross-signing identity.
    pub master_key: Option<MasterKey>,
    /// The logged-in account has verified this master key.
    pub verified: bool,
    /// Only for a key identity (`@k…`); `None` for every other account.
    pub key_identity: Option<KeyIdentityCheck>,
}

impl IdentityCheck {
    /// The verdict, from the key-identity part.
    pub fn verdict(&self) -> IdentityVerdict {
        let Some(check) = &self.key_identity else {
            return IdentityVerdict::Consistent;
        };
        match (&check.declaration, &check.remembered) {
            (DeclarationStatus::Valid { chain, master_key, .. }, _) if chain.is_trusted() => {
                let other_account = check.remembered_from.as_ref().is_some_and(|from| *from != self.user_id);
                match master_key {
                    MasterKeyBinding::Replayed => IdentityVerdict::Warning,
                    MasterKeyBinding::Changed => IdentityVerdict::Changed,
                    MasterKeyBinding::Accepted if other_account => IdentityVerdict::Changed,
                    MasterKeyBinding::Accepted => IdentityVerdict::Consistent,
                }
            }
            (DeclarationStatus::Missing, None) => IdentityVerdict::Unbound,
            _ => IdentityVerdict::Warning,
        }
    }
}

/// A change to report to the modules that keep track of contacts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityEvent {
    /// Checking a contact again gave another result than the check before:
    /// it rotated its key, uses another master key, or its declaration
    /// failed or disappeared. Comes from [`IdentityProvider::check_contact`]
    /// and from the checks the implementation makes on its own, for example
    /// after a rotation notice.
    ContactChanged(IdentityCheck),
    /// The user confirmed a contact's changed identity (`SecurityApi`). WP5
    /// registers this master key and chain end for its direct chats with the
    /// contact and rewrites their peer records.
    ContactConfirmed {
        /// The contact.
        user_id: UserId,
        /// The master key the user confirmed.
        master_key: MasterKey,
        /// For a key identity, the end of the chain the user confirmed.
        chain_end: Option<ChainEnd>,
    },
    /// The devices of an account changed: one was added or removed. Also
    /// for the account itself.
    DevicesChanged {
        /// The account.
        user_id: UserId,
    },
}

/// Key identities, the identities of contacts, and encrypted records.
///
/// Every method that needs the logged-in account fails with `Unauthorized`
/// (`USIR_CLIENT_NO_SESSION`) before login.
#[async_trait]
pub trait IdentityProvider: Send + Sync {
    /// Creates a key identity for a registration on `server_name`: generates
    /// a seed, keeps it in the platform's secure storage, and returns the
    /// account ID it derives with the mnemonic to show once.
    ///
    /// Fails with `InvalidInput` when `server_name` is not a server name, and
    /// with `Conflict` ([`codes::KEY_IDENTITY_EXISTS`]) when this device
    /// already holds a key identity: [`forget_key_identity`] first.
    ///
    /// [`forget_key_identity`]: IdentityProvider::forget_key_identity
    async fn create_key_identity(&self, server_name: &str, language: MnemonicLanguage) -> Result<NewKeyIdentity>;

    /// Restores a key identity from its mnemonic, in either language, read
    /// as `identity.md` says: any white space between the words, Chinese
    /// words also without. The account is the one the key derives on
    /// `server_name`.
    ///
    /// Restoring the key identity this device already holds returns it;
    /// another one fails with `Conflict` ([`codes::KEY_IDENTITY_EXISTS`]).
    /// A wrong mnemonic fails with `InvalidInput`:
    /// [`codes::MNEMONIC_WORD_COUNT`], [`codes::MNEMONIC_UNKNOWN_WORD`] or
    /// [`codes::MNEMONIC_CHECKSUM`].
    ///
    /// Only for a key that was never rotated: the key of a later rotation
    /// does not derive the account ID. That case gets an account ID
    /// parameter together with rotation.
    async fn restore_key_identity(&self, mnemonic: &str, server_name: &str) -> Result<OwnKeyIdentity>;

    /// The key identity this device holds, if any.
    async fn own_key_identity(&self) -> Result<Option<OwnKeyIdentity>>;

    /// Removes the key identity from this device, after a registration that
    /// did not complete or a logout that keeps nothing. Does nothing when
    /// there is none.
    async fn forget_key_identity(&self) -> Result<()>;

    /// The key-login signature (`identity.md`, "密钥登录的签名") for
    /// `server_name` over `challenge`, signed with the current key: the
    /// `signature` of `POST /_usir/client/v1/auth/key/verify`.
    ///
    /// `server_name` must be the name the app determined itself: the server
    /// the user chose or typed, or the official one, whose name the API
    /// address was discovered from. Never the name a server reports about
    /// itself (`server_info.server_name`), which is only compared with it;
    /// on a mismatch, do not sign. Only for a challenge the app fetched
    /// itself from that server.
    ///
    /// Fails with `InvalidInput` when `server_name` is not a server name and
    /// with `NotFound` ([`codes::NO_KEY_IDENTITY`]) without a key identity.
    /// Needs no login.
    async fn sign_key_login(&self, server_name: &str, challenge: &[u8; 32]) -> Result<Value>;

    /// The signature of a second verification with the key
    /// (`usir:key-reauth:v1`, `identity.md`) for `server_name`, over the
    /// decoded `reauth_id` and its `purpose` as `POST /auth/reauth/start`
    /// gave them (`matrix_uia` or `deactivate`): the `signature` of
    /// `POST /auth/reauth/verify`. Show the user what the purpose confirms
    /// before signing. The rules for `server_name` are those of
    /// [`sign_key_login`](IdentityProvider::sign_key_login).
    ///
    /// Fails with `InvalidInput` for another purpose or when `server_name`
    /// is not a server name, and with `NotFound` ([`codes::NO_KEY_IDENTITY`])
    /// without a key identity.
    async fn sign_key_reauth(&self, server_name: &str, reauth_id: &[u8; 32], purpose: &str) -> Result<Value>;

    /// Publishes the identity declaration in the logged-in account's profile
    /// (`org.usir.identity`), binding the current key to the account's
    /// master cross-signing key. Call it once cross-signing is set up, never
    /// at registration, and again after cross-signing was reset.
    ///
    /// Fails with `NotFound` ([`codes::NO_KEY_IDENTITY`]) without a key
    /// identity and with `Conflict` ([`codes::NO_CROSS_SIGNING`]) before
    /// cross-signing is set up.
    async fn publish_declaration(&self) -> Result<()>;

    /// Checks the identity of `user`: the master key it uses now and, for a
    /// key identity, the declaration in its profile, checked against that
    /// master key, with its chain compared to the longest chain remembered
    /// for the root ID. A longer valid chain of the original account is
    /// remembered from then on. When another account shows the remembered
    /// root ID, the original account is checked again first, and nothing
    /// that account shows is remembered.
    ///
    /// Asks the server every time: check when a conversation is opened, when
    /// a user link or QR code is scanned, and after a rotation notice. A
    /// result that differs from the previous check of `user` also goes out as
    /// [`IdentityEvent::ContactChanged`].
    async fn check_contact(&self, user: &UserId) -> Result<IdentityCheck>;

    /// Adds what a peer record kept, read after a restore from the server
    /// only, to what is remembered for `user`'s root ID: the chain end and
    /// the master key registered with it, with `user` as the original
    /// account. Does nothing when a chain at least as long is remembered
    /// already. A later check finds a declaration `Same` or `Extended` only
    /// when its chain has `end.key` after `end.length` rotations.
    ///
    /// Fails with `InvalidInput` when `user` is not a key identity.
    async fn remember_chain_end(&self, user: &UserId, end: &ChainEnd, master_key: &MasterKey) -> Result<()>;

    /// Seals `record` in the `usir-sealed-v1` format (`sealed-record.md`) for
    /// the account data of `room`, with the purpose `ctx` (for example
    /// `usir:dm-peer:v1`). The result is the content to store.
    ///
    /// `record` must be a JSON object whose `room_id` is `room`, within the
    /// limits of canonical JSON, else `InvalidInput`. Fails with `NotFound`
    /// ([`codes::RECORD_KEY_MISSING`]) while this device has no record key.
    async fn seal(&self, ctx: &str, room: &RoomId, record: &Value) -> Result<Value>;

    /// Opens what [`seal`](IdentityProvider::seal) made: the record, or
    /// `None` when any check fails (another format, changed content, another
    /// room, account, purpose or record key). Treat `None` as a record that
    /// cannot be read.
    ///
    /// Fails with `NotFound` ([`codes::RECORD_KEY_MISSING`]) while this
    /// device has no record key, which may arrive later.
    async fn unseal(&self, ctx: &str, room: &RoomId, sealed: &Value) -> Result<Option<Value>>;

    /// The events from now on.
    fn subscribe(&self) -> BoxStream<'static, IdentityEvent>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> IdentityPublicKey {
        IdentityPublicKey::new(format!("key{n}"))
    }

    const ALICE: &str = "@kaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:hs1.usir.test";

    fn key_identity(declaration: DeclarationStatus, remembered: Option<(ChainEnd, &str)>) -> IdentityCheck {
        let (remembered, remembered_from) = match remembered {
            Some((end, from)) => (Some(end), Some(UserId::new(from))),
            None => (None, None),
        };
        IdentityCheck {
            user_id: UserId::new(ALICE),
            master_key: Some(MasterKey::new("master")),
            verified: false,
            key_identity: Some(KeyIdentityCheck {
                declaration,
                remembered,
                remembered_from,
            }),
        }
    }

    #[test]
    fn codes_never_reuse_a_server_code() {
        for info in crate::error_codes::ALL {
            assert!(!info.code.starts_with("USIR_SECURITY_"), "{}", info.code);
        }
        let all = [
            codes::NO_KEY_IDENTITY,
            codes::KEY_IDENTITY_EXISTS,
            codes::MNEMONIC_WORD_COUNT,
            codes::MNEMONIC_UNKNOWN_WORD,
            codes::MNEMONIC_CHECKSUM,
            codes::NO_CROSS_SIGNING,
            codes::RECORD_KEY_MISSING,
        ];
        assert!(all.iter().all(|code| code.starts_with("USIR_SECURITY_")));
    }

    #[test]
    fn debug_hides_the_mnemonic() {
        let mnemonic = Mnemonic::new(MnemonicLanguage::English, "abandon ".repeat(11) + "about");
        assert_eq!(format!("{mnemonic:?}"), "Mnemonic(English, 12 words)");
        assert!(mnemonic.expose().ends_with("about"));
    }

    #[test]
    fn chain_comparisons_have_the_codes_of_the_format() {
        let codes: Vec<_> = [
            ChainComparison::New,
            ChainComparison::Same,
            ChainComparison::Extended,
            ChainComparison::Shorter,
            ChainComparison::Forked,
        ]
        .into_iter()
        .map(|c| (c.as_str(), c.is_trusted()))
        .collect();
        assert_eq!(
            codes,
            [
                ("new", true),
                ("same", true),
                ("extended", true),
                ("shorter", false),
                ("forked", false)
            ]
        );
        assert_eq!(serde_json::to_value(ChainComparison::Extended).unwrap(), "extended");
    }

    #[test]
    fn verdicts() {
        let end = ChainEnd { length: 1, key: key(1) };
        let regular = IdentityCheck {
            user_id: UserId::new("@uaaaaaaaaaaaaaaaa:hs1.usir.test"),
            master_key: None,
            verified: false,
            key_identity: None,
        };
        assert_eq!(regular.verdict(), IdentityVerdict::Consistent);

        let valid = |chain, master_key| DeclarationStatus::Valid {
            chain,
            presented: end.clone(),
            master_key,
        };
        let here = Some((end.clone(), ALICE));
        let moved = Some((end.clone(), "@kaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:hs2.usir.test"));
        let cases = [
            (
                valid(ChainComparison::New, MasterKeyBinding::Accepted),
                None,
                IdentityVerdict::Consistent,
            ),
            (
                valid(ChainComparison::Extended, MasterKeyBinding::Accepted),
                here.clone(),
                IdentityVerdict::Consistent,
            ),
            (
                valid(ChainComparison::Extended, MasterKeyBinding::Changed),
                here.clone(),
                IdentityVerdict::Changed,
            ),
            (
                valid(ChainComparison::Same, MasterKeyBinding::Changed),
                here.clone(),
                IdentityVerdict::Changed,
            ),
            (
                valid(ChainComparison::Same, MasterKeyBinding::Replayed),
                here.clone(),
                IdentityVerdict::Warning,
            ),
            // The root ID remembered from another account.
            (
                valid(ChainComparison::Same, MasterKeyBinding::Accepted),
                moved.clone(),
                IdentityVerdict::Changed,
            ),
            (
                valid(ChainComparison::Shorter, MasterKeyBinding::Accepted),
                moved,
                IdentityVerdict::Warning,
            ),
            (
                valid(ChainComparison::Shorter, MasterKeyBinding::Accepted),
                here.clone(),
                IdentityVerdict::Warning,
            ),
            (
                valid(ChainComparison::Forked, MasterKeyBinding::Accepted),
                here.clone(),
                IdentityVerdict::Warning,
            ),
            (
                DeclarationStatus::Invalid {
                    reason: "master_key_mismatch".into(),
                },
                None,
                IdentityVerdict::Warning,
            ),
            (DeclarationStatus::Missing, None, IdentityVerdict::Unbound),
            (DeclarationStatus::Missing, here, IdentityVerdict::Warning),
        ];
        for (declaration, remembered, expected) in cases {
            let check = key_identity(declaration, remembered);
            assert_eq!(check.verdict(), expected, "{check:?}");
        }
        assert_eq!(serde_json::to_value(MasterKeyBinding::Replayed).unwrap(), "replayed");
    }
}
