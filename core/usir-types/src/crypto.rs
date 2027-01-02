// SPDX-License-Identifier: AGPL-3.0-only

//! Cross-signing and secret storage, as seen by the logged-in device.
//!
//! Defined by WP3 and used by WP4. The real implementation is the same
//! object as the [`crate::MatrixGateway`] in `usir-matrix`; the fake is
//! `usir_testkit::matrix::FakeMatrix`.
//!
//! Secret storage (Matrix's `m.secret_storage`, the recovery of C7
//! `identity.md`) keeps the account's private cross-signing keys, the key of
//! its key backup and the app's own secrets in the account data, encrypted
//! with a secret storage key. That key is opened with a
//! [`RecoverySecret`]: a passphrase (derived from a key identity's seed, or
//! chosen by the user) or a recovery key. The app sets every passphrase
//! key up with the same parameters, and opens only keys whose parameters
//! keep the derivation short, checked before anything is derived: the
//! server could otherwise stall a recovery with a huge iteration count.
//!
//! A key rotation (C7 `identity.md`, "更换密钥的做法") is for a seed that may
//! have leaked. It replaces everything the old secret protects, and no value
//! from before it is ever written under the key of the new secret, except in
//! one transition secret. Each step can be run again:
//!
//! 1. WP4 makes the new seed and signs the rotation statement.
//! 2. [`CryptoGateway::prepare_key_rotation`]: the key of the new secret,
//!    with nothing under it but the transition secret, which holds the new
//!    chain and the keys of the old key backups.
//! 3. [`CryptoGateway::pause_for_key_rotation`], then WP4 submits the
//!    rotation (C3 `rotateKey`). When the server refuses it or the user gives
//!    up, [`CryptoGateway::abandon_key_rotation`] instead of the rest.
//! 4. [`CryptoGateway::set_default_recovery_key`].
//! 5. In this order:
//!    1. new cross-signing keys: [`CryptoGateway::start_cross_signing_reset`],
//!       [`CryptoGateway::submit_cross_signing_reset`],
//!       [`CryptoGateway::finish_cross_signing_reset`] and
//!       [`CryptoGateway::store_cross_signing_keys`];
//!    2. [`CryptoGateway::reset_key_backup`];
//!    3. [`CryptoGateway::discard_outbound_room_keys`];
//!    4. WP4 stores the chain ([`CryptoGateway::set_secret`]) and publishes
//!       the identity declaration; then
//!       [`CryptoGateway::resume_after_key_rotation`];
//!    5. WP4 makes a new record key ([`CryptoGateway::set_secret`]);
//!    6. [`CryptoGateway::finish_key_rotation`], which is 5.6 and 5.7 of
//!       `identity.md`: the room keys of the old key backups move to the new
//!       one, then the old backups, the old key and the transition secret go.
//!
//! A phone restored with the new mnemonic while this stopped half-way reads
//! the chain with [`CryptoGateway::key_rotation_chain`] and does the rest from
//! step 4, with [`CryptoGateway::create_default_recovery_key`] when nothing
//! opens with the new secret.
//!
//! A backup file (C7 `backup.md`) takes the account's keys along with
//! [`CryptoGateway::export_private_keys`] and
//! [`CryptoGateway::export_room_keys`]. WP4 finds out who wrote a file before
//! it hands anything in it to [`CryptoGateway::import_private_keys`] or
//! [`CryptoGateway::import_room_keys`].
//!
//! A new device can also get the account's keys from one that has them, after
//! the user has compared what both show ([`crate::verification`]).
//!
//! Still to add by WP3 for WP4: events when an identity changes.

use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::{self, BoxStream};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use zeroize::Zeroizing;

use crate::canonical_json;
use crate::error::ErrorKind;
use crate::ids::string_id;
use crate::key_rotation::KEY_ROTATION_SECRET;
use crate::matrix::{RoomEvent, codes};
use crate::verification::{DeviceVerification, VerificationRequest};
use crate::{DeviceId, EventId, Result, RoomId, SecretBytes, UserId, UsirError};

string_id!(
    /// The public master cross-signing key of an account, in unpadded base64
    /// as Matrix shows it. It is public: it may be shown, compared and
    /// stored.
    MasterKey
);

string_id!(
    /// The public key a device encrypts with (its Curve25519 identity key),
    /// in unpadded base64 as Matrix shows it. It stands for the device
    /// itself: only that device can encrypt with it. A device ID is no more
    /// than a name, and the homeserver can give it to another device.
    DeviceKey
);

/// The cross-signing state of the logged-in account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnCrossSigning {
    /// The account's master key on the server; `None` until cross-signing
    /// has been set up.
    pub master_key: Option<MasterKey>,
    /// This device holds the three private cross-signing keys of
    /// `master_key`, because it created them or received them through
    /// verification or recovery: the public keys computed from the private
    /// keys it holds are the account's current ones on the server. False
    /// when it holds keys that the server no longer shows, for example
    /// after another device reset cross-signing or the server replaced the
    /// keys.
    pub has_private_keys: bool,
    /// The account's self-signing key has signed this device.
    pub device_signed: bool,
}

/// A passphrase that opens secret storage: the one derived from a key
/// identity's seed (C7 `usir:recovery:v1`, 43 characters) or one the user
/// chose. Used exactly as given, without normalization.
///
/// Making a key from it is slow on purpose: a second or so on a phone. So it
/// remembers what came of that ([`Self::tried`]), together with its clones,
/// and whoever opens secret storage several times in a row does so with the
/// same one.
///
/// Secret: wiped from memory when the last clone is dropped, with what it
/// remembers, and never shown by `Debug`.
#[derive(Clone)]
pub struct RecoveryPassphrase {
    text: Zeroizing<String>,
    /// By the description of the key.
    tried: Arc<Mutex<Vec<(String, Tried)>>>,
}

/// What came of a [`RecoveryPassphrase`] for one secret storage key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tried {
    /// It opens the key, which is this one.
    Opens(RecoveryKey),
    /// It is the passphrase of another key.
    Wrong,
}

impl RecoveryPassphrase {
    /// The fewest characters (Unicode scalar values) of a passphrase.
    pub const MIN_CHARS: usize = 12;

    /// Takes ownership of `passphrase`. Fails with `InvalidInput`
    /// ([`codes::RECOVERY_PASSPHRASE_TOO_SHORT`]) when it has fewer than
    /// [`Self::MIN_CHARS`] characters.
    pub fn new(passphrase: String) -> Result<Self> {
        let passphrase = Zeroizing::new(passphrase);
        if passphrase.chars().count() < Self::MIN_CHARS {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                codes::RECOVERY_PASSPHRASE_TOO_SHORT,
                format!("a recovery passphrase has at least {} characters", Self::MIN_CHARS),
            ));
        }
        Ok(Self {
            text: passphrase,
            tried: Arc::default(),
        })
    }

    /// The passphrase itself. Keep the borrow short and never log it.
    pub fn expose(&self) -> &str {
        &self.text
    }

    /// What came of it earlier for the key with this description, for a
    /// [`CryptoGateway`] to ask before it makes a key from it. `description`
    /// has all that the passphrase is made into a key with, and the check
    /// value of the key: with anything else in it, it counts as another key.
    pub fn tried(&self, description: &str) -> Option<Tried> {
        let tried = self.tried.lock().unwrap_or_else(PoisonError::into_inner);
        let known = tried.iter().find(|(known, _)| known == description);
        known.map(|(_, tried)| tried.clone())
    }

    /// The description of a key that it opens, the last one that it was found
    /// to; `None` when it remembers none.
    pub fn opened(&self) -> Option<String> {
        let tried = self.tried.lock().unwrap_or_else(PoisonError::into_inner);
        let opened = tried.iter().rfind(|(_, came)| matches!(came, Tried::Opens(_)));
        opened.map(|(description, _)| description.clone())
    }

    /// Remembers what came of it for the key with this description.
    pub fn remember(&self, description: String, came: Tried) {
        let mut tried = self.tried.lock().unwrap_or_else(PoisonError::into_inner);
        tried.retain(|(known, _)| *known != description);
        tried.push((description, came));
    }
}

/// By the passphrase itself, whatever it remembers.
impl PartialEq for RecoveryPassphrase {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl Eq for RecoveryPassphrase {}

impl fmt::Debug for RecoveryPassphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryPassphrase(<hidden>)")
    }
}

/// A recovery key: the secret storage key itself, written as Matrix shows it
/// to people (base58 in groups of four characters), from
/// [`CryptoGateway::generate_recovery_key`] or typed in by the user.
/// Whitespace in it does not matter.
///
/// Secret: wiped from memory when dropped, never shown by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryKey(Zeroizing<String>);

