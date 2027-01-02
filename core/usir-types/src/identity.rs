// SPDX-License-Identifier: AGPL-3.0-only

//! Key identities, the identities of contacts, and encrypted records.
//!
//! Defined by WP4; the formats are C7 (`contracts/formats/identity.md`,
//! `account-id.md`, `sealed-record.md`). The real implementation goes into
//! `usir-security`; the fake is `usir_testkit::identity::FakeIdentity`.
//!
//! The interface has five parts:
//!
//! - this device's key identity: creating one for a registration, restoring
//!   it from its mnemonic, signing key logins and second verifications, and
//!   publishing the identity declaration from a device that holds the
//!   account's cross-signing keys. WP3 builds the key-identity part of
//!   `AuthApi` on it;
//! - the identity of a contact: [`IdentityProvider::check_contact`] checks an
//!   account's identity declaration against the master key it actually uses
//!   and against what this device remembers for its root ID, and
//!   [`IdentityCheck::action`] turns the result into what to do (the table
//!   "核对的结论" of `identity.md`). What is remembered changes only at the
//!   first sight of a root ID, when the user confirms
//!   ([`IdentityProvider::confirm_contact`]), after verifying in person
//!   ([`IdentityProvider::verify_in_person`]) and from peer records
//!   ([`IdentityProvider::remember_peer_record`]). WP5, WP6 and WP7 use it;
//! - the record key and the sealing of encrypted records (`usir-sealed-v1`),
//!   which WP5 uses for the peer record of every direct chat
//!   (`org.usir.dm.peer`);
//! - the notice that tells the user's contacts once this account has replaced
//!   its key ([`IdentityProvider::rotation_notice`]), which WP5 sends to those
//!   of the direct chats;
//! - [`IdentityEvent`]s when a contact's identity or devices change.
//!
//! Keys and seeds never leave the implementation, except the mnemonic of a
//! new key identity, which the user has to see once. The record key is 32
//! random bytes, kept in the local archive and, as `org.usir.record_key`, in
//! Matrix secret storage.
//!
//! What replaces the key is not here but in `usir_security::provider`: only
//! `usir-core` needs it. Restoring a key that was rotated needs the account ID
//! as well (see [`IdentityProvider::restore_key_identity`]).

use std::fmt;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::crypto::RecoverySecret;
use crate::ids::string_id;
use crate::{MasterKey, Result, RoomId, UserId};

/// The most rotations a chain holds (`identity.md`): a chain end beyond it
/// does not exist.
pub const MAX_ROTATIONS: u32 = 64;

/// The type of the to-device message with which a key identity tells a
/// contact that it has replaced its key
/// (`contracts/events/identity/org.usir.identity.rotated.schema.json`).
pub const ROTATION_NOTICE: &str = "org.usir.identity.rotated";

/// Client error codes of this interface (`USIR_SECURITY_*`).
pub mod codes {
    /// This device holds no key identity (`NotFound`).
    pub const NO_KEY_IDENTITY: &str = "USIR_SECURITY_NO_KEY_IDENTITY";
    /// This device already holds another key identity, or one that can be
    /// read (`Conflict`).
    pub const KEY_IDENTITY_EXISTS: &str = "USIR_SECURITY_KEY_IDENTITY_EXISTS";
    /// What this device's secure storage holds as its key identity, or only
    /// the seed of it, cannot be read any more. It does not count as none,
    /// so no other one is written over it. When only the seed is gone, the
    /// mnemonic, a key file or a backup brings it back
    /// ([`IdentityProvider::restore_key_identity`]). For the rest, the user
    /// first has to agree to remove it
    /// ([`IdentityProvider::discard_unreadable_key_identity`])
    /// (`Internal`).
    ///
    /// [`IdentityProvider::restore_key_identity`]: super::IdentityProvider::restore_key_identity
    /// [`IdentityProvider::discard_unreadable_key_identity`]: super::IdentityProvider::discard_unreadable_key_identity
    pub const KEY_IDENTITY_UNREADABLE: &str = "USIR_SECURITY_KEY_IDENTITY_UNREADABLE";
    /// A later version of the app stored this device's key identity: this
    /// one cannot read it, and never removes it. Ask the user to update
    /// the app (`Unsupported`).
    pub const KEY_IDENTITY_NEWER: &str = "USIR_SECURITY_KEY_IDENTITY_NEWER";
    /// The key identity is the one of the logged-in account, so removing it
    /// could remove the only copy of its seed: log out first (`Conflict`).
    pub const KEY_IDENTITY_IN_USE: &str = "USIR_SECURITY_KEY_IDENTITY_IN_USE";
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
    /// This device does not hold the private keys of the account's master
    /// key, or that master key has not signed this device: the server may
    /// have replaced the account's cross-signing identity. Nothing is
    /// signed; warn the user (`Conflict`).
    pub const CROSS_SIGNING_NOT_HELD: &str = "USIR_SECURITY_CROSS_SIGNING_NOT_HELD";
    /// The key was rotated, and the private key of the account's master key
    /// is not in secret storage under the key that the current seed's
    /// passphrase opens (`identity.md`, "发布身份声明", condition 4):
    /// cross-signing has to be reset first, by the device making the
    /// rotation or one that finishes it ([`OwnDeclaration::NotReset`]).
    /// Nothing from before a rotation is ever written there, so what can be
    /// read there is not from before it. The app never declares a new chain
    /// with an old master key, whose private key whoever holds the old seed
    /// has too, and makes no new record key before the reset (`Conflict`).
    ///
    /// [`OwnDeclaration::NotReset`]: super::OwnDeclaration::NotReset
    pub const CROSS_SIGNING_NOT_RESET: &str = "USIR_SECURITY_CROSS_SIGNING_NOT_RESET";
    /// The logged-in account is not the account of this device's key
    /// identity (`Conflict`).
    pub const OTHER_ACCOUNT: &str = "USIR_SECURITY_OTHER_ACCOUNT";
    /// The profile does not show the declaration just written: the server
    /// did not keep it (`Unavailable`).
    pub const DECLARATION_NOT_KEPT: &str = "USIR_SECURITY_DECLARATION_NOT_KEPT";
    /// What the user was shown is not what the last check found: show the
    /// new result and ask again (`Conflict`).
    pub const CHECK_CHANGED: &str = "USIR_SECURITY_CHECK_CHANGED";
    /// The last check found nothing the user can confirm: a warning (a
    /// declaration that fails, a shorter or forked chain, an extended chain
    /// with the same master key, an old declaration shown again, or no
    /// declaration although the root ID is known), which only verifying in
    /// person ends; an unbound key identity, which only verifying in person
    /// lets through; or no master key at all (`Conflict`).
    pub const NOT_CONFIRMABLE: &str = "USIR_SECURITY_NOT_CONFIRMABLE";
    /// Verifying in person cannot vouch for the account: the master key
    /// scanned is not the one it uses now, or, for a key identity, its
    /// declaration fails, is missing although its root ID is known, or ends
    /// with another key than the current key scanned (`Conflict`).
    pub const IN_PERSON_MISMATCH: &str = "USIR_SECURITY_IN_PERSON_MISMATCH";
    /// The account may have a record key that is still to come to this
    /// device, which does not hold the private keys of the account's identity
    /// yet and cannot tell without them whether a record key is the
    /// account's. Both come with the recovery key, the recovery password or
    /// the identity backup, or from the old device after verification. Or a
    /// key identity's device cannot open its secret storage, or a newer
    /// version of the app wrote the record key there. Wait for it
    /// ([`IdentityEvent::RecordKeyChanged`]); do not fall back
    /// (`NotFound`).
    ///
    /// [`IdentityEvent::RecordKeyChanged`]: super::IdentityEvent::RecordKeyChanged
    pub const RECORD_KEY_PENDING: &str = "USIR_SECURITY_RECORD_KEY_PENDING";
    /// There is no record key: none was set up
    /// ([`IdentityProvider::set_up_record_key`]), or none since the account
    /// reset its cryptographic identity or rotated its key; or the account's
    /// identity came to this device of a regular account without it. Do not
    /// wait: none is on its way. When the user brings one after all,
    /// [`IdentityEvent::RecordKeyChanged`] says so (`NotFound`).
    ///
    /// [`IdentityProvider::set_up_record_key`]: super::IdentityProvider::set_up_record_key
    pub const NO_RECORD_KEY: &str = "USIR_SECURITY_NO_RECORD_KEY";
    /// The recovery key or password that is to go with a new cross-signing
    /// identity opens what is there from before it. The server still has all
    /// that was ever under it, and could show the old identity again to
    /// whoever recovers with it (`sealed-record.md`, "重置加密身份"): ask for
    /// another one (`InvalidInput`).
    pub const RECOVERY_SECRET_REUSED: &str = "USIR_SECURITY_RECOVERY_SECRET_REUSED";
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
    /// The account, `@k<root ID>:<server name>` (`account-id.md`). Its
    /// server name is the one signatures name.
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

/// What a second verification confirms (C3 `POST /auth/reauth/start`).
///
/// The app explains the purpose to the user before signing and signs no
/// other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReauthPurpose {
    /// Matrix user-interactive authentication: removing a device or resetting
    /// cross-signing.
    MatrixUia,
    /// Deleting the account.
    Deactivate,
}

