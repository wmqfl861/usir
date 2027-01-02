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
//! to C4; no matrix-sdk or ruma type appears here. Room messages are
//! end-to-end encrypted except in rooms with [`KeyRule::Unencrypted`] and
//! for [`MatrixGateway::nudge`], which says nothing, and to-device messages
//! always are; state events go in the clear, as Matrix requires.
//!
//! # Key recipient rules
//!
//! Every room that this account sends messages in has a [`KeyRule`], set by
//! the module that owns the room. It decides whether messages are encrypted
//! and who gets the room keys; the server can change neither. In a channel
//! of a community only its members that are in the community's space as well
//! get them, and never the creator, the server's service account. In a
//! direct chat only the peer registered by the caller gets them,
//! and only while the peer's current master key is the registered one. In
//! both, nothing goes out while the server shows the room without
//! encryption. Without a rule no message goes out at all. A sync reports
//! what the rules guard against as [`SyncItem::KeyRuleAlert`], and in a
//! direct chat the events of any third account are not passed on. See
//! `docs/adr/0008-key-recipient-rules.md` for how `usir-matrix` enforces
//! this inside matrix-sdk.
//!
//! # Deleted messages
//!
//! [`MatrixGateway::redact`] deletes what a message says on the server. Of a
//! deleted message nothing comes any more: a sync and
//! [`MatrixGateway::fill_gap`] leave it out, and [`MatrixGateway::event`] and
//! [`EventReader::event`] do not find it. The deletion is an event in the
//! timeline, `m.room.redaction` with the ID of the message in
//! `content.redacts`, and is never encrypted.
//!
//! So the server can make one up in the name of anybody in the room, and it
//! can keep one back. A device that has the message does not delete it
//! because of such an event, unless the server may decide that: of a message
//! that came encrypted, the word of whoever takes it back has to come
//! encrypted as well, as in direct chats (`org.usir.dm.recall`, C4).
//!
//! Still to add by WP3:
//! - media: reserved upload addresses, streaming upload and download;
//! - transaction IDs for sending exactly once;
//! - the display name and avatar of the account, which the server also
//!   writes into the member event of every room.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::{self, BoxStream};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::crypto::ReauthCredential;
use crate::ids::string_id;
use crate::media::{MediaDownload, MediaStream};
use crate::{
    CryptoGateway, DeviceId, DeviceKey, EventId, MasterKey, MediaUri, MessageId, PushRules, Pushers, Result,
    RoomCreation, RoomId, RoomKeyId, Timestamp, UserId, UsirError,
};

/// Error codes of [`MatrixGateway`], returned by the real client and the
/// fake alike. Client codes, never sent by a server.
pub mod codes {
    /// A message cannot go out in a room without a [`super::KeyRule`],
    /// encrypted or not. Nor can one in an encrypted room whose rule is
    /// [`super::KeyRule::Unencrypted`]: nobody would get its room key.
    pub const KEY_RULE_MISSING: &str = "USIR_MATRIX_KEY_RULE_MISSING";
    /// The room must be encrypted by its [`super::KeyRule`], but the
    /// account's server shows no `m.room.encryption` for it: the server
    /// hides it, or the room was never encrypted. The message was not sent,
    /// because it would have gone out in the clear. The next one asks the
    /// server again.
    pub const ROOM_NOT_ENCRYPTED: &str = "USIR_MATRIX_ROOM_NOT_ENCRYPTED";
    /// The peer of a direct chat does not have the master key registered in
    /// its [`super::KeyRule::Direct`], so it gets no room keys; the caller
    /// registers the new key once the user has accepted it.
    pub const PEER_KEY_CHANGED: &str = "USIR_MATRIX_PEER_KEY_CHANGED";
    /// The server of another account does not answer the account's own, so
    /// nothing can be said about the identity and the devices of that account
    /// (`Unavailable`): not that it has none, nor that they are others now.
    /// Another try can succeed later. The same when there is no such server,
    /// as when the user misspelt the account ID.
    pub const OTHER_SERVER_UNREACHABLE: &str = "USIR_MATRIX_OTHER_SERVER_UNREACHABLE";
    /// The ID of a room does not prove what the server says about its
    /// creation ([`super::MatrixGateway::room_creation`]): it stands for
    /// another creation event, or the room has a version whose IDs prove
    /// nothing. Such a room is no channel of a community, and
    /// [`super::KeyRule::Community`] cannot be set there.
    pub const ROOM_CREATION_UNPROVEN: &str = "USIR_MATRIX_ROOM_CREATION_UNPROVEN";
    /// An account is not in the space that the [`super::KeyRule::Community`]
    /// of a room names, so it gets no room keys there: this account, which
    /// then cannot send a message, or the one to be invited with
    /// [`super::MatrixGateway::invite_with_history`].
    pub const OUTSIDE_COMMUNITY: &str = "USIR_MATRIX_OUTSIDE_COMMUNITY";
    /// Joining by a restricted join rule failed: as far as the server
    /// knows, the account is in none of the rooms the rule names. It can
    /// succeed later, once the server has seen the account join one of
    /// them. Other refusals of a join keep the server's code, such as
    /// `M_FORBIDDEN` for a ban.
    pub const RESTRICTED_JOIN_DENIED: &str = "USIR_MATRIX_RESTRICTED_JOIN_DENIED";

    /// The server no longer takes a gap ([`super::MatrixGateway::fill_gap`]):
    /// what is missing there stays missing.
    pub const GAP_REFUSED: &str = "USIR_MATRIX_GAP_REFUSED";
    /// The message was deleted ([`super::MatrixGateway::redact`]), and the
    /// server has nothing of it any more ([`super::MatrixGateway::event`];
    /// `NotFound`).
    pub const MESSAGE_DELETED: &str = "USIR_MATRIX_MESSAGE_DELETED";
    /// There was no connection to the server, so nothing of a message left
    /// this device ([`super::MatrixGateway::send_message`]; `Network`). After
    /// any other failure of the network the server may have the message.
    pub const NOT_SENT: &str = "USIR_MATRIX_NOT_SENT";
    /// Something in the stores of this device cannot be read: the phone's
    /// storage has gone bad there (`Internal`). That does not pass. Once the
    /// device is closed, [`super::Devices::mend`] may help.
    pub const STORES_DAMAGED: &str = "USIR_MATRIX_STORES_DAMAGED";

    /// This device knows the Megolm session of an event only from a later
    /// message index than the event's, so it cannot give the key of
    /// that message ([`crate::CryptoGateway::message_keys`]).
    pub const ROOM_KEY_INDEX_UNAVAILABLE: &str = "USIR_MATRIX_ROOM_KEY_INDEX_UNAVAILABLE";
    /// The server's copy of an event is not the message the caller shows, or
    /// this device cannot decrypt it, so its key is not given out
    /// ([`crate::CryptoGateway::message_keys`]).
    pub const EVENT_NOT_AS_SHOWN: &str = "USIR_MATRIX_EVENT_NOT_AS_SHOWN";

    /// The account has no secret storage that this app can use
    /// ([`crate::crypto::RecoveryState::Disabled`]).
    pub const RECOVERY_DISABLED: &str = "USIR_MATRIX_RECOVERY_DISABLED";
    /// The description of the default secret storage key has parameters
    /// the app does not open ([`crate::crypto::RecoverySecret`]); nothing
    /// was derived from the secret.
    pub const RECOVERY_PARAMS_REJECTED: &str = "USIR_MATRIX_RECOVERY_PARAMS_REJECTED";
    /// The passphrase or recovery key does not open the secret storage key.
    pub const RECOVERY_SECRET_WRONG: &str = "USIR_MATRIX_RECOVERY_SECRET_WRONG";
    /// The text is not a recovery key, for example a typo that breaks its
    /// check byte.
    pub const RECOVERY_KEY_MALFORMED: &str = "USIR_MATRIX_RECOVERY_KEY_MALFORMED";
    /// A recovery passphrase is shorter than
    /// [`crate::crypto::RecoveryPassphrase::MIN_CHARS`].
    pub const RECOVERY_PASSPHRASE_TOO_SHORT: &str = "USIR_MATRIX_RECOVERY_PASSPHRASE_TOO_SHORT";
    /// The default secret storage key lacks a private cross-signing key.
    pub const RECOVERY_INCOMPLETE: &str = "USIR_MATRIX_RECOVERY_INCOMPLETE";
    /// This device does not hold the account's current private
    /// cross-signing keys.
    pub const CROSS_SIGNING_KEYS_MISSING: &str = "USIR_MATRIX_CROSS_SIGNING_KEYS_MISSING";
    /// The private cross-signing keys in secret storage, or in a file, are
    /// not those of the account's current keys on the server: left from an
    /// earlier identity, or the server shows keys of its own. Also when the
    /// server shows an identity again that this device knows to be replaced.
    pub const CROSS_SIGNING_MISMATCH: &str = "USIR_MATRIX_CROSS_SIGNING_MISMATCH";
    /// No reset of cross-signing waits
    /// ([`crate::CryptoGateway::submit_cross_signing_reset`],
    /// [`crate::CryptoGateway::finish_cross_signing_reset`]): none was
    /// started, it finished already, or the app stopped since.
    pub const CROSS_SIGNING_RESET_NOT_STARTED: &str = "USIR_MATRIX_CROSS_SIGNING_RESET_NOT_STARTED";
    /// The server refused the credential of a second verification: expired,
    /// used, or of another account or UIA session.
    pub const REAUTH_REFUSED: &str = "USIR_MATRIX_REAUTH_REFUSED";
    /// This device does not hold the key of the key backup version a call
    /// needs: the server's current version, which in a key rotation has to
    /// be one started after it
    /// ([`crate::CryptoGateway::finish_key_rotation`]), or a version the
    /// server still has
    /// ([`crate::CryptoGateway::restore_room_keys_from_backup`]). It has no
    /// key, or one of another version. [`crate::CryptoGateway::recover`]
    /// restores the key of the current version when secret storage holds
    /// it. When no device holds it, as after a
    /// [`crate::CryptoGateway::reset_key_backup`] whose answer was lost,
    /// another reset starts a version whose key this device holds.
    pub const BACKUP_KEY_MISSING: &str = "USIR_MATRIX_BACKUP_KEY_MISSING";
    /// This device has not completed a sync yet, so it knows none of the
    /// account's rooms
    /// ([`crate::CryptoGateway::restore_room_keys_from_backup`],
    /// [`crate::CryptoGateway::finish_key_rotation`]): sync, then run the
    /// call again.
    pub const NOT_SYNCED: &str = "USIR_MATRIX_NOT_SYNCED";
    /// This device holds the key of the server's current key backup version
    /// but does not upload its room keys there
    /// ([`crate::CryptoGateway::finish_key_rotation`]): the server has
    /// refused an upload because another version was the current one, for
    /// example one to the earlier version that reached the server after the
    /// new version. Running [`crate::CryptoGateway::recover`] again with the
    /// current secret, or opening the client again, resumes the upload;
    /// then run the call again.
    pub const BACKUP_UPLOAD_STOPPED: &str = "USIR_MATRIX_BACKUP_UPLOAD_STOPPED";
    /// A key rotation pauses this device
    /// ([`crate::CryptoGateway::pause_for_key_rotation`]), and the call
    /// would hand out, store or use what the old secret still opens
    /// (`Unavailable`): try again once the rotation is over.
    pub const KEY_ROTATION_UNDER_WAY: &str = "USIR_MATRIX_KEY_ROTATION_UNDER_WAY";
    /// The key of the new recovery secret already holds the transition
    /// secret of a rotation that a newer app started
    /// ([`crate::CryptoGateway::prepare_key_rotation`]; `Unsupported`):
    /// this app cannot read it and leaves it as it is.
    pub const KEY_ROTATION_NEWER: &str = "USIR_MATRIX_KEY_ROTATION_NEWER";
    /// The server does not show what this device just wrote, also after a
    /// second try, so it did not keep it (`Unavailable`): a secret or its key
    /// in secret storage ([`crate::CryptoGateway::prepare_key_rotation`]), or
    /// the restored room keys in the current key backup version
    /// ([`crate::CryptoGateway::finish_key_rotation`]).
    pub const SECRET_NOT_KEPT: &str = "USIR_MATRIX_SECRET_NOT_KEPT";