impl RecoveryKey {
    /// Takes ownership of `text`. It is checked when it is used.
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    /// The key as text. Show it to the user once; never log or store it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RecoveryKey(<hidden>)")
    }
}

/// What opens secret storage, or what a new secret storage key is made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecoverySecret {
    /// A passphrase. A new key from it uses PBKDF2 with HMAC-SHA-512
    /// (`m.pbkdf2`), 500000 iterations, 256 bits and a new random salt.
    /// Keys are opened with `m.pbkdf2`, 1 to 1000000 iterations, 256 bits
    /// and a salt of at most 256 bytes, and with no other parameters (C7
    /// `identity.md`).
    Passphrase(RecoveryPassphrase),
    /// A recovery key: the key itself, no derivation.
    Key(RecoveryKey),
}

/// By what a device knows a secret storage key again, and so the secret that
/// opens it, without anything that is under the key and also when the server
/// has it no more ([`CryptoGateway::opens`]): what the server has as the
/// description of the key (`m.secret_storage.key.<ID>`).
///
/// It gives nobody the key. But whoever has it can try passphrases on it, each
/// as slow as opening the key: it is for the server that has it anyway, and for
/// places as private as the app's archive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryKeyCheck {
    /// The initialization vector of the check value: 16 bytes in unpadded
    /// base64.
    pub iv: String,
    /// The check value: 32 bytes in unpadded base64.
    pub mac: String,
    /// How a passphrase is made into the key; `None` when only a recovery key
    /// opens it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<KeyDerivation>,
}

/// How a passphrase is made into a secret storage key: PBKDF2 with
/// HMAC-SHA-512 into 256 bits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyDerivation {
    /// At most 256 bytes.
    pub salt: String,
    /// 1 to 1000000.
    pub iterations: u64,
}

/// What a device noted in the account when it was done with its secret storage
/// ([`CryptoGateway::set_recovery_note`]): the account data
/// [`RECOVERY_NOTE_EVENT_TYPE`] (C7 `identity.md`, "账号里记着什么能恢复它").
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryNote {
    /// The identity of the account that the key backup and the app's secrets
    /// go with.
    pub master_key: MasterKey,
    /// The ID of the secret storage key that brings back that identity and all
    /// that goes with it; `None` when nobody has what opens it.
    #[serde(rename = "key", default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<String>,
}

/// Whether the account's secret storage can restore its keys, from what is
/// stored where and what this device holds; the stored secrets are not
/// decrypted for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    /// No secret storage this app can use: no default key, or its
    /// description is missing, emptied, or has parameters the app does not
    /// open ([`RecoverySecret`]).
    Disabled,
    /// The default key holds the three private cross-signing keys and the key
    /// of the server's current key backup.
    Enabled,
    /// It holds the three private cross-signing keys, but a new device would
    /// not get back what it needs to read earlier messages: the account has
    /// no key backup, the default key does not hold the key of that, or this
    /// device, which holds the account's identity, does not hold it, and so
    /// backs up its room keys nowhere (another device or the server has
    /// replaced the one it backed up to).
    WithoutKeyBackup,
    /// There is a default key, but it lacks some of the private cross-signing
    /// keys, so [`CryptoGateway::recover`] restores nothing.
    Incomplete,
}

/// What [`CryptoGateway::recover`] restored on this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryOutcome {
    /// The private cross-signing keys, and the key of the server's current
    /// key backup: this device signed itself and backs up its room keys
    /// there, and [`CryptoGateway::restore_room_keys_from_backup`] restores
    /// the room keys from there.
    Complete,
    /// The private cross-signing keys only: there is no key backup, or
    /// secret storage holds no key for its current version.
    /// [`CryptoGateway::reset_key_backup`] starts a new version. What secret
    /// storage does hold may be the key of an earlier one, which that takes
    /// the place of: first restore from there
    /// ([`CryptoGateway::restore_room_keys_with`]).
    WithoutKeyBackup,
}

/// How many versions of the key backup before the current one
/// [`CryptoGateway::restore_room_keys_with`] looks at. There is one more
/// after each [`CryptoGateway::reset_key_backup`] that stopped half-way.
pub const EARLIER_KEY_BACKUPS: u64 = 10;

/// The credential of a second verification for Matrix user-interactive
/// auth: what C3 `POST /_usir/client/v1/auth/reauth/verify` answers after
/// `reauth/start` with purpose `matrix_uia` and the UIA session of
/// [`CrossSigningReset::NeedsReauth`]. The server takes it for that session
/// and account only, once, within 10 minutes.
///
/// Secret: wiped from memory when dropped, never shown by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct ReauthCredential(Zeroizing<String>);

impl ReauthCredential {
    /// Takes ownership of `credential`, as the server gave it.
    pub fn new(credential: String) -> Self {
        Self(Zeroizing::new(credential))
    }

    /// The credential itself. Keep the borrow short and never log it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ReauthCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ReauthCredential(<hidden>)")
    }
}

/// How far [`CryptoGateway::submit_cross_signing_reset`] got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrossSigningReset {
    /// The new keys are the account's and this device signed itself with
    /// them: the server asked for no second verification, as for an account
    /// without cross-signing, and as when it already has these very keys
    /// because only the answer of an earlier upload was lost.
    Done,
    /// The server asks for a second verification first, the Matrix UIA
    /// stage `org.usir.reauth`: start it with this session (C3
    /// `reauth/start`, purpose `matrix_uia`), then pass the credential to
    /// [`CryptoGateway::finish_cross_signing_reset`].
    NeedsReauth {
        /// The Matrix UIA session, for `uia_session` of `reauth/start`.
        uia_session: String,
    },
}

/// What [`CryptoGateway::prepare_key_rotation`] could not take along. The
/// messages that only these key backups can decrypt are lost after the
/// rotation: tell the user before it goes on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyRotationPrepared {
    /// Versions of old key backups, newest first, for which the transition
    /// secret had no room: it holds eight.
    pub dropped_backups: Vec<String>,
    /// The server's current key backup version, when neither this device nor
    /// secret storage has the key that reads it.
    pub unreadable_backup: Option<String>,
}

/// What [`CryptoGateway::key_rotation_chain`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyRotationChain {
    /// No transition secret under a key that the secret opens.
    Missing,
    /// It cannot be decrypted or is not one: as good as none.
    Malformed,
    /// A newer app wrote it, and this one cannot read it. It is neither
    /// rewritten nor deleted under this key: ask the user to update the app.
    Newer,
    /// The rotation chain, a canonical JSON array of at least one statement,
    /// oldest first. The statements are not checked (C7 `identity.md`,
    /// "自己的链从哪里读、怎么核对", from step 4 on).
    Chain(canonical_json::Value),
}

/// What became of the key backups from before a key rotation
/// ([`CryptoGateway::finish_key_rotation`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OldKeyBackups {
    /// The transition secret was read. The versions in it that the server
    /// still had are restored and deleted, except those in `left`.
    Restored {
        /// How many room keys this device took from them.
        room_keys: u64,
        /// The versions left on the server, because the key in the
        /// transition secret is not theirs: what they hold is not restored.
        left: Vec<String>,
    },
    /// There is no transition secret: an earlier run finished, or the server
    /// does not show it. Older versions stay on the server, not restored.
    Missing,
    /// The transition secret could not be read, and is deleted. Older
    /// versions stay on the server, not restored.
    Malformed,
    /// A newer app wrote the transition secret: it stays, with the versions
    /// it lists, for an updated app to restore.
    Newer,
}

/// The cross-signing state of another account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerCrossSigning {
    /// The account's current master key; `None` if it has no
    /// cross-signing identity.
    pub master_key: Option<MasterKey>,
    /// The logged-in account has verified this identity. Always false while
    /// a key rotation pauses this device
    /// ([`CryptoGateway::pause_for_key_rotation`]): whoever has the old seed
    /// has the key that signed it as well.
    pub verified: bool,
}

/// The key of one encrypted message, for a report (ADR 0003): one entry of
/// `events` in `MegolmEvidence` of C3
/// (`contracts/http/client-governance.yaml`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageKey {
    /// The encrypted event.
    pub event_id: EventId,
    /// The 32 bytes that C3 calls `message_key`: HMAC-SHA-256, with a key of
    /// 32 zero bytes, over the Megolm ratchet at the event's message index.
    /// It decrypts this message and no other. Never log it.
    pub key: SecretBytes,
}