impl ReauthPurpose {
    /// Every purpose, in the order of C3.
    pub const ALL: [Self; 2] = [Self::MatrixUia, Self::Deactivate];

    /// The name in C3 and in the signature.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MatrixUia => "matrix_uia",
            Self::Deactivate => "deactivate",
        }
    }

    /// The purpose of a C3 name, or `None` for one the app does not know:
    /// never sign for that.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.as_str() == name)
    }
}

/// What this device's own declaration looks like
/// ([`IdentityProvider::check_own_declaration`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OwnDeclaration {
    /// The profile shows this device's declaration of the current chain,
    /// binding the account's master key, whose private keys this device
    /// holds. Only this key identity's own devices sign a declaration of
    /// their current chain, and none signs one with a master key from before
    /// it, so this needs no look at secret storage.
    Published,
    /// The profile shows no declaration, one that fails, or one of this key
    /// identity for an older chain or another master key, and this device
    /// holds the private keys of the account's master key: publish again.
    Outdated,
    /// The account's master key is not one whose private keys this device
    /// holds, or it has not signed this device: the server may have replaced
    /// the account's cross-signing identity. Warn the user like a contact's
    /// warning; never publish for it.
    NotHeld,
    /// A declaration has to be published (the profile shows none that is
    /// [`Self::Published`]), this device keeps none that still fits, the
    /// chain is not empty, and the private key of the account's master key
    /// is not in secret storage under the key that the current seed's
    /// passphrase opens (`identity.md`, "发布身份声明", condition 4): after a
    /// rotation on this device, until cross-signing is reset.
    ///
    /// The device making the rotation goes on with step 5. Any other device
    /// reads secret storage again and, if this stays, finishes the rotation
    /// from step 4 on (`identity.md`, "更换密钥的做法"): it cannot tell a
    /// rotation that stopped from secrets the server hides, and need not,
    /// because everything it then makes is new. When the reset cannot be
    /// done, warn the user as for [`Self::NotHeld`]. Until then contacts see
    /// the declaration in the profile, and the app shows no user QR code for
    /// verifying in person: it would carry the new current key with a master
    /// key whose private key whoever holds the old seed has too.
    ///
    /// The device making the rotation also stops, from before it submits the
    /// rotation (step 3) until the new declaration is published, whatever
    /// would use its old cross-signing keys or its old key backup: it sends
    /// no encrypted messages, takes no record key from other devices and
    /// gives them no room keys, and [`IdentityCheck::verified`] counts no
    /// user signature.
    NotReset,
    /// The profile shows a declaration of the root ID that verifies, whatever
    /// master key it names, and forks off this device's chain at a key it
    /// rotated away from: someone who holds that retired key signed it, and
    /// the server shows it. Publish again now, and tell the user that
    /// contacts who saw it see a warning that only verifying in person ends;
    /// rotating again does not help.
    Foreign {
        /// It names the account's master key, so whoever signed it holds
        /// that private key too: reset cross-signing before publishing
        /// again, and show no user QR code for verifying in person until
        /// then. This device remembers it, and says so until the account has
        /// another master key, whatever the profile shows by then.
        names_master_key: bool,
    },
    /// The profile shows a declaration of the root ID that verifies, whatever
    /// master key it names, and extends this device's chain: someone who
    /// holds the current key rotated it. The key has leaked: publish again
    /// now (when this device cannot, the rotation settles that too) and have
    /// the user rotate the key, which resets cross-signing. Keep reminding
    /// them, and show no user QR code for verifying in person, until they
    /// do.
    Leaked,
    /// The account has no cross-signing identity yet: publish once it is set
    /// up.
    NoCrossSigning,
}

/// The end of a rotation chain, as the peer record `org.usir.dm.peer` keeps
/// it in `chain_end`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChainEnd {
    /// The number of rotations: 0 is the root key alone. At most
    /// [`MAX_ROTATIONS`].
    pub length: u32,
    /// The last key of the chain.
    pub key: IdentityPublicKey,
}

/// How the rotation chain of a valid declaration compares with what this
/// device remembers for its root ID (`identity.md`, "更换链的记忆"): the
/// chain accepted, and the extensions of it seen but not confirmed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChainComparison {
    /// Nothing was remembered for the root ID; this check is its first sight
    /// and the chain is remembered now.
    New,
    /// The accepted chain.
    Same,
    /// The accepted chain and more: the contact rotated its key, or whoever
    /// holds a retired key shows a rotation. Ask the user; nothing is
    /// remembered until the user confirms. With the accepted master key it
    /// is a warning: the app resets cross-signing with every rotation, so it
    /// never declares a longer chain with the same master key.
    Extended,
    /// Shorter than the accepted chain, or than an extension of it seen
    /// before: its last key has been rotated away, by the contact or by
    /// whoever holds that key. When only the end of the accepted chain is
    /// known, it may also be a shorter fork. Warn; it is not the contact.
    Shorter,
    /// Neither the accepted chain nor this one starts the other, or two
    /// extensions seen go different ways: a key of the chain signed two
    /// different rotations, so it has leaked, and the accepted chain is not
    /// necessarily the contact's either. Warn; only verifying in person ends
    /// it.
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

    /// Whether the chain can be the contact's: `New`, `Same` and `Extended`.
    /// Only `Same` and `New` need no confirmation.
    pub fn is_trusted(self) -> bool {
        matches!(self, Self::New | Self::Same | Self::Extended)
    }
}

/// How the master key that a valid declaration binds compares with the one
/// accepted for the account checked (`identity.md`, "更换链的记忆"):
/// remembered per account, not per root ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MasterKeyBinding {
    /// Nothing was accepted for this account before this check: the first
    /// sight of the root ID, or an account the root ID was not known from.
    New,
    /// The accepted master key. With an `Extended` chain a warning: see
    /// [`ChainComparison::Extended`].
    Accepted,
    /// Another master key, with a longer chain or in a newer declaration
    /// than the accepted one: the contact rotated its key or reset its
    /// encryption identity. Ask the user.
    Changed,
    /// Another master key in a declaration with the same chain that is not
    /// newer than the accepted one: an old declaration shown again. Warn.
    Replayed,
}

impl MasterKeyBinding {
    /// The result code of `identity.md` and the test vectors.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Accepted => "accepted",
            Self::Changed => "changed",
            Self::Replayed => "replayed",
        }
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
        /// Its chain compared with what was remembered before this check.
        chain: ChainComparison,
        /// The end of its chain.
        presented: ChainEnd,
        /// Its `ts`, in milliseconds.
        ts: i64,
        /// Its master key compared with the one accepted for this account.
        master_key: MasterKeyBinding,
    },
}

/// How the account checked relates to the accounts its root ID is known
/// from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KnownAccounts {
    /// Nothing is remembered for the root ID: no valid declaration of it was
    /// seen yet.
    None,
    /// The account checked is one the root ID is known from: it was seen
    /// there first, the user confirmed it there, verified it in person, or a
    /// peer record named it.
    This {
        /// The other accounts the root ID is known from, if any.
        others: Vec<UserId>,
    },
    /// The root ID is known only from other accounts, for example after a
    /// move to another server, or because someone registered a retired
    /// key elsewhere. Only recognised: the user confirms to add this
    /// account; nothing else is taken over.
    Others {
        /// The accounts the root ID is known from.
        accounts: Vec<UserId>,
        /// They were all checked again just before, each with a valid
        /// declaration and no warning. `false` when one could not be checked
        /// (its server could not be reached) or its check was a warning (its
        /// declaration withheld or failing, its chain shorter): then the app
        /// cannot tell whether the contact rotated its key there, and says
        /// so.
        rechecked: bool,
    },
}

/// The key-identity part of an [`IdentityCheck`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyIdentityCheck {
    /// What the declaration shows.
    pub declaration: DeclarationStatus,
    /// The end of the chain accepted for the root ID after this check, if
    /// any. A check sets it only at the first sight of the root ID; after
    /// that only a confirmation, verifying in person or a peer record changes
    /// it. WP5 keeps it in the peer record.
    pub remembered: Option<ChainEnd>,
    /// The accounts the root ID is known from.
    pub accounts: KnownAccounts,
}

