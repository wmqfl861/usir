// SPDX-License-Identifier: AGPL-3.0-only

//! [`ChatsApi`]: The list of private chats; starting, accepting and declining chat requests; blocking; and per chat the "never through the server" and "hide IP" settings.
//!
//! Defined and implemented by WP5, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! A private chat has two accounts and starts with a request: the
//! requester's app creates the chat and sends the request, the peer's app
//! shows it, and the chat opens once the peer accepts. Until then neither
//! phone answers the other's probes, connection offers or online notices,
//! so the two never see each other's network address before the peer
//! agreed. A `NoticeKind::DmRequest` notice of [`crate::api::app::UsirApp`]
//! has the chat's [`ChatSummary::chat_id`] as its `subject_id`.
//!
//! Error codes of the core library besides those of every module
//! (`USIR_CLIENT_*`):
//!
//! - `USIR_CHAT_NOTE_UNCONFIRMED` (`InvalidInput`): a request with a note
//!   while "never through the server" is on, without the user's
//!   confirmation that the note goes through the server
//!   ([`NewChat::note_via_server_confirmed`]). Nothing was sent.
//! - `USIR_CHAT_NO_RELAY` (`Forbidden`): "hide IP" needs a relay of the
//!   account's server, and it has none.
//! - `USIR_CHAT_WRONG_STATE` (`Conflict`): the chat is not in the
//!   [`ChatState`] that the call needs, such as declining a chat that is
//!   not an incoming request.
//!
//! The server's own codes pass through, such as
//! `USIR_DM_REQUEST_LIMIT_EXCEEDED` when the account sent as many requests
//! today as its server allows, with the server's `retry_in_ms` as
//! `retry_after_ms`. Its kind is open: the server returns it from a Synapse
//! callback with HTTP 403, which reads as `Forbidden` today, and
//! `RateLimited` would have callers retry on their own, which a daily cap
//! must not. WP5 decides it with WP3, who maps the callbacks' codes; the
//! app goes by the code.
//!
//! The functions with a stream never fail; what ends each stream is in its
//! documentation.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::api::conversation::Conversation;
use crate::core::Core;
use crate::frb_generated::StreamSink;

/// A change to the list of private chats; see the rules of lists in
/// `crate::api`. The list is in the order the app shows it, the chat with
/// the latest activity first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatListDiff {
    /// The whole list; the first batch is this alone.
    Reset {
        /// Every chat, in order.
        items: Vec<ChatSummary>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The new chat.
        item: ChatSummary,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The chat as it is now.
        item: ChatSummary,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// One private chat in the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatSummary {
    /// Opaque, stable identifier.
    pub chat_id: String,
    /// The peer's display name, if it has one.
    pub peer_name: Option<String>,
    /// The peer's account, such as `@name:server`. `None` while a request
    /// that came through a community's member list waits or was declined:
    /// the app shows no account IDs of community members, so that the
    /// member list does not hand out what a request by account ID needs.
    pub peer_user_id: Option<String>,
    /// Where the chat stands.
    pub state: ChatState,
    /// The request that started the chat, while it waits or after it was
    /// declined; `None` once the chat is active.
    pub request: Option<ChatRequest>,
    /// The latest message, for the preview.
    pub last_message: Option<ChatPreview>,
    /// Messages from the peer that this account has not read.
    pub unread_count: u32,
    /// Whether notifications of this chat are off.
    pub muted: bool,
    /// Whether this account blocked the peer: its app then answers none of
    /// the peer's requests, connection offers and online notices, and new
    /// requests from the peer do not show. A block is per account: it holds
    /// in every chat with the peer, also in a chat started later and after
    /// the chat it was made in left the list.
    pub blocked: bool,
    /// What the user should know about the safety of the chat, in the order
    /// of [`ChatAlert`]; empty when nothing is wrong.
    pub alerts: Vec<ChatAlert>,
}

/// Where a private chat stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatState {
    /// This account sent the request; the peer has not answered.
    Requested,
    /// The peer sent a request that this account has not answered.
    Incoming,
    /// Both accounts are in the chat.
    Active,
    /// The peer declined this account's request, or its app declined it
    /// because of the peer's settings; the two look the same.
    Declined,
    /// The peer left the chat after it was active.
    PeerLeft,
}

