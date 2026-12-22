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
//! A key rotation (C7 `identity.md`, "更换密钥的做法") changes the secret in
//! steps that can each be run again: [`CryptoGateway::add_recovery_key`]
//! (step 2), [`CryptoGateway::set_default_recovery_key`] (step 4), then in
//! step 5 a reset of cross-signing with a second verification
//! ([`CryptoGateway::start_cross_signing_reset`],
//! [`CryptoGateway::finish_cross_signing_reset`]), the room keys moved to a
//! new key backup version ([`CryptoGateway::restore_room_keys_from_backup`],
//! [`CryptoGateway::reset_key_backup`] and
//! [`CryptoGateway::delete_other_key_backups`], in this order) and
//! [`CryptoGateway::remove_other_recovery_keys`], and in step 6
//! [`CryptoGateway::discard_outbound_room_keys`].
//!
//! Still to add by WP3 for WP4: verification states of devices and
//! identities, room key import and export, and events when an identity
//! changes.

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
    /// there, and [`CryptoGateway::restore_room_keys_from_backup`] restores
    /// the room keys from there.
    Complete,
    /// The private cross-signing keys only: there is no key backup, or
    /// secret storage holds no key for its current version.
    /// [`CryptoGateway::reset_key_backup`] starts a new version.
    WithoutKeyBackup,
}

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