    /// Every code of this module.
    pub const ALL: &[&str] = &[
        KEY_RULE_MISSING,
        ROOM_NOT_ENCRYPTED,
        PEER_KEY_CHANGED,
        OTHER_SERVER_UNREACHABLE,
        RESTRICTED_JOIN_DENIED,
        GAP_REFUSED,
        NOT_SENT,
        ROOM_KEY_INDEX_UNAVAILABLE,
        EVENT_NOT_AS_SHOWN,
        RECOVERY_DISABLED,
        RECOVERY_PARAMS_REJECTED,
        RECOVERY_SECRET_WRONG,
        ROOM_CREATION_UNPROVEN,
        OUTSIDE_COMMUNITY,
        RECOVERY_KEY_MALFORMED,
        RECOVERY_PASSPHRASE_TOO_SHORT,
        RECOVERY_INCOMPLETE,
        CROSS_SIGNING_KEYS_MISSING,
        CROSS_SIGNING_MISMATCH,
        CROSS_SIGNING_RESET_NOT_STARTED,
        REAUTH_REFUSED,
        BACKUP_KEY_MISSING,
        NOT_SYNCED,
        BACKUP_UPLOAD_STOPPED,
        KEY_ROTATION_UNDER_WAY,
        KEY_ROTATION_NEWER,
        SECRET_NOT_KEPT,
        MESSAGE_DELETED,
    ];
}

/// Whether the messages of one room are encrypted, and who gets the room
/// keys.
///
/// The rule decides this, never the server: with [`KeyRule::Community`] and
/// [`KeyRule::Direct`] no message goes out in the clear, whatever the server
/// says about the room. The account's own cross-signed devices always get
/// the room keys. Rules live in memory: after every start the module that
/// owns a room sets its rule again (WP5 from the registration of each direct
/// chat, WP6 for the channels of joined communities), and until then no
/// message goes out there.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum KeyRule {
    /// A channel of a community: the members that are in the community's
    /// space as well, each invited or joined, except the creators of the
    /// channel ([`RoomCreation::creators`]).
    ///
    /// The members of a community see who is in its space. An account that a
    /// server puts into a channel alone gets no room keys, and is reported
    /// ([`KeyRuleAlert::OutsideCommunity`]). The creators are those that the
    /// ID of the channel proves, so no server can pass off the service
    /// account as a member.
    Community {
        /// The space of the community. A room that belongs to none can name
        /// itself: every member but the creators gets its room keys then.
        space: RoomId,
    },
    /// A direct chat: only `peer`, and only while its current master
    /// cross-signing key is `master_key`.
    Direct {
        /// The account registered as the other side of the chat.
        peer: UserId,
        /// The peer's master key at registration.
        master_key: MasterKey,
    },
    /// A room that is meant to be unencrypted: a channel of a community that
    /// anyone may join. Messages go out in the clear, and there are no room
    /// keys. If the room is encrypted after all, no message goes out until
    /// it gets another rule.
    Unencrypted,
}

/// Something a sync showed that a [`KeyRule`] guards against. The rule has
/// already held; the alert is for the user. Each alert is reported once per
/// client and condition, and again after the room's rule is set anew or after
/// [`MatrixGateway::repeat_alerts`].
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum KeyRuleAlert {
    /// A creator of a community room has a device with encryption keys,
    /// which the service account never has: someone logged in as it with a
    /// client, or the server made the device up. The device gets no room
    /// key; the room starts a new room key for its next message all the
    /// same.
    CreatorDevice {
        /// The room.
        room_id: RoomId,
        /// The creator.
        user_id: UserId,
        /// The device.
        device_id: DeviceId,
    },
    /// An account is in a channel of a community, but has not been in the
    /// community's space for [`OUTSIDE_COMMUNITY_AFTER`]. Those who leave a
    /// community are taken out of its channels a little later, by the
    /// community's server; this one stayed, or never was in the space. The
    /// members of the community do not see it among them, and it gets no
    /// room keys.
    OutsideCommunity {
        /// The channel.
        room_id: RoomId,
        /// The account.
        user_id: UserId,
        /// Its membership in the channel, [`Membership::Invite`] or
        /// [`Membership::Join`].
        membership: Membership,
    },
    /// An account other than the two of a direct chat is invited to its
    /// room or joined it. It gets no room keys, and its events are not
    /// passed on.
    ExtraMember {
        /// The room.
        room_id: RoomId,
        /// The third account.
        user_id: UserId,
        /// [`Membership::Invite`] or [`Membership::Join`].
        membership: Membership,
    },
    /// The peer of a direct chat shows another master key than the
    /// registered one. No room keys go out to it until the caller registers
    /// the new key, once the user has accepted it.
    PeerKeyChanged {
        /// The room.
        room_id: RoomId,
        /// The peer.
        peer: UserId,
        /// The key in the [`KeyRule`].
        registered: MasterKey,
        /// The key the server shows now.
        current: MasterKey,
    },
}

/// The membership of an account in a room.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Membership {
    /// Invited, not joined yet.
    Invite,
    /// Joined.
    Join,
    /// Asked to join.
    Knock,
    /// Left, was removed or declined.
    Leave,
    /// Banned.
    Ban,
}

impl Membership {
    /// The value of `membership` in `m.room.member`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invite => "invite",
            Self::Join => "join",
            Self::Knock => "knock",
            Self::Leave => "leave",
            Self::Ban => "ban",
        }
    }

    /// Parses the value of `membership` in `m.room.member`.
    pub fn parse(membership: &str) -> Option<Self> {
        Some(match membership {
            "invite" => Self::Invite,
            "join" => Self::Join,
            "knock" => Self::Knock,
            "leave" => Self::Leave,
            "ban" => Self::Ban,
            _ => return None,
        })
    }

    /// Invited or joined: the members that get room keys, as far as the
    /// key rule of the room lets them.
    pub fn is_active(self) -> bool {
        matches!(self, Self::Invite | Self::Join)
    }
}

/// One account in the member list of a room.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    /// The account.
    pub user_id: UserId,
    /// Its membership.
    pub membership: Membership,
    /// The name it gave itself in this room, if any.
    pub display_name: Option<String>,
}

/// How an account shows in one room, in place of its global profile
/// ([`MatrixGateway::set_own_room_profile`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomProfile {
    /// The name; `None`: the one of the global profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub displayname: Option<String>,
    /// The picture, an `mxc://` URI; `None`: the one of the global profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar_url: Option<String>,
}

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
    /// More fields for the content of the creation event (`m.room.create`),
    /// which nobody can change later ([`MatrixGateway::room_creation`]), such
    /// as `additional_creators`. The server adds the room version itself.
    pub creation_content: serde_json::Map<String, Value>,
}

impl Default for CreateRoom {
    fn default() -> Self {
        Self {
            encrypted: true,
            name: None,
            invite: Vec::new(),
            is_direct: false,
            initial_state: Vec::new(),
            creation_content: serde_json::Map::new(),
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
        /// The ID of the device that encrypted it, as that device gave it, if
        /// known. `None` when this device has the room key from elsewhere
        /// than that device: from the key backup, or from a member who
        /// invited it with the history. A homeserver can make up a device
        /// with the ID of a real one, so this does not tell who sent it.
        sender_device: Option<DeviceId>,
        /// The master key of the identity that signed that device (through
        /// its self-signing key); `None` for a device no identity of the
        /// sender signed, or when the device is not known. Compare it with
        /// the registered master key before trusting who wrote the message,
        /// not with the one the server shows now.
        ///
        /// It is the sender's current identity when that signed the device,
        /// otherwise the one that had signed it when this device learned
        /// about both. So after a key change (C7 `identity.md`) all messages
        /// of the phone that made it carry the new master key, the ones from
        /// before too when [`MatrixGateway::event`] fetches them again, and
        /// those of a device that only the old identity signed keep the old
        /// one.
        ///
        /// Also `None` while this device does not know the sender's
        /// identity. A sync asks for the identities of the members it shows
        /// before it gives out their messages, but the server may not
        /// answer. Once a later sync got the answer,
        /// [`MatrixGateway::look_again`] gives the same message with it.
        sender_master_key: Option<MasterKey>,
        /// The key that it was encrypted with. A server can show the same
        /// encrypted message once more as another event, and this device
        /// decrypts that as well: whoever keeps the messages tells such a
        /// copy by this key together with what its sender's phone put into
        /// the message to tell it from its others.
        room_key: RoomKeyId,
    },
    /// Encrypted, and this device has no key for it, for example because the
    /// sender withheld the key from this device. The event type is then
    /// `m.room.encrypted` and the content is the encrypted content, whose
    /// `session_id` is the [`RoomKeyId`] of the key that is missing. That may
    /// still come ([`MatrixGateway::room_keys`]).
    UnableToDecrypt,
}

/// What a state event took the place of ([`RoomEvent::replaces`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplacedState {
    /// The state event of the same type and state key that counted before.
    pub event_id: EventId,
    /// Its content. `None` when the server left it out, which it does at
    /// times except in a sync and in [`MatrixGateway::fill_gap`]: then
    /// [`MatrixGateway::event`] has it.
    pub content: Option<Value>,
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
    /// When the sender's server received it, as that says: any time that has
    /// a date ([`Timestamp::said_by_server`]).
    pub origin_server_ts: Timestamp,
    /// The content after decryption.
    pub content: Value,
    /// Whether and how it was encrypted.
    pub encryption: EventEncryption,
    /// Of a state event, the one whose place it took; `None` when it is the
    /// first of its type and state key, and for other events. Tells someone
    /// who changed their name from someone who joined.
    ///
    /// The account's own server adds this, and nobody signs it: it is there
    /// to be shown, not to decide by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<ReplacedState>,
    /// The ID under which this device sent it
    /// ([`MatrixGateway::send_message_as`]). The server tells it only to the
    /// device that sent the message, whenever that gets it. That is the
    /// server's word alone. What this device sent without an ID can have one
    /// here as well, of which nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent_as: Option<MessageId>,
}

/// A message that the server has taken ([`MatrixGateway::send_message_as`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentMessage {
    /// Its event.
    pub event_id: EventId,
    /// The room key that it was encrypted with just now; `None` in a room
    /// without encryption. When the server had the message already, that one
    /// can have another key: [`EventEncryption::Decrypted`] tells for certain.
    pub room_key: Option<RoomKeyId>,
}

/// The type of the message that asks the other side of a direct chat to come
/// online ([`MatrixGateway::nudge`]).
pub const NUDGE: &str = "org.usir.dm.nudge";

/// The message event types that matrix-sdk sends in the clear even in an
/// encrypted room, so [`check_encryptable`] refuses them. An encrypted
/// reaction needs a type of our own, with the emoji outside `m.relates_to`
/// and another `rel_type` than `m.annotation`, which Synapse takes only with
/// the emoji inside.
pub const NEVER_ENCRYPTED_TYPES: &[&str] = &["m.reaction"];

/// Fails with `InvalidInput` when the server could read something of a
/// message even in an encrypted room: when it has one of the
/// [`NEVER_ENCRYPTED_TYPES`], or when its `m.relates_to` says more than which
/// events it relates to and how. Matrix leaves that whole field outside the
/// ciphertext.
///
/// The field may have `event_id`, `rel_type`, `is_falling_back`, and
/// `m.in_reply_to` with an `event_id`.
pub fn check_encryptable(event_type: &str, content: &Value) -> Result<()> {
    if NEVER_ENCRYPTED_TYPES.contains(&event_type) {
        return Err(UsirError::invalid_input(format!("{event_type} is never encrypted")));
    }
    let Some(relation) = content.get("m.relates_to") else {
        return Ok(());
    };
    let only_references = has_only(relation, |field, value| match field {
        "event_id" | "rel_type" => value.is_string(),
        "is_falling_back" => value.is_boolean(),
        "m.in_reply_to" => has_only(value, |field, value| field == "event_id" && value.is_string()),
        _ => false,
    });
    if only_references {
        Ok(())
    } else {
        Err(UsirError::invalid_input(
            "m.relates_to is never encrypted and may only refer to events",
        ))
    }
}