/// What the account ID says an account is (`account-id.md`). Only a check
/// says whether an `@k` account really is a key identity: never show one as
/// checked because of the shape of its ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    /// `@u<16>:<server>`: a regular account.
    Regular,
    /// `@k<32>:<server>`: a key identity.
    Key,
    /// Neither (`not_a_usir_account_id`): an account of a server that is not
    /// a U社 server, or a lookalike. Only its server vouches for it.
    Other,
}

/// How much an [`IdentityCheck`] supports the account's identity: only the
/// declaration layer. What to do is [`IdentityCheck::action`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IdentityVerdict {
    /// Nothing in the check objects: a regular or other account, for which
    /// only the server vouches, unless the user accepted another master key
    /// for it ([`IdentityCheck::accepted`]); or a key identity whose valid
    /// declaration has the accepted chain and binds the accepted master key
    /// on an account its root ID is known from (or is the first sight of
    /// it). Not a permission to send by itself.
    NoObjection,
    /// A key identity without a declaration and with nothing remembered for
    /// its root ID: its master key is bound to nothing, so only the server
    /// vouches for it, and the server can bring this state about. Show it
    /// apart from a bound one; it is never marked as checked by its account
    /// ID. No direct chat with it, in either direction, and no invitation
    /// until the user verified its master key in person by scanning its
    /// user QR code ([`IdentityCheck::verified_in_person`]; `identity.md`,
    /// "没有声明的密钥身份").
    Unbound,
    /// The declaration is valid but asks the user: it extends the chain (the
    /// contact rotated its key), binds another master key (it reset its
    /// encryption identity), or shows a known root ID on another account. Or
    /// a regular or other account uses another master key than the one the
    /// user confirmed or verified in person ([`IdentityCheck::accepted`]):
    /// it reset its encryption identity, or the server put in its own. Or
    /// nothing else objects, but it is not what the user scanned last on the
    /// contact's own phone ([`IdentityCheck::not_as_scanned`]). Until the
    /// user confirms, treat it like a changed identity.
    Changed,
    /// Warn the user and do not treat the key identity as the account's: the
    /// declaration fails, its chain is shorter or forked, its chain is
    /// extended with the accepted master key, it shows an old declaration
    /// again, or it is missing although the root ID is known. Only verifying
    /// in person ends it, and where the declaration fails or is missing, the
    /// contact's app has to publish it again first.
    Warning,
}

/// What a direct chat registered for an account (WP5), for
/// [`IdentityCheck::action`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration<'a> {
    /// No direct chat with the account.
    None,
    /// The master key the direct chat registered (`peer_master_key`): on
    /// this device, or from a peer record whose `source` is `confirmed`. A
    /// record whose `source` is `membership` (members of the room that
    /// nobody confirmed, written by no current version) registers nothing:
    /// that chat passes [`Self::Lost`].
    Key(&'a MasterKey),
    /// A direct chat with history whose peer record cannot be read: missing,
    /// [`Unsealed::Unreadable`], [`Unsealed::NewerFormat`] or
    /// [`Unsealed::OtherRecordKey`], a record whose `source` is
    /// `membership`, or [`IdentityProvider::unseal`] failing with
    /// [`codes::NO_RECORD_KEY`] because the account's record key is gone.
    /// The app knew the account before, so what the server shows now is no
    /// first sight: a server that deleted or spoiled the record, or the
    /// secret of the record key, and then put in another master key looks
    /// just like this (`identity.md`, "对方记录").
    Lost,
}

/// What a module does with a contact after a check (`identity.md`, "核对的结论").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ContactAction {
    /// Go on: encrypt to its devices, invite it.
    Proceed,
    /// Ask the user first, and go on only after
    /// [`IdentityProvider::confirm_contact`] with what the user was shown.
    Ask,
    /// Do not encrypt to it or invite it, and do not accept its direct chat
    /// invitations; warn. Only verifying in person
    /// ([`IdentityProvider::verify_in_person`]) ends it. Also for an account
    /// without a master key, which nothing could be registered for: that is
    /// no warning about the account; say it has not set up encryption yet.
    Refuse,
}

/// What the user was shown of a check and confirms: pass it to
/// [`IdentityProvider::confirm_contact`], which fails when the last check
/// found something else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownIdentity {
    /// The master key shown.
    pub master_key: MasterKey,
    /// For a key identity with a valid declaration, its chain end and `ts`.
    pub declaration: Option<(ChainEnd, i64)>,
}

/// What the user scanned from the contact's own phone, its user QR code
/// (C7 `links.md`), for [`IdentityProvider::verify_in_person`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedIdentity {
    /// The master cross-signing key the QR code carries.
    pub master_key: MasterKey,
    /// For a key identity, the current key the QR code carries: the old key
    /// until the server accepted a rotation, the new one after. `None` for
    /// every other account.
    pub current_key: Option<IdentityPublicKey>,
}

/// What checking the identity of an account found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentityCheck {
    /// The account.
    pub user_id: UserId,
    /// What its account ID says it is.
    pub kind: AccountKind,
    /// The master cross-signing key the account uses now; `None` when it has
    /// no cross-signing identity.
    pub master_key: Option<MasterKey>,
    /// The logged-in account verified this master key: in person on this
    /// device ([`IdentityProvider::verify_in_person`]), or with the SDK's
    /// user verification, which may compare emoji at a distance. Lost when
    /// the account's master key changes. The second counts only while this
    /// device holds the private keys of the identity that verified it, also
    /// in an earlier check read again: not after the logged-in account reset
    /// its own. And not while this device makes a key rotation and has not
    /// reset cross-signing yet: the key that signs it is in the old seed's
    /// secret storage too.
    pub verified: bool,
    /// The user verified this master key in person on this device, by
    /// scanning the contact's user QR code. Lost when the account's master
    /// key changes, and never with [`Self::not_as_scanned`]: a later scan
    /// says otherwise. Only this lets an `Unbound` key identity through; the
    /// SDK's user verification does not.
    pub verified_in_person: bool,
    /// For an account that is no key identity, the master key that the user
    /// accepted for it last on this device: confirmed
    /// ([`IdentityProvider::confirm_contact`]) or verified in person. It
    /// stays when the account uses another one: only the servers say so,
    /// and the user is asked ([`IdentityVerdict::Changed`]) until they
    /// accept that one or the account uses this one again. `None` when the
    /// user did neither: one that was only seen is not remembered, and
    /// nobody is asked about it here. Always `None` for a key identity,
    /// whose declaration is compared with what was accepted
    /// ([`MasterKeyBinding`]).
    pub accepted: Option<MasterKey>,
    /// The user verified in person, on this device, what this check compares
    /// the account with: the master key accepted last or, for a key
    /// identity, what was accepted of its declaration. Stays when the
    /// account uses another one, unlike `verified_in_person`: then
    /// ([`IdentityVerdict::Changed`]) the app asks the user to meet the
    /// contact again rather than only to confirm.
    pub accepted_in_person: bool,
    /// The user scanned the contact's user QR code in person, what it carries
    /// did not fit ([`codes::IN_PERSON_MISMATCH`]), and it still does not:
    /// the account uses another master key than the one scanned or, for a key
    /// identity, has a valid declaration that ends with another key. Either
    /// the servers show an identity that is not the contact's, or the code
    /// was not the present one: from a phone the contact does not use any
    /// more, for example.
    ///
    /// This device keeps what was scanned until a later scan fits, or the
    /// user confirms what the account shows
    /// ([`IdentityProvider::confirm_contact`]): so it does not matter whether
    /// the user remembers it. When the account comes to show just what was
    /// scanned, and nothing else objects, that is what the user accepted, in
    /// person ([`Self::accepted_in_person`]). It does not count as verified
    /// in person: the scan had failed.
    pub not_as_scanned: bool,
    /// Only for a key identity (`AccountKind::Key`); `None` for every other
    /// account.
    pub key_identity: Option<KeyIdentityCheck>,
}

impl IdentityCheck {
    /// The verdict, from the key-identity part, or for any other account
    /// from the master key that the user accepted. Where that has nothing to
    /// object, a scan that did not fit has ([`Self::not_as_scanned`]).
    pub fn verdict(&self) -> IdentityVerdict {
        match self.verdict_without_scan() {
            IdentityVerdict::NoObjection if self.not_as_scanned => IdentityVerdict::Changed,
            verdict => verdict,
        }
    }

