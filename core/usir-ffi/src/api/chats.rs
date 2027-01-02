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
//! The streams show what this phone has of the account, logged in or not.
//! The other calls need a login, and wait while another phone has the
//! account (`SessionPhase::TakeoverPending`).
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
//! - `USIR_CHAT_PEER_BLOCKED` (`Conflict`): this account blocked the peer;
//!   the app offers to unblock it first.
//! - `USIR_CHAT_PEER_UNAVAILABLE` (`NotFound`): there is no such account,
//!   or it has not set up encryption yet: the two look the same, and
//!   nothing could be encrypted to either.
//! - `USIR_CHAT_IDENTITY_UNCONFIRMED` (`Conflict`): the peer's identity
//!   changed since this phone last accepted it, or the user has not said yet
//!   who the peer of a restored chat is ([`ChatAlert::PeerUnconfirmed`],
//!   [`ChatAlert::PeerChoiceNeeded`]). The app shows that, and calls again
//!   once the user has confirmed the identity (`SecurityApi`) or chosen the
//!   peer ([`Conversation::choose_peer`]).
//! - `USIR_CHAT_IDENTITY_UPDATING` (`Unavailable`): the peer is changing its
//!   identity key, and what its server shows does not fit together yet,
//!   which usually takes seconds. The app says that the peer is updating
//!   and lets the user try again after `retry_after_ms`.
//! - `USIR_CHAT_IDENTITY_REFUSED` (`Forbidden`): the peer's identity fails
//!   its check, or it is a key identity that declares none. The app warns;
//!   only verifying the peer in person (`SecurityApi`) lets it through.
//!
//! The server's own codes pass through. `USIR_DM_REQUEST_LIMIT_EXCEEDED`
//! (`RateLimited`) comes when the account sent as many requests today as
//! its server allows; `retry_after_ms` says when the next one can go. The
//! core library never sends a request again on its own.
//! `USIR_DM_NUDGE_LIMIT_EXCEEDED` is the same for [`ChatsApi::nudge`].
//! `USIR_GOVERNANCE_SERVER_BLOCKED` (`Forbidden`) means that the operator of
//! the account's server blocked the server of the peer.
//!
//! The functions with a stream never fail; what ends each stream is in its
//! documentation.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_dm::Engine;
use usir_types::{ConversationId, UsirError};

use crate::api::conversation::Conversation;
use crate::chats;
use crate::conversation::Chat;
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
    /// The peer's name, if it has one: its display name, or for a request
    /// through a community's member list the name it has in that community,
    /// until the chat is active.
    pub peer_name: Option<String>,
    /// The peer's account, such as `@name:server`. `None` while a request
    /// that came through a community's member list waits or was declined:
    /// the app shows no account IDs of community members, so that the
    /// member list does not hand out what a request by account ID needs.
    /// `None` as well, without a name, for as long as the user has to choose
    /// the peer ([`ChatAlert::PeerChoiceNeeded`]).
    pub peer_user_id: Option<String>,
    /// Where the chat stands.
    pub state: ChatState,
    /// Why the chat is over, or the request, when that was not the peer's
    /// doing. `None` otherwise, and always unless the state is
    /// [`ChatState::Declined`] or [`ChatState::PeerLeft`].
    pub ended: Option<ChatEnd>,
    /// The request that started the chat, while it waits or after it was
    /// declined; `None` once the chat is active. Its note is the first
    /// message of the conversation then, on both phones, which can be quoted
    /// and recalled like any other. Nobody counts it as unread.
    pub request: Option<ChatRequest>,
    /// The latest message, for the preview.
    pub last_message: Option<ChatPreview>,
    /// Messages from the peer that the user has not read. One that the peer
    /// took back does not count.
    pub unread_count: u32,
    /// Whether notifications of this chat are off.
    pub muted: bool,
    /// Whether this account blocked the peer (see
    /// [`ChatsApi::block_peer`]).
    pub blocked: bool,
    /// What the user should know about the safety of the chat, in the order
    /// of [`ChatAlert`]; empty when nothing is wrong. Once the peer has
    /// declined or left ([`Self::state`]) there is no
    /// [`ChatAlert::IdentityUpdating`] and no [`ChatAlert::IdentityRefused`]:
    /// nothing goes to them, and an account that was deleted can prove
    /// nothing any more.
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

