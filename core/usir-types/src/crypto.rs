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
//! Still to add by WP3 for WP4: resetting cross-signing with a second
//! verification (Matrix user-interactive auth), changing the secret in the
//! steps of a key rotation (C7 `identity.md`), verification states of
//! devices and identities, room key import and export, downloading room
//! keys from the key backup, and events when an identity changes.

use std::fmt;

use async_trait::async_trait;
use zeroize::Zeroizing;

use crate::error::ErrorKind;
use crate::ids::string_id;
use crate::matrix::codes;
use crate::{EventId, Result, RoomId, SecretBytes, UserId, UsirError};

string_id!(
    /// The public master cross-signing key of an account, in unpadded base64
    /// as Matrix shows it. It is public: it may be shown, compared and
    /// stored.
    MasterKey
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
/// Secret: wiped from memory when dropped, never shown by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct RecoveryPassphrase(Zeroizing<String>);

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
        Ok(Self(passphrase))
    }

    /// The passphrase itself. Keep the borrow short and never log it.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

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

/// Whether the account's secret storage can restore its keys, from what is
/// stored where; the stored secrets are not decrypted for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryState {
    /// No secret storage this app can use: no default key, or its
    /// description is missing, emptied, or has parameters the app does not
    /// open ([`RecoverySecret`]).
    Disabled,
    /// The default key holds the three private cross-signing keys, and the
    /// key of the server's current key backup when there is a key backup.
    Enabled,
    /// There is a default key, but it lacks some of them.
    Incomplete,
}

/// What [`CryptoGateway::recover`] restored on this device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryOutcome {
    /// The private cross-signing keys, and the key of the server's current
    /// key backup: this device signed itself and backs up its room keys
    /// there.
    Complete,
    /// The private cross-signing keys only: there is no key backup, or
    /// secret storage holds no key for its current version.
    /// [`CryptoGateway::reset_key_backup`] starts a new version.
    WithoutKeyBackup,
}

/// The cross-signing state of another account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerCrossSigning {
    /// The account's current master key; `None` if it has no
    /// cross-signing identity.
    pub master_key: Option<MasterKey>,
    /// The logged-in account has verified this identity.
    pub verified: bool,
}

/// One Megolm session of a room, exported for a report: one
/// `MegolmEvidence` of C3 (`contracts/http/client-governance.yaml`).
#[derive(Clone, PartialEq, Eq)]
pub struct RoomKeyExport {
    /// The session's ID, which is its Ed25519 public key in unpadded base64.
    pub session_id: String,
    /// The events this session encrypted, in the order the caller gave.
    pub event_ids: Vec<EventId>,
    /// The session exported at the message index of the earliest of
    /// `event_ids`: 165 bytes in the Megolm session export format (version
    /// byte 1, the index as a 4-byte big-endian integer, the 128-byte
    /// ratchet, the session's 32-byte Ed25519 public key). It decrypts
    /// those events and the later messages of the session, never earlier
    /// ones. Secret: never logged, also not by `Debug`.
    pub session_key: Vec<u8>,
}

impl fmt::Debug for RoomKeyExport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RoomKeyExport")
            .field("session_id", &self.session_id)
            .field("event_ids", &self.event_ids)
            .finish_non_exhaustive()
    }
}

/// Cross-signing of the logged-in account and of others.
///
/// As in [`crate::MatrixGateway`], methods added after the first ones have
/// a default that fails with `Unsupported`; the real client and
/// `FakeMatrixClient` implement every method.
#[async_trait]
pub trait CryptoGateway: Send + Sync {
    /// Sets up cross-signing for the logged-in account and signs this device.
    ///
    /// Does nothing when the account already has a cross-signing identity,
    /// so the trust of other devices is never reset; a second device of the
    /// account becomes trusted only through verification (WP4). A separate
    /// step after login, never part of it.
    async fn bootstrap_cross_signing(&self) -> Result<()>;

    /// The cross-signing state of the logged-in account.
    async fn own_cross_signing(&self) -> Result<OwnCrossSigning>;

    /// The cross-signing identity of `user`. For an account that shares an
    /// encrypted room with this device, the one it last saw, which the
    /// server announces changes of in a sync; for others, asked of the
    /// server. [`Self::fetch_peer_cross_signing`] always asks.
    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning>;

    /// Exports the Megolm sessions that encrypted `events` in `room`, for a
    /// report (ADR 0003): one [`RoomKeyExport`] per session, at the message
    /// index of its earliest event. Reads each event's session and index
    /// from the server's copy of the encrypted event.
    ///
    /// The exports come in the order of each session's earliest event in
    /// `events`; `event_ids` keep the order of `events`. All or nothing:
    /// fails with `NotFound` when the server does not show an event or this
    /// device does not know its session, with `InvalidInput` when an event
    /// is not encrypted with Megolm (`m.megolm.v1.aes-sha2`), and with
    /// [`crate::matrix::codes::ROOM_KEY_INDEX_UNAVAILABLE`] when this device
    /// knows a session only from a later index than its earliest event's.
    async fn export_room_keys(&self, room: &RoomId, events: &[EventId]) -> Result<Vec<RoomKeyExport>> {
        let _ = (room, events);
        Err(UsirError::unsupported("export_room_keys"))
    }