    fn verdict_without_scan(&self) -> IdentityVerdict {
        let Some(check) = &self.key_identity else {
            let replaced = self.accepted.is_some() && self.accepted != self.master_key;
            return if replaced {
                IdentityVerdict::Changed
            } else {
                IdentityVerdict::NoObjection
            };
        };
        match &check.declaration {
            DeclarationStatus::Missing if check.remembered.is_none() => IdentityVerdict::Unbound,
            DeclarationStatus::Missing | DeclarationStatus::Invalid { .. } => IdentityVerdict::Warning,
            DeclarationStatus::Valid { chain, master_key, .. } => {
                // The app resets cross-signing with every rotation, so a longer
                // chain with the same master key is never one it declared.
                let not_reset = *chain == ChainComparison::Extended && *master_key == MasterKeyBinding::Accepted;
                if !chain.is_trusted() || *master_key == MasterKeyBinding::Replayed || not_reset {
                    IdentityVerdict::Warning
                } else if matches!(check.accounts, KnownAccounts::Others { .. })
                    || *chain == ChainComparison::Extended
                    || *master_key == MasterKeyBinding::Changed
                {
                    IdentityVerdict::Changed
                } else {
                    IdentityVerdict::NoObjection
                }
            }
        }
    }

    /// What to do, given what a direct chat registered for the account (WP5):
    /// the table "核对的结论" of `identity.md`.
    ///
    /// An account without a master key refuses: nothing could be
    /// registered. `Warning` refuses and `Changed` asks whatever was
    /// registered. An `Unbound` key identity refuses until its master key
    /// was verified in person ([`Self::verified_in_person`]; `identity.md`,
    /// "没有声明的密钥身份"). Otherwise a master key other than the
    /// registered one asks, and so does a direct chat whose peer record is
    /// lost, unless the master key is verified; the rest proceeds.
    pub fn action(&self, registered: Registration<'_>) -> ContactAction {
        if self.master_key.is_none() {
            return ContactAction::Refuse;
        }
        match self.verdict() {
            IdentityVerdict::Warning => ContactAction::Refuse,
            IdentityVerdict::Unbound if !self.verified_in_person => ContactAction::Refuse,
            IdentityVerdict::Changed => ContactAction::Ask,
            IdentityVerdict::NoObjection | IdentityVerdict::Unbound => match registered {
                Registration::Key(registered) if self.master_key.as_ref() != Some(registered) => ContactAction::Ask,
                Registration::Lost if !self.verified => ContactAction::Ask,
                _ => ContactAction::Proceed,
            },
        }
    }

    /// What to pass to [`IdentityProvider::confirm_contact`] after showing
    /// this check; `None` without a master key, which nothing can confirm.
    pub fn shown(&self) -> Option<ShownIdentity> {
        let declaration = match self.key_identity.as_ref().map(|k| &k.declaration) {
            Some(DeclarationStatus::Valid { presented, ts, .. }) => Some((presented.clone(), *ts)),
            _ => None,
        };
        Some(ShownIdentity {
            master_key: self.master_key.clone()?,
            declaration,
        })
    }
}

/// What a peer record (`org.usir.dm.peer`) keeps of a key identity, read
/// back after a restore from the server only. Only a record whose `source`
/// is `confirmed` gives one. What a `membership` record says nobody
/// confirmed, and this carries no `source`, so passed here it would count
/// as accepted: such a chat passes [`Registration::Lost`] instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedIdentity {
    /// The registered master key (`peer_master_key`).
    pub master_key: MasterKey,
    /// The end of the accepted chain (`chain_end`).
    pub chain_end: ChainEnd,
    /// The `ts` of the accepted declaration (`declaration_ts`).
    pub declaration_ts: i64,
    /// When the record was written (`updated_ts`): between two records that
    /// disagree, the later one counts.
    pub updated_ts: i64,
}

/// What [`IdentityProvider::remember_peer_record`] did with a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordOutcome {
    /// Nothing was remembered for the root ID or for the account: the record
    /// is now.
    Added,
    /// What is remembered ends where the record ends, with its master key:
    /// kept, with the later of the two `ts`.
    Agreed,
    /// What is remembered disagreed, or went further than the record, and
    /// came from a first sight or from an older record: the record replaced
    /// it. A chain seen at a first sight that agrees with the record and is
    /// longer becomes the record's end, accepted, and an extension seen but
    /// not confirmed, as if the record had been read first. A
    /// [`IdentityEvent::ContactChanged`] follows when the account was
    /// checked before.
    Replaced,
    /// What is remembered disagreed, or went further than the record, but
    /// the user confirmed it or verified it in person on this device, or it
    /// came from a newer record: kept. The record is out of date; rewrite it
    /// from the next check.
    Kept,
}

/// What [`IdentityProvider::unseal`] found. A direct chat with history whose
/// record is anything but [`Unsealed::Record`] passes [`Registration::Lost`]
/// to [`IdentityCheck::action`], and so does one whose `unseal` fails with
/// [`codes::NO_RECORD_KEY`], and one whose record has the `source`
/// `membership`: no record key and a registration nobody confirmed are no
/// first sight either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unsealed {
    /// The record.
    Record(Value),
    /// Not a record anyone can read: changed, moved to another room or
    /// account, sealed for another purpose, sealed with an earlier record
    /// key of the account (this device used the one in the account's
    /// current secret storage), or not a sealed record at all. Treat it like
    /// no record; it may be rewritten.
    Unreadable,
    /// A format or version this app does not know: written by a newer app
    /// on another device of the account. Treat it like no record, but never
    /// rewrite it.
    NewerFormat,
    /// Sealed with another record key than the one this device keeps, while
    /// it cannot open the account's current secret storage: its key may be
    /// out of date, for example after a rotation or a reset of secret
    /// storage on another device. Treat it like no record, but never
    /// rewrite it with this device's key, except where
    /// [`IdentityEvent::RecordKeyChanged`] says to write every record again.
    OtherRecordKey,
}

/// What tells a contact that this account has replaced its key
/// ([`IdentityProvider::rotation_notice`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RotationNotice {
    /// How often this key identity has replaced its key: whoever was told of
    /// as many replacements knows them all.
    pub rotations: u32,
    /// The content of the message ([`ROTATION_NOTICE`]).
    pub content: Value,
}

/// A change to report to the modules that keep track of contacts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityEvent {
    /// Checking a contact again gave another result than the check before:
    /// it rotated its key, uses another master key, or its declaration
    /// failed or disappeared; or a peer record replaced what was remembered;
    /// or the user scanned something else on the contact's own phone.
    /// Comes from [`IdentityProvider::check_contact`],
    /// [`IdentityProvider::remember_peer_record`],
    /// [`IdentityProvider::verify_in_person`] when it fails with
    /// [`codes::IN_PERSON_MISMATCH`], and the checks the implementation makes
    /// on its own, for example after a rotation notice.
    ContactChanged(IdentityCheck),
    /// The user confirmed a contact's identity
    /// ([`IdentityProvider::confirm_contact`]) or verified it in person
    /// ([`IdentityProvider::verify_in_person`]). WP5 registers this master
    /// key, chain end and `ts` for its direct chats with the contact and
    /// rewrites their peer records. Only a notice, which a late subscriber
    /// misses: what the provider remembers counts, and the next check shows
    /// it.
    ContactConfirmed {
        /// The contact.
        user_id: UserId,
        /// The master key confirmed.
        master_key: MasterKey,
        /// For a key identity, the end of the chain confirmed.
        chain_end: Option<ChainEnd>,
        /// For a key identity, the `ts` of the declaration confirmed.
        declaration_ts: Option<i64>,
        /// Verified in person rather than only confirmed.
        in_person: bool,
    },
    /// The devices of an account changed: one was added or removed. Also
    /// for the account itself. Or a contact has said that it replaced its key
    /// ([`ROTATION_NOTICE`]), and this device had not seen that: what the
    /// last check found is out of date then, and the contact is to be checked
    /// again right away.
    DevicesChanged {
        /// The account.
        user_id: UserId,
    },
    /// This device seals with another record key from now on, or has one now
    /// after [`codes::RECORD_KEY_PENDING`] or [`codes::NO_RECORD_KEY`]: one
    /// made after a rotation or after the account reset its cryptographic
    /// identity, or one that another device of the account made. Whoever
    /// keeps sealed records reads the ones it waited for, and writes every
    /// record again from what this device knows itself, never from what the
    /// account data holds: the ones sealed before do not open any more
    /// (`sealed-record.md`, "记录密钥"). Only a notice, which a late
    /// subscriber misses: what [`IdentityProvider::seal`] makes has another
    /// `kid` then.
    RecordKeyChanged,
    /// A newer version of the app wrote a secret of the account that this
    /// version cannot read. It goes on without it and leaves it as it is
    /// (`identity.md`, "自己的链从哪里读、怎么核对"; `sealed-record.md`,
    /// "记录密钥"). Ask the user to update the app.
    UpdateNeeded,
    /// This account has replaced its key, and its profile shows the new
    /// declaration: there is a notice for its contacts from now on
    /// ([`IdentityProvider::rotation_notice`]). Comes once in every run of the
    /// app, also long after the replacement, for whoever was not told yet.
    RotationDeclared,
}