/// The request that started a private chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatRequest {
    /// The note, plain text of at most 500 characters. The app shows it as
    /// it is, without turning addresses into links: a request carries no
    /// links and no files until the peer accepts.
    pub note: Option<String>,
    /// The community through whose member list the requester found the
    /// peer. On an incoming request only when this phone confirmed that
    /// both accounts are members of it.
    pub source_community_id: Option<String>,
    /// When the request was sent, milliseconds since the Unix epoch.
    pub sent_at_ms: i64,
}

/// The latest message of a chat, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatPreview {
    /// What the message is.
    pub kind: PreviewKind,
    /// The text of a text message or the name of a file, plain text and
    /// possibly cut short; `None` for the other kinds.
    pub text: Option<String>,
    /// Whether this account sent it.
    pub outgoing: bool,
    /// When it was sent, milliseconds since the Unix epoch.
    pub sent_at_ms: i64,
}

/// What kind of message a [`ChatPreview`] shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewKind {
    /// Text.
    Text,
    /// An image.
    Image,
    /// A voice message.
    Voice,
    /// A video.
    Video,
    /// Any other file.
    File,
    /// A message that its sender recalled.
    Recalled,
    /// A kind this version of the app does not know.
    Unknown,
}

/// Something about the safety of a private chat that the user should see.
/// The conversation shows the details, and the user confirms or chooses
/// there ([`Conversation`]), not in the list. Where an alert says that
/// nothing is sent, that includes the chat's delivery settings
/// ([`ChatsApi::set_never_server`], [`ChatsApi::set_hide_ip`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAlert {
    /// The room has another account besides the two, which only a server
    /// can bring in. It gets no room keys, and its events stay out of the
    /// conversation.
    ExtraAccount,
    /// The peer's identity changed. Nothing is sent until the user confirms
    /// the new one.
    IdentityChanged,
    /// Restored from the server only, this phone has more than one account
    /// besides itself in the room and none on record as the peer. Nothing
    /// is sent until the user chooses the peer.
    PeerChoiceNeeded,
    /// Restored from the server only, this phone took the peer from the
    /// room's members, and the user has not confirmed it on this phone.
    /// Nothing is sent until the user confirms the peer.
    PeerUnconfirmed,
}

/// The peer of a new private chat, as the app found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatTarget {
    /// By account ID, from the peer's link or QR code
    /// (`LinkTarget::User`). The request carries no community.
    User {
        /// The account.
        user_id: String,
    },
    /// From a community's member list, whose entries carry no account IDs.
    /// The request names the community, and the peer's app declines it
    /// when the peer does not take private chats from members of its
    /// communities.
    Member {
        /// The community.
        community_id: String,
        /// The member's opaque identifier in the community's member list:
        /// the `handle` of its entry in the list that `Community::members`
        /// (WP6) gives.
        member_id: String,
    },
}

/// What [`ChatsApi::start_chat`] sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewChat {
    /// The peer.
    pub target: ChatTarget,
    /// The note, plain text of at most 500 characters; `None` for none.
    pub note: Option<String>,
    /// The user confirmed that the note goes through the server. The note
    /// has to reach the peer before it accepted, so it cannot wait for a
    /// direct connection; with "never through the server" on, a note is
    /// sent only with this set. A request without a note needs nothing.
    pub note_via_server_confirmed: bool,
}

/// The delivery settings of one private chat. Each one is either this
/// chat's own choice or the default of all private chats, which
/// `SettingsApi` holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatSettings {
    /// This chat's own choice for "never through the server"; `None`
    /// follows the default.
    pub never_server: Option<bool>,
    /// This chat's own choice for "hide IP"; `None` follows the default.
    pub hide_ip: Option<bool>,
    /// Whether "never through the server" is on in this chat, by its own
    /// choice or by the default.
    pub never_server_on: bool,
    /// Whether "hide IP" is on in this chat, by its own choice or by the
    /// default.
    pub hide_ip_on: bool,
    /// Whether the account's server has a relay. Without one "hide IP"
    /// cannot be turned on, and a direct connection that fails has no
    /// relay to fall back on. "Hide IP" can still be on without a relay,
    /// when the default is on or the relay went away; the chat then makes
    /// no connection to the peer, and its messages go through the server
    /// or, with "never through the server" on, wait.
    pub relay_available: bool,
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct ChatsApi {
    core: Arc<Core>,
}