/// The account's private keys that a device holds, for a backup file (the
/// `secrets.json` of C7 `backup.md`) or for the account's next phone. Every
/// value is the text that secret storage holds for it, standard base64.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivateKeys {
    /// The private cross-signing keys, all three or none.
    pub cross_signing: Option<CrossSigningKeys>,
    /// The key of a key backup.
    pub key_backup: Option<KeyBackupKey>,
}

/// The three private cross-signing keys of an account, as secret storage
/// holds them. Never log them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossSigningKeys {
    /// `m.cross_signing.master`.
    pub master: SecretBytes,
    /// `m.cross_signing.self_signing`.
    pub self_signing: SecretBytes,
    /// `m.cross_signing.user_signing`.
    pub user_signing: SecretBytes,
}

/// The key that decrypts the room keys in one version of the account's key
/// backup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyBackupKey {
    /// The version, as the server names it.
    pub version: String,
    /// `m.megolm_backup.v1`, as secret storage holds it. Never log it.
    pub key: SecretBytes,
}

/// What [`CryptoGateway::import_room_keys`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomKeysImported {
    /// The room keys this device did not have, or had only from a later
    /// message on.
    pub taken: u64,
    /// Those it cannot read: not written as a room key, or of an algorithm
    /// it does not know.
    pub unreadable: u64,
}

/// Cross-signing of the logged-in account and of others.
///
/// As in [`crate::MatrixGateway`], methods added after the first ones have
/// a default that fails with `Unsupported`; the real client and
/// `FakeMatrixClient` implement every method.
///
/// [`Self::held_master_key`], [`Self::last_held_master_key`],
/// [`Self::export_private_keys`] and [`Self::export_room_keys`] need nothing
/// but what the device has stored. They work also once its login is over, so
/// that the next one on the same phone can take the keys of the account over.
#[async_trait]
pub trait CryptoGateway: Send + Sync {
    /// Sets up cross-signing for the logged-in account and signs this device.
    ///
    /// Does nothing when the account already has a cross-signing identity,
    /// so the trust of other devices is never reset; a second device of the
    /// account becomes trusted only through verification (WP4). A separate
    /// step after login, never part of it.
    ///
    /// After a failure it is called again, and goes on where it stopped: the
    /// server may have the identity by then, or this device alone, for which
    /// it is not the account's yet ([`Self::own_cross_signing`]). A device
    /// that has taken the private keys, and stopped before it had signed
    /// itself ([`Self::recover`]), signs itself here, and needs nothing to
    /// open secret storage with for that.
    async fn bootstrap_cross_signing(&self) -> Result<()>;

    /// The cross-signing state of the logged-in account, asked of the server.
    /// The whole answer is about one identity of the account.
    async fn own_cross_signing(&self) -> Result<OwnCrossSigning>;

    /// The master key of the account's identity while this device holds its
    /// three private keys, and `None` otherwise.
    ///
    /// Makes no request, so it is about the identity that this device last
    /// saw. Once the server has shown it another one, the private keys here
    /// belong to it no more and the answer is `None`.
    async fn held_master_key(&self) -> Result<Option<MasterKey>> {
        Err(UsirError::unsupported("held_master_key"))
    }

    /// The master key of the last identity of the account whose three private
    /// keys this device held: after setting up or resetting cross-signing,
    /// [`Self::recover`] and [`Self::import_private_keys`] the new one. `None`
    /// only when it has held none since the login. Makes no request.
    ///
    /// Unlike [`Self::held_master_key`] and [`Self::own_cross_signing`] it
    /// does not follow the server: it stays the same when the server shows
    /// another identity, for which this device drops its private keys. So this
    /// is the one to compare with when the server could be lying.
    ///
    /// It is noted a moment before the private keys are in place, so that no
    /// stop in between brings an earlier one back. So a device that holds none
    /// of its keys has not been told of another identity by that alone: the one
    /// that it last saw ([`Self::peer_cross_signing`]) says so.
    async fn last_held_master_key(&self) -> Result<Option<MasterKey>> {
        Err(UsirError::unsupported("last_held_master_key"))
    }

    /// This device's Ed25519 signature of `message` with its own key, the one
    /// Matrix calls `ed25519:<device ID>`. For what says which device of the
    /// account it comes from (C7 `signing.md`), such as the first message
    /// between two phones face to face, and never for a text that somebody
    /// else chose. Makes no request.
    async fn sign_with_device_key(&self, message: &str) -> Result<[u8; 64]> {
        let _ = message;
        Err(UsirError::unsupported("sign_with_device_key"))
    }

    /// The Ed25519 key that `device`, a device of the account itself, signs
    /// with ([`Self::sign_with_device_key`]), always asked of the server.
    /// `None` when the server shows no such device: it is logged out, or has
    /// not synced yet since its login.
    ///
    /// It is only what the server says, which could make up a device of the
    /// account.
    async fn own_device_signing_key(&self, device: &DeviceId) -> Result<Option<[u8; 32]>> {
        let _ = device;
        Err(UsirError::unsupported("own_device_signing_key"))
    }

    /// The cross-signing identity of `user`. For an account that shares an
    /// encrypted room with this device, and for the logged-in one itself once
    /// this device has begun to sync, the one it last saw, which the server
    /// announces changes of in a sync; for others, asked of the server.
    /// [`Self::fetch_peer_cross_signing`] always asks.
    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning>;

