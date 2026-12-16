// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix homeserver, as seen by one logged-in device.
//!
//! Defined by WP3; this minimal version is 0B's, enough for WP4 to WP6 to
//! start. The real implementation is `usir_matrix::MatrixClient`, the fake is
//! `usir_testkit::matrix::FakeMatrix`; both run the conformance suite in
//! `usir_testkit::matrix::conformance`, the real one against a local
//! Synapse.
//!
//! Event contents are JSON. Each module parses the events it owns according
//! to C4; no matrix-sdk or ruma type appears here. Room messages and
//! to-device messages are always end-to-end encrypted in encrypted rooms and
//! for every to-device message; only state events go in the clear, as Matrix
//! requires.
//!
//! Still to add by WP3:
//! - media: reserved upload addresses, streaming upload and download;
//! - push registration and push rules; fetching one event by its ID;
//! - the key recipient rules per room. In community rooms the creator is not
//!   a recipient. In direct chat rooms only the peer registered by the caller
//!   is a recipient: no keys go out without a registration, nor when the
//!   peer's current master key differs from the registered one; an event
//!   reports another account in a direct chat room and a differing master
//!   key;
//! - inviting without handing over the keys of earlier messages;
//! - transaction IDs for sending exactly once, logout, the member list.

use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{DeviceId, EventId, Result, RoomId, Timestamp, UserId};

/// A logged-in device. The caller keeps it in the [`crate::SecretStore`]
/// and passes it to [`MatrixGateway::restore_session`] after a restart.
/// `Debug` hides the tokens.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// The account.
    pub user_id: UserId,
    /// The device created by the login.
    pub device_id: DeviceId,
    /// The access token.
    pub access_token: String,
    /// The refresh token, if the server issued one.
    pub refresh_token: Option<String>,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("user_id", &self.user_id)
            .field("device_id", &self.device_id)
            .field("access_token", &"<hidden>")
            .field("refresh_token", &self.refresh_token.as_ref().map(|_| "<hidden>"))
            .finish()
    }
}

/// A state event: type, state key and content.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateEvent {
    /// For example `m.room.name`.
    pub event_type: String,
    /// Often empty; the user ID for `m.room.member`.
    pub state_key: String,
    /// The content, as JSON.
    pub content: Value,
}

impl StateEvent {
    /// A state event with an empty state key.
    pub fn new(event_type: impl Into<String>, content: Value) -> Self {
        Self::with_key(event_type, "", content)
    }

    /// A state event with a state key.
    pub fn with_key(event_type: impl Into<String>, state_key: impl Into<String>, content: Value) -> Self {
        Self {
            event_type: event_type.into(),
            state_key: state_key.into(),
            content,
        }
    }
}

/// How to create a room.
#[derive(Clone, Debug, PartialEq)]
pub struct CreateRoom {
    /// End-to-end encrypted. On by default.
    pub encrypted: bool,
    /// The room name, if any.
    pub name: Option<String>,
    /// Accounts invited when the room is created.
    pub invite: Vec<UserId>,
    /// Marks the room as a direct chat for the invited accounts.
    pub is_direct: bool,
    /// More state events in the initial state.
    pub initial_state: Vec<StateEvent>,
}

impl Default for CreateRoom {
    fn default() -> Self {
        Self {
            encrypted: true,
            name: None,
            invite: Vec::new(),
            is_direct: false,
            initial_state: Vec::new(),
        }
    }
}

/// Whether and how an event was encrypted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum EventEncryption {
    /// Sent unencrypted. State events are never encrypted.
    Plain,
    /// Decrypted on this device.
    Decrypted {
        /// The device that encrypted it, if known.
        sender_device: Option<DeviceId>,
    },
    /// Encrypted, and this device has no key for it, for example because the
    /// sender withheld the key from this device. The event type is then
    /// `m.room.encrypted` and the content is the encrypted content.
    UnableToDecrypt,
}

/// An event in the timeline of a room.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoomEvent {
    /// The room.
    pub room_id: RoomId,
    /// The event.
    pub event_id: EventId,
    /// The account that sent it.
    pub sender: UserId,
    /// The type after decryption.
    pub event_type: String,
    /// The state key of a state event; `None` for other events.
    pub state_key: Option<String>,
    /// When the sender's server received it.
    pub origin_server_ts: Timestamp,
    /// The content after decryption.
    pub content: Value,
    /// Whether and how it was encrypted.
    pub encryption: EventEncryption,
}