/// Key identities, the identities of contacts, and encrypted records.
///
/// Every method that needs the logged-in account fails with `Unauthorized`
/// (`USIR_CLIENT_NO_SESSION`) before login. Every method that needs this
/// device's key identity, or for the account of one to know whether it is
/// here, fails with `Internal` ([`codes::KEY_IDENTITY_UNREADABLE`]) or
/// `Unsupported` ([`codes::KEY_IDENTITY_NEWER`]) when the secure storage
/// holds one that cannot be read.
///
/// The seed of the key identity can be read, and stored, only while the phone
/// is unlocked. A method that needs it fails with `Unavailable`
/// ([`LOCKED`](crate::secret_store::codes::LOCKED)) otherwise and changes
/// nothing: call it again once the user is there. These need it:
///
/// - [`create_key_identity`](IdentityProvider::create_key_identity) and
///   [`restore_key_identity`](IdentityProvider::restore_key_identity);
/// - [`recovery_secret`](IdentityProvider::recovery_secret) and the two
///   signatures ([`sign_key_login`](IdentityProvider::sign_key_login),
///   [`sign_key_reauth`](IdentityProvider::sign_key_reauth));
/// - a declaration that has to be signed anew
///   ([`publish_declaration`](IdentityProvider::publish_declaration)), and
///   the check whether it may be, after a rotation
///   ([`check_own_declaration`](IdentityProvider::check_own_declaration));
/// - for the account of a key identity
///   [`set_up_record_key`](IdentityProvider::set_up_record_key), and
///   [`seal`](IdentityProvider::seal) and
///   [`unseal`](IdentityProvider::unseal) on a device that has kept no
///   record key yet.
///
/// Everything else goes on while the phone is locked: messages come in then
/// too. The same is so when only the seed cannot be read any more.
#[async_trait]
pub trait IdentityProvider: Send + Sync {
    /// Creates a key identity for a registration on `server_name`, the name
    /// the app determined itself (the server the user chose or typed, or the
    /// official one) in lower case: generates a seed, keeps it in the
    /// platform's secure storage, and returns the account ID it derives with
    /// the mnemonic to show once.
    ///
    /// Fails with `InvalidInput` when `server_name` is not a server name in
    /// lower case, and with `Conflict` ([`codes::KEY_IDENTITY_EXISTS`]) when
    /// this device already holds a key identity: [`forget_key_identity`]
    /// first.
    ///
    /// [`forget_key_identity`]: IdentityProvider::forget_key_identity
    async fn create_key_identity(&self, server_name: &str, language: MnemonicLanguage) -> Result<NewKeyIdentity>;

    /// Restores a key identity from its mnemonic, in either language, read
    /// as `identity.md` says: any white space between the words, Chinese
    /// words also without. The account is the one the key derives on
    /// `server_name`, with the rules of
    /// [`create_key_identity`](IdentityProvider::create_key_identity).
    ///
    /// Restoring the key identity this device already holds returns it, and
    /// brings its seed back when nobody could read that any more. Another one
    /// fails with `Conflict` ([`codes::KEY_IDENTITY_EXISTS`]). A wrong
    /// mnemonic fails with `InvalidInput`: [`codes::MNEMONIC_WORD_COUNT`],
    /// [`codes::MNEMONIC_UNKNOWN_WORD`] or [`codes::MNEMONIC_CHECKSUM`].
    ///
    /// Only for a key that was never rotated, or the current one of the key
    /// identity that this device already holds: the key of a later rotation
    /// does not derive the account ID. That case gets an account ID
    /// parameter together with rotation.
    async fn restore_key_identity(&self, mnemonic: &str, server_name: &str) -> Result<OwnKeyIdentity>;

    /// The key identity this device holds, if any.
    async fn own_key_identity(&self) -> Result<Option<OwnKeyIdentity>>;

    /// What opens this key identity's secret storage: the passphrase that its
    /// current seed derives (`identity.md`, `usir:recovery:v1`), for the
    /// methods of [`CryptoGateway`](crate::CryptoGateway) that ask for it,
    /// such as [`recover`](crate::CryptoGateway::recover) on a phone
    /// restored from the mnemonic. It opens everything in secret storage:
    /// only for calls inside the core, never kept, shown or logged.
    ///
    /// Fails with `NotFound` ([`codes::NO_KEY_IDENTITY`]) without a key
    /// identity.
    async fn recovery_secret(&self) -> Result<RecoverySecret>;

    /// Removes the key identity from this device, after a registration that
    /// did not complete or after logging out, whether or not the messages
    /// stay. Its seed may be the only copy: the app removes it only once the
    /// user confirmed the backup or chose to lose the account. Does nothing
    /// when there is none.
    ///
    /// Fails with `Conflict` ([`codes::KEY_IDENTITY_IN_USE`]) while logged
    /// in to its account.
    async fn forget_key_identity(&self) -> Result<()>;

    /// Removes what the secure storage holds as this device's key identity
    /// when that, or only the seed in it, cannot be read any more
    /// ([`codes::KEY_IDENTITY_UNREADABLE`]). Then the key identity can be
    /// restored, or another one created. Works while logged in too: until it
    /// is restored, the account goes on without it. Does nothing when there
    /// is none.
    ///
    /// The app asks the user first, and says what it takes to get the
    /// account back: the mnemonic, a key file or a backup.
    ///
    /// Never removes one that some version of the app can read. Fails with
    /// `Conflict` ([`codes::KEY_IDENTITY_EXISTS`]) when this one can
    /// ([`forget_key_identity`](IdentityProvider::forget_key_identity)
    /// removes it), with `Unsupported` ([`codes::KEY_IDENTITY_NEWER`]) when
    /// a later version stored it, and with the error of the secure storage
    /// when that does not answer.
    async fn discard_unreadable_key_identity(&self) -> Result<()>;

    /// The key-login signature (`identity.md`, "密钥登录的签名") over
    /// `challenge`, signed with the current key for the server in the key
    /// identity's account ID: the `signature` of
    /// `POST /_usir/client/v1/auth/key/verify`. Only for a challenge the app
    /// fetched itself from that server; compare the name the server reports
    /// about itself (`server_info.server_name`) with the account's and do
    /// not log in on a mismatch.
    ///
    /// Fails with `NotFound` ([`codes::NO_KEY_IDENTITY`]) without a key
    /// identity. Needs no login.
    async fn sign_key_login(&self, challenge: &[u8; 32]) -> Result<Value>;

    /// The signature of a second verification with the key
    /// (`usir:key-reauth:v1`, `identity.md`) over the decoded `reauth_id` and
    /// its `purpose` as `POST /auth/reauth/start` gave them, for the server
    /// in the key identity's account ID: the `signature` of
    /// `POST /auth/reauth/verify`. Show the user what the purpose confirms
    /// before signing; a purpose that [`ReauthPurpose::parse`] does not know
    /// is never signed.
    ///
    /// Fails with `NotFound` ([`codes::NO_KEY_IDENTITY`]) without a key
    /// identity.
    async fn sign_key_reauth(&self, reauth_id: &[u8; 32], purpose: ReauthPurpose) -> Result<Value>;