/// Whether `value` is an object whose fields are all `allowed`.
fn has_only(value: &Value, allowed: impl Fn(&str, &Value) -> bool) -> bool {
    value
        .as_object()
        .is_some_and(|fields| fields.iter().all(|(field, value)| allowed(field, value)))
}

/// The to-device message types that are delivered unencrypted, and only
/// unencrypted: they come from accounts without device keys. Today only C4
/// `org.usir.community.application_closed`, from the service account of a
/// community's server to an applicant.
pub const PLAIN_TO_DEVICE_TYPES: &[&str] = &["org.usir.community.application_closed"];

/// Whether `event_type` is one of [`PLAIN_TO_DEVICE_TYPES`].
pub fn is_plain_to_device_type(event_type: &str) -> bool {
    PLAIN_TO_DEVICE_TYPES.contains(&event_type)
}

/// A to-device message for this device: decrypted, except for the types in
/// [`PLAIN_TO_DEVICE_TYPES`], which are delivered only unencrypted (an
/// encrypted one of those types is dropped). No other unencrypted
/// to-device message is delivered to callers, so the type alone tells
/// whether it was encrypted ([`ToDeviceEvent::encrypted`]).
///
/// The sender of an unencrypted message is the account the homeserver
/// says sent it: over federation, a server can send only for its own
/// accounts. Nothing else vouches for it; check the sender, and that it
/// may send this, before acting on it.
///
/// The same goes for an encrypted message while `sender_master_key` is not
/// the master key the caller expects: a homeserver can make up a device,
/// give it the account and the device ID of a real one, and encrypt with
/// it. So the sender is who it claims to be only
/// - when `sender_master_key` is the master key registered for it, or
/// - for a sender without a registered one, whose first message mostly
///   comes with `None`: when its identity has been checked now, and the
///   device of [`MatrixGateway::devices`] with the key `sender_key` is
///   signed by the master key of that check. Do not look the device up by
///   its ID.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToDeviceEvent {
    /// The account that sent it.
    pub sender: UserId,
    /// The ID of the device that encrypted it, as that device gave it, if
    /// known; `None` when it was not encrypted. An answer goes there, but it
    /// does not tell who sent this.
    pub sender_device: Option<DeviceId>,
    /// The key of the device that encrypted it; `None` when it was not
    /// encrypted.
    pub sender_key: Option<DeviceKey>,
    /// The master key of the sender's identity, when that identity vouches
    /// for the device with `sender_key`: its self-signing key signed it. It
    /// is the identity this device knew when the message came. `None`
    /// otherwise, also while this device does not know the sender's identity
    /// ([`CryptoGateway::peer_cross_signing`] asks for it), when a new
    /// device of the sender was not signed yet, and when the message was not
    /// encrypted.
    ///
    /// [`CryptoGateway::peer_cross_signing`]: crate::CryptoGateway::peer_cross_signing
    pub sender_master_key: Option<MasterKey>,
    /// The type (after decryption, for an encrypted one), for example
    /// `org.usir.p2p.offer`.
    pub event_type: String,
    /// The content (after decryption, for an encrypted one).
    pub content: Value,
}

impl ToDeviceEvent {
    /// Whether the message was encrypted: false exactly for the types in
    /// [`PLAIN_TO_DEVICE_TYPES`].
    pub fn encrypted(&self) -> bool {
        !is_plain_to_device_type(&self.event_type)
    }
}

/// How long after comparing the rooms that this device has with the server's
/// list of the account's rooms a sync does so again ([`SyncItem::Gone`]).
pub const ROOM_LIST_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Which syncs compare the rooms that this device has with the server's list
/// of the account's rooms ([`SyncItem::Gone`]), for the implementations of
/// [`MatrixGateway`].
#[derive(Clone, Copy, Debug, Default)]
pub struct RoomListCheck {
    synced: Option<Timestamp>,
    compared: Option<Timestamp>,
}

impl RoomListCheck {
    /// After this long without a sync, the next one brings its news without
    /// waiting for anything else.
    const PAUSE: Duration = Duration::from_secs(60);

    /// Whether the sync that starts at `now` compares them.
    pub fn is_due(&self, now: Timestamp) -> bool {
        // `None` for a time that is still to come: the clock was set back.
        let since = |at| now.checked_duration_since(at);
        let resumed = self.synced.and_then(since).is_none_or(|passed| passed > Self::PAUSE);
        let recent = self
            .compared
            .and_then(since)
            .is_some_and(|passed| passed < ROOM_LIST_INTERVAL);
        !resumed && !recent
    }

    /// A sync has ended at `now`, and `compared` them.
    pub fn synced(&mut self, now: Timestamp, compared: bool) {
        self.synced = Some(now);
        if compared {
            self.compared = Some(now);
        }
    }
}

/// How long an account can be in a channel of a community without being in
/// the community's space before [`KeyRuleAlert::OutsideCommunity`] tells of
/// it. The community's server takes those who left the space out of the
/// channels within minutes, and what happens to an account in both reaches
/// other servers one after the other.
pub const OUTSIDE_COMMUNITY_AFTER: Duration = Duration::from_secs(10 * 60);

/// The accounts that this device found in channels of communities but not
/// in their spaces, for the implementations of [`MatrixGateway`].
#[derive(Clone, Debug, Default)]
pub struct Outsiders {
    /// When each channel was last compared with its space, and when each
    /// account found there was found first.
    channels: BTreeMap<RoomId, (Timestamp, BTreeMap<UserId, Timestamp>)>,
    /// When the server was last asked for the members of each space because
    /// of an account that was missing there.
    asked: BTreeMap<RoomId, BTreeMap<UserId, Timestamp>>,
}

impl Outsiders {
    /// How long after a comparison the next sync compares a channel again.
    const INTERVAL: Duration = Duration::from_secs(5 * 60);

    /// How many channels a sync compares at most. Each takes two lists of
    /// members, long ones in a large community; without a limit the first
    /// sync after a start would do that for every channel.
    const AT_ONCE: usize = 8;

    /// Those of `channels` whose members a sync now compares with the ones of
    /// their spaces, which the account is in: where the last comparison is
    /// too long ago, the ones that waited longest first.
    pub fn due(&self, channels: impl IntoIterator<Item = RoomId>, now: Timestamp) -> BTreeSet<RoomId> {
        let compared = |channel: &RoomId| self.channels.get(channel).map(|(compared, _)| *compared);
        let channels = channels.into_iter().map(|channel| (compared(&channel), channel));
        let mut due: Vec<(Option<Timestamp>, RoomId)> = channels
            .filter(|(compared, _)| compared.is_none_or(|compared| has_passed(Self::INTERVAL, compared, now)))
            .collect();
        due.sort();
        due.truncate(Self::AT_ONCE);
        due.into_iter().map(|(_, channel)| channel).collect()
    }

    /// Notes that `outside` are all the accounts in `channel` that are not
    /// in its space, and returns those that have been outside for
    /// [`OUTSIDE_COMMUNITY_AFTER`].
    pub fn compared(&mut self, channel: &RoomId, outside: &BTreeSet<UserId>, now: Timestamp) -> BTreeSet<UserId> {
        let (_, before) = self.channels.remove(channel).unwrap_or_default();
        let since = |user: &UserId| {
            // Not a time still to come: the clock was set back.
            let before = before.get(user).filter(|since| **since <= now);
            before.copied().unwrap_or(now)
        };
        let found: BTreeMap<UserId, Timestamp> = outside.iter().map(|user| (user.clone(), since(user))).collect();
        let settled = found
            .iter()
            .filter(|(_, since)| has_passed(OUTSIDE_COMMUNITY_AFTER, **since, now));
        let settled = settled.map(|(user, _)| user.clone()).collect();
        self.channels.insert(channel.clone(), (now, found));
        settled
    }

    /// Whether to ask the server for the members of `space` before
    /// `outside`, accounts in one of its channels, get no room key: it may
    /// know more by now than this device. Not again for the same accounts
    /// within [`OUTSIDE_COMMUNITY_AFTER`].
    pub fn must_ask(&self, space: &RoomId, outside: &BTreeSet<UserId>, now: Timestamp) -> bool {
        let asked = self.asked.get(space);
        let asked = |user: &UserId| asked.and_then(|asked| asked.get(user));
        outside
            .iter()
            .any(|user| asked(user).is_none_or(|at| has_passed(OUTSIDE_COMMUNITY_AFTER, *at, now)))
    }

    /// The server has given the members of `space` because of `outside`.
    pub fn asked(&mut self, space: &RoomId, outside: &BTreeSet<UserId>, now: Timestamp) {
        let asked = self.asked.entry(space.clone()).or_default();
        asked.retain(|_, at| !has_passed(OUTSIDE_COMMUNITY_AFTER, *at, now));
        asked.extend(outside.iter().map(|user| (user.clone(), now)));
    }

    /// Forgets what was found in `channel`, whose rule is set anew: the next
    /// sync compares it again.
    pub fn forget(&mut self, channel: &RoomId) {
        self.channels.remove(channel);
    }

    /// The next syncs compare the channels again in which somebody was found,
    /// and still know since when.
    pub fn look_again(&mut self) {
        for (compared, outside) in self.channels.values_mut() {
            if !outside.is_empty() {
                *compared = Timestamp::UNIX_EPOCH;
            }
        }
    }
}

/// The rooms that somebody left as `items` of a sync show, or may have left
/// in what they leave out, for the implementations of [`MatrixGateway`]: the
/// next message in such a room, and in each channel of a community whose
/// space it is, needs a new room key. Whoever left may have got the current
/// one in a key bundle, from another member than the one who sends with it.
pub fn rooms_left(items: &[SyncItem]) -> BTreeSet<&RoomId> {
    let left = |event: &RoomEvent| {
        let membership = event.content["membership"].as_str().and_then(Membership::parse);
        event.event_type == "m.room.member" && matches!(membership, Some(Membership::Leave | Membership::Ban))
    };
    let rooms = items.iter().filter_map(|item| match item {
        SyncItem::Gap { room_id, .. } => Some(room_id),
        SyncItem::State(event) | SyncItem::Timeline(event) if left(event) => Some(&event.room_id),
        _ => None,
    });
    rooms.collect()
}

/// Whether `duration` has passed from `since` to `now`. A time that is still
/// to come has passed as well: the clock was set back.
fn has_passed(duration: Duration, since: Timestamp, now: Timestamp) -> bool {
    now.checked_duration_since(since)
        .is_none_or(|passed| passed >= duration)
}

string_id!(
    /// Events of a room that this device did not get ([`SyncItem::Gap`]), as
    /// a text that only [`MatrixGateway::fill_gap`] reads. It is for this
    /// account in this room.
    TimelineGap
);

impl TimelineGap {
    /// All that the server has of a room, from its latest event back to the
    /// beginning. For whoever starts to keep the messages of a room that this
    /// device has been in for a while: no sync brings the earlier ones again.
    #[must_use]
    pub fn whole_timeline() -> Self {
        Self::new("whole_timeline")
    }
}

/// A part of what was missing ([`MatrixGateway::fill_gap`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GapPage {
    /// The events, oldest first. They come right before those that this
    /// device had after the gap.
    pub events: Vec<RoomEvent>,
    /// The messages in this part that are deleted by now, for whoever has had
    /// them for longer and compares what they have. `events` leaves them out.
    /// That they are deleted, and by whom, can come only with a later sync.
    pub deleted: Vec<EventId>,
    /// What is still missing before `events`, in the place of the gap that
    /// was asked for; `None` when nothing is. Servers often say that only
    /// with one more page, which has no events then.
    pub left: Option<TimelineGap>,
}

/// How far the syncs of a device have come since it was opened
/// ([`MatrixGateway::position`]). What is later is greater.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SyncPosition(u64);

impl SyncPosition {
    /// The one after the next sync that brings something, for the
    /// implementations of [`MatrixGateway`].
    #[must_use]
    pub fn following(self) -> Self {
        Self(self.0 + 1)
    }
}