/// A decrypted to-device message for this device. Unencrypted to-device
/// messages are never delivered to callers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToDeviceEvent {
    /// The account that sent it.
    pub sender: UserId,
    /// The device that encrypted it, if known.
    pub sender_device: Option<DeviceId>,
    /// The type after decryption, for example `org.usir.p2p.offer`.
    pub event_type: String,
    /// The content after decryption.
    pub content: Value,
}

/// What one sync brought.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum SyncItem {
    /// The logged-in account was invited to a room.
    Invited {
        /// The room.
        room_id: RoomId,
        /// The account that sent the invite, if known.
        inviter: Option<UserId>,
    },
    /// An event in the timeline of a room the account is in, state events
    /// included. The account's own leave event is the last one of a room.
    Timeline(RoomEvent),
    /// Room account data of the logged-in account changed. An empty object
    /// means it was deleted.
    RoomAccountData {
        /// The room.
        room_id: RoomId,
        /// The type, for example `org.usir.dm.peer`.
        event_type: String,
        /// The new content.
        content: Value,
    },
    /// A decrypted to-device message for this device.
    ToDevice(ToDeviceEvent),
}

/// One device of one account.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceTarget {
    /// The account.
    pub user_id: UserId,
    /// The device.
    pub device_id: DeviceId,
}

/// A device as known to this device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// The account.
    pub user_id: UserId,
    /// The device.
    pub device_id: DeviceId,
    /// The name the device gave itself, if any.
    pub display_name: Option<String>,
    /// The owner's self-signing key has signed the device.
    pub cross_signed: bool,
}

/// The outcome of sending a to-device message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToDeviceReport {
    /// The targets the message could not be encrypted for, for example
    /// unknown devices. The message went to all other targets.
    pub failed: Vec<DeviceTarget>,
}

/// One logged-in device on a Matrix homeserver.
#[async_trait]
pub trait MatrixGateway: Send + Sync {
    /// Logs in with a login token (`m.login.token`) and the device ID of
    /// the same login result (C3 `LoginResult`), from the U社 login
    /// interfaces or the development login. Creates that device. The
    /// server's login check refuses a token without the device ID it chose
    /// (`USIR_AUTH_LOGIN_NOT_ALLOWED`); only the development login accepts
    /// any. Cross-signing is a separate step, see
    /// [`crate::CryptoGateway::bootstrap_cross_signing`].
    async fn login_with_token(&self, token: &str, device_id: &DeviceId) -> Result<Session>;

    /// Restores a session saved after an earlier login, without a request to
    /// the server.
    async fn restore_session(&self, session: Session) -> Result<()>;

    /// The current session; `None` before login.
    fn session(&self) -> Option<Session>;

    /// Runs one sync: waits at most `timeout` for news, processes the
    /// response and returns its items. Every subscriber gets the same items.
    async fn sync_once(&self, timeout: Duration) -> Result<Vec<SyncItem>>;

    /// The items of every later sync.
    fn subscribe(&self) -> BoxStream<'static, SyncItem>;

    /// Creates a room with this account as its creator.
    async fn create_room(&self, request: CreateRoom) -> Result<RoomId>;

    /// Invites `user` to `room`.
    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()>;

    /// Joins `room`, which the account was invited to.
    async fn join(&self, room: &RoomId) -> Result<()>;

    /// Leaves `room`, or declines its invite.
    async fn leave(&self, room: &RoomId) -> Result<()>;

    /// The content of a state event as of the last sync; `None` if there is
    /// none.
    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>>;

    /// Sends a state event.
    async fn send_state(&self, room: &RoomId, event: StateEvent) -> Result<EventId>;

    /// Sends a message event, encrypted if the room is.
    async fn send_message(&self, room: &RoomId, event_type: &str, content: Value) -> Result<EventId>;

    /// The devices of `user`, asking the server when this device does not
    /// know them yet.
    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>>;

    /// Sends an encrypted to-device message to each target. Never sends it
    /// in the clear.
    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        content: Value,
    ) -> Result<ToDeviceReport>;

    /// Room account data of the logged-in account; `None` if there is none
    /// or it was deleted.
    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> Result<Option<Value>>;

    /// Sets room account data of the logged-in account.
    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> Result<()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_debug_hides_tokens() {
        let session = Session {
            user_id: UserId::new("@a:s"),
            device_id: DeviceId::new("D"),
            access_token: "secret-access".into(),
            refresh_token: Some("secret-refresh".into()),
        };
        let shown = format!("{session:?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert!(shown.contains("@a:s"));
    }

    #[test]
    fn rooms_are_encrypted_by_default() {
        assert!(CreateRoom::default().encrypted);
    }
}