impl ChatsApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    fn not_yet(&self) -> UsirError {
        let _ = &self.core;
        UsirError::unsupported("private chats are not implemented yet")
    }

    /// The private chats: the whole list first, then every change. Never
    /// fails: without private chats, or without an account on this device,
    /// the list is empty. The stream ends only when the core library
    /// closes; nothing comes after the end, and the list stays as it is.
    pub fn chat_list(&self, sink: StreamSink<Vec<ChatListDiff>>) -> Result<(), UsirError> {
        // Until the private chat engine is wired in there are no chats and
        // nothing feeds the stream: the empty list, then the stream ends
        // early, when the sink is dropped.
        let _ = sink.add(vec![ChatListDiff::Reset { items: Vec::new() }]);
        Ok(())
    }

    /// Starts a private chat: creates it and sends the request. Gives the
    /// new chat's ID, or that of the chat with this peer that is already
    /// waiting or active, in which case nothing is sent. Fails with
    /// `USIR_CHAT_NOTE_UNCONFIRMED` for a note that needs the user's
    /// confirmation, and with `USIR_CLIENT_INVALID_INPUT` for a note longer
    /// than 500 characters or a request to this account itself. A new chat
    /// with an account this one blocked shows as blocked; whether the call
    /// should rather fail is open (WP5).
    pub async fn start_chat(&self, chat: NewChat) -> Result<String, UsirError> {
        let _ = chat;
        Err(self.not_yet())
    }

    /// Accepts an incoming request. With `hide_ip` the chat's own "hide
    /// IP" is turned on first, as the app offers when it tells the user
    /// that a direct connection shows each phone's address to the other;
    /// `USIR_CHAT_NO_RELAY` then leaves the request unanswered. Accepting
    /// an active chat again does nothing.
    pub async fn accept_request(&self, chat_id: String, hide_ip: bool) -> Result<(), UsirError> {
        let _ = (chat_id, hide_ip);
        Err(self.not_yet())
    }

    /// Declines an incoming request; the chat leaves the list. The
    /// requester sees it as declined, the same as when the app declines on
    /// its own. Declining it again fails with `USIR_CLIENT_NOT_FOUND`, as
    /// the chat is gone.
    pub async fn decline_request(&self, chat_id: String) -> Result<(), UsirError> {
        let _ = chat_id;
        Err(self.not_yet())
    }

    /// Blocks the peer's account, in every chat with it (see
    /// [`ChatSummary::blocked`]). Doing it again does nothing.
    pub async fn block_peer(&self, chat_id: String) -> Result<(), UsirError> {
        let _ = chat_id;
        Err(self.not_yet())
    }

    /// Unblocks the peer's account, in every chat with it. Doing it again
    /// does nothing. A block whose chats all left the list cannot be lifted
    /// here; where the list of blocked accounts goes (here or
    /// `SettingsApi`) is open (WP5).
    pub async fn unblock_peer(&self, chat_id: String) -> Result<(), UsirError> {
        let _ = chat_id;
        Err(self.not_yet())
    }

    /// The delivery settings of a chat: the current ones first, then every
    /// change, including those of the defaults. Never fails: for a chat
    /// that is not in the list the stream ends without a value, and it ends
    /// when the chat leaves the list.
    pub fn chat_settings(&self, chat_id: String, sink: StreamSink<ChatSettings>) -> Result<(), UsirError> {
        // Until the private chat engine is wired in no chat is in the list:
        // the stream ends when the sink is dropped.
        let _ = (chat_id, sink);
        Ok(())
    }

    /// Sets the chat's own "never through the server", or with `None`
    /// makes it follow the default. The setting holds on this phone at
    /// once; the peer's app learns the change over encrypted channels only,
    /// once no [`ChatAlert`] holds sending.
    pub async fn set_never_server(&self, chat_id: String, value: Option<bool>) -> Result<(), UsirError> {
        let _ = (chat_id, value);
        Err(self.not_yet())
    }

    /// Sets the chat's own "hide IP", or with `None` makes it follow the
    /// default. Turning it on fails with `USIR_CHAT_NO_RELAY` when the
    /// account's server has no relay. The peer's app learns the change as
    /// with [`ChatsApi::set_never_server`].
    pub async fn set_hide_ip(&self, chat_id: String, value: Option<bool>) -> Result<(), UsirError> {
        let _ = (chat_id, value);
        Err(self.not_yet())
    }

    /// The conversation of a private chat.
    pub async fn open_conversation(&self, chat_id: String) -> Result<Conversation, UsirError> {
        let _ = chat_id;
        Err(self.not_yet())
    }
}