/// What one sync brought.
///
/// The items of a room come in the order in which things happened to the
/// account there: what it still saw as a member ([`SyncItem::Gap`],
/// [`SyncItem::State`], then [`SyncItem::Timeline`], and once more
/// [`SyncItem::State`]), then the invite or the knock that followed.
///
/// An item can come twice, also in another sync
/// ([`MatrixGateway::taken`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum SyncItem {
    /// The logged-in account was invited to a room; also once more, by
    /// another member, while it had not answered yet.
    Invited {
        /// The room.
        room_id: RoomId,
        /// The account that sent the invite, if known.
        inviter: Option<UserId>,
    },
    /// The logged-in account asked to join a room (`knock`) and waits for
    /// the answer. The first sync of a device brings one for every room the
    /// account waits for. The answer is an [`SyncItem::Invited`], or the
    /// account's own leave event when it was refused or took the knock back.
    Knocked {
        /// The room.
        room_id: RoomId,
    },
    /// The sync left events out of a room's timeline: this device did not
    /// get those between the ones it had before and the ones of this sync. A
    /// sync gives only the latest events of each room, 50 at most, and 10 when
    /// it is the first one of a device or comes after a failed one. So this
    /// comes after the device was away, or in a busy room. Of the state
    /// changes among them the last ones come as [`SyncItem::State`], of the
    /// messages none: [`MatrixGateway::fill_gap`] asks for them.
    ///
    /// The first sync after the account joined, and the first one of a new
    /// device, bring a gap that goes back to the beginning of the room.
    ///
    /// Once it is taken ([`MatrixGateway::taken`]) no later sync brings the
    /// same gap again. Whoever keeps the messages of the room keeps the gap as
    /// well, in its place before the first of them that came after it, until
    /// it is filled.
    Gap {
        /// The room.
        room_id: RoomId,
        /// What is missing.
        gap: TimelineGap,
    },
    /// A state event that a sync left out of the room's timeline
    /// ([`SyncItem::Gap`]), ahead of it: of each type and state key that the
    /// timeline has no event of, the last one. After the timeline come the
    /// member events that are the room's state although the timeline ends with
    /// another one of the same account. State events of both kinds together,
    /// taken in order, lead to the room's current state.
    ///
    /// The first sync after the account joined, and the first one of a new
    /// device, bring the whole state of the room like this, but no member
    /// events of other accounts, of which a large community has thousands;
    /// [`MatrixGateway::state_events`] and [`MatrixGateway::members`] have
    /// them. The syncs after it bring those of everybody who comes or goes.
    ///
    /// An event can also be one this device has seen before. Above all the
    /// server may tell once more who somebody is who wrote something.
    ///
    /// Not a new message: a conversation does not show it. In a room with a
    /// [`KeyRule::Direct`], only the events of the account itself and of the
    /// peer.
    State(RoomEvent),
    /// An event in the timeline of a room the account is in, state events
    /// included. The account's own leave event is the last one of a room.
    /// In a room with a [`KeyRule::Direct`], only the events of the
    /// account itself and of the peer.
    ///
    /// A change of the state comes only when it is in effect after the
    /// timeline, or when the timeline has one after it that is. Of two changes
    /// at the same time the servers keep one, and the other can be the later
    /// one in the timeline. And what was changed in a room while nobody of its
    /// accounts was there, a server may hear of only after one of them joined,
    /// when something else has long been in effect. Member events all come.
    Timeline(RoomEvent),
    /// The list of a room's members that this device keeps
    /// ([`MatrixGateway::members`], and [`MatrixGateway::state_events`] of
    /// `m.room.member`) was replaced as a whole: whoever uses it reads it
    /// again. The device asks the server for all of it when somebody needs
    /// it, because the syncs do not name everybody. By that list goes who gets
    /// the room keys, and it can have accounts that no sync has shown. Comes
    /// after all other items but the alerts. A sync that waits for news ends
    /// when a list has come that somebody asked for.
    ///
    /// It is lost when the app ends before anybody has it. So whoever starts
    /// with a list of their own reads this one first.
    ///
    /// Whoever has read the list goes by what the syncs tell from then on. But
    /// a sync can bring the room as a new one ([`SyncItem::State`]) although
    /// this device had it: what brought it first was not taken
    /// ([`MatrixGateway::taken`]), or the account's server had lost the room.
    /// Then nobody says who came or went in between, and this comes as well.
    Members {
        /// The room.
        room_id: RoomId,
    },
    /// The account is not in a room any more in which this device still had
    /// it, and no sync said so: the server deleted the room with everyone in
    /// it, as it does with the rooms of a dissolved community, or went back
    /// to a backup from before the account came there. The device has the
    /// room as left from now on.
    ///
    /// Found by comparing with the server's list of the account's rooms, at
    /// most once in [`ROOM_LIST_INTERVAL`]. The first sync after a start or a
    /// pause does not wait for this, the next one does. Comes after all other
    /// items but [`SyncItem::Members`] and the alerts.
    Gone {
        /// The room.
        room_id: RoomId,
    },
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
    /// Another device of the logged-in account came or went since the last
    /// sync. The first sync of a new device brings this when the account has
    /// others. Only devices that show encryption keys count, which an app does
    /// soon after its login; [`MatrixGateway::logged_in_devices`] has the
    /// others as well.
    OwnDevices,
    /// The push rules of the account have changed, by this device or another
    /// one: [`PushRules::synced_push_rules`](crate::PushRules::synced_push_rules)
    /// has them as they are now. The first sync of a new device brings this
    /// when there are some of the app's.
    ///
    /// It is lost when the app ends before anybody has it.
    PushRules,
    /// A device of another account came or went. Only of an account that the
    /// [`KeyRule::Direct`] of a room names, not of the thousands of people in
    /// a community. When a rule names the account only later, the first sync
    /// after that tells what has changed since the app started. As with
    /// [`SyncItem::OwnDevices`], only devices that show encryption keys count.
    ///
    /// The server tells it of accounts that are in a room with this one. As
    /// long as the peer has not come into the direct chat, and shares no
    /// community either, nothing says that they have another phone.
    ///
    /// It is lost when the app ends before anybody has it, and can come once
    /// more for devices that [`MatrixGateway::devices`] has shown already.
    PeerDevices {
        /// The account.
        user_id: UserId,
    },
    /// A decrypted to-device message for this device.
    ToDevice(ToDeviceEvent),
    /// A key rule guarded against something; comes after the other items of
    /// the same sync.
    KeyRuleAlert(KeyRuleAlert),
}

/// One device of one account.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DeviceTarget {
    /// The account.
    pub user_id: UserId,
    /// The device.
    pub device_id: DeviceId,
}

/// The account whose devices `targets` are; `None` when there are none.
/// Fails with `InvalidInput` when they are devices of several accounts: one
/// to-device message goes to one account ([`MatrixGateway::send_to_device`]).
pub fn target_account(targets: &[DeviceTarget]) -> Result<Option<&UserId>> {
    let Some(DeviceTarget { user_id, .. }) = targets.first() else {
        return Ok(None);
    };
    if targets.iter().any(|target| target.user_id != *user_id) {
        return Err(UsirError::invalid_input(
            "the targets of a to-device message are devices of several accounts",
        ));
    }
    Ok(Some(user_id))
}

/// A device as known to this device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    /// The account.
    pub user_id: UserId,
    /// The device.
    pub device_id: DeviceId,
    /// The key it encrypts with, which tells it from another device with the
    /// same ID; `None` for a device that shows none, which can neither send
    /// nor read anything encrypted.
    pub key: Option<DeviceKey>,
    /// The name the device gave itself, if any.
    pub display_name: Option<String>,
    /// The master key of the owner's identity, when that identity vouches
    /// for the device: its self-signing key signed it. `None` otherwise.
    ///
    /// Whoever checked the owner's identity before compares this with what
    /// that check found: the server may have replaced the identity since,
    /// and then the devices are those of the new one. It may do so after
    /// this answer as well: whatever goes to the device by its ID names the
    /// master key again, see [`MatrixGateway::send_to_device`].
    pub signed_by: Option<MasterKey>,
}

/// A device that is logged in to the account, as the server lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedInDevice {
    /// The device.
    pub device_id: DeviceId,
    /// The name it gave itself, if any. It proves nothing.
    pub display_name: Option<String>,
    /// When the server last heard from it, if it says so.
    pub last_seen: Option<Timestamp>,
}

/// What the server says when it is asked to log out another device
/// ([`MatrixGateway::remove_device`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceRemoval {
    /// The device is logged out: the server asked for no second
    /// verification.
    Done,
    /// The server asks for a second verification first, the Matrix UIA
    /// stage `org.usir.reauth`: start it with this session (C3
    /// `reauth/start`, purpose `matrix_uia`), then pass both on to
    /// [`MatrixGateway::finish_device_removal`].
    NeedsReauth {
        /// The Matrix UIA session, for `uia_session` of `reauth/start`.
        uia_session: String,
    },
}

/// The outcome of sending a to-device message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToDeviceReport {
    /// The targets that got nothing: unknown devices, for example, and
    /// those the expected identity did not sign. The message went to all
    /// other targets.
    pub failed: Vec<DeviceTarget>,
}

/// Makes the devices that this phone is on Matrix homeservers.
#[async_trait]
pub trait Devices: Send + Sync {
    /// The device whose stores are in `store_dir`: the one that logged in
    /// there before, or a new one when the directory is empty. `store_key`
    /// is what the stores are encrypted with, 32 random bytes that a new
    /// device gets from the caller, who keeps them in the
    /// [`crate::SecretStore`]. `homeserver_url` is
    /// [`crate::server_api::ServerAddress::url`].
    ///
    /// Asks nobody. Not logged in yet: [`MatrixGateway::login_with_token`] or
    /// [`MatrixGateway::restore_session`] comes next. One device per
    /// directory and one at a time.
    async fn open(&self, homeserver_url: &str, store_dir: &Path, store_key: &[u8; 32]) -> Result<Device>;

    /// Has the device in `store_dir` go on although a part of its stores is
    /// damaged ([`codes::STORES_DAMAGED`]). Nobody may have it open, and
    /// [`Self::open`] comes next.
    ///
    /// It keeps its keys, and is the same device as before. What the server
    /// can give once more is gone: the next sync brings everything, as the
    /// first one of a new device does.
    ///
    /// Fails, and changes nothing, when what only this device has is damaged
    /// as well. Then the user has to log in again.
    async fn mend(&self, store_dir: &Path) -> Result<()>;
}

/// A device: all of its interfaces.
#[derive(Clone)]
pub struct Device {
    /// Its rooms and messages.
    pub matrix: Arc<dyn MatrixGateway>,
    /// Its encryption.
    pub crypto: Arc<dyn CryptoGateway>,
    /// Where the server sends signals that something has arrived.
    pub pushers: Arc<dyn Pushers>,
    /// What it sends them for.
    pub push_rules: Arc<dyn PushRules>,
}

impl Device {
    /// The device that `client` is.
    pub fn new<C: MatrixGateway + CryptoGateway + Pushers + PushRules + 'static>(client: Arc<C>) -> Self {
        Self {
            matrix: client.clone(),
            crypto: client.clone(),
            pushers: client.clone(),
            push_rules: client,
        }
    }
}

