// SPDX-License-Identifier: AGPL-3.0-only

//! Cross-signing, as seen by the logged-in device.
//!
//! Defined by WP3 and used by WP4. The real implementation is the same
//! object as the [`crate::MatrixGateway`] in `usir-matrix`; the fake is
//! `usir_testkit::matrix::FakeMatrix`.
//!
//! Still to add by WP3 for WP4: verification states of devices and
//! identities, the recovery key, custom secrets in secret storage (the record
//! key `org.usir.record_key`), key import and export, and events when an
//! identity changes.

use std::fmt;

use async_trait::async_trait;

use crate::ids::string_id;
use crate::{EventId, Result, RoomId, UserId, UsirError};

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
    /// This device holds the three private cross-signing keys, because it
    /// created them or received them through verification.
    pub has_private_keys: bool,
    /// The account's self-signing key has signed this device.
    pub device_signed: bool,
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

    /// The current cross-signing identity of `user`, asking the server when
    /// this device does not know it yet.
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
}