    /// The key of each of `events` in `room`, in their order, for a report
    /// (ADR 0003). Each decrypts its own message alone, neither an earlier
    /// nor a later one of the same Megolm session.
    ///
    /// The session and the message index are only in the server's copy of the
    /// encrypted event, and a server that wants to read a message nobody
    /// reported can answer with that one. So this device decrypts the very
    /// copy it reads them from and gives the key only when `is_shown` says
    /// that this is the message the user chose. The caller compares the
    /// sender, the type and the content with the message it has stored and
    /// shows; not the `encryption`, which can change in between.
    ///
    /// All or nothing: fails with `NotFound` when the server does not show an
    /// event or this device does not know its session, with `InvalidInput`
    /// when an event is not encrypted with Megolm (`m.megolm.v1.aes-sha2`) or
    /// was deleted, with
    /// [`crate::matrix::codes::ROOM_KEY_INDEX_UNAVAILABLE`] when this
    /// device knows the session only from a later message on, and with
    /// `Conflict` [`crate::matrix::codes::EVENT_NOT_AS_SHOWN`] when an event
    /// is another one than the user chose, or cannot be decrypted at all.
    async fn message_keys(
        &self,
        room: &RoomId,
        events: &[EventId],
        is_shown: &(dyn for<'e> Fn(&'e RoomEvent) -> bool + Send + Sync),
    ) -> Result<Vec<MessageKey>> {
        let _ = (room, events, is_shown);
        Err(UsirError::unsupported("message_keys"))
    }

    /// The account's private keys that this device holds: the cross-signing
    /// keys while it holds all three of the identity it last saw (as
    /// [`Self::held_master_key`]), and the key of the key backup it uploads
    /// to. Makes no request.
    ///
    /// Fails with `Unavailable` [`codes::KEY_ROTATION_UNDER_WAY`] while a key
    /// rotation pauses this device: these would be keys that are about to
    /// go. Finish the rotation first.
    async fn export_private_keys(&self) -> Result<PrivateKeys> {
        Err(UsirError::unsupported("export_private_keys"))
    }

    /// Takes the account's private keys from a backup file or from the
    /// account's other phone, when the caller has found that the account
    /// itself wrote them (C7 `backup.md`, "先认出是谁写的"). It finds that by
    /// what it has recorded itself, not by [`Self::own_cross_signing`] or
    /// [`Self::held_master_key`], which follow what the server shows.
    ///
    /// The cross-signing keys must be the account's current ones on the
    /// server, all three. A device that has held those of an identity before
    /// takes no others from here, whatever the server shows: a server could
    /// show an identity from before a reset again, and the own old file has
    /// its private keys. So after a reset on another phone this one first
    /// gets the new keys with [`Self::recover`], and then takes the file.
    ///
    /// This device then takes them just as [`Self::recover`] takes those from
    /// secret storage: with a look at the server first, without the trust in
    /// other devices that this device alone noted, and signing itself. Keys
    /// without cross-signing keys need a device that holds the current ones
    /// already.
    ///
    /// Of the backup key only the key itself counts, and only when it is the
    /// one of the server's current key backup version. Answers
    /// [`RecoveryOutcome::Complete`] when this device holds the key of that
    /// version afterwards, be it from `keys` or from before.
    ///
    /// Fails, and changes nothing, with `Conflict`
    /// [`codes::CROSS_SIGNING_MISMATCH`] for the keys of another identity,
    /// with `Conflict` [`codes::CROSS_SIGNING_KEYS_MISSING`] when neither
    /// `keys` nor this device has the current ones, and with `Unavailable`
    /// [`codes::KEY_ROTATION_UNDER_WAY`] while a key rotation pauses this
    /// device. That does not cover the private keys that this device drops,
    /// here as after any sync, when the server shows another identity than
    /// theirs. Can be run again.
    async fn import_private_keys(&self, keys: &PrivateKeys) -> Result<RecoveryOutcome> {
        let _ = keys;
        Err(UsirError::unsupported("import_private_keys"))
    }

    /// Every room key this device has, each from the earliest message on that
    /// it decrypts: the `ExportedSessionData` of the Matrix specification
    /// ("Key exports"), without the encryption that a file of them has there.
    /// In no particular order. Never log one.
    ///
    /// The phone reads them as the stream is read, a part at a time: all of
    /// them may not fit into its memory. So reading can fail in the middle, and
    /// then the stream goes on where it was: whoever gives up at an error does
    /// not have all. Room keys that come meanwhile may be left out.
    async fn export_room_keys(&self) -> Result<BoxStream<'static, Result<Json>>> {
        Err(UsirError::unsupported("export_room_keys"))
    }

    /// Takes `room_keys`, each as [`Self::export_room_keys`] writes them:
    /// those this device does not have, or has only from a later message on.
    /// What it cannot read is left out and counted, and so is a room key
    /// under the ID of another session, which would keep the real one out. A
    /// caller with many hands them over in parts. Can be run again.
    ///
    /// Nobody vouches for where they come from: messages they decrypt have no
    /// `sender_master_key` ([`crate::matrix::EventEncryption::Decrypted`]),
    /// and a history invite does not hand them over until this device sees
    /// them used (ADR 0009). They count as not backed up, so this device
    /// uploads them to its key backup after its next syncs.
    async fn import_room_keys(&self, room_keys: Vec<Json>) -> Result<RoomKeysImported> {
        let _ = room_keys;
        Err(UsirError::unsupported("import_room_keys"))
    }

    /// The current cross-signing identity of `user`, always asked of the
    /// server. [`Self::peer_cross_signing`] answers for an account this
    /// device shares an encrypted room with from what it last saw, which
    /// can be a sync behind a change.
    ///
    /// No master key in the answer means that `user` has none. When the
    /// account's server has nothing of `user` and theirs does not answer it,
    /// this fails with `Unavailable`
    /// [`OTHER_SERVER_UNREACHABLE`](crate::matrix::codes::OTHER_SERVER_UNREACHABLE).
    async fn fetch_peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        let _ = user;
        Err(UsirError::unsupported("fetch_peer_cross_signing"))
    }

    /// A new random recovery key, for [`Self::enable_recovery`] or
    /// [`Self::change_recovery_secret`].
    /// Makes no request and stores nothing: show it to the user once, and
    /// keep it until the call that sets it up has succeeded, so that a
    /// failed call can be run again with the same key.
    fn generate_recovery_key(&self) -> Result<RecoveryKey> {
        Err(UsirError::unsupported("generate_recovery_key"))
    }

    /// What the user typed, as a recovery key; `None` when it is none, such as
    /// a passphrase. A recovery key has a prefix and a check digit, so a
    /// mistake in one shows; the white space in it does not matter. Makes no
    /// request.
    fn read_recovery_key(&self, text: &str) -> Result<Option<RecoveryKey>> {
        let _ = text;
        Err(UsirError::unsupported("read_recovery_key"))
    }

    /// The state of the account's secret storage, asked of the server.
    async fn recovery_state(&self) -> Result<RecoveryState> {
        Err(UsirError::unsupported("recovery_state"))
    }

    /// What the account's default secret storage key is known by, asked of the
    /// server: a passphrase opens it when that says how to make one into the
    /// key ([`RecoveryKeyCheck::passphrase`]), and otherwise only a recovery key
    /// does. `None` without a key that this app can use
    /// ([`RecoveryState::Disabled`]).
    async fn default_recovery_key(&self) -> Result<Option<RecoveryKeyCheck>> {
        Err(UsirError::unsupported("default_recovery_key"))
    }

    /// The ID of the account's default secret storage key, asked of the
    /// server; `None` when there is none. It changes with every new default
    /// key, so it tells whether what this device keeps is from the current
    /// one. It says nothing about whether the key can be opened.
    async fn default_recovery_key_id(&self) -> Result<Option<String>> {
        Err(UsirError::unsupported("default_recovery_key_id"))
    }

    /// What was noted last of the account's secret storage
    /// ([`Self::set_recovery_note`]), asked of the server; `None` when there is
    /// nothing that this app can read. The server can make it up, so it is
    /// for what the user is told, and nothing that is to stay secret can
    /// depend on it.
    async fn recovery_note(&self) -> Result<Option<RecoveryNote>> {
        Err(UsirError::unsupported("recovery_note"))
    }

    /// Notes in the account which identity its secret storage and its key
    /// backup are set up for, and what brings all of it back. Whoever sets
    /// them up does this last. It takes many requests, and
    /// [`Self::recovery_state`] does not tell at which of them it stopped: not
    /// whether the keys that are there are those of the present identity, nor
    /// whether the app's own secrets are there too. While the note has another
    /// identity or another key than the account, something is missing.
    async fn set_recovery_note(&self, note: &RecoveryNote) -> Result<()> {
        let _ = note;
        Err(UsirError::unsupported("set_recovery_note"))
    }

    /// Whether `secret` opens one of the account's secret storage keys that
    /// the app can use: the default one, or another that a secret has a copy
    /// under. [`Self::enable_recovery`] and
    /// [`Self::create_default_recovery_key`] go on with such a key, whatever
    /// the server still knows from under it, and make a new one only for a
    /// `secret` that opens none.
    async fn opens_recovery_key(&self, secret: &RecoverySecret) -> Result<bool> {
        let _ = secret;
        Err(UsirError::unsupported("opens_recovery_key"))
    }

    /// Whether `secret` opens the key that `check` is of, wherever that key is
    /// by now. `false` for one with parameters that the app does not open.
    /// Fails with `InvalidInput` [`codes::RECOVERY_KEY_MALFORMED`] for text
    /// that is not a recovery key. Makes no request; as slow as opening a key
    /// for a passphrase that has not been tried on this one before.
    async fn opens(&self, secret: &RecoverySecret, check: &RecoveryKeyCheck) -> Result<bool> {
        let _ = (secret, check);
        Err(UsirError::unsupported("opens"))
    }

    /// By what to know `secret` again later ([`Self::opens`]): a key that a
    /// passphrase remembers to open, or else one made up for this, which
    /// nothing is under and no server has. Makes no request.
    async fn recovery_key_check(&self, secret: &RecoverySecret) -> Result<RecoveryKeyCheck> {
        let _ = secret;
        Err(UsirError::unsupported("recovery_key_check"))
    }

    /// Sets up secret storage with a new default key made from `secret`, and
    /// stores under it the three private cross-signing keys of this device
    /// and the key of its key backup when it backs up to the server's
    /// current version. Needs the private keys: fails with `Conflict`
    /// ([`codes::CROSS_SIGNING_KEYS_MISSING`]) unless
    /// [`OwnCrossSigning::has_private_keys`].
    ///
    /// Starts over without the current secret: the secrets it stores lose
    /// their copies under other keys, and descriptions of keys that no
    /// secret uses any more are emptied. Secrets it cannot store itself
    /// (the app's own ones from [`Self::set_secret`], or a backup key this
    /// device does not have) stay under their earlier key; when the current
    /// secret is known, [`Self::change_recovery_secret`] keeps everything.
    /// Can be run again after a failure: a key that `secret` opens (the
    /// default, or one that secrets have copies under) is used again instead
    /// of a new one. So after a reset of cross-signing outside a key
    /// rotation, the secret of the default key stores the new private keys
    /// under that key and leaves the app's own secrets there as they are.
    ///
    /// Fails with `Unavailable` [`codes::KEY_ROTATION_UNDER_WAY`] while a key
    /// rotation pauses this device: it would store what the old secret
    /// opened. [`Self::store_cross_signing_keys`] stores the new keys.
    ///
    /// Answers the key itself, the one that `secret` opened or was made into,
    /// for the calls that follow: a passphrase is slow, as every call derives
    /// the key from it again. Only a call that may make another key, as this
    /// one may, needs the passphrase itself, which would not open a key that
    /// is made from the answer. The answer is as secret as `secret` is: drop
    /// it after those calls, and show it to nobody.
    async fn enable_recovery(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        let _ = secret;
        Err(UsirError::unsupported("enable_recovery"))
    }

    /// Restores the account's keys on this device from secret storage: the
    /// three private cross-signing keys, with which it then signs itself,
    /// and the key of the server's current key backup if secret storage
    /// holds it.
    ///
    /// The keys come from the default key or, when `secret` does not open
    /// it, from another key that a secret has a copy under: a change of the
    /// secret that stopped before its new key became the default left copies
    /// there, which the new secret opens. In a key rotation that is the
    /// transition secret alone until step 5, so the new secret then answers
    /// [`codes::RECOVERY_INCOMPLETE`].
    ///
    /// Right before and right after it takes the private keys, also when it
    /// holds them already, this device forgets which of the account's other
    /// devices were trusted on this device alone, and it drops the backup
    /// keys that other devices sent it (C7 `identity.md`,
    /// "换私钥时清掉以前的信任"): the server may give a new phone the ID of an
    /// old one, whose store it then goes on using. Devices that were verified
    /// under the current keys stay verified, as those keys signed them.
    ///
    /// Fails with `Conflict` [`codes::RECOVERY_DISABLED`] without usable
    /// secret storage; `Conflict` [`codes::RECOVERY_PARAMS_REJECTED`] when
    /// the default key's description has parameters the app does not open
    /// (see [`RecoverySecret`]), checked before any key derivation;
    /// `InvalidInput` [`codes::RECOVERY_KEY_MALFORMED`] for text that is not
    /// a recovery key and [`codes::RECOVERY_SECRET_WRONG`] when `secret`
    /// opens none of the keys; `Conflict` [`codes::RECOVERY_INCOMPLETE`]
    /// when the key it opens lacks a cross-signing key; and `Conflict`
    /// [`codes::CROSS_SIGNING_MISMATCH`] when the stored keys are not the
    /// account's current ones on the server, or are those of an identity that
    /// this device held before the one it held last: the account has replaced
    /// that one, and a server that shows it again, with the secret storage of
    /// that time, would undo the reset. That changes nothing on this device.
    /// An unreadable backup key only leaves the key backup out.
    ///
    /// When the key backup version it restores is another than the one
    /// this device backed up to, every room key of this device counts as
    /// not backed up there, so that [`Self::finish_key_rotation`] waits for
    /// them; an upload round under way ends first, as its answer would
    /// count room keys as backed up again. From then on this device uploads
    /// to the restored version.
    async fn recover(&self, secret: &RecoverySecret) -> Result<RecoveryOutcome> {
        let _ = secret;
        Err(UsirError::unsupported("recover"))
    }

    /// Replaces the default key with a new one made from `new` (a new key ID
    /// and, for a passphrase, a new salt): re-encrypts every secret under it
    /// (the private cross-signing keys, the backup key and the app's own
    /// secrets from [`Self::set_secret`]), makes it the default, then
    /// removes from each secret its copies under other keys and empties the
    /// descriptions of keys that no secret uses any more. The cross-signing
    /// keys and the backup key come from this device when it holds the
    /// current ones, otherwise from secret storage. `current` opens the
    /// default key; errors as [`Self::recover`].
    ///
    /// Not for a key rotation: this keeps the account's keys, and whoever
    /// had the old secret keeps them too. Fails with `Unavailable`
    /// [`codes::KEY_ROTATION_UNDER_WAY`] while one pauses this device.
    ///
    /// Can be run again with the same arguments after a failure at any
    /// step: a key that `new` opens (the default, or one that secrets have
    /// copies under) is taken as the new key, and `current` may then open
    /// an earlier key that a secret still uses.
    async fn change_recovery_secret(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<()> {
        let _ = (current, new);
        Err(UsirError::unsupported("change_recovery_secret"))
    }

    /// Restores on this device the room keys of the key backup version whose
    /// key it holds, usually the server's current one: the Megolm sessions
    /// it does not have, or has only from a later message index, of every
    /// room this device knows from its syncs (rooms it is in or was invited
    /// to, and rooms it saw the account leave) except those it knows to be
    /// unencrypted. Answers how many it imported, 0 when it had them all. The
    /// other rooms keep their sessions in the backup only: those the account
    /// left before this device logged in, and those the account joined since
    /// this device's last sync. So sync right before.
    ///
    /// Needs on this device the key of a version that the server still
    /// has: the current one, which [`Self::recover`] restores
    /// ([`RecoveryOutcome::Complete`]) and [`Self::reset_key_backup`] makes,
    /// or an earlier one while the current one holds no room keys. Fails
    /// with `NotFound` (`M_NOT_FOUND`) when the account has no key backup,
    /// and with `Conflict` [`codes::BACKUP_KEY_MISSING`] when this device has
    /// no key, one of a version the server no longer has, or one of an
    /// earlier version while the current one holds room keys; then
    /// [`Self::recover`] first, as a device that starts a version stores its
    /// key in secret storage. When that answers
    /// [`RecoveryOutcome::WithoutKeyBackup`], secret storage holds no key of
    /// the current version, as when the [`Self::reset_key_backup`] that
    /// started it failed before storing it and was not run again: only the
    /// device it ran on can read that version, and a run there again stores
    /// a key. Then fails with `Conflict` [`codes::NOT_SYNCED`] while this
    /// device has not completed a sync: it knows no rooms yet, and 0 would
    /// read as "it had them all". Nothing is imported then.
    ///
    /// An earlier version counts because of a [`Self::reset_key_backup`]
    /// whose answer was lost: the server then has a newer version whose key
    /// no device holds and which holds nothing, and the restore takes the
    /// room keys of the version before it, which this device holds. Once the
    /// current version holds room keys, as after another device started it
    /// and uploaded to it, only its key will do: a restore from the earlier
    /// version would leave them unread. So a restore that succeeds has read
    /// the current version, or an earlier one while the current one held
    /// nothing.
    ///
    /// The imported sessions count as backed up in that version, and not
    /// as seen used: a history invite
    /// ([`crate::MatrixGateway::invite_with_history`]) hands one over only
    /// once this device has seen it used at or after the cutoff, in a sync,
    /// a fetched event or by paging back (ADR 0009).
    ///
    /// No request is retried: one that fails ends the call with its error,
    /// and the sessions imported until then stay. Can be run again; what
    /// this device has is not imported twice.
    ///
    /// The old key backups of a key rotation are restored by
    /// [`Self::finish_key_rotation`] instead.
    async fn restore_room_keys_from_backup(&self) -> Result<u64> {
        Err(UsirError::unsupported("restore_room_keys_from_backup"))
    }

    /// Restores room keys as [`Self::restore_room_keys_from_backup`] does, but
    /// with the key that secret storage has for a key backup, under a key that
    /// `secret` opens. This device takes neither that key nor an identity, and
    /// uploads nothing there. For what a key backup still holds when its key is
    /// about to go from secret storage and [`Self::recover`] does not give it
    /// to this device:
    ///
    /// - the private keys next to it are not those of the account's identity
    ///   ([`codes::CROSS_SIGNING_MISMATCH`]): a reset stopped right after the
    ///   server had taken the new identity, and nobody has the private keys of
    ///   that;
    /// - it is of a version before the current one
    ///   ([`RecoveryOutcome::WithoutKeyBackup`]): a [`Self::reset_key_backup`]
    ///   stopped before it stored the new key, or another app of the user has
    ///   started that version and stored its key nowhere.
    ///
    /// Takes the server's current version, or else the last one before it that
    /// a key there belongs to, of at most [`EARLIER_KEY_BACKUPS`]. What it
    /// imports does not count as backed up, so that this device uploads it to
    /// the version that it backs up to.
    ///
    /// Fails with `NotFound` (`M_NOT_FOUND`) when the account has no key
    /// backup, with `Conflict` [`codes::BACKUP_KEY_MISSING`] when no key of
    /// one of these versions is there, or `secret` does not open it, and then
    /// with `Conflict` [`codes::NOT_SYNCED`], as that one does.
    async fn restore_room_keys_with(&self, secret: &RecoverySecret) -> Result<u64> {
        let _ = secret;
        Err(UsirError::unsupported("restore_room_keys_with"))
    }

    /// Starts a new version of the key backup with a new key, uploads all
    /// room keys of this device to it, and then stores the new key in secret
    /// storage under the current default key, opened with `recovery` (errors
    /// as [`Self::recover`]), in the place of the old backup key.
    ///
    /// In this order, as this device may be lost in between: the old key
    /// leads to the version before ([`Self::restore_room_keys_with`]) until
    /// the new one, which takes its place, leads to all of it. An upload that
    /// fails or takes more than some seconds does not hold that up: it goes
    /// on in the background, also after a restart. Nor does the key wait for
    /// it while a key rotation pauses this device: then the transition
    /// secret has the old one.
    ///
    /// As soon as the new version is there, and before that upload, it does
    /// what [`Self::discard_outbound_room_keys`] does: whoever has the key of
    /// an earlier version may have the sessions in use as well, and reads
    /// nothing that this device sends from then on.
    ///
    /// Earlier versions stay on the server; what only they hold reaches the
    /// new version only through a device that restored it first
    /// ([`Self::restore_room_keys_from_backup`], or in a key rotation
    /// [`Self::finish_key_rotation`]).
    ///
    /// First lets the upload to the earlier version catch up: a request of
    /// it that reached the server after the new version would stop this
    /// device's upload to the new one ([`codes::BACKUP_UPLOAD_STOPPED`]). A
    /// round under way ends, or one runs for the room keys not uploaded
    /// there yet, which takes as long as their upload: little right after a
    /// sync, all of them when this runs again after a run that started a
    /// version and then failed. That leaves only a sync that ends just
    /// then. Then drops the backup keys that other devices sent to this one:
    /// matrix-sdk would switch to such a key once the server shows its
    /// version as the current one.
    ///
    /// While a key rotation pauses this device (step 5.2) nothing waits to
    /// be uploaded to the earlier version, and the new one is the only one
    /// this device uploads to until [`Self::resume_after_key_rotation`]. It
    /// then fails with `Unavailable` [`codes::KEY_ROTATION_UNDER_WAY`], and
    /// starts nothing, until this device has reset cross-signing: until the
    /// account's master key is the one of the last
    /// [`Self::start_cross_signing_reset`] since the pause began and this
    /// device holds all three private keys. Before that, matrix-sdk would
    /// hand the new key to devices that whoever has the old seed signed. It
    /// is not enough that the server shows another master key than before,
    /// as it can show one of its own, nor that this device holds the private
    /// keys of that, as an old phone may have handed them over.
    ///
    /// Can be run again after a failure; each run starts another version.
    async fn reset_key_backup(&self, recovery: &RecoverySecret) -> Result<()> {
        let _ = recovery;
        Err(UsirError::unsupported("reset_key_backup"))
    }

    /// The app's secret `name`, decrypted with the first key that
    /// `recovery` opens of those the secret has copies under, the default
    /// first, and `None` when it opens only the default key and there is no
    /// copy under it; errors as [`Self::recover`], of which
    /// [`codes::RECOVERY_INCOMPLETE`] says that the copy is damaged. Names are
    /// `org.usir.` and up to 64 lower-case letters, digits, `.` and `_`, for
    /// example `org.usir.record_key` (C7 `sealed-record.md`); other names, and
    /// `org.usir.key_rotation` ([`Self::key_rotation_chain`]), fail with
    /// `InvalidInput`.
    async fn secret(&self, recovery: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        let _ = (recovery, name);
        Err(UsirError::unsupported("secret"))
    }

    /// Stores the app's secret `name` (as in [`Self::secret`]) under the
    /// current default key opened with `recovery`, replacing earlier
    /// values and removing its copies under other keys. The value is UTF-8
    /// text of at most 64 KiB, as Matrix secrets are text: other values
    /// fail with `InvalidInput`. The name is also listed in the account
    /// data `org.usir.secret_names` (`{"names": [...]}`), so that
    /// [`Self::change_recovery_secret`] on any device re-encrypts it, and
    /// [`Self::finish_key_rotation`] removes what is left under an old key.
    ///
    /// While a key rotation pauses this device, fails with `Unavailable`
    /// [`codes::KEY_ROTATION_UNDER_WAY`] until cross-signing is reset, as
    /// [`Self::reset_key_backup`] does.
    async fn set_secret(&self, recovery: &RecoverySecret, name: &str, value: &SecretBytes) -> Result<()> {
        let _ = (recovery, name, value);
        Err(UsirError::unsupported("set_secret"))
    }

    /// The account's private master cross-signing key from secret storage,
    /// for signing the identity declaration (C7 `identity.md`): the value of
    /// `m.cross_signing.master`, the 32-byte seed of the key in unpadded
    /// standard base64, decrypted as in [`Self::secret`] (and with its
    /// errors). `None` when it is not stored under a key that `recovery`
    /// opens. Fails with `Conflict`
    /// [`codes::CROSS_SIGNING_MISMATCH`] when it is not the account's
    /// current master key on the server. Wipe it after use; never log it.
    async fn cross_signing_master_secret(&self, recovery: &RecoverySecret) -> Result<Option<SecretBytes>> {
        let _ = recovery;
        Err(UsirError::unsupported("cross_signing_master_secret"))
    }

    /// Asks the other devices of the account that its identity has signed to
    /// verify this one, which does not hold its private keys
    /// ([`crate::verification`]). Asks them again now and then until one
    /// accepts or ten minutes are over: a device that was off for a while
    /// learns of this one only after its first sync.
    ///
    /// Ends another verification of this device that is under way.
    ///
    /// Fails with `NotFound` when the server shows no other device that the
    /// identity has signed, or no identity; with `InvalidInput` when this
    /// device holds the keys already; with `Conflict`
    /// [`codes::CROSS_SIGNING_MISMATCH`] when the server shows an identity
    /// that this device knows to be replaced, whose keys would undo that; and
    /// with `Unavailable` [`codes::KEY_ROTATION_UNDER_WAY`] while a key
    /// rotation pauses this device. When the server cannot be reached for the
    /// question, that is an error as well.
    async fn request_verification(&self) -> Result<Arc<dyn DeviceVerification>> {
        Err(UsirError::unsupported("request_verification"))
    }

    /// The requests of other devices that wait for an answer here: the whole
    /// list first, then the newest on every change. One goes when it is
    /// answered, on any device, when it is withdrawn, and after ten minutes.
    ///
    /// None are listed while this device cannot give the keys: it does not
    /// hold the current ones, or a key rotation pauses it.
    fn verification_requests(&self) -> BoxStream<'static, Vec<VerificationRequest>> {
        stream::iter([Vec::new()]).boxed()
    }

    /// Accepts the request with this ID ([`VerificationRequest::id`]). Ends
    /// another verification of this device that is under way. Fails with
    /// `NotFound` when the request is not in the list any more.
    async fn accept_verification(&self, id: &str) -> Result<Arc<dyn DeviceVerification>> {
        let _ = id;
        Err(UsirError::unsupported("accept_verification"))
    }

    /// Declines the request with this ID, which ends the verification on the
    /// device that asks. Does nothing when it is not in the list any more.
    async fn decline_verification(&self, id: &str) -> Result<()> {
        let _ = id;
        Err(UsirError::unsupported("decline_verification"))
    }

    /// Step 2 of a key rotation (C7 `identity.md`): makes a key from `new`
    /// and writes a single secret under it, the transition secret
    /// `org.usir.key_rotation`. It holds `chain`, the rotation statements from
    /// the root key to the new key, and the private keys of the key backups
    /// from before the rotation. Nothing changes under the current keys, and
    /// the default key stays, so `current` still opens everything.
    ///
    /// The backup keys come from this device and from what `current` opens:
    /// the key of the server's current version, a key this device still has
    /// of another version, and those in the transition secret of an earlier
    /// rotation that did not get to its end. When `current` opens nothing,
    /// what it would have opened counts as not found.
    /// [`KeyRotationPrepared`] says what could not be taken along.
    ///
    /// Reads back the description of a new key and the secret, and writes
    /// the secret once more when the server shows something else.
    ///
    /// Fails with `InvalidInput` when `chain` is not a canonical JSON array
    /// of at least one statement (the statements are not checked), and when
    /// `new` opens the default key; with `Unsupported`
    /// [`codes::KEY_ROTATION_NEWER`] when the key that `new` opens holds the
    /// transition secret of a newer app; and with `Unavailable`
    /// [`codes::SECRET_NOT_KEPT`] when the server does not show what was
    /// written. Can be run again with the same arguments: it then takes the
    /// key that `new` opens and keeps the backup keys in its transition
    /// secret.
    async fn prepare_key_rotation(
        &self,
        current: &RecoverySecret,
        new: &RecoverySecret,
        chain: &canonical_json::Value,
    ) -> Result<KeyRotationPrepared> {
        let _ = (current, new, chain);
        Err(UsirError::unsupported("prepare_key_rotation"))
    }

    /// The rotation chain in the transition secret, read with a key that
    /// `recovery` opens: for a phone restored with the new mnemonic, which has
    /// no chain of its own yet, and for a look at what a rotation left before
    /// another one starts. Never hands out the backup keys there. Errors as
    /// [`Self::secret`].
    async fn key_rotation_chain(&self, recovery: &RecoverySecret) -> Result<KeyRotationChain> {
        let _ = recovery;
        Err(UsirError::unsupported("key_rotation_chain"))
    }

    /// Step 3 of a key rotation, before it is submitted: holds back what
    /// would give whoever has the old seed more than they have already, until
    /// [`Self::resume_after_key_rotation`].
    ///
    /// - Room keys go to no key backup but the one that
    ///   [`Self::reset_key_backup`] starts during the pause.
    /// - Messages in encrypted rooms are not sent and fail with `Unavailable`
    ///   [`codes::KEY_ROTATION_UNDER_WAY`]: the room keys would also go to
    ///   devices that the old self-signing key signed.
    /// - [`PeerCrossSigning::verified`] is false.
    /// - Other devices of the account that ask for a room key get none.
    /// - Backup keys that other devices of the account send are not taken.
    /// - No other device is verified, and a verification under way ends:
    ///   [`Self::request_verification`] and [`Self::accept_verification`] fail.
    /// - [`Self::enable_recovery`] and [`Self::change_recovery_secret`] fail.
    ///   So do [`Self::reset_key_backup`] and [`Self::set_secret`] until the
    ///   account has the master key of the last
    ///   [`Self::start_cross_signing_reset`] on this device since the pause
    ///   began and this device holds its private keys: any other identity
    ///   may be the server's doing.
    ///
    /// Then waits for the upload to the old key backup that is under way, if
    /// there is one: until it ends, whether or not it succeeds, but at most
    /// 10 seconds. Its room keys are from before the pause, and a server that
    /// never answers must not hold up the rotation. Asks the server nothing
    /// itself.
    ///
    /// The pause outlives restarts: a rotation whose answer was lost may have
    /// succeeded. The client keeps it and heeds it before anything else when
    /// the session is restored. An app that starts and has no rotation under
    /// way resumes. Can be run again during the pause; what was reset and
    /// started since stays noted. A phone restored with the new mnemonic
    /// halfway through a rotation has nothing old to hold back and needs no
    /// pause.
    async fn pause_for_key_rotation(&self) -> Result<()> {
        Err(UsirError::unsupported("pause_for_key_rotation"))
    }

    /// Ends the pause of [`Self::pause_for_key_rotation`]: in step 5.4, once
    /// the new identity declaration is published, and when the server refused
    /// the rotation. Does nothing without a pause.
    async fn resume_after_key_rotation(&self) -> Result<()> {
        Err(UsirError::unsupported("resume_after_key_rotation"))
    }

    /// Whether a key rotation pauses this device, also since before a
    /// restart.
    fn paused_for_key_rotation(&self) -> Result<bool> {
        Err(UsirError::unsupported("paused_for_key_rotation"))
    }

    /// Gives up a key rotation before the server took it: ends the pause
    /// ([`Self::resume_after_key_rotation`]), deletes the transition secret
    /// under the key that `new` opens and empties the description of that
    /// key. The rest was never touched.
    ///
    /// Fails with `InvalidInput`, and changes nothing, when `new` opens the
    /// default key: the rotation is past step 4 then. When `new` opens no
    /// key, only the pause ends. Can be run again.
    async fn abandon_key_rotation(&self, new: &RecoverySecret) -> Result<()> {
        let _ = new;
        Err(UsirError::unsupported("abandon_key_rotation"))
    }

    /// Step 4 of a key rotation: makes the key that `new` opens the default,
    /// although nothing is under it yet but the transition secret. What is
    /// under other keys stays there until [`Self::finish_key_rotation`].
    ///
    /// Fails with `InvalidInput` [`codes::RECOVERY_SECRET_WRONG`] when `new`
    /// opens none of the keys that a secret has a copy under, and otherwise as
    /// [`Self::recover`] does for want of a key: nothing changes then. Can be
    /// run again.
    async fn set_default_recovery_key(&self, new: &RecoverySecret) -> Result<()> {
        let _ = new;
        Err(UsirError::unsupported("set_default_recovery_key"))
    }

    /// Makes the key that `secret` opens the default, or when it opens none, a
    /// new key made from it: for a phone that logged in with the account's
    /// current mnemonic, while [`Self::recover`] finds no key that it opens
    /// (C7 `identity.md`, "恢复"), as there never was one or the server does
    /// not show it. A new key holds nothing: step 5 of a key rotation comes
    /// next, from the reset of cross-signing on. Can be run again.
    ///
    /// Answers the key itself, as [`Self::enable_recovery`] does.
    async fn create_default_recovery_key(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        let _ = secret;
        Err(UsirError::unsupported("create_default_recovery_key"))
    }

    /// Makes new cross-signing keys for the account in this client's memory
    /// and answers their master key. Nothing else changes yet: not the
    /// server, and not the private keys this device holds. Needs none of the
    /// current private keys, so it also helps a device that cannot recover
    /// them.
    ///
    /// Store the master key before going on. After a restart half-way, the
    /// reset is done when that is the account's master key and this device
    /// holds its private keys ([`Self::own_cross_signing`]), if need be after
    /// another [`Self::submit_cross_signing_reset`]; go on with
    /// [`Self::store_cross_signing_keys`] then, and start over in every other
    /// case. Nothing less will do: a server can show any master key, and
    /// another device can send the private keys of the old one.
    ///
    /// The keys wait for [`Self::submit_cross_signing_reset`]. They are lost
    /// when the app stops, except while an upload of them has had no answer,
    /// and another call replaces them.
    async fn start_cross_signing_reset(&self) -> Result<MasterKey> {
        Err(UsirError::unsupported("start_cross_signing_reset"))
    }

    /// Uploads the keys of the last [`Self::start_cross_signing_reset`]: the
    /// account's identity changes, which its contacts see.
    ///
    /// Answers [`CrossSigningReset::Done`] when the server took the keys, and
    /// [`CrossSigningReset::NeedsReauth`] when it asks for a second
    /// verification first; the keys then go on waiting, for
    /// [`Self::finish_cross_signing_reset`] or for another call of this,
    /// which starts another UIA session. When the answer to an upload was
    /// lost, this uploads the same keys again. It does so after a restart as
    /// well, once the account shows them: this device stores the keys of an
    /// upload until it has the answer, and counts them as none of its own
    /// before. Fails with `Conflict`
    /// [`codes::CROSS_SIGNING_RESET_NOT_STARTED`] when no keys wait, and with
    /// `Unsupported` when the server asks for a verification other than the
    /// single stage `org.usir.reauth` (a server that is not a U社 one).
    ///
    /// Once the server has taken the keys, this device takes them as its own
    /// and signs itself. Right before that, and once more right after, it
    /// forgets which of the account's other devices were trusted on this
    /// device alone, and it drops the backup keys that other devices sent it
    /// (C7 `identity.md`, "换私钥时清掉以前的信任"); otherwise matrix-sdk would
    /// hand the new private keys to an old phone that was verified once. A
    /// reset that the server refuses changes none of that. The other devices
    /// of the account now hold keys that are no longer the account's, and
    /// lose their signature ([`OwnCrossSigning::has_private_keys`] and
    /// [`OwnCrossSigning::device_signed`] are false there). Secret storage
    /// still has the old private keys until
    /// [`Self::store_cross_signing_keys`].
    async fn submit_cross_signing_reset(&self) -> Result<CrossSigningReset> {
        Err(UsirError::unsupported("submit_cross_signing_reset"))
    }

    /// Uploads the keys as [`Self::submit_cross_signing_reset`] does, with the
    /// credential of the second verification for its UIA session.
    ///
    /// Fails with `Conflict` [`codes::CROSS_SIGNING_RESET_NOT_STARTED`]
    /// when no keys wait for a second verification (none submitted, finished
    /// already, or started before the app stopped), and with `Forbidden`
    /// [`codes::REAUTH_REFUSED`] when the server refuses the credential
    /// (expired, used, or of another account or session): the new keys keep
    /// waiting, and another second verification for the same UIA session
    /// gives a credential to try again with. When the answer is lost, submit
    /// again.
    async fn finish_cross_signing_reset(&self, credential: &ReauthCredential) -> Result<()> {
        let _ = credential;
        Err(UsirError::unsupported("finish_cross_signing_reset"))
    }

    /// Stores the three private cross-signing keys this device holds under
    /// the default key, opened with `recovery` (errors as [`Self::recover`]).
    /// Nothing else is stored, above all not the key of the key backup, which
    /// is still the old one at this point of a key rotation. Copies under
    /// other keys stay, so that [`Self::finish_key_rotation`] finds the old
    /// key by them. Also signs this device when a stop right after the
    /// upload left it unsigned.
    ///
    /// `master_key` is what [`Self::start_cross_signing_reset`] answered:
    /// fails with `Conflict` [`codes::CROSS_SIGNING_MISMATCH`] when the
    /// server shows another master key for the account, and with
    /// [`codes::CROSS_SIGNING_KEYS_MISSING`] when this device does not hold
    /// its private keys, and stores nothing then. Can be run again.
    async fn store_cross_signing_keys(&self, recovery: &RecoverySecret, master_key: &MasterKey) -> Result<()> {
        let _ = (recovery, master_key);
        Err(UsirError::unsupported("store_cross_signing_keys"))
    }

    /// Drops this device's outbound Megolm session of every room, so that its
    /// next message in a room starts a new session, which only the room's
    /// current key rule hands out. In step 5.3 of a key rotation, because
    /// the sessions until then also went to devices that the old
    /// self-signing key signed, and into the old key backup.
    async fn discard_outbound_room_keys(&self) -> Result<()> {
        Err(UsirError::unsupported("discard_outbound_room_keys"))
    }

    /// The end of a key rotation (step 5.6 of C7 `identity.md`), once all
    /// that is new is in place:
    ///
    /// 1. restores the room keys of the key backups that the transition
    ///    secret lists, of the rooms that
    ///    [`Self::restore_room_keys_from_backup`] restores;
    /// 2. waits until this device has uploaded every room key it has to the
    ///    current version of the key backup, and reads the restored ones
    ///    back from there: each starts at the same message or earlier;
    /// 3. deletes from the server the versions it restored, and no other;
    /// 4. removes the copies that secrets have under other keys than the
    ///    default, also when they have none under the default, and empties
    ///    the descriptions of those keys;
    /// 5. deletes the transition secret.
    ///
    /// Answers what became of the old key backups. Their keys only download:
    /// nothing is uploaded to the old versions, and this device does not keep
    /// the keys. A transition secret that a newer app wrote stays with the
    /// versions it lists, and the rest is done all the same. When the
    /// transition secret is missing or damaged, the older versions stay.
    ///
    /// Checks first, and changes nothing unless all of this holds:
    /// - `recovery` opens the default key itself, not only an earlier one
    ///   (`InvalidInput` [`codes::RECOVERY_SECRET_WRONG`]; other errors as
    ///   [`Self::recover`]);
    /// - this device holds the account's current private cross-signing keys
    ///   (`Conflict` [`codes::CROSS_SIGNING_KEYS_MISSING`]) and the key of
    ///   the current key backup version, and that version is not one of the
    ///   old ones ([`codes::BACKUP_KEY_MISSING`], or `NotFound`
    ///   (`M_NOT_FOUND`) without a key backup):
    ///   [`Self::reset_key_backup`] first;
    /// - the default key holds the same (`Conflict`
    ///   [`codes::RECOVERY_INCOMPLETE`]): the old copies are about to go;
    /// - when there is something to restore, this device has completed a sync
    ///   (`Conflict` [`codes::NOT_SYNCED`]).
    ///
    /// The upload can take a while, about 100 room keys a request and 100 ms
    /// between requests. What was uploaded and restored stays when it fails,
    /// and nothing is deleted: with `Network` (`USIR_CLIENT_NETWORK`) when
    /// an upload fails (the SDK gives no cause, so also when the server
    /// refused it or the store failed), with `Conflict`
    /// [`codes::BACKUP_UPLOAD_STOPPED`] when this device holds the current
    /// key but does not upload to it ([`Self::recover`] again or opening the
    /// client again resumes the upload), with `Internal` when the upload has
    /// not caught up after three rounds, and with `Unavailable`
    /// [`codes::SECRET_NOT_KEPT`] when the server took the restored room keys
    /// twice and still does not show them all.
    ///
    /// No request is retried: one that fails ends the call with its error.
    /// Can be run again, also after it succeeded.
    async fn finish_key_rotation(&self, recovery: &RecoverySecret) -> Result<OldKeyBackups> {
        let _ = recovery;
        Err(UsirError::unsupported("finish_key_rotation"))
    }
}