/// One logged-in device on a Matrix homeserver.
///
/// No request is retried inside: a failure comes back at once, with
/// `retry_after_ms` when the server asked to wait (`M_LIMIT_EXCEEDED`), and
/// the caller decides when to try again. Errors keep the server's code.
///
/// Methods added after the first ones have a default that fails with
/// `Unsupported` ([`crate::error::codes::UNSUPPORTED`]), so the test
/// doubles of other work packages keep compiling as the interface grows; a
/// double that passes calls on to a real one delegates the new methods it
/// needs. The real client and `FakeMatrixClient` implement every method,
/// which the conformance suite checks.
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

    /// Logs this device out: the server deletes the device, and its access
    /// token counts no longer. Nothing changes on this side, what is in its
    /// stores included. When the server does not know the device any more,
    /// nothing is left to do, and this succeeds.
    async fn log_out(&self) -> Result<()> {
        Err(UsirError::unsupported("log_out"))
    }

    /// The devices that are logged in to the account now, this one included.
    /// Unlike [`Self::devices`] this has those as well that show no
    /// encryption keys, and says nothing about whose they are.
    async fn logged_in_devices(&self) -> Result<Vec<LoggedInDevice>> {
        Err(UsirError::unsupported("logged_in_devices"))
    }

    /// Logs out `device`, another one of the account: the server deletes it,
    /// and its access token counts no longer. What is on it stays there. A
    /// U社 server first asks for a second verification, also for a device
    /// that is not logged in (any more): it does not say so.
    async fn remove_device(&self, device: &DeviceId) -> Result<DeviceRemoval> {
        let _ = device;
        Err(UsirError::unsupported("remove_device"))
    }

    /// Goes on with [`Self::remove_device`] once the user has passed the
    /// second verification for the session `uia_session` that it gave for
    /// `device`, with `credential`. Fails with [`codes::REAUTH_REFUSED`]
    /// when the server does not take that for this session.
    ///
    /// The server takes a credential once, and remembers that the session
    /// passed. So when its answer got lost, the same call again succeeds.
    async fn finish_device_removal(
        &self,
        device: &DeviceId,
        uia_session: &str,
        credential: &ReauthCredential,
    ) -> Result<()> {
        let _ = (device, uia_session, credential);
        Err(UsirError::unsupported("finish_device_removal"))
    }

    /// Runs one sync: waits at most `timeout` for news, processes the
    /// response and returns its items. A list of members that comes meanwhile
    /// is news as well ([`SyncItem::Members`]). Every subscriber gets the same
    /// items.
    ///
    /// The first sync of a new device has the rooms the account is in, its
    /// open invites and knocks, and the rooms that others removed or banned
    /// it from, up to the event that did it. It has nothing of the rooms that
    /// the account left itself.
    ///
    /// What it brings counts as not here yet until somebody has stored it,
    /// see [`Self::taken`].
    ///
    /// A phone with too little space left for what may come asks the server
    /// nothing, and this fails with
    /// [`STORAGE_FULL`](crate::archive::codes::STORAGE_FULL). Once a sync has
    /// failed with that for want of more, the phone has to have so much more
    /// than then, or some minutes have to pass.
    ///
    /// When the stores of this device are damaged where a sync reads or
    /// writes, each one fails with [`codes::STORES_DAMAGED`].
    ///
    /// Whoever starts a sync waits for its end: when its future is dropped
    /// while it is at the server's answer, what that has is missing until the
    /// app starts again. To have one end early there are
    /// [`Self::interrupt_sync`] and [`Self::break_off_sync`]. After a failure
    /// the next sync goes on where this one was.
    async fn sync_once(&self, timeout: Duration) -> Result<Vec<SyncItem>>;

    /// Has a [`Self::sync_once`] end that still waits for the server: it
    /// fails at once with [`ErrorKind::Cancelled`], nothing is lost, and the
    /// next one asks for the same again. One whose answer has begun to come
    /// goes on to its end. Does nothing when there is none.
    fn interrupt_sync(&self) {}

    /// The same, but it also ends one of whose answer only a part is there:
    /// for when the rest may never come, or nobody waits for it any more. What
    /// has come of it comes again with the next one. Only once all of it is
    /// there the sync goes on to its end, which can still take a while: it may
    /// have to ask the server for something else.
    fn break_off_sync(&self) {
        self.interrupt_sync();
    }

    /// The items of every later sync.
    fn subscribe(&self) -> BoxStream<'static, SyncItem>;

    /// The end of what the syncs have brought since the device was opened,
    /// for [`Self::taken`]. To be asked after a sync and before the next.
    fn position(&self) -> SyncPosition {
        SyncPosition::default()
    }

    /// Whoever uses what the syncs bring has stored all of it up to
    /// `position`, or needs no more of it.
    ///
    /// Until then a restart goes back: once the device is opened again,
    /// however the app ended before, the first sync brings what was not taken
    /// once more, together with what has come since. So nothing gets lost on
    /// the way from the server to where it is kept.
    ///
    /// It does not come as it did the first time. The server is asked for it
    /// again: of many messages in a room it gives the last few, with a
    /// [`SyncItem::Gap`] from where the syncs were taken up to, and of the
    /// state what it is by then. Only the to-device messages, which it gives
    /// once, are kept with the device. Some of it may have been stored
    /// already, and comes all the same.
    ///
    /// A `position` that is not later than another one before changes
    /// nothing. When this fails, more than that comes again after a restart,
    /// until a later call succeeds.
    async fn taken(&self, position: SyncPosition) -> Result<()> {
        let _ = position;
        Err(UsirError::unsupported("taken"))
    }

    /// Gives `items`, which a sync has brought, to every subscriber once more:
    /// for whoever takes the place of a subscriber that had not stored them.
    /// To be called between two syncs.
    fn repeat(&self, items: &[SyncItem]) {
        let _ = items;
    }

    /// Has every [`SyncItem::KeyRuleAlert`] count as not reported yet: the next
    /// syncs bring those once more that still hold. For whoever takes the place
    /// of a subscriber that had stored them, and was gone before it had done
    /// what they call for. To be called between two syncs.
    fn repeat_alerts(&self) {}

    /// Creates a room with this account as its creator.
    async fn create_room(&self, request: CreateRoom) -> Result<RoomId>;

    /// Invites `user` to `room`, without handing over the keys of earlier
    /// messages. This device's next message in the room starts a new
    /// Megolm session (matrix-sdk reloads the member list and starts one as
    /// a precaution); the same after joining.
    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()>;

    /// Invites `user` to `room` and first hands over to the user's
    /// cross-signed devices the room keys of earlier messages (a key
    /// bundle, MSC4268): the Megolm sessions that this device has seen used
    /// in a message sent at or after `since`, for example the room's
    /// retention period back from now, so the bundle stays small in an old
    /// room. A device has seen a session used in the messages it got in a
    /// sync or from [`Self::event`] and in the messages it sent itself; a
    /// session it took from a key bundle when it joined counts as used
    /// then. Messages that its syncs left out (a sync gives only the
    /// latest few events of a room, as after the device was offline) count
    /// as well: before the bundle is built, the device pages back through
    /// those gaps in the room's timeline as far as `since`, at most 100,000
    /// encrypted messages an invite, the next invite going on from there.
    /// Sessions it has from elsewhere, such as a key backup, stay out until
    /// it sees them used. A session runs for up to a week or 100 messages,
    /// so some older messages of a session that is handed over can be read
    /// as well. As after [`Self::invite`], this device's next message starts
    /// a new session.
    ///
    /// Only in a room whose key rule is [`KeyRule::Community`], to a user
    /// who is in the space of the community, and never to a creator of the
    /// room: fails with [`codes::KEY_RULE_MISSING`] without a rule or with
    /// [`KeyRule::Unencrypted`], with [`codes::OUTSIDE_COMMUNITY`] for a
    /// user who is not in the space, and with `InvalidInput` in a direct
    /// chat or for a creator. So invite to the space first; that counts at
    /// once, without a sync in between, because this asks the server.
    ///
    /// Pass in `signed_by` the master key of the user whenever something
    /// was decided by it: it was checked, as for an account with a key
    /// identity, a registered peer or somebody verified in person, or it was
    /// what the admin was shown. Take it from there and do not ask the
    /// server for it again. Then the keys go only to devices that this
    /// master key vouches for. With another key there, or none, this fails
    /// with [`codes::PEER_KEY_CHANGED`], hands over nothing and does not
    /// invite. Checking the user's key before the call is not enough,
    /// because the server may replace the user's identity and devices at
    /// any moment. While the user's server does not answer it fails with
    /// `Unavailable` [`codes::OTHER_SERVER_UNREACHABLE`] instead, and can be
    /// tried again. With `None`, for a user of whom nothing was checked, the
    /// keys go to whatever devices the server shows as cross-signed by the
    /// user.
    ///
    /// Hands over nothing, and still invites, while the room's history
    /// visibility is `joined` or `invited` or before this account has set
    /// up cross-signing. When storing the keys on the server fails, for
    /// example with `M_TOO_LARGE` because the account's file quota is used
    /// up, the error keeps the server's code and no invite goes out. The
    /// invitee's device takes the keys when it joins after a sync showed
    /// the invite, or within a day of joining when they arrive later.
    async fn invite_with_history(
        &self,
        room: &RoomId,
        user: &UserId,
        since: Timestamp,
        signed_by: Option<&MasterKey>,
    ) -> Result<()> {
        let _ = (room, user, since, signed_by);
        Err(UsirError::unsupported("invite_with_history"))
    }

    /// Joins `room`, which the account was invited to.
    ///
    /// Only for a room that nobody else on the account's server has just
    /// joined: while the server still loads it for them it may not find the
    /// invite, and refuses with `NotFound`. [`Self::join_via`] does not need
    /// it to.
    async fn join(&self, room: &RoomId) -> Result<()>;

    /// Leaves `room`, declines its invite, or takes back the account's knock
    /// on it. Succeeds also when the server has deleted the room meanwhile.
    async fn leave(&self, room: &RoomId) -> Result<()>;

    /// Joins `room` with the account's invite, or without one as its join
    /// rule allows: a public room, or a restricted one (`restricted`,
    /// `knock_restricted`) while the account is in one of the rooms the rule
    /// names. `via` names servers in the room to ask when this account's
    /// server is not in it yet or still loads it, the one of whoever sent the
    /// invite first: the next one is only asked when one does not answer or
    /// cannot decide. Fails with [`codes::RESTRICTED_JOIN_DENIED`] when the
    /// account has no invite and is in none of those rooms as far as the
    /// server knows.
    async fn join_via(&self, room: &RoomId, via: &[String]) -> Result<()>;

    /// Asks to join `room`, whose join rule is `knock` or
    /// `knock_restricted`, with `reason`, for example the answer to a
    /// community's join question. Members see a member event with
    /// membership `knock` and the reason; an invite lets the account in.
    async fn knock(&self, room: &RoomId, via: &[String], reason: Option<&str>) -> Result<()>;

    /// Removes `user` from `room`. The user may come back as the join rule
    /// allows. Needs the power level the room sets for kicking.
    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()>;

    /// Bans `user` from `room`, also one that is not in it. Needs the power
    /// level the room sets for banning.
    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()>;

    /// Lifts the ban of `user` in `room`; the user can then be invited or
    /// join as the join rule allows. Needs the power level for banning.
    async fn unban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()>;

    /// The content of a state event as of the last sync; `None` if there is
    /// none. Only when this device cannot tell whether another account is a
    /// member does it ask the server, for this one, and fails without an
    /// answer.
    ///
    /// Of a room that the account is invited to or knocked on, it is what
    /// came along, once the sync with the invite or the knock is in: the
    /// name, the picture, the topic, the join rule, the encryption, the
    /// markers of communities, channels and direct chats
    /// (`org.usir.community`, `org.usir.channel`, `org.usir.dm`), and the
    /// member events of the account itself and of who invited it. This
    /// stripped state is not signed, see [`Self::room_creator`]. Of any other
    /// state there is `None` until the account is in the room. When it is out
    /// again, it is what the device still has.
    ///
    /// Fails with `NotFound` for a room that this device does not know.
    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>>;

    /// One event of `room`, asked of the server and decrypted on this
    /// device if it can: [`EventEncryption::UnableToDecrypt`] when it has no
    /// key for it. The server shows an event as the room's history
    /// visibility allows: with `shared` (the default) every event to the
    /// current members, with `joined` only those since the account joined.
    /// Fails with `NotFound`: with [`codes::MESSAGE_DELETED`] for a deleted
    /// message, else with `M_NOT_FOUND`. That is so when the server does not
    /// show the event to this account, also when the account is not in the
    /// room, for events of third accounts in a direct chat, as in a sync, and
    /// when the server does not know the event. It then may well exist: a
    /// server knows nothing of what was written before the first of its
    /// accounts came into the room, until somebody asks it for that
    /// ([`Self::fill_gap`]).
    async fn event(&self, room: &RoomId, event: &EventId) -> Result<RoomEvent> {
        let _ = (room, event);
        Err(UsirError::unsupported("event"))
    }

    /// `event`, which this device got before from a sync, [`Self::fill_gap`]
    /// or [`Self::event`], as it sees it now. Nobody is asked. A message that
    /// it could not decrypt is decrypted if the key has come since, and of a
    /// decrypted one it says who encrypted it as far as it knows by now
    /// ([`EventEncryption::Decrypted`]). What it knows no more about is as it
    /// was. [`Self::room_keys`] tells when another look is worth it.
    ///
    /// Fails with `NotFound` for a room that this device does not know.
    async fn look_again(&self, event: &RoomEvent) -> Result<RoomEvent> {
        let _ = event;
        Err(UsirError::unsupported("look_again"))
    }

    /// The keys of messages in rooms, each with its room, that this device
    /// gets from now on, wherever from, and those of which it has learned
    /// whose they are. They can be used by then: [`Self::look_again`] may
    /// open messages that waited for one of them, or say who sent them. One
    /// can come several times, also without any news.
    ///
    /// What this device lacks in the channels of communities
    /// ([`KeyRule::Community`]) it asks the devices of whoever wrote it for, two
    /// minutes after it got the message, and it answers the others that ask it
    /// (`org.usir.community.key_request`). It does both beside its syncs, and
    /// keeps the messages for that to itself.
    fn room_keys(&self) -> BoxStream<'static, Vec<(RoomId, RoomKeyId)>> {
        stream::pending().boxed()
    }

    /// The latest events of what `gap` stands for in the timeline of `room`,
    /// asked of the server with one request: at most `limit`, which counts as
    /// between 1 and 1000. They are as in a sync, state events included; what
    /// the room's history visibility hides from the account does not come,
    /// nor do deleted messages ([`Self::redact`]), of which there is only the
    /// ID ([`GapPage::deleted`]). The gap is one of a sync, what was left of
    /// one, or [`TimelineGap::whole_timeline`].
    ///
    /// There can be fewer than `limit`, or none, with more still missing
    /// ([`GapPage::left`]). Some may be events that this device already has:
    /// whoever keeps them goes by their IDs. How far back to go is up to the
    /// caller, such as the time from which the server keeps messages.
    ///
    /// Fails with `NotFound` for a room that this device does not know, and
    /// with [`codes::GAP_REFUSED`] (`NotFound`) when the server does not take
    /// the gap any more.
    async fn fill_gap(&self, room: &RoomId, gap: &TimelineGap, limit: usize) -> Result<GapPage> {
        let _ = (room, gap, limit);
        Err(UsirError::unsupported("fill_gap"))
    }

    /// One gap in place of two in the same room, `earlier` and `later`, for
    /// whoever has nothing to show between them: it goes back as far as
    /// `earlier` does, and stands for what is missing at both from there on,
    /// and for the events between them, which come once more. `earlier` can be
    /// [`TimelineGap::whole_timeline`] too. `None` for a text that is no gap
    /// of a sync.
    fn join_gaps(&self, earlier: &TimelineGap, later: &TimelineGap) -> Option<TimelineGap> {
        let _ = (earlier, later);
        None
    }

    /// Whether at `gap` everything is missing that the room had up to there,
    /// as after the first sync that brings it to a device. Its pages have
    /// whatever stands there in the room, so that whoever has some of that
    /// already can tell where the rest belongs. At any other gap only what
    /// reached the server between two syncs is missing, whatever its place in
    /// the room: the pages leave out what is there besides.
    fn goes_to_the_beginning(&self, gap: &TimelineGap) -> bool {
        *gap == TimelineGap::whole_timeline()
    }

    /// The creation of `room`, as the ID of the room proves it: which
    /// account created it, with which content. No server can tell another
    /// story about an existing room, but a server can make up a room that
    /// never existed, created by whoever it likes; see
    /// [`crate::room_creation`].
    ///
    /// `None` as long as this device does not have the whole creation event:
    /// of a room that it does not know, of one that the account is invited
    /// to or knocked on (what comes along then leaves out the time), and
    /// after joining or creating a room until the next sync. After leaving a
    /// room it may be `None` again.
    ///
    /// Fails with `Conflict` [`codes::ROOM_CREATION_UNPROVEN`] when the ID
    /// stands for another creation event than the one the server shows, and
    /// for every room of another version than
    /// [`crate::room_creation::PROVABLE_VERSION`], whose ID proves nothing.
    async fn room_creation(&self, room: &RoomId) -> Result<Option<RoomCreation>> {
        let _ = room;
        Err(UsirError::unsupported("room_creation"))
    }

    /// The account that created `room`, the sender of its `m.room.create`,
    /// as of the last sync: from the room's state for a room the account is
    /// or was in, and otherwise from the stripped state that came with an
    /// invite or, in the sync after it, with a knock (Synapse includes
    /// `m.room.create` there by default); still known after such a room was
    /// left, for example after a refused knock. `None` for a room this
    /// device does not know, also one it just created or knocked on before
    /// the next sync, for one whose stripped state lacked the creation
    /// event, and for one whose ID shows that the server names a false
    /// creator. Only the sender: not the `additional_creators` of room
    /// version 12.
    ///
    /// This is only what the servers say, the room's and the account's own,
    /// where [`Self::room_creation`] has no answer: before joining, and in a
    /// room of an older version.
    async fn room_creator(&self, room: &RoomId) -> Result<Option<UserId>> {
        let _ = room;
        Err(UsirError::unsupported("room_creator"))
    }

    /// Every current state event of `room`, asked of the server: one
    /// request, so a view that needs all of a community's state reads it at
    /// once. The events are [`EventEncryption::Plain`], in no set order.
    async fn room_state(&self, room: &RoomId) -> Result<Vec<RoomEvent>>;

    /// The state events of `event_type` in `room` as of the last sync, one
    /// for each state key, in no set order: what [`Self::room_state`] has of
    /// that type, but from what this device keeps itself, so that it is there
    /// without a network, also after a restart and whether or not the sync was
    /// [taken](Self::taken). [`RoomEvent::replaces`] is always `None`, because
    /// the device does not keep what an event took the place of.
    ///
    /// Only the member events (`m.room.member`) are not all there from the
    /// beginning. In a room that the account is in, this asks the server for
    /// the others and waits up to 10 seconds for them. Without an answer it
    /// gives those that are there, as it does until a sync has brought a room
    /// that the account has just joined. Once the others have come,
    /// [`SyncItem::Members`] says so.
    ///
    /// There are none of a room that no sync has shown the account in yet:
    /// one that it has just created or joined, or that it is only invited to
    /// or knocks on ([`Self::state`] has what came along with that). Of one
    /// that it is out of again, they are what the device still has.
    ///
    /// Fails with `NotFound` for a room that this device does not know.
    async fn state_events(&self, room: &RoomId, event_type: &str) -> Result<Vec<RoomEvent>> {
        let _ = (room, event_type);
        Err(UsirError::unsupported("state_events"))
    }

    /// The member list of `room` as of the last sync, ordered by account:
    /// everybody who is there or invited, and of those who knock, left or were
    /// banned the ones that this device has heard of. Not narrowed by the key
    /// rule.
    ///
    /// When somebody may be missing who is there, this asks the server, waits
    /// up to 10 seconds, and fails without an answer. The list can still come
    /// then, and [`SyncItem::Members`] says so. Until a sync has brought a room
    /// that the account has just joined, this gives what the device has.
    ///
    /// Also accounts that this device has only from a whole list
    /// ([`Self::complete_members`]). They stay in it when a later one leaves
    /// them out, until a sync says that they are out.
    async fn members(&self, room: &RoomId) -> Result<Vec<Member>>;

    /// The member list of `room` like [`Self::members`], but complete, also
    /// with everybody who left or was banned: when something may be missing in
    /// it, as after a sync that left events out or after inviting someone,
    /// this asks the server for all of it first, however long that takes, and
    /// fails when there is no answer. It is the list that decides who
    /// gets the room keys, before the key rule narrows it. A message to a
    /// community has the device do the same for its space. The next sync says
    /// so ([`SyncItem::Members`]).
    ///
    /// Fails with `Forbidden` (`M_FORBIDDEN`) in a room that the account is
    /// not in, and with `NotFound` for one that this device does not know.
    async fn complete_members(&self, room: &RoomId) -> Result<Vec<Member>> {
        let _ = room;
        Err(UsirError::unsupported("complete_members"))
    }

    /// Sets the key rule of `room`, replacing an earlier one. From the next
    /// message on, its room key goes only to the recipients of the new rule;
    /// an account the new rule leaves out gets no later room key. When the
    /// new rule differs from the one it replaces, that message also starts a
    /// new room key: after a peer changed its keys, the earlier one may lie
    /// in a key backup that the peer's old recovery secret still opens. The
    /// first rule after a start replaces nothing, so call this before you
    /// store a changed registration, not after.
    ///
    /// Set the rules after a start before the first sync, as far as the
    /// caller remembers its rooms: when a sync shows that someone left the
    /// space of a community, the next message in each of its channels starts
    /// a new room key as well.
    ///
    /// Fails with `NotFound` while the room, or for [`KeyRule::Community`]
    /// its creation ([`Self::room_creation`]), is not known on this device
    /// yet: sync first. Fails with [`codes::ROOM_CREATION_UNPROVEN`] when the
    /// creation of a room for [`KeyRule::Community`] cannot be proven. Fails
    /// with `InvalidInput` when the peer of [`KeyRule::Direct`] is the
    /// account itself, and when the room has the rule [`KeyRule::Direct`]
    /// and `rule` is another kind: a direct chat stays one, whatever the
    /// server says about the room. The other way round is allowed, since
    /// rules are only kept in memory and the first one after a start may
    /// come from the wrong module.
    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> Result<()>;

    /// The key rule of `room`; `None` if it has none.
    fn key_rule(&self, room: &RoomId) -> Option<KeyRule>;

    /// Sends a state event. When what is there already comes from this account
    /// and says the same, the server makes no new event, and the ID is that of
    /// the one that is there. Fails with `Forbidden` (`M_FORBIDDEN`) when the
    /// account is not in the room any more, also without a word to the server
    /// when this device knows it ([`SyncItem::Gone`] is enough for that).
    async fn send_state(&self, room: &RoomId, event: StateEvent) -> Result<EventId>;

    /// Sends a message event, encrypted unless the room's [`KeyRule`] is
    /// [`KeyRule::Unencrypted`]. The room key goes only to the recipients of
    /// the rule.
    ///
    /// Sends nothing and fails:
    /// - with [`codes::KEY_RULE_MISSING`] when the room has no rule, or when
    ///   its rule is [`KeyRule::Unencrypted`] and the room is encrypted;
    /// - with [`codes::ROOM_NOT_ENCRYPTED`] when its rule is another one and
    ///   the server shows the room without encryption;
    /// - with [`codes::PEER_KEY_CHANGED`] when the peer of a direct chat
    ///   does not have the registered master key, also when that shows only
    ///   while sending;
    /// - with `Unavailable` [`codes::OTHER_SERVER_UNREACHABLE`] when this
    ///   device cannot tell whether the peer has it, because their server does
    ///   not answer: send it again later;
    /// - with [`codes::OUTSIDE_COMMUNITY`] when its rule is
    ///   [`KeyRule::Community`] and this account is not in the space;
    /// - with `Forbidden` (`M_FORBIDDEN`) when the account is not in the room
    ///   any more, as in [`Self::send_state`];
    /// - with `InvalidInput` in an encrypted room when the server could read
    ///   something of the message, see [`check_encryptable`];
    /// - with `Unavailable` [`codes::KEY_ROTATION_UNDER_WAY`] in an encrypted
    ///   room while a key rotation pauses this device
    ///   ([`crate::CryptoGateway::pause_for_key_rotation`]). That takes a
    ///   second or two, longer when the rotation is interrupted: keep the
    ///   message and send it later;
    /// - with `Network` [`codes::NOT_SENT`] when there is no connection to
    ///   the server.
    ///
    /// After any other failure the server may have the message all the same,
    /// under an ID that only a later sync tells.
    async fn send_message(&self, room: &RoomId, event_type: &str, content: Value) -> Result<EventId>;

    /// Sends a message event as [`Self::send_message`] does, under the ID that
    /// it has on this device. When the server has one of this device with that
    /// ID in the room already, it takes no second one, and this gives the
    /// event of the first, whatever it says. So a message can be sent again
    /// when nobody knows whether it arrived, also after a restart of the app.
    ///
    /// That holds for a day: Synapse forgets an ID 24 hours after the message
    /// came. For another device of the account, also one on the same phone,
    /// the server knows none of the IDs of this one.
    ///
    /// The device gets the ID back with the event ([`RoomEvent::sent_as`]).
    async fn send_message_as(
        &self,
        room: &RoomId,
        id: &MessageId,
        event_type: &str,
        content: Value,
    ) -> Result<SentMessage> {
        let _ = (room, id, event_type, content);
        Err(UsirError::unsupported("send_message_as"))
    }

    /// The keys that this device has made in `room` for what it sends there,
    /// in no order; none in a room without encryption. One of them is that of
    /// a message whose answer never came ([`Self::send_message_as`]), for
    /// which [`SentMessage::room_key`] is missing. Nobody is asked.
    ///
    /// Fails with `NotFound` for a room that this device does not know.
    async fn own_room_keys(&self, room: &RoomId) -> Result<Vec<RoomKeyId>> {
        let _ = room;
        Err(UsirError::unsupported("own_room_keys"))
    }

    /// Deletes what the message `event` of `room` says on the server: it
    /// gives nobody the content or the ciphertext any more, and tells the
    /// other servers in the room to do the same. Synapse keeps both in its
    /// database for some days longer. That there was a message, by whom and
    /// when, stays, and everybody in the room can see who deleted it. There
    /// is no reason to give, as the server could read it. See the module for
    /// what the members make of it: the devices that have the message keep
    /// it, this one included.
    ///
    /// An account can delete its own messages, and with the power level that
    /// the room sets for it (`redact`) those of others. Not for state
    /// events. As nothing is encrypted, this needs no [`KeyRule`] and works
    /// while a key rotation pauses this device.
    ///
    /// Succeeds for a message that is deleted already, so it can be repeated
    /// after a failure. Fails with `Forbidden` (`M_FORBIDDEN`) when the
    /// account may not delete the message or is not in the room any more,
    /// and with `NotFound` when this device does not know the room or the
    /// server does not have the message, such as after the time for which it
    /// keeps messages. An account that may delete any message, such as the
    /// one that created the room, does not learn of the latter.
    async fn redact(&self, room: &RoomId, event: &EventId) -> Result<()> {
        let _ = (room, event);
        Err(UsirError::unsupported("redact"))
    }

    /// Asks the other side of the direct chat `room` to come online: sends a
    /// message of the type [`NUDGE`] with nothing in it. Their server sends a
    /// signal to their phone for it if they have a push rule for that
    /// ([`PushRules`]).
    ///
    /// It goes out unencrypted, as the only message to do so in an encrypted
    /// room: the server has to see that it is no other message, to count it
    /// and to find the push rule. So this needs no [`KeyRule`] and works
    /// while a key rotation pauses this device. Whoever gets one knows from
    /// the server only who sent it, and that server can make one up.
    ///
    /// Each call sends another one, so the caller decides whether to repeat
    /// one that failed: unless it failed with `Network` [`codes::NOT_SENT`],
    /// it may have arrived. In a sync it comes like any message, on this
    /// device as well.
    ///
    /// Fails with `Forbidden` (`M_FORBIDDEN`) when the room is no direct
    /// chat (`org.usir.dm`, C4) or this account is not in it, with
    /// `RateLimited` (`USIR_DM_NUDGE_LIMIT_EXCEEDED`) and `retry_after_ms`
    /// when the server lets the account ask this peer no more for now, and
    /// with `NotFound` when this device does not know the room.
    async fn nudge(&self, room: &RoomId) -> Result<()> {
        let _ = room;
        Err(UsirError::unsupported("nudge"))
    }

    /// Reserves an address on the account's server for a file. The server
    /// keeps it for a day, and lets an account have a few at a time.
    ///
    /// Fails with `RateLimited` `M_LIMIT_EXCEEDED` when it has too many that
    /// nothing was uploaded to.
    async fn reserve_media(&self) -> Result<MediaUri> {
        Err(UsirError::unsupported("reserve_media"))
    }

    /// Uploads a file of `size` bytes to an address that
    /// [`Self::reserve_media`] gave and that the server knows what for
    /// ([`crate::ServerApi::declare_media`]). An encrypted file has the
    /// `media_type` `application/octet-stream`. Nothing says its name: the
    /// server would keep that.
    ///
    /// `bytes` is asked for more as the server takes them. Nothing here ends
    /// an upload that takes long: whoever calls sees by `bytes` whether it
    /// goes on, and drops the future to give it up. The server has then
    /// nothing of it, and it can start again at the same address.
    ///
    /// Fails
    /// - with the error of `bytes`;
    /// - with `Conflict` `M_CANNOT_OVERWRITE_MEDIA` when a file is there or
    ///   just comes in: an earlier upload whose answer got lost;
    /// - with `NotFound` when the address is not reserved (any more);
    /// - with `InvalidInput` when the server does not take the file, for one
    ///   because its size is not the declared one.
    async fn upload_media(&self, to: &MediaUri, media_type: &str, size: u64, bytes: MediaStream) -> Result<()> {
        let _ = (to, media_type, size, bytes);
        Err(UsirError::unsupported("upload_media"))
    }

    /// Asks the account's server for a file. Returns when the first bytes
    /// come, and those of a file on another server only come when the own one
    /// has got all of it from there. As with [`Self::upload_media`] nothing
    /// here ends a download that takes long.
    ///
    /// Anybody can have put anything there. Whoever asks for an encrypted file
    /// finds out from its message whether it is the right one; about any other
    /// there is only the word of the servers.
    ///
    /// Fails
    /// - with `NotFound` when there is no such file (any more);
    /// - with `Unavailable` when the server that has it cannot be reached, and
    ///   with that and `M_NOT_YET_UPLOADED` when it is still to come;
    /// - with `RateLimited` when the own server gets no more files from others
    ///   for this phone for now.
    async fn download_media(&self, from: &MediaUri) -> Result<MediaDownload> {
        let _ = from;
        Err(UsirError::unsupported("download_media"))
    }

    /// The devices of `user`, asking the server when this device does not
    /// know them yet. Fails with `Unavailable`
    /// [`codes::OTHER_SERVER_UNREACHABLE`] when it has to ask and the server
    /// of `user` does not answer.
    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>>;

    /// Sends an encrypted to-device message to each of `targets`, devices of
    /// one account. Never sends it in the clear.
    ///
    /// `signed_by` is the master key the caller knows that account by: of a
    /// peer the registered one, of the account itself its own. It comes from
    /// what this device recorded, not from the server right before sending,
    /// which would answer with whatever key it wants to be used. A device gets
    /// the message only when the account has this master key now and its
    /// identity signed the very keys the message is encrypted for; the
    /// others go to [`ToDeviceReport::failed`]. Finding the device with
    /// [`Self::devices`] before is not enough: the server can take a device
    /// away and show its own one under the same ID.
    ///
    /// Fails with `InvalidInput` and sends nothing when the targets are
    /// devices of several accounts. Fails with `Unavailable`
    /// [`codes::OTHER_SERVER_UNREACHABLE`] when none of them gets it, and this
    /// device does not know one of them because the server of the account does
    /// not answer.
    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Value,
    ) -> Result<ToDeviceReport>;

    /// Room account data of the logged-in account; `None` if there is none
    /// or it was deleted.
    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> Result<Option<Value>>;

    /// Sets room account data of the logged-in account.
    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> Result<()>;

    /// Whom the homeserver of the logged-in account keeps away from it: the
    /// account's ignore list ([`Self::set_ignore_list`]), as the last sync of
    /// this device has it. `None` before a sync has told of one. Asks nobody,
    /// and what was written since the last sync is not in there yet.
    async fn ignore_list(&self) -> Result<Option<BTreeSet<UserId>>> {
        Err(UsirError::unsupported("ignore_list"))
    }

    /// Writes the ignore list of the logged-in account
    /// (`m.ignored_user_list`) over the one that it has. It holds for all
    /// devices of the account, and its homeserver can read it.
    ///
    /// From then on the server gives the account nothing of what these
    /// accounts write in any room, in a sync or when it is asked
    /// ([`Self::event`], [`Self::fill_gap`]), and no invitation of theirs. It
    /// does not say that it leaves something out, and nothing of that comes by
    /// itself once an account is off the list. State events and messages to
    /// devices come as before.
    async fn set_ignore_list(&self, users: &BTreeSet<UserId>) -> Result<()> {
        let _ = users;
        Err(UsirError::unsupported("set_ignore_list"))
    }

    /// Shows the logged-in account in `room` as `profile` says: writes its
    /// member event there anew, for which the server fills in what `profile`
    /// leaves to the global profile. When the room shows it so already, no
    /// new event comes of it.
    ///
    /// It does not last: when the global profile changes, the server writes
    /// that over the member events of all rooms of the account, whatever this
    /// set. The sync brings the new event, and the caller sets it again.
    ///
    /// Fails with `Forbidden` and writes nothing when the server has the
    /// account not in the room (any more). Between that look and the write
    /// the account can still be taken out. The write then is a join, which
    /// the join rule of the room may let through: Matrix has one event for
    /// both.
    async fn set_own_room_profile(&self, room: &RoomId, profile: &RoomProfile) -> Result<()> {
        let _ = (room, profile);
        Err(UsirError::unsupported("set_own_room_profile"))
    }

    /// Sets the name in the global profile of the logged-in account; `None`
    /// takes it away, and so does an empty one. Everybody sees it who knows
    /// the account; [`Self::profile_field`] reads it as `displayname`. The
    /// server also writes it into the account's member event in every room,
    /// over what [`Self::set_own_room_profile`] has set there, and may still
    /// be at that when this returns: the sync brings the new events. Fails
    /// with `InvalidInput` when the name is too long for the server; Synapse
    /// takes 256 characters.
    async fn set_global_name(&self, name: Option<&str>) -> Result<()> {
        let _ = name;
        Err(UsirError::unsupported("set_global_name"))
    }

    /// The same for the picture there: a file on the account's server, which
    /// [`Self::profile_field`] reads as `avatar_url`. The server writes it
    /// into the member events as well, and with it the name of the global
    /// profile over one that is set in a room only.
    async fn set_global_avatar(&self, uri: Option<&MediaUri>) -> Result<()> {
        let _ = uri;
        Err(UsirError::unsupported("set_global_avatar"))
    }

    /// The value of `field` in the profile of `user`, asked of the server
    /// each time; for an account of another server, the server asks that
    /// one. `None` when the field is not set, and also when there is no such
    /// account: the server answers both with 404 `M_NOT_FOUND`. Profiles
    /// are public, anyone can read them. Fields other than `displayname`
    /// and `avatar_url` need a server with extended profiles (Matrix 1.16).
    async fn profile_field(&self, user: &UserId, field: &str) -> Result<Option<Value>>;

    /// Sets `field` of this account's profile to `value`, or deletes it
    /// with `None`; deleting a field that is not set succeeds. Not for
    /// `displayname` and `avatar_url`, which the server also writes into
    /// the member event of every room (`InvalidInput`). The server refuses,
    /// as `InvalidInput` with its own code, a `null` value
    /// (`M_INVALID_PARAM`), a field name over 255 bytes (`M_KEY_TOO_LARGE`)
    /// and a profile of more than 64 KiB as JSON (`M_PROFILE_TOO_LARGE`).
    async fn set_profile_field(&self, field: &str, value: Option<Value>) -> Result<()>;
}