    /// Publishes the identity declaration in the logged-in account's profile
    /// (`org.usir.identity`), binding the current chain to the account's
    /// master cross-signing key, then reads it back.
    ///
    /// Only what this device did itself triggers it (`identity.md`,
    /// "发布身份声明"): this device set up or reset cross-signing, rotated
    /// the key, or found its declaration [`OwnDeclaration::Outdated`]. Never
    /// because the master key on the server changed: that is a warning about
    /// the account itself ([`OwnDeclaration::NotHeld`]).
    ///
    /// Only when the logged-in account is the key identity's and this
    /// device holds the private keys of the account's master key and is
    /// signed by it. This device keeps the declaration it signed last: while
    /// that one still fits (the current chain, the account's master key), it
    /// is written again as it is. So a server that hides both the
    /// declaration and what secret storage holds does not make a device in
    /// use reset cross-signing.
    ///
    /// Otherwise signs a new one; after a rotation only with a master key
    /// whose private key is in secret storage under the key that the current
    /// seed's passphrase opens, where nothing from before the rotation is
    /// ever written (see [`OwnDeclaration::NotReset`]), and with the chain
    /// in the secret `org.usir.identity_chain` before the declaration is
    /// written. Its `ts` is the later of the start of the day (UTC) and
    /// one more than that of every declaration this key identity made
    /// before, taken only from this device's memory and from a declaration
    /// of this device's current chain whose signatures verify: only the
    /// current key signs those, so neither the server nor whoever holds a
    /// retired key can move it.
    ///
    /// The master key signs the declaration too (`master_sig`): read from
    /// secret storage each time, only to sign, wiped afterwards, never
    /// logged, and its public key compared byte for byte with the account's
    /// master key on the server and the one the SDK holds before anything is
    /// signed. The result passes the checks of `identity.md` before it is
    /// written.
    ///
    /// Writing covers up what the profile shows, so this looks at it first
    /// and notes what somebody else signed, as
    /// [`check_own_declaration`](IdentityProvider::check_own_declaration)
    /// does. Nothing is written when it cannot be fetched or noted.
    ///
    /// Fails with `NotFound` ([`codes::NO_KEY_IDENTITY`]) without a key
    /// identity; with `Conflict`: [`codes::OTHER_ACCOUNT`] when logged in to
    /// another account, [`codes::NO_CROSS_SIGNING`] before cross-signing is
    /// set up, [`codes::CROSS_SIGNING_NOT_HELD`] when this device does not
    /// hold the master key's private keys or is not signed by it,
    /// [`codes::CROSS_SIGNING_NOT_RESET`] until cross-signing is reset, when
    /// it has to sign a new one after a rotation
    /// ([`OwnDeclaration::NotReset`]) or somebody with a retired key holds
    /// the private key of the master key too ([`OwnDeclaration::Foreign`]);
    /// and with `Unavailable` ([`codes::DECLARATION_NOT_KEPT`]) when the
    /// profile does not show the declaration afterwards.
    async fn publish_declaration(&self) -> Result<()>;

    /// Checks this device's own declaration against its chain and the
    /// account's cross-signing: on start, after a sync that changed the
    /// account's master key, and once a day; on a restored phone, once it has
    /// recovered cross-signing or finished the rotation. `Outdated`,
    /// `Foreign` and `Leaked` mean publishing now, a `Foreign` one that names
    /// the account's master key only after cross-signing is reset; `NotReset`
    /// means going on with the rotation, or finishing it
    /// ([`OwnDeclaration::NotReset`]); `NotHeld`, `Foreign` and `Leaked`
    /// mean warning the user.
    ///
    /// `Leaked` and `Foreign` come first, also when this device cannot
    /// publish: publishing covers up what someone else signed, and nobody
    /// could tell the user afterwards. So the device notes these two before
    /// this returns, and keeps them until they do not matter any more: what
    /// it has to tell the user goes by that, not by the last result
    /// (`identity.md`, "发布身份声明"). When it cannot note them, this fails.
    ///
    /// Fails like `publish_declaration` without a key identity or when logged
    /// in to another account, and with the error of a request that failed:
    /// secrets that could not be asked for do not count as missing.
    async fn check_own_declaration(&self) -> Result<OwnDeclaration>;

    /// Checks the identity of `user`: the master key it uses now and, for a
    /// key identity, the declaration in its profile, checked against that
    /// master key and compared with what is remembered for its root ID and
    /// for the account. At the first sight of a root ID its chain, the
    /// account and its master key are remembered; after that a check
    /// remembers only extensions seen, to find a key that signed two
    /// different rotations. When the root ID is known only from other
    /// accounts, those are checked again first.
    ///
    /// Asks the servers each time, which tells them when this device looks
    /// at the contact: check on events (the first contact, scanning a user
    /// link or QR code, a rotation notice, a change of the contact's master
    /// key or devices) and at most once a day otherwise; use
    /// [`last_check`](IdentityProvider::last_check) in between. On a
    /// `master_key_mismatch` the implementation fetches the master key again
    /// once before concluding. It is what everyone sees between a contact's
    /// reset of cross-signing and its new declaration, so the app shows
    /// "updating" and checks again a minute later before it shows the
    /// warning; it refuses meanwhile.
    ///
    /// Fails with `Network` or `Unavailable` when the profile cannot be
    /// fetched, for any account whose server does not answer: that is not a
    /// missing declaration, nor a missing master key; the last result stays
    /// and no event goes out. A result that differs from the previous check
    /// of `user` also goes out as [`IdentityEvent::ContactChanged`].
    async fn check_contact(&self, user: &UserId) -> Result<IdentityCheck>;

    /// The last check of `user` on this device, without asking any server,
    /// with what is remembered now; `None` when it was never checked.
    async fn last_check(&self, user: &UserId) -> Result<Option<IdentityCheck>>;

    /// The user confirms `user`'s identity as `shown` (from
    /// [`IdentityCheck::shown`] of the check the user saw): its master key
    /// becomes the one accepted for the account ([`IdentityCheck::accepted`])
    /// and, for a key identity, its chain the one accepted for the root ID,
    /// and the account one the root ID is known from. A scan that did not fit
    /// is settled with it ([`IdentityCheck::not_as_scanned`]); where it spoke
    /// against a master key verified in person before, that one does not count
    /// as verified in person any more. Sends
    /// [`IdentityEvent::ContactConfirmed`] and returns the last check as it
    /// reads now.
    ///
    /// Fails with `NotFound` when `user` was not checked; with `Conflict`:
    /// [`codes::CHECK_CHANGED`] when the last check found another master
    /// key, chain end or `ts` than `shown` (show the new one),
    /// [`codes::NOT_CONFIRMABLE`] when it found nothing to confirm (a
    /// warning, which only verifying in person ends; an unbound key
    /// identity, which only verifying in person lets through; no master
    /// key).
    async fn confirm_contact(&self, user: &UserId, shown: &ShownIdentity) -> Result<IdentityCheck>;

    /// The user scanned `user`'s user QR code on the contact's own phone,
    /// which carries `scanned`. Checks the account again; when it uses that
    /// master key, the master key is accepted and verified in person (checks
    /// show `verified` and `verified_in_person` while the account uses it).
    ///
    /// For a key identity the QR code also carries the current key, and the
    /// chain counts only when the declaration ends with it: then what is
    /// remembered for the account and its root ID starts again from this
    /// check, past any warning about the chain. Whoever holds a retired key
    /// (and, halfway through a rotation, the old master key) can sign a
    /// declaration of another chain, but not one that ends with the key on
    /// the contact's phone. The only way past a `Shorter` or `Forked` chain,
    /// an extended chain with the same master key or a replayed declaration,
    /// and past an `Unbound` key identity: for that one the current key
    /// scanned is kept with the master key, and the first declaration seen
    /// later is compared with it (ending with it: accepted; with it earlier
    /// in the chain: extended, to confirm; without it: forked). Sends
    /// [`IdentityEvent::ContactConfirmed`] with `in_person` and returns the
    /// check as it reads now.
    ///
    /// Fails like [`check_contact`](IdentityProvider::check_contact); with
    /// `InvalidInput` when `scanned` has a current key for an account that
    /// is not a key identity, or none for one; and with `Conflict`
    /// ([`codes::IN_PERSON_MISMATCH`]) when the account uses another master
    /// key or, for a key identity, its declaration fails, is missing
    /// although its root ID is known (the contact's app publishes it again
    /// on its own, [`OwnDeclaration::Outdated`]), or ends with another key
    /// than the current key scanned. What was scanned is kept then, and
    /// [`IdentityEvent::ContactChanged`] goes out when it speaks against what
    /// the account shows ([`IdentityCheck::not_as_scanned`]).
    async fn verify_in_person(&self, user: &UserId, scanned: &ScannedIdentity) -> Result<IdentityCheck>;

    /// Adds what a peer record kept, read after a restore from the server
    /// only, to what is remembered for `user` and its root ID, comparing it
    /// in full: the chain end at its position, the master key and the `ts`.
    /// What came from a first sight or an older record gives way to the
    /// record; what the user confirmed or verified in person on this device
    /// does not. Only for a record whose `source` is `confirmed`
    /// ([`RecordedIdentity`]).
    ///
    /// Fails with `InvalidInput` when `user` is not a key identity, when the
    /// chain end is longer than [`MAX_ROTATIONS`], and when its key is not
    /// the base64url of 32 bytes.
    async fn remember_peer_record(&self, user: &UserId, record: &RecordedIdentity) -> Result<RecordOutcome>;