/// How far [`CryptoGateway::start_cross_signing_reset`] got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CrossSigningReset {
    /// The new keys are the account's and this device signed itself with
    /// them: the server asked for no second verification, as for an account
    /// without cross-signing.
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

    /// A new random recovery key, for [`Self::enable_recovery`],
    /// [`Self::change_recovery_secret`] or [`Self::add_recovery_key`].
    /// Makes no request and stores nothing: show it to the user once, and
    /// keep it until the call that sets it up has succeeded, so that a
    /// failed call can be run again with the same key.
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
    /// of a new one. So after [`Self::finish_cross_signing_reset`], the
    /// secret of the default key stores the new private keys under that key
    /// and leaves the app's own secrets there as they are.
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
    ///
    /// When the key backup version it restores is another than the one
    /// this device backed up to, every room key of this device counts as
    /// not backed up there, so that [`Self::delete_other_key_backups`] waits
    /// for them; an upload round under way ends first, as its answer would
    /// count room keys as backed up again. A device that was uploading to
    /// an earlier version stops once the server refuses that version. When
    /// that happens in this call (it had room keys to upload), it uploads to
    /// the restored version from then on; otherwise once the client is
    /// opened again or this runs again ([`codes::BACKUP_UPLOAD_STOPPED`]).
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
    /// The three steps [`Self::add_recovery_key`],
    /// [`Self::set_default_recovery_key`] and
    /// [`Self::remove_other_recovery_keys`] in one call; a key rotation
    /// calls them one by one, with other steps between them.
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
    /// unencrypted. Answers how many it imported, 0 when it had them all. The other rooms keep their
    /// sessions in the backup only: those the account left before this
    /// device logged in, and those the account joined since this device's
    /// last sync. So sync right before; in step 5 of a key rotation, a sync
    /// that completed after step 3, once the account's other devices are
    /// logged out and join no more rooms.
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
    /// An earlier version counts so that step 5 of a key rotation can be
    /// run again in its order after a [`Self::reset_key_backup`] whose
    /// answer was lost: the server then has a newer version whose key no
    /// device holds and which holds nothing, and the restore takes the room
    /// keys of the version before it, which this device holds. Once the
    /// current version holds room keys, as after another device started it
    /// and uploaded to it, only its key will do: a restore from the earlier
    /// version would leave them unread, and the rest of step 5 deletes
    /// them. So a restore that succeeds has read the current version, or an
    /// earlier one while the current one held nothing.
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
    /// In step 5 of a key rotation (C7 `identity.md`) this comes first,
    /// then [`Self::reset_key_backup`], whose new version this device
    /// uploads all its room keys to, these included, and last
    /// [`Self::delete_other_key_backups`], which waits for that upload.
    /// Run after the reset, it restores from the new version, and the
    /// sessions that only the old one held are deleted with it.
    async fn restore_room_keys_from_backup(&self) -> Result<u64> {
        Err(UsirError::unsupported("restore_room_keys_from_backup"))
    }

    /// Starts a new version of the key backup with a new key, which this
    /// device then uploads all its room keys to, and stores the new key in
    /// secret storage under the current default key, opened with
    /// `recovery` (errors as [`Self::recover`]), replacing the old backup
    /// key there. The upload runs in the background, starting with the next
    /// sync, and goes on after a restart; [`Self::delete_other_key_backups`]
    /// waits for it. Earlier versions stay on the server until then; their
    /// room keys reach the new version only through this device, so a key
    /// rotation first restores them
    /// ([`Self::restore_room_keys_from_backup`]).
    ///
    /// First lets the upload to the earlier version catch up: a request of
    /// it that reached the server after the new version would stop this
    /// device's upload to the new one ([`codes::BACKUP_UPLOAD_STOPPED`]). A
    /// round under way ends, or one runs for the room keys not uploaded
    /// there yet, which takes as long as their upload: little right after a
    /// sync, all of them when this runs again after a run that started a
    /// version and then failed. That leaves only a sync that ends just
    /// then.
    ///
    /// Can be run again after a failure; each run starts another version.
    /// After a run that succeeded, also when the app restarted since, a key
    /// rotation goes on with [`Self::delete_other_key_backups`] instead:
    /// another run would start yet another version and upload everything
    /// again.
    async fn reset_key_backup(&self, recovery: &RecoverySecret) -> Result<()> {
        let _ = recovery;
        Err(UsirError::unsupported("reset_key_backup"))
    }

    /// Deletes from the server every key backup version but the current
    /// one, with the room keys they hold: in step 5 of a key rotation, after
    /// [`Self::reset_key_backup`], the versions whose keys secret storage
    /// held under the old secret. Never deletes the version that is current
    /// when the call starts.
    ///
    /// Needs the key of the current version on this device, so that the
    /// version that stays is one this device backs up to: fails with
    /// `NotFound` (`M_NOT_FOUND`) when the account has no key backup, and
    /// with `Conflict` [`codes::BACKUP_KEY_MISSING`] when this device has no
    /// key or one of another version; nothing is deleted then.
    ///
    /// First waits until this device has uploaded every room key it has to
    /// the current version (the upload that [`Self::reset_key_backup`]
    /// starts), those restored before the reset included, so that they are
    /// in the version that stays before the others go. That can take as
    /// long as the upload, about 100 room keys a request and 100 ms between
    /// requests. What was uploaded stays; nothing is deleted when the wait
    /// fails: with `Network` (`USIR_CLIENT_NETWORK`) when an upload fails
    /// (the SDK gives no cause, so also when the server refused it or the
    /// store failed), with `Conflict` [`codes::BACKUP_UPLOAD_STOPPED`] when
    /// this device holds the current key but does not upload to it
    /// ([`Self::recover`] again or opening the client again resumes the
    /// upload), and with `Internal` when the upload has not caught up after
    /// three rounds.
    ///
    /// The Matrix API lists no versions. U社's server (Synapse) numbers each
    /// account's versions 1, 2, 3 and so on and never gives a number twice,
    /// so this asks for each lower number in turn and deletes the versions
    /// the server still has. Fails with `Unsupported` after the wait, so
    /// with the upload done, deleting nothing, when the current version is
    /// not such a number of at most 1000: the versions of another kind of
    /// server, or so many that a call would take too long.
    ///
    /// No request is retried: one that fails ends the call with its error,
    /// and what was deleted until then stays deleted. Can be run again, also
    /// when no other version is left.
    async fn delete_other_key_backups(&self) -> Result<()> {
        Err(UsirError::unsupported("delete_other_key_backups"))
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

    /// Like [`Self::set_secret`], but under the key that `recovery` opens
    /// of the default and the keys that secrets have copies under, as in
    /// [`Self::secret`]: the only copy of the secret is then under that
    /// key. For the steps of a key rotation between
    /// [`Self::add_recovery_key`] and [`Self::set_default_recovery_key`],
    /// when a secret must not go under the old default key (C7
    /// `identity.md`, `org.usir.identity_chain`); [`Self::set_secret`] takes
    /// the default key only, so that a secret never goes back under an old
    /// key once the new one is the default.
    async fn set_secret_under(&self, recovery: &RecoverySecret, name: &str, value: &SecretBytes) -> Result<()> {
        let _ = (recovery, name, value);
        Err(UsirError::unsupported("set_secret_under"))
    }

    /// The account's private master cross-signing key from secret storage,
    /// for signing the identity declaration (C7 `identity.md`): the value of
    /// `m.cross_signing.master`, the 32-byte seed of the key in unpadded
    /// standard base64, decrypted with the first key that `recovery` opens
    /// of the default and the keys the secret has copies under, as in
    /// [`Self::secret`] (and with its errors). `None` when it is not stored
    /// under that key. Fails with `Conflict`
    /// [`codes::CROSS_SIGNING_MISMATCH`] when it is not the account's
    /// current master key on the server. Wipe it after use; never log it.
    async fn cross_signing_master_secret(&self, recovery: &RecoverySecret) -> Result<Option<SecretBytes>> {
        let _ = recovery;
        Err(UsirError::unsupported("cross_signing_master_secret"))
    }

    /// Step 2 of a key rotation (C7 `identity.md`): adds a key made from
    /// `new` to secret storage, or takes the one `new` already opens, and
    /// stores under it a copy of every secret (the private cross-signing
    /// keys, the backup key and the app's own secrets) next to the copies
    /// they have. The values come from this device when it holds the
    /// current ones, otherwise from secret storage opened with `current`
    /// (errors as [`Self::recover`]). The default key and the other copies
    /// stay as they are, so `current` still opens everything, and so does
    /// `new` from now on ([`Self::recover`] and [`Self::secret`] find the key
    /// that the copies name).
    ///
    /// Can be run again with the same arguments after a failure, also after
    /// later steps: `current` may then open an earlier key that a secret
    /// still uses, or none when the key of `new` already holds everything.
    async fn add_recovery_key(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<()> {
        let _ = (current, new);
        Err(UsirError::unsupported("add_recovery_key"))
    }

    /// Step 4 of a key rotation: makes the key that `new` opens the default.
    /// The copies under other keys stay; [`Self::remove_other_recovery_keys`]
    /// removes them.
    ///
    /// Fails with `InvalidInput` [`codes::RECOVERY_SECRET_WRONG`] when `new`
    /// opens none of the keys that the secrets have copies under (and
    /// [`codes::RECOVERY_KEY_MALFORMED`], [`codes::RECOVERY_PARAMS_REJECTED`]
    /// as in [`Self::recover`]), and with `Conflict`
    /// [`codes::RECOVERY_INCOMPLETE`] when a secret that the current default
    /// key holds has no copy under the key of `new` that `new` decrypts:
    /// nothing changes then. Can be run again.
    async fn set_default_recovery_key(&self, new: &RecoverySecret) -> Result<()> {
        let _ = new;
        Err(UsirError::unsupported("set_default_recovery_key"))
    }

    /// The last change of a key rotation: every secret that has a copy under
    /// the default key that `recovery` decrypts loses its copies under other
    /// keys, and the keys that no secret has a copy under any more get their
    /// description emptied (`{}`). A secret without a copy under the default
    /// key keeps its copies, and their keys their descriptions: nothing is
    /// lost.
    ///
    /// `recovery` has to open the default key itself, not an earlier one
    /// (`InvalidInput` [`codes::RECOVERY_SECRET_WRONG`] otherwise; other
    /// errors as [`Self::recover`]). Can be run again.
    async fn remove_other_recovery_keys(&self, recovery: &RecoverySecret) -> Result<()> {
        let _ = recovery;
        Err(UsirError::unsupported("remove_other_recovery_keys"))
    }

    /// Makes new cross-signing keys for the account, with a new master key,
    /// and uploads them: the account's identity changes, which its contacts
    /// see. Needs none of the current private keys, so it also helps a
    /// device that cannot recover them.
    ///
    /// Answers [`CrossSigningReset::Done`] when the server took the keys
    /// without a second verification (an account without cross-signing),
    /// and [`CrossSigningReset::NeedsReauth`] when it asks for one; the new
    /// keys then wait in this client's memory for
    /// [`Self::finish_cross_signing_reset`]. They are lost when the app
    /// stops, and replaced by another call, which starts over with other
    /// keys and another UIA session. Fails with `Unsupported` when the
    /// server asks for a verification other than the single stage
    /// `org.usir.reauth` (a server that is not a U社 one).
    ///
    /// Once the new keys are uploaded, the other devices of the account
    /// hold keys that are no longer the account's and lose their
    /// signature ([`OwnCrossSigning::has_private_keys`] and
    /// [`OwnCrossSigning::device_signed`] are false there), and secret
    /// storage still holds the old private keys: [`Self::enable_recovery`]
    /// stores the new ones, under the default key when its secret opens it.
    async fn start_cross_signing_reset(&self) -> Result<CrossSigningReset> {
        Err(UsirError::unsupported("start_cross_signing_reset"))
    }

    /// Uploads the keys of the last [`Self::start_cross_signing_reset`] with
    /// the credential of a second verification for its UIA session, then
    /// signs this device with them.
    ///
    /// Fails with `Conflict` [`codes::CROSS_SIGNING_RESET_NOT_STARTED`]
    /// when no reset waits (none started, finished already, or started
    /// before the app stopped), and with `Forbidden`
    /// [`codes::REAUTH_REFUSED`] when the server refuses the credential
    /// (expired, used, or of another account or session): the new keys keep
    /// waiting, and another second verification for the same UIA session
    /// gives a credential to try again with.
    async fn finish_cross_signing_reset(&self, credential: &ReauthCredential) -> Result<()> {
        let _ = credential;
        Err(UsirError::unsupported("finish_cross_signing_reset"))
    }

    /// Step 6 of a key rotation: drops this device's outbound Megolm
    /// session of every room, so that its next message in a room starts a
    /// new session, which only the room's current key rule hands out.
    async fn discard_outbound_room_keys(&self) -> Result<()> {
        Err(UsirError::unsupported("discard_outbound_room_keys"))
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
            &format!("org.usir.{}", "a".repeat(65)),
        ] {
            assert!(!is_secret_name(name), "{name}");
        }
        assert!(is_secret_name(&format!("org.usir.{}", "a".repeat(64))));
    }
}