/// The account data that lists the names of the app's own secrets in
/// secret storage ([`CryptoGateway::set_secret`]).
pub const SECRET_NAMES_EVENT_TYPE: &str = "org.usir.secret_names";

/// The account data that says what brings the account back
/// ([`RecoveryNote`]).
pub const RECOVERY_NOTE_EVENT_TYPE: &str = "org.usir.recovery";

/// The prefix of the app's own secret names.
pub const SECRET_NAME_PREFIX: &str = "org.usir.";

/// Whether `name` is a valid name for one of the app's own secrets. Neither
/// the transition secret of a key rotation is one of them nor what the app
/// keeps in the open under such a name.
pub fn is_secret_name(name: &str) -> bool {
    name.strip_prefix(SECRET_NAME_PREFIX).is_some_and(|rest| {
        !rest.is_empty()
            && rest.len() <= 64
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_')
    }) && ![SECRET_NAMES_EVENT_TYPE, RECOVERY_NOTE_EVENT_TYPE, KEY_ROTATION_SECRET].contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passphrases_have_twelve_characters() {
        let short = RecoveryPassphrase::new("elevenchars".to_owned()).unwrap_err();
        assert_eq!(short.kind, ErrorKind::InvalidInput);
        assert_eq!(short.code, codes::RECOVERY_PASSPHRASE_TOO_SHORT);
        assert!(RecoveryPassphrase::new("twelve chars".to_owned()).is_ok());
        // Characters, not bytes: twelve Chinese characters are enough, eleven are not.
        assert!(RecoveryPassphrase::new("一二三四五六七八九十百千".to_owned()).is_ok());
        assert!(RecoveryPassphrase::new("一二三四五六七八九十百".to_owned()).is_err());
    }

    #[test]
    fn passphrases_remember_what_they_were_tried_on() {
        let new = || RecoveryPassphrase::new("correct horse battery".to_owned()).unwrap();
        let passphrase = new();
        let clone = passphrase.clone();
        assert_eq!(passphrase.tried("one"), None);
        let opens = Tried::Opens(RecoveryKey::new("EsTc 1234 abcd".to_owned()));
        passphrase.remember("one".to_owned(), opens.clone());
        clone.remember("another".to_owned(), Tried::Wrong);
        for passphrase in [&passphrase, &clone] {
            assert_eq!(passphrase.tried("one"), Some(opens.clone()));
            assert_eq!(passphrase.tried("another"), Some(Tried::Wrong));
            assert_eq!(passphrase.tried("a third"), None);
            assert_eq!(passphrase.opened().as_deref(), Some("one"));
        }
        passphrase.remember("a third".to_owned(), opens.clone());
        passphrase.remember("one".to_owned(), Tried::Wrong);
        assert_eq!(clone.opened().as_deref(), Some("a third"));
        // Another one with the same text is the same passphrase, and has not
        // been tried yet.
        assert_eq!(passphrase, new());
        assert_eq!((new().tried("one"), new().opened()), (None, None));
        assert!(!format!("{passphrase:?} {opens:?}").contains("1234"));
    }

    #[test]
    fn debug_hides_recovery_secrets() {
        let passphrase = RecoveryPassphrase::new("correct horse battery".to_owned()).unwrap();
        let key = RecoveryKey::new("EsTc 1234 abcd".to_owned());
        let credential = ReauthCredential::new("credential-5678".to_owned());
        let shown = format!(
            "{:?} {:?} {credential:?}",
            RecoverySecret::Passphrase(passphrase),
            RecoverySecret::Key(key)
        );
        assert!(
            !shown.contains("horse") && !shown.contains("1234") && !shown.contains("5678"),
            "{shown}"
        );
    }

    #[test]
    fn secret_names() {
        assert!(is_secret_name("org.usir.record_key"));
        assert!(is_secret_name("org.usir.a.b_2"));
        for name in [
            "org.usir.",
            "m.cross_signing.master",
            "org.usir.Record",
            "org.usir.record-key",
            "org.usir.secret_names",
            "org.usir.key_rotation",
            &format!("org.usir.{}", "a".repeat(65)),
        ] {
            assert!(!is_secret_name(name), "{name}");
        }
        assert!(is_secret_name(&format!("org.usir.{}", "a".repeat(64))));
    }
}