    /// Writes the record key into the account's secret storage when that has
    /// none of the account's current identity: the one this device keeps,
    /// when it belongs to that identity, else a new one. Call it where
    /// secret storage is set up (the key backup after registration, a reset
    /// of secret storage or of the account's cryptographic identity, or step
    /// 5 of a key rotation), and after a recovery where
    /// [`receive_record_key`](IdentityProvider::receive_record_key) finds
    /// none. Nothing else makes a record key, so that two devices never make
    /// two. When secret storage has one already, this device keeps that one.
    /// A key stored here is sent to the account's other devices that its
    /// identity signed.
    ///
    /// A record key belongs to the account's master key at the time it was
    /// made, which is written next to it wherever it goes, and on a key
    /// identity's device also to its current key (`sealed-record.md`). Once
    /// the account has another one, after a reset of its cryptographic
    /// identity or a rotation, the record key counts as none, here and in
    /// [`seal`](IdentityProvider::seal) and
    /// [`unseal`](IdentityProvider::unseal), and it never goes back into
    /// secret storage: whoever took a phone away has it. After this call
    /// made another one, [`IdentityEvent::RecordKeyChanged`] follows.
    ///
    /// `recovery` is the recovery key or password that opens the secret
    /// storage of a regular account. A key identity's device opens it with
    /// its own seed: `None` there, and ignored otherwise.
    ///
    /// Fails with `InvalidInput` without `recovery` when the logged-in
    /// account is not this device's key identity; like
    /// [`CryptoGateway::secret`](crate::CryptoGateway::secret) when secret
    /// storage cannot be opened, since what is in it is not known then; like
    /// [`CryptoGateway::set_secret`](crate::CryptoGateway::set_secret) when
    /// the seed or `recovery` was replaced on another device and opens only
    /// what is left from before: this device keeps no new key then; with
    /// `Conflict` ([`codes::CROSS_SIGNING_NOT_HELD`]) while this device does
    /// not hold the private keys of the account's master key: set up,
    /// recover or reset cross-signing first; with `NotFound`
    /// ([`codes::RECORD_KEY_PENDING`]) when a newer version of the app wrote
    /// the one there ([`IdentityEvent::UpdateNeeded`]); and with `Conflict`
    /// ([`codes::CROSS_SIGNING_NOT_RESET`]) after a rotation until
    /// cross-signing is reset: until then the devices signed with the old
    /// keys count as the account's, and would be sent the new record key.
    async fn set_up_record_key(&self, recovery: Option<&RecoverySecret>) -> Result<()>;

    /// Takes the record key from the secret storage that `recovery` opens
    /// and keeps it: on a new device of a regular account, right after
    /// [`CryptoGateway::recover`](crate::CryptoGateway::recover) with the
    /// same recovery key or password, which the user types only then. A key
    /// identity's device reads it on its own when it needs it.
    ///
    /// The app restores with `DeviceIdentity::restore_keys` of `usir-security`,
    /// which reads it before the identity comes, so that a restore that stops
    /// halfway leaves no device with the one and without the other.
    ///
    /// Fails with `NotFound` ([`codes::NO_RECORD_KEY`]) when secret storage
    /// holds none, or one of another master key than the account's: call
    /// [`set_up_record_key`](IdentityProvider::set_up_record_key) with the
    /// same `recovery` then. Otherwise fails like that method.
    async fn receive_record_key(&self, recovery: &RecoverySecret) -> Result<()>;

    /// The number of the record key that this device keeps for the account's
    /// current identity: the `kid` of what [`seal`](IdentityProvider::seal)
    /// makes with it. `None` while it keeps none.
    ///
    /// Asks no server, which may have another one by now, and does not wait
    /// for whoever asks it. Whoever has sealed records compares it, when the
    /// app starts, with the one that they are sealed with: the app may have
    /// ended before they heard of [`IdentityEvent::RecordKeyChanged`].
    async fn record_key_id(&self) -> Result<Option<String>>;

    /// Seals `record` in the `usir-sealed-v1` format (`sealed-record.md`) for
    /// the account data of `room`, with the purpose `ctx` (for example
    /// `usir:dm-peer:v1`). The result is the content to store.
    ///
    /// Uses the record key in the account's current secret storage when
    /// this device can open it, else the one it keeps, and either only when
    /// it belongs to the account's current identity
    /// ([`set_up_record_key`](IdentityProvider::set_up_record_key)), whose
    /// private keys this device holds. `record` must be a JSON object whose
    /// `room_id` is `room`, within the limits of canonical JSON, else
    /// `InvalidInput`. Fails with `NotFound`:
    /// [`codes::RECORD_KEY_PENDING`] while one is still to come to this
    /// device, [`codes::NO_RECORD_KEY`] when none is, as after a rotation
    /// until the new one is made. While the user brings the account's keys to
    /// this device, or sets or resets them, it answers when that is over.
    async fn seal(&self, ctx: &str, room: &RoomId, record: &Value) -> Result<Value>;

    /// Opens what [`seal`](IdentityProvider::seal) made. Anything that is
    /// not the record is one of the other [`Unsealed`] results; only
    /// [`Unsealed::Unreadable`] may be overwritten.
    ///
    /// Fails like `seal` without the record key. For a direct chat with
    /// history, [`codes::NO_RECORD_KEY`] passes [`Registration::Lost`] like
    /// an unreadable record; [`codes::RECORD_KEY_PENDING`] means waiting.
    async fn unseal(&self, ctx: &str, room: &RoomId, sealed: &Value) -> Result<Unsealed>;

    /// The notice that this account has replaced its key, for the contacts of
    /// its user (`identity.md`, "更换通知"). Asks no server.
    ///
    /// `None` for an account that never did, and until this run of the app has
    /// found that the profile shows the declaration of the present key: a
    /// contact looks there as soon as it hears, and would take an earlier one
    /// for a warning. [`IdentityEvent::RotationDeclared`] says when that is.
    async fn rotation_notice(&self) -> Result<Option<RotationNotice>>;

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
    const MOVED: &str = "@kaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa:hs2.usir.test";