/// What besides the peer ends a private chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatEnd {
    /// The operator of this account's server blocked the server of the peer:
    /// the two servers exchange nothing any more. A new request to the peer
    /// fails with `USIR_GOVERNANCE_SERVER_BLOCKED` until that changes.
    ServerBlocked,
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
    /// How it travelled; `None` while a message of this account waits on
    /// this phone. This is what the list shows of a chat's delivery: it
    /// says nothing about whether the peer is online now, which the app
    /// never shows.
    pub path: Option<MessagePath>,
}

/// How a message of a private chat travelled from one phone to the other.
/// A message that took more than one way has the one that exposes it the
/// most, which is the last of them in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessagePath {
    /// Directly from phone to phone.
    Direct,
    /// Through the relays of the two accounts' servers, which pass it on
    /// encrypted and keep nothing.
    Relayed,
    /// Through the accounts' servers, which keep it, encrypted, until their
    /// retention period ends.
    Server,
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
/// The details are in the conversation, not in the list, and from there the
/// user confirms who the peer is (`SecurityApi`) or chooses it
/// ([`Conversation::choose_peer`]). Where an alert says that nothing is
/// sent, that includes the chat's delivery settings
/// ([`ChatsApi::set_never_server`], [`ChatsApi::set_hide_ip`]), and this
/// phone does not answer the peer either.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAlert {
    /// The room has another account besides the two, which only a server
    /// can bring in. It gets no room keys, and its events stay out of the
    /// conversation.
    ExtraAccount,
    /// The peer's identity changed, or it is not the one that the user
    /// scanned on the peer's phone (`ContactIdentity::not_as_scanned`).
    /// Nothing is sent until the user confirms it.
    IdentityChanged,
    /// The peer is changing its identity key, and what its server shows does
    /// not fit together yet, which usually takes seconds. The app says that
    /// the peer is updating. Nothing is sent, and there is nothing to
    /// confirm: this phone looks again after some seconds, and a few times
    /// more. Only what still does not fit after a minute is
    /// [`Self::IdentityRefused`].
    IdentityUpdating,
    /// The peer's identity fails its check, for example because someone
    /// shows it with a key the peer has replaced. Nothing is sent, and
    /// there is nothing to confirm: only verifying the peer in person ends
    /// it.
    IdentityRefused,
    /// Restored from the server only, this phone has more than one account
    /// besides itself in the room and none on record as the peer. Nothing
    /// is sent, and no message of the others shows, until the user chooses
    /// the peer. No other alert comes with this one.
    PeerChoiceNeeded,
    /// Restored from the server only, this phone took the peer from the
    /// room's members, and the user has not confirmed it on this phone.
    /// Nothing is sent, and no message of the peer shows, until the user
    /// confirms it.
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
    /// This chat's own choice for "hide IP"; `None` follows the default. It
    /// is about the peer: every chat with the same peer has the same one.
    /// There are two such chats when both sides asked at the same time.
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