/// Reads single events for notifications, beside the app's
/// [`MatrixGateway`]: in the iOS notification extension or a background
/// service of Android, while the app runs or after it ended.
///
/// It changes nothing, neither what the app keeps on the phone nor what the
/// server keeps for it, so the app receives everything as if nobody had read
/// it before.
#[async_trait]
pub trait EventReader: Send + Sync {
    /// The event `event` of `room`, asked of the server and decrypted on this
    /// device if it can: [`EventEncryption::UnableToDecrypt`] when neither the
    /// app has its room key nor the server has it waiting.
    ///
    /// `rule` is the one that the app sets for the room. As in
    /// [`MatrixGateway::event`], a deleted message is `NotFound`
    /// (`M_NOT_FOUND`), and with [`KeyRule::Direct`] an event of a third
    /// account is; whether the event is encrypted at all, and by whom, is for
    /// the caller to compare with the rule. Fails with `Unauthorized` when
    /// the server does not take the session any more.
    async fn event(&self, room: &RoomId, event: &EventId, rule: &KeyRule) -> Result<RoomEvent>;

    /// The name of `user` in `room` as the server has it now, for somebody
    /// whom the app does not know yet. `None` when they have none there.
    async fn member_name(&self, room: &RoomId, user: &UserId) -> Result<Option<String>>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ErrorKind;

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