    /// The current cross-signing identity of `user`, always asked of the
    /// server. [`Self::peer_cross_signing`] answers for an account this
    /// device shares an encrypted room with from what it last saw, which
    /// can be a sync behind a change.
    async fn fetch_peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        let _ = user;
        Err(UsirError::unsupported("fetch_peer_cross_signing"))
    }

    /// A new random recovery key, for [`Self::enable_recovery`] or
    /// [`Self::change_recovery_secret`]. Makes no request and stores
    /// nothing: show it to the user once, and keep it until the call that
    /// sets it up has succeeded, so that a failed call can be run again
    /// with the same key.
    fn generate_recovery_key(&self) -> Result<RecoveryKey> {
        Err(UsirError::unsupported("generate_recovery_key"))
    }

    /// The state of the account's secret storage, asked of the server.
    async fn recovery_state(&self) -> Result<RecoveryState> {
        Err(UsirError::unsupported("recovery_state"))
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
    /// of a new one.
    async fn enable_recovery(&self, secret: &RecoverySecret) -> Result<()> {
        let _ = secret;
        Err(UsirError::unsupported("enable_recovery"))
    }

    /// Restores the account's keys on this device from secret storage: the
    /// three private cross-signing keys, with which it then signs itself,
    /// and the key of the server's current key backup if secret storage
    /// holds it.
    ///
    /// The keys come from the default key or, when `secret` does not open
    /// it, from another key that the cross-signing keys have copies under:
    /// a change of the secret in steps (a key rotation of C7
    /// `identity.md`) that stopped before its new key became the default
    /// left copies under the new key, which the new secret opens.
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
    /// account's current ones on the server, which then changes nothing on
    /// this device. An unreadable backup key only leaves the key backup
    /// out.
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
    /// Can be run again with the same arguments after a failure at any
    /// step: a key that `new` opens (the default, or one that secrets have
    /// copies under) is taken as the new key, and `current` may then open
    /// an earlier key that a secret still uses.
    async fn change_recovery_secret(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<()> {
        let _ = (current, new);
        Err(UsirError::unsupported("change_recovery_secret"))
    }

    /// Starts a new version of the key backup with a new key, which this
    /// device then uploads all its room keys to, and stores the new key in
    /// secret storage under the current default key, opened with
    /// `recovery` (errors as [`Self::recover`]), replacing the old backup
    /// key there. Earlier versions stay on the server. Can be run again
    /// after a failure; each run starts another version.
    async fn reset_key_backup(&self, recovery: &RecoverySecret) -> Result<()> {
        let _ = recovery;
        Err(UsirError::unsupported("reset_key_backup"))
    }

    /// The app's secret `name`, decrypted with the first key that
    /// `recovery` opens of the default and the keys the secret has copies
    /// under, as in [`Self::recover`] (and with its errors); `None` when it
    /// is not stored under that key. Names are `org.usir.` and up to 64
    /// lower-case letters, digits, `.` and `_`, for example
    /// `org.usir.record_key` (C7 `sealed-record.md`); other names fail with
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
    /// [`Self::change_recovery_secret`] on any device re-encrypts it.
    async fn set_secret(&self, recovery: &RecoverySecret, name: &str, value: &SecretBytes) -> Result<()> {
        let _ = (recovery, name, value);
        Err(UsirError::unsupported("set_secret"))
    }
}

/// The account data that lists the names of the app's own secrets in
/// secret storage ([`CryptoGateway::set_secret`]).
pub const SECRET_NAMES_EVENT_TYPE: &str = "org.usir.secret_names";

/// The prefix of the app's own secret names.
pub const SECRET_NAME_PREFIX: &str = "org.usir.";

/// Whether `name` is a valid name for one of the app's own secrets.
pub fn is_secret_name(name: &str) -> bool {
    name.strip_prefix(SECRET_NAME_PREFIX).is_some_and(|rest| {
        !rest.is_empty()
            && rest.len() <= 64
            && rest
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_')
    }) && name != SECRET_NAMES_EVENT_TYPE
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
    fn debug_hides_recovery_secrets() {
        let passphrase = RecoveryPassphrase::new("correct horse battery".to_owned()).unwrap();
        let key = RecoveryKey::new("EsTc 1234 abcd".to_owned());
        let shown = format!(
            "{:?} {:?}",
            RecoverySecret::Passphrase(passphrase),
            RecoverySecret::Key(key)
        );
        assert!(!shown.contains("horse") && !shown.contains("1234"), "{shown}");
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
            &format!("org.usir.{}", "a".repeat(65)),
        ] {
            assert!(!is_secret_name(name), "{name}");
        }
        assert!(is_secret_name(&format!("org.usir.{}", "a".repeat(64))));
    }
}