    fn key_identity(
        declaration: DeclarationStatus,
        remembered: Option<ChainEnd>,
        accounts: KnownAccounts,
    ) -> IdentityCheck {
        IdentityCheck {
            user_id: UserId::new(ALICE),
            kind: AccountKind::Key,
            master_key: Some(MasterKey::new("master")),
            verified: false,
            verified_in_person: false,
            accepted: None,
            accepted_in_person: false,
            not_as_scanned: false,
            key_identity: Some(KeyIdentityCheck {
                declaration,
                remembered,
                accounts,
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
            codes::KEY_IDENTITY_UNREADABLE,
            codes::KEY_IDENTITY_NEWER,
            codes::KEY_IDENTITY_IN_USE,
            codes::MNEMONIC_WORD_COUNT,
            codes::MNEMONIC_UNKNOWN_WORD,
            codes::MNEMONIC_CHECKSUM,
            codes::NO_CROSS_SIGNING,
            codes::CROSS_SIGNING_NOT_HELD,
            codes::CROSS_SIGNING_NOT_RESET,
            codes::OTHER_ACCOUNT,
            codes::DECLARATION_NOT_KEPT,
            codes::CHECK_CHANGED,
            codes::NOT_CONFIRMABLE,
            codes::IN_PERSON_MISMATCH,
            codes::RECORD_KEY_PENDING,
            codes::NO_RECORD_KEY,
        ];
        assert!(all.iter().all(|code| code.starts_with("USIR_SECURITY_")));
        let distinct: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(distinct.len(), all.len());
    }

    #[test]
    fn debug_hides_the_mnemonic() {
        let mnemonic = Mnemonic::new(MnemonicLanguage::English, "abandon ".repeat(11) + "about");
        assert_eq!(format!("{mnemonic:?}"), "Mnemonic(English, 12 words)");
        assert!(mnemonic.expose().ends_with("about"));
    }

    #[test]
    fn reauth_purposes_have_the_names_of_c3() {
        let names: Vec<_> = ReauthPurpose::ALL.iter().map(|p| p.as_str()).collect();
        assert_eq!(names, ["matrix_uia", "deactivate"]);
        for purpose in ReauthPurpose::ALL {
            assert_eq!(ReauthPurpose::parse(purpose.as_str()), Some(purpose));
            assert_eq!(serde_json::to_value(purpose).unwrap(), purpose.as_str());
        }
        assert_eq!(ReauthPurpose::parse("Deactivate"), None);
        assert_eq!(ReauthPurpose::parse("login"), None);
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
        assert_eq!(serde_json::to_value(MasterKeyBinding::Replayed).unwrap(), "replayed");
        assert_eq!(serde_json::to_value(MasterKeyBinding::New).unwrap(), "new");
    }

    #[test]
    fn verdicts_and_actions() {
        use ChainComparison as C;
        use ContactAction as A;
        use IdentityVerdict as V;
        use MasterKeyBinding as B;

        let end = ChainEnd { length: 1, key: key(1) };
        let valid = |chain, master_key| DeclarationStatus::Valid {
            chain,
            presented: end.clone(),
            ts: 5,
            master_key,
        };
        let this = || KnownAccounts::This { others: vec![] };
        let others = |rechecked| KnownAccounts::Others {
            accounts: vec![UserId::new(MOVED)],
            rechecked,
        };
        let known = Some(end.clone());
        let cases = [
            // The first sight, and the same again.
            (valid(C::New, B::New), known.clone(), this(), V::NoObjection),
            (valid(C::Same, B::Accepted), known.clone(), this(), V::NoObjection),
            // A rotation asks; the app resets cross-signing with it, so a longer
            // chain with the same master key warns.
            (valid(C::Extended, B::Changed), known.clone(), this(), V::Changed),
            (valid(C::Extended, B::Accepted), known.clone(), this(), V::Warning),
            (valid(C::Extended, B::New), known.clone(), others(true), V::Changed),
            (valid(C::Same, B::Changed), known.clone(), this(), V::Changed),
            (valid(C::Same, B::Replayed), known.clone(), this(), V::Warning),
            // The root ID known from another account.
            (valid(C::Same, B::New), known.clone(), others(true), V::Changed),
            (valid(C::Same, B::New), known.clone(), others(false), V::Changed),
            (valid(C::Shorter, B::New), known.clone(), others(true), V::Warning),
            (valid(C::Shorter, B::Accepted), known.clone(), this(), V::Warning),
            (valid(C::Forked, B::Accepted), known.clone(), this(), V::Warning),
            (
                DeclarationStatus::Invalid {
                    reason: "master_key_mismatch".into(),
                },
                None,
                KnownAccounts::None,
                V::Warning,
            ),
            (DeclarationStatus::Missing, None, KnownAccounts::None, V::Unbound),
            (DeclarationStatus::Missing, known.clone(), this(), V::Warning),
            (DeclarationStatus::Missing, known, others(false), V::Warning),
        ];
        for (declaration, remembered, accounts, of_the_rest) in cases {
            // Not verified; verified with the SDK only; verified in person;
            // a scan that did not fit, without and with the SDK's.
            for (verified, in_person, not_as_scanned) in [
                (false, false, false),
                (true, false, false),
                (true, true, false),
                (false, false, true),
                (true, false, true),
            ] {
                let mut check = key_identity(declaration.clone(), remembered.clone(), accounts.clone());
                check.verified = verified;
                check.verified_in_person = in_person;
                check.not_as_scanned = not_as_scanned;
                // Such a scan objects where nothing else does.
                let expected = match of_the_rest {
                    V::NoObjection if not_as_scanned => V::Changed,
                    of_the_rest => of_the_rest,
                };
                assert_eq!(check.verdict(), expected, "{check:?}");
                // Verified in person, an unbound key identity is like one
                // with no objection; the SDK's verification is not enough,
                // and nothing else changes.
                let action = match expected {
                    V::NoObjection => A::Proceed,
                    V::Unbound if in_person => A::Proceed,
                    V::Changed => A::Ask,
                    V::Unbound | V::Warning => A::Refuse,
                };
                assert_eq!(check.action(Registration::None), action, "{check:?}");
                assert_eq!(
                    check.action(Registration::Key(&MasterKey::new("master"))),
                    action,
                    "{check:?}"
                );
                let other = MasterKey::new("other");
                let registered_elsewhere = if action == A::Proceed { A::Ask } else { action };
                assert_eq!(
                    check.action(Registration::Key(&other)),
                    registered_elsewhere,
                    "{check:?}"
                );
                // A lost peer record asks, unless the master key is verified.
                let lost = if action == A::Proceed && !verified {
                    A::Ask
                } else {
                    action
                };
                assert_eq!(check.action(Registration::Lost), lost, "{check:?}");
            }
        }
    }

    #[test]
    fn regular_and_other_accounts_depend_on_the_registration() {
        for kind in [AccountKind::Regular, AccountKind::Other] {
            let check = IdentityCheck {
                user_id: UserId::new("@uaaaaaaaaaaaaaaaa:hs1.usir.test"),
                kind,
                master_key: Some(MasterKey::new("master")),
                verified: false,
                verified_in_person: false,
                accepted: None,
                accepted_in_person: false,
                not_as_scanned: false,
                key_identity: None,
            };
            assert_eq!(check.verdict(), IdentityVerdict::NoObjection);
            assert_eq!(check.action(Registration::None), ContactAction::Proceed);
            assert_eq!(
                check.action(Registration::Key(&MasterKey::new("master"))),
                ContactAction::Proceed
            );
            assert_eq!(
                check.action(Registration::Key(&MasterKey::new("other"))),
                ContactAction::Ask
            );
            assert_eq!(check.action(Registration::Lost), ContactAction::Ask);
            let verified = IdentityCheck {
                verified: true,
                ..check.clone()
            };
            assert_eq!(verified.action(Registration::Lost), ContactAction::Proceed);
            assert_eq!(
                check.shown(),
                Some(ShownIdentity {
                    master_key: MasterKey::new("master"),
                    declaration: None
                })
            );
            // The one the user accepted changes nothing; another one asks,
            // whatever a direct chat registered.
            for (accepted, verdict) in [
                ("master", IdentityVerdict::NoObjection),
                ("other", IdentityVerdict::Changed),
            ] {
                let accepting = IdentityCheck {
                    accepted: Some(MasterKey::new(accepted)),
                    ..check.clone()
                };
                assert_eq!(accepting.verdict(), verdict);
                let (master, other) = (MasterKey::new("master"), MasterKey::new("other"));
                for registered in [
                    Registration::None,
                    Registration::Key(&master),
                    Registration::Key(&other),
                    Registration::Lost,
                ] {
                    let action = match verdict {
                        IdentityVerdict::Changed => ContactAction::Ask,
                        _ => check.action(registered),
                    };
                    assert_eq!(accepting.action(registered), action, "{accepted} {registered:?}");
                }
            }
            // One that was scanned and did not fit asks as well, whatever the
            // user accepted, a direct chat registered or the SDK verified.
            for accepted in [None, Some(MasterKey::new("master")), Some(MasterKey::new("other"))] {
                let scanned = IdentityCheck {
                    accepted,
                    not_as_scanned: true,
                    ..verified.clone()
                };
                assert_eq!(scanned.verdict(), IdentityVerdict::Changed);
                let (master, other) = (MasterKey::new("master"), MasterKey::new("other"));
                for registered in [
                    Registration::None,
                    Registration::Key(&master),
                    Registration::Key(&other),
                    Registration::Lost,
                ] {
                    assert_eq!(scanned.action(registered), ContactAction::Ask, "{registered:?}");
                }
            }
        }
        // Without a master key nothing could be registered: no direct chat,
        // whatever the rest says.
        let without = IdentityCheck {
            user_id: UserId::new("@uaaaaaaaaaaaaaaaa:hs1.usir.test"),
            kind: AccountKind::Regular,
            master_key: None,
            verified: false,
            verified_in_person: false,
            accepted: None,
            accepted_in_person: false,
            not_as_scanned: false,
            key_identity: None,
        };
        assert_eq!(without.shown(), None);
        let master = MasterKey::new("master");
        let gone = IdentityCheck {
            accepted: Some(master.clone()),
            ..without.clone()
        };
        let hidden = IdentityCheck {
            not_as_scanned: true,
            ..without.clone()
        };
        for lost in [&gone, &hidden] {
            assert_eq!(lost.verdict(), IdentityVerdict::Changed);
        }
        for registered in [Registration::None, Registration::Key(&master), Registration::Lost] {
            for check in [&without, &gone, &hidden] {
                assert_eq!(check.action(registered), ContactAction::Refuse);
            }
        }
        let unbound_without = IdentityCheck {
            master_key: None,
            verified: true,
            verified_in_person: true,
            ..key_identity(DeclarationStatus::Missing, None, KnownAccounts::None)
        };
        assert_eq!(unbound_without.action(Registration::None), ContactAction::Refuse);
    }

    #[test]
    fn what_was_shown_carries_the_declaration() {
        let end = ChainEnd { length: 2, key: key(2) };
        let check = key_identity(
            DeclarationStatus::Valid {
                chain: ChainComparison::Extended,
                presented: end.clone(),
                ts: 42,
                master_key: MasterKeyBinding::Changed,
            },
            Some(ChainEnd { length: 1, key: key(1) }),
            KnownAccounts::This { others: vec![] },
        );
        assert_eq!(
            check.shown(),
            Some(ShownIdentity {
                master_key: MasterKey::new("master"),
                declaration: Some((end, 42)),
            })
        );
    }
}