    #[test]
    fn syncs_show_which_rooms_somebody_left() {
        let member = |room: &str, membership: &str| RoomEvent {
            room_id: RoomId::new(room),
            event_id: EventId::new("$event"),
            sender: UserId::new("@a:s"),
            event_type: "m.room.member".to_owned(),
            state_key: Some("@a:s".to_owned()),
            origin_server_ts: Timestamp::from_millis(1),
            content: json!({ "membership": membership }),
            encryption: EventEncryption::Plain,
            replaces: None,
            sent_as: None,
        };
        let topic = RoomEvent {
            event_type: "m.room.topic".to_owned(),
            ..member("!topic", "leave")
        };
        let gap = SyncItem::Gap {
            room_id: RoomId::new("!gap"),
            gap: TimelineGap::new("gap"),
        };
        let items = [
            SyncItem::Timeline(member("!join", "join")),
            SyncItem::Timeline(member("!invite", "invite")),
            SyncItem::Timeline(topic),
            SyncItem::Knocked {
                room_id: RoomId::new("!knocked"),
            },
            SyncItem::Timeline(member("!left", "leave")),
            SyncItem::State(member("!banned", "ban")),
            SyncItem::Timeline(member("!left", "join")),
            gap,
        ];
        let left = ["!banned", "!gap", "!left"].map(RoomId::new);
        assert_eq!(rooms_left(&items), left.iter().collect());
        assert_eq!(rooms_left(&items[..4]), BTreeSet::new());
    }