/// An account that this one blocked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockedAccount {
    /// Opaque, stable identifier, for [`ChatsApi::unblock_account`].
    pub block_id: String,
    /// The name this phone last knew the account by, if any.
    pub name: Option<String>,
    /// The account. `None` for one that this account knows only through a
    /// community's member list, as with [`ChatSummary::peer_user_id`]. A
    /// phone restored from the server only knows no names and no lists, and
    /// has the account in every entry.
    pub user_id: Option<String>,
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

    /// Has the engine do `what` with a chat.
    async fn call<F>(&self, chat_id: String, what: impl FnOnce(Engine, ConversationId) -> F) -> Result<(), UsirError>
    where
        F: Future<Output = Result<(), UsirError>>,
    {
        let chat = ConversationId::new(chat_id);
        self.core.online.with(|modules| what(modules.chats, chat)).await
    }

    /// The private chats: the whole list first, then every change. Never
    /// fails: without private chats, or without an account on this device,
    /// the list is empty. The stream ends only when the core library
    /// closes; nothing comes after the end, and the list stays as it is.
    pub fn chat_list(&self, sink: StreamSink<Vec<ChatListDiff>>) -> Result<(), UsirError> {
        self.core.forward(chats::list(&self.core), sink);
        Ok(())
    }

    /// Starts a private chat: creates it and sends the request. Gives the
    /// new chat's ID, or that of the chat with this peer that is already
    /// waiting or active, in which case nothing is sent. Fails with
    /// `USIR_CHAT_NOTE_UNCONFIRMED` for a note that needs the user's
    /// confirmation, with `USIR_CLIENT_NOT_FOUND` for a member that the list
    /// of the community does not have, and with `USIR_CLIENT_INVALID_INPUT`
    /// for a note longer than 500 characters, a request to this account
    /// itself, and what is not the ID of an account or a community. Also
    /// fails, with nothing sent, with `USIR_CHAT_PEER_BLOCKED`,
    /// `USIR_CHAT_PEER_UNAVAILABLE`, `USIR_CHAT_IDENTITY_UNCONFIRMED`,
    /// `USIR_CHAT_IDENTITY_UPDATING` and `USIR_CHAT_IDENTITY_REFUSED`.
    pub async fn start_chat(&self, chat: NewChat) -> Result<String, UsirError> {
        let online = &self.core.online;
        online.with(|modules| chats::start(modules, chat)).await
    }

    /// Accepts an incoming request. With `hide_ip` the chat's own "hide
    /// IP" is turned on first ([`ChatSettings::hide_ip`]), as the app offers
    /// when it tells the user that a direct connection shows each phone's
    /// address to the other;
    /// `USIR_CHAT_NO_RELAY` then leaves the request unanswered, and so do
    /// `USIR_CHAT_PEER_BLOCKED`, `USIR_CHAT_PEER_UNAVAILABLE`,
    /// `USIR_CHAT_IDENTITY_UNCONFIRMED`, `USIR_CHAT_IDENTITY_UPDATING` and
    /// `USIR_CHAT_IDENTITY_REFUSED`. Accepting an active chat again does
    /// nothing.
    pub async fn accept_request(&self, chat_id: String, hide_ip: bool) -> Result<(), UsirError> {
        self.call(chat_id, async move |engine, chat| engine.accept(&chat, hide_ip).await)
            .await
    }

    /// Declines an incoming request; the chat leaves the list. The
    /// requester sees it as declined, the same as when the app declines on
    /// its own. Declining it again fails with `USIR_CLIENT_NOT_FOUND`, as
    /// the chat is gone.
    pub async fn decline_request(&self, chat_id: String) -> Result<(), UsirError> {
        self.call(chat_id, async |engine, chat| engine.decline(&chat).await)
            .await
    }

    /// Leaves a chat, in whatever state it is, and deletes it with its
    /// messages from this phone; there is no way back, so the app asks
    /// first. A request that waits is withdrawn and one that came in is
    /// declined; the peer of an active chat sees that this account left. A
    /// new chat with the peer takes a new request. Doing it again fails
    /// with `USIR_CLIENT_NOT_FOUND`, as the chat is gone.
    ///
    /// When the app asks, it also says what stays: this phone, and backups
    /// of it, keep the account ID of the peer and its identity key, so that
    /// the user notices when somebody else comes back as this account. It
    /// keeps neither for a request that was declined.
    pub async fn delete_chat(&self, chat_id: String) -> Result<(), UsirError> {
        self.call(chat_id, async |engine, chat| engine.delete(&chat).await)
            .await
    }

    /// Blocks the peer's account: this phone answers none of its requests,
    /// connection offers and online notices and does not show its new
    /// requests, and the server no longer delivers what it sends, in
    /// communities too. A block is per account: it holds in every chat with
    /// the peer, and after they all left the list. The peer is not told. The
    /// account's server keeps whom it blocks, for its next phone too; when it
    /// cannot be reached now, it hears of it later, and until then only this
    /// phone ignores the peer. Doing it again does nothing. Fails with
    /// `USIR_CHAT_IDENTITY_UNCONFIRMED` for a chat in which the user has to
    /// choose the peer first ([`ChatAlert::PeerChoiceNeeded`]).
    pub async fn block_peer(&self, chat_id: String) -> Result<(), UsirError> {
        let online = &self.core.online;
        online.with(|modules| chats::block_peer(modules, chat_id)).await
    }

    /// Unblocks the peer's account. Once the server knows, what the peer
    /// wrote in private chats meanwhile comes, as far as the server still has
    /// it. What it wrote in communities and its requests do not. Doing it
    /// again does nothing.
    pub async fn unblock_peer(&self, chat_id: String) -> Result<(), UsirError> {
        let online = &self.core.online;
        online.with(|modules| chats::unblock_peer(modules, chat_id)).await
    }

    /// Blocks an account that there may be no chat with, such as a member
    /// of a community, as [`ChatsApi::block_peer`] does. Fails with
    /// `USIR_CLIENT_NOT_FOUND` for a member that the list of the community
    /// does not have, and with `USIR_CLIENT_INVALID_INPUT` for this account
    /// itself and for what is not the ID of an account or a community.
    pub async fn block_account(&self, target: ChatTarget) -> Result<(), UsirError> {
        let online = &self.core.online;
        online.with(|modules| chats::block(modules, target)).await
    }

    /// Unblocks an account of [`ChatsApi::blocked_accounts`]. Doing it again
    /// does nothing.
    pub async fn unblock_account(&self, block_id: String) -> Result<(), UsirError> {
        let online = &self.core.online;
        online.with(|modules| chats::unblock(modules, block_id)).await
    }

    /// The accounts this one blocked, in no set order: the whole list, and
    /// again on every change. Never fails, and ends as
    /// [`ChatsApi::chat_list`] does.
    pub fn blocked_accounts(&self, sink: StreamSink<Vec<BlockedAccount>>) -> Result<(), UsirError> {
        self.core.forward(chats::blocked(&self.core), sink);
        Ok(())
    }

    /// The delivery settings of a chat: the current ones first, then every
    /// change, including those of the defaults. Never fails: for a chat
    /// that is not in the list the stream ends without a value, and it ends
    /// when the chat leaves the list.
    pub fn chat_settings(&self, chat_id: String, sink: StreamSink<ChatSettings>) -> Result<(), UsirError> {
        self.core.forward(chats::settings(&self.core, chat_id), sink);
        Ok(())
    }

    /// Asks the peer of an active chat to open the app: its phone rings
    /// and shows who asks. For a peer that is offline while something waits
    /// for it. Nobody learns whether the peer was reached, or whether it
    /// wants no such reminders ([`Settings::accept_nudges`]), so the app says
    /// that it asked and no more.
    ///
    /// The reminder has no content and goes through the server and the push
    /// service of the peer's phone, also with "never through the server". A
    /// peer can be asked three times an hour. After that, or earlier when the
    /// server allows fewer, this fails with `USIR_DM_NUDGE_LIMIT_EXCEEDED`,
    /// and `retry_after_ms` says when it goes again. Fails with
    /// `USIR_CHAT_WRONG_STATE` for a chat that is not active, with
    /// `USIR_CHAT_PEER_BLOCKED`, with the `USIR_CHAT_IDENTITY_*` codes while
    /// a [`ChatAlert`] about the peer's identity holds sending, and with
    /// `Network` without a network. It is never sent again on its own.
    ///
    /// [`Settings::accept_nudges`]: crate::api::settings::Settings::accept_nudges
    pub async fn nudge(&self, chat_id: String) -> Result<(), UsirError> {
        self.call(chat_id, async |engine, chat| engine.nudge(&chat).await).await
    }

    /// Sets the chat's own "never through the server", or with `None`
    /// makes it follow the default. The setting holds on this phone at
    /// once; the peer's app learns the change over encrypted channels only,
    /// once no [`ChatAlert`] holds sending.
    pub async fn set_never_server(&self, chat_id: String, value: Option<bool>) -> Result<(), UsirError> {
        self.call(chat_id, async move |engine, chat| {
            engine.set_never_server(&chat, value).await
        })
        .await
    }

    /// Sets the chat's own "hide IP" ([`ChatSettings::hide_ip`]), or with
    /// `None` makes it follow the default. Turning it on fails with
    /// `USIR_CHAT_NO_RELAY` when the account's server has no relay. The
    /// peer's app learns the change as with [`ChatsApi::set_never_server`].
    pub async fn set_hide_ip(&self, chat_id: String, value: Option<bool>) -> Result<(), UsirError> {
        self.call(chat_id, async move |engine, chat| {
            engine.set_hide_ip(&chat, value).await
        })
        .await
    }

    /// The conversation of a private chat, in whatever state it is. Fails
    /// with `USIR_CLIENT_NOT_FOUND` for one that is not in the list.
    pub async fn open_conversation(&self, chat_id: String) -> Result<Conversation, UsirError> {
        let chat = Chat::open(self.core.clone(), chat_id).await?;
        Ok(Conversation::new(self.core.clone(), Arc::new(chat)))
    }
}