    #[test]
    fn the_room_list_is_compared_once_an_hour_and_not_in_the_first_sync() {
        let at = |minutes: i64| Timestamp::from_millis(minutes * 60_000);
        let mut check = RoomListCheck::default();
        assert!(!check.is_due(at(1000)), "the first sync after a start");
        check.synced(at(1000), false);
        assert!(check.is_due(at(1000)), "the next one");
        check.synced(at(1001), false);
        assert!(check.is_due(at(1001)), "the server gave no list");
        check.synced(at(1002), true);
        for minute in 1002..1062 {
            assert!(!check.is_due(at(minute)), "at {minute}");
            check.synced(at(minute), false);
        }
        assert!(check.is_due(at(1062)), "an hour later");
        assert!(!check.is_due(at(1200)), "the first sync after a pause");
        check.synced(at(1200), false);
        assert!(check.is_due(at(1200)));
        check.synced(at(1200), true);

        assert!(
            !check.is_due(at(500)),
            "the clock was set back: the first sync after that"
        );
        check.synced(at(500), false);
        assert!(check.is_due(at(500)), "the last comparison seems to be still to come");
    }

    #[test]
    fn relations_only_refer_to_events_in_encrypted_rooms() {
        let relating = |relation: Value| json!({ "body": "hello", "m.relates_to": relation });
        for allowed in [
            json!({ "msgtype": "m.text", "body": "hello", "key": "👍" }),
            relating(json!({ "rel_type": "m.replace", "event_id": "$a" })),
            relating(json!({ "m.in_reply_to": { "event_id": "$a" } })),
            relating(json!({
                "rel_type": "m.thread",
                "event_id": "$a",
                "is_falling_back": true,
                "m.in_reply_to": { "event_id": "$b" },
            })),
        ] {
            check_encryptable("m.room.message", &allowed).expect("the server learns no content");
        }
        for readable in [
            json!("👍"),
            json!(["👍"]),
            json!({ "rel_type": "m.annotation", "event_id": "$a", "key": "👍" }),
            json!({ "rel_type": "m.reference", "event_id": { "text": "👍" } }),
            json!({ "rel_type": "m.thread", "event_id": "$a", "is_falling_back": "👍" }),
            json!({ "m.in_reply_to": { "event_id": "$a", "body": "👍" } }),
            json!({ "m.in_reply_to": "👍" }),
        ] {
            let err = check_encryptable("m.room.message", &relating(readable.clone())).expect_err("readable content");
            assert_eq!(err.kind, ErrorKind::InvalidInput, "{readable}");
        }
        assert!(check_encryptable("m.reaction", &json!({})).is_err());
    }

    #[test]
    fn only_listed_to_device_types_are_unencrypted() {
        let event = |event_type: &str| ToDeviceEvent {
            sender: UserId::new("@usir-service:hs1.usir.test"),
            sender_device: None,
            sender_key: None,
            sender_master_key: None,
            event_type: event_type.to_owned(),
            content: Value::Null,
        };
        assert!(is_plain_to_device_type("org.usir.community.application_closed"));
        assert!(!event("org.usir.community.application_closed").encrypted());
        for other in ["org.usir.p2p.offer", "org.usir.community.application", "m.room_key", ""] {
            assert!(!is_plain_to_device_type(other), "{other}");
            assert!(event(other).encrypted(), "{other}");
        }
    }

    #[test]
    fn membership_round_trips() {
        for membership in [
            Membership::Invite,
            Membership::Join,
            Membership::Knock,
            Membership::Leave,
            Membership::Ban,
        ] {
            assert_eq!(Membership::parse(membership.as_str()), Some(membership));
            let json = serde_json::to_value(membership).unwrap();
            assert_eq!(json, membership.as_str());
        }
        assert_eq!(Membership::parse("other"), None);
        assert!(Membership::Invite.is_active() && Membership::Join.is_active());
        assert!(!Membership::Knock.is_active() && !Membership::Leave.is_active());
    }

    #[test]
    fn key_rules_serialize_with_their_kind() {
        let rule = KeyRule::Direct {
            peer: UserId::new("@b:s"),
            master_key: MasterKey::new("key"),
        };
        let json = serde_json::to_value(&rule).unwrap();
        assert_eq!(json, json!({ "kind": "direct", "peer": "@b:s", "master_key": "key" }));
        assert_eq!(serde_json::from_value::<KeyRule>(json).unwrap(), rule);
        let space = RoomId::new("!space");
        assert_eq!(
            serde_json::to_value(KeyRule::Community { space }).unwrap(),
            json!({ "kind": "community", "space": "!space" })
        );
    }

    #[test]
    fn accounts_outside_a_community_are_reported_after_ten_minutes() {
        let at = |minutes: i64| Timestamp::from_millis(minutes * 60_000);
        let users = |names: &[&str]| names.iter().map(|name| UserId::new(*name)).collect::<BTreeSet<_>>();
        let channel = RoomId::new("!channel");
        let is_due = |outsiders: &Outsiders, now| !outsiders.due([channel.clone()], now).is_empty();
        let mut outsiders = Outsiders::default();
        assert!(is_due(&outsiders, at(100)), "never compared");
        assert_eq!(outsiders.compared(&channel, &users(&["@a:s"]), at(100)), users(&[]));
        assert!(!is_due(&outsiders, at(104)));
        assert!(is_due(&outsiders, at(105)));

        assert_eq!(
            outsiders.compared(&channel, &users(&["@a:s", "@b:s"]), at(105)),
            users(&[])
        );
        assert_eq!(
            outsiders.compared(&channel, &users(&["@a:s", "@b:s"]), at(110)),
            users(&["@a:s"])
        );
        // One that was in the space meanwhile starts anew.
        assert_eq!(
            outsiders.compared(&channel, &users(&["@b:s"]), at(115)),
            users(&["@b:s"])
        );
        assert_eq!(
            outsiders.compared(&channel, &users(&["@a:s", "@b:s"]), at(120)),
            users(&["@b:s"])
        );
        // The clock was set back: nobody has been there for long.
        assert!(is_due(&outsiders, at(50)));
        assert_eq!(
            outsiders.compared(&channel, &users(&["@a:s", "@b:s"]), at(50)),
            users(&[])
        );
        assert_eq!(
            outsiders.compared(&channel, &users(&["@a:s"]), at(60)),
            users(&["@a:s"])
        );

        // Somebody asks once more: it has been there for as long.
        outsiders.look_again();
        assert!(is_due(&outsiders, at(61)));
        assert_eq!(
            outsiders.compared(&channel, &users(&["@a:s"]), at(61)),
            users(&["@a:s"])
        );
        assert_eq!(outsiders.compared(&channel, &users(&[]), at(62)), users(&[]));
        outsiders.look_again();
        assert!(!is_due(&outsiders, at(62)), "nobody was there");

        outsiders.compared(&channel, &users(&["@a:s"]), at(63));
        outsiders.forget(&channel);
        assert!(is_due(&outsiders, at(63)));
        assert_eq!(outsiders.compared(&channel, &users(&["@a:s"]), at(73)), users(&[]));
    }

    #[test]
    fn a_sync_compares_a_few_channels_and_every_one_gets_its_turn() {
        let at = |seconds: i64| Timestamp::from_millis(seconds * 1000);
        let channels: Vec<RoomId> = (0..200).map(|n| RoomId::new(format!("!{n}"))).collect();
        let mut outsiders = Outsiders::default();
        let mut last: BTreeMap<RoomId, i64> = BTreeMap::new();
        // Two hours of syncs that nothing ends before the 30 seconds.
        for now in (0..7200).step_by(30) {
            let due = outsiders.due(channels.clone(), at(now));
            assert!(due.len() <= Outsiders::AT_ONCE, "{} at once", due.len());
            for channel in due {
                outsiders.compared(&channel, &BTreeSet::new(), at(now));
                last.insert(channel, now);
            }
        }
        // 200 channels, 8 with each sync: every one is compared once in 25.
        assert_eq!(last.len(), channels.len());
        assert!(last.values().all(|last| 7200 - last <= 25 * 30), "{last:?}");
    }

    #[test]
    fn the_server_is_asked_once_about_an_account_outside() {
        let at = |minutes: i64| Timestamp::from_millis(minutes * 60_000);
        let users = |names: &[&str]| names.iter().map(|name| UserId::new(*name)).collect::<BTreeSet<_>>();
        let space = RoomId::new("!space");
        let mut outsiders = Outsiders::default();
        assert!(!outsiders.must_ask(&space, &users(&[]), at(0)), "nobody is missing");
        assert!(outsiders.must_ask(&space, &users(&["@a:s"]), at(0)));
        assert!(outsiders.must_ask(&space, &users(&["@a:s"]), at(0)), "no answer yet");
        outsiders.asked(&space, &users(&["@a:s"]), at(0));
        assert!(!outsiders.must_ask(&space, &users(&["@a:s"]), at(9)));
        assert!(outsiders.must_ask(&RoomId::new("!other"), &users(&["@a:s"]), at(9)));

        // Another account, maybe in another channel of the community.
        assert!(outsiders.must_ask(&space, &users(&["@b:s"]), at(9)));
        outsiders.asked(&space, &users(&["@b:s"]), at(9));
        assert!(!outsiders.must_ask(&space, &users(&["@a:s"]), at(9)));
        assert!(outsiders.must_ask(&space, &users(&["@a:s", "@b:s"]), at(10)));
        assert!(!outsiders.must_ask(&space, &users(&["@b:s"]), at(18)));
        assert!(
            outsiders.must_ask(&space, &users(&["@b:s"]), at(8)),
            "the clock was set back"
        );
    }

    #[test]
    fn matrix_codes_are_client_codes() {
        for code in codes::ALL {
            assert!(code.starts_with("USIR_MATRIX_"), "{code}");
            assert!(
                crate::error_codes::ALL.iter().all(|info| info.code != *code),
                "{code} is a server code"
            );
        }
    }
}
