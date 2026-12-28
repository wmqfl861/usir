// SPDX-License-Identifier: AGPL-3.0-only

//! The private chats as C1 shows them ([`crate::api::chats`]).
//!
//! What is shown comes from the archive, so it is there without a login as
//! well; what the user does goes to the engine.

use std::collections::BTreeSet;
use std::future::ready;

use futures::StreamExt;
use futures::future::Either::{Left, Right};
use futures::stream::{BoxStream, iter, once, select};
use usir_core::online::{Modules, Present, QuietRooms, changes_only, together};
use usir_dm::delivery::Path;
use usir_dm::engine::{self, Block, StartChat};
use usir_dm::view::{self, ChatRow, ChatView, LatestMessage};
use usir_types::{CommunityRef, ConversationId, ErrorKind, UserId, UsirError};

use crate::api::app::{Notice, NoticeKind};
use crate::api::chats::{
    BlockedAccount, ChatAlert, ChatEnd, ChatListDiff, ChatPreview, ChatRequest, ChatSettings, ChatState, ChatSummary,
    ChatTarget, MessagePath, NewChat,
};
use crate::communities;
use crate::content::preview;
use crate::core::Core;
use crate::lists::{ListChange, batches};

/// What the user sees of the list, for as long as the app is open.
pub(crate) fn list(core: &Core) -> BoxStream<'static, Vec<ChatListDiff>> {
    let clock = core.clock.clone();
    let lists = core.online.follow(move |present| match present.archive() {
        Some(archive) => view::chats(archive.clone(), clock.clone()),
        None => once(ready(Vec::new())).boxed(),
    });
    let lists = together(lists, core.online.quiet_rooms());
    let summaries = lists.map(|(rows, quiet)| rows.into_iter().map(|row| summary(row, &quiet)).collect::<Vec<_>>());
    batches(summaries, |chat| &chat.chat_id).boxed()
}

/// The accounts that the user blocked, and all of them again after every
/// change.
pub(crate) fn blocked(core: &Core) -> BoxStream<'static, Vec<BlockedAccount>> {
    let clock = core.clock.clone();
    let lists = core.online.follow(move |present| match present.archive() {
        Some(archive) => view::blocks(archive.clone(), clock.clone()),
        None => once(ready(Vec::new())).boxed(),
    });
    let lists = lists.map(|blocks| blocks.into_iter().map(BlockedAccount::from).collect());
    changes_only(lists.boxed())
}

/// What waits for the user in the private chats. Without a login nobody can
/// deal with any of it.
pub(crate) fn notices(core: &Core) -> BoxStream<'static, Vec<Notice>> {
    let clock = core.clock.clone();
    let lists = core.online.follow(move |present| match present {
        Present::Nothing | Present::Kept(_) => once(ready(Vec::new())).boxed(),
        Present::AtWork(modules) => {
            let chats = view::chats(modules.archive.clone(), clock.clone());
            chats
                .map(|rows| rows.iter().filter_map(|row| notice(&row.chat)).collect())
                .boxed()
        }
    });
    changes_only(lists)
}

/// What waits for the user in one chat: whether to accept it, or whether the
/// peer is still who it was.
fn notice(chat: &ChatView) -> Option<Notice> {
    use engine::ChatState::{Active, Declined, Incoming, PeerLeft, Requested};
    let (kind, name, at) = match chat.state {
        _ if chat.blocked => return None,
        Incoming => (NoticeKind::DmRequest, "request", chat.request.as_ref()?.at),
        Requested | Active => (NoticeKind::IdentityChanged, "identity", chat.identity_changed?),
        Declined | PeerLeft => return None,
    };
    let chat_id = chat.id.as_str();
    Some(Notice {
        id: format!("{name}/{chat_id}"),
        kind,
        subject_id: chat_id.to_owned(),
        created_at_ms: at.as_millis(),
    })
}

/// The delivery settings of a chat, for as long as it is in the list.
pub(crate) fn settings(core: &Core, chat_id: String) -> BoxStream<'static, ChatSettings> {
    let (clock, id) = (core.clock.clone(), ConversationId::new(chat_id));
    let of_chat = core.online.follow(move |present| {
        let archive = present.archive().cloned();
        let chats = archive.map(|archive| view::chat(archive, clock.clone(), id.clone()));
        let settings = iter(chats).flatten().map(|chat| Some(chat.settings));
        // The one that follows them goes on when they end.
        settings.chain(once(ready(None)))
    });
    let relay = core.online.server_info().map(|server| {
        // As long as nobody knows, the engine takes it that there is one.
        server.is_none_or(|server| server.info.relay_available)
    });
    let news = select(of_chat.map(Left), relay.map(Right));
    let settings = news.scan((None, None), |(of_chat, has_relay), news| {
        match news {
            Left(None) => return ready(None),
            Left(now) => *of_chat = now,
            Right(has) => *has_relay = Some(has),
        }
        ready(Some(of_chat.clone().zip(*has_relay)))
    });
    changes_only(settings.filter_map(ready).map(ChatSettings::from).boxed())
}

/// Starts a chat with whom the app found.
pub(crate) async fn start(modules: Modules, chat: NewChat) -> Result<String, UsirError> {
    let Found { user, name, community } = find(&modules, chat.target).await?;
    let start = StartChat {
        peer: user,
        name,
        source: community,
        note: chat.note,
        note_via_server_confirmed: chat.note_via_server_confirmed,
    };
    Ok(modules.chats.start_chat(start).await?.into_string())
}

/// Blocks whom the app found.
pub(crate) async fn block(modules: Modules, target: ChatTarget) -> Result<(), UsirError> {
    let Found { user, name, community } = find(&modules, target).await?;
    modules.chats.block(user, name, community.is_none()).await
}

/// Blocks the peer of a chat.
pub(crate) async fn block_peer(modules: Modules, chat_id: String) -> Result<(), UsirError> {
    let chat = read(&modules, chat_id).await?;
    let (name, shows_account) = (chat.peer_name().cloned(), !chat.is_through_community());
    let peer = chat.peer.ok_or_else(no_peer)?;
    modules.chats.block(peer, name, shows_account).await
}

/// Unblocks the peer of a chat.
pub(crate) async fn unblock_peer(modules: Modules, chat_id: String) -> Result<(), UsirError> {
    match read(&modules, chat_id).await?.peer {
        Some(peer) => modules.chats.unblock(peer).await,
        // Nobody could block it either.
        None => Ok(()),
    }
}

/// Why something about the peer is not possible in a chat of which the user
/// has to say first who that is.
pub(crate) fn no_peer() -> UsirError {
    let message = "the user has not said who the peer of the chat is";
    UsirError::new(ErrorKind::Conflict, usir_dm::codes::IDENTITY_UNCONFIRMED, message)
}

/// Unblocks the account of an entry of the list of the blocked ones.
pub(crate) async fn unblock(modules: Modules, block_id: String) -> Result<(), UsirError> {
    let blocks = view::read_blocks(&*modules.archive).await?;
    match blocks.into_iter().find(|block| block.id == block_id) {
        Some(block) => modules.chats.unblock(block.user).await,
        // Somebody did it before.
        None => Ok(()),
    }
}

/// A chat as it is now.
pub(crate) async fn read(modules: &Modules, chat_id: String) -> Result<ChatView, UsirError> {
    let chat = view::read_chat(&*modules.archive, &ConversationId::new(chat_id)).await?;
    chat.ok_or_else(|| UsirError::not_found("no such private chat"))
}

/// An account that the app names.
pub(crate) struct Found {
    pub(crate) user: UserId,
    /// Its name in `community`.
    name: Option<String>,
    /// The community in whose member list the user found it. The app shows no
    /// account IDs of such.
    community: Option<CommunityRef>,
}

pub(crate) async fn find(modules: &Modules, target: ChatTarget) -> Result<Found, UsirError> {
    let (community_id, handle) = match target {
        ChatTarget::User { user_id } => {
            return Ok(Found {
                user: UserId::new(user_id),
                name: None,
                community: None,
            });
        }
        ChatTarget::Member {
            community_id,
            member_id,
        } => (community_id, member_id),
    };
    let community = communities::named(&community_id)?;
    let engine = modules.communities.engine().await;
    let space = &community.space_id;
    let user = engine.member(space, &handle);
    let user = user.ok_or_else(|| UsirError::not_found("no such member"))?;
    let name = engine.sender(space, &user).and_then(|member| member.display_name);
    Ok(Found {
        user,
        name,
        community: Some(community),
    })
}

/// A chat of the list, with what the user has muted.
fn summary(ChatRow { chat, latest }: ChatRow, quiet: &QuietRooms) -> ChatSummary {
    ChatSummary {
        muted: is_muted(&chat.id, quiet),
        peer_name: chat.peer_name().cloned(),
        peer_user_id: match chat.is_through_community() {
            true => None,
            false => chat.peer.map(UserId::into_string),
        },
        chat_id: chat.id.into_string(),
        state: chat.state.into(),
        ended: chat.server_blocked.then_some(ChatEnd::ServerBlocked),
        request: chat.request.map(Into::into),
        last_message: latest.map(Into::into),
        unread_count: chat.unread,
        blocked: chat.blocked,
        alerts: chat.alerts.into_iter().map(Into::into).collect(),
    }
}

/// Whether the user has muted the chat `id`.
pub(crate) fn is_muted(id: &ConversationId, quiet: &QuietRooms) -> bool {
    let room = id.room_of_direct_chat();
    room.is_some_and(|room| quiet.of(&room).is_some())
}

impl From<(view::ChatSettings, bool)> for ChatSettings {
    fn from((of_chat, relay_available): (view::ChatSettings, bool)) -> Self {
        Self {
            never_server: of_chat.never_server,
            hide_ip: of_chat.hide_ip,
            never_server_on: of_chat.never_server_on,
            hide_ip_on: of_chat.hide_ip_on,
            relay_available,
        }
    }
}

impl From<engine::ChatRequest> for ChatRequest {
    fn from(request: engine::ChatRequest) -> Self {
        Self {
            note: request.note.map(|note| note.text),
            source_community_id: request.source.map(|community| community.id()),
            sent_at_ms: request.at.as_millis(),
        }
    }
}

impl From<LatestMessage> for ChatPreview {
    fn from(latest: LatestMessage) -> Self {
        let (kind, text) = preview(&latest.message);
        Self {
            kind,
            text,
            outgoing: latest.is_own,
            sent_at_ms: latest.message.timestamp.as_millis(),
            path: mark(&latest.paths),
        }
    }
}

/// How a message that took `paths` is marked: by the one that shows the most
/// to others. `None` while it took none.
pub(crate) fn mark(paths: &BTreeSet<Path>) -> Option<MessagePath> {
    paths.last().map(|path| (*path).into())
}

impl From<Path> for MessagePath {
    fn from(path: Path) -> Self {
        match path {
            Path::Direct => Self::Direct,
            Path::Relayed => Self::Relayed,
            Path::Server => Self::Server,
        }
    }
}

impl From<engine::ChatState> for ChatState {
    fn from(state: engine::ChatState) -> Self {
        match state {
            engine::ChatState::Requested => Self::Requested,
            engine::ChatState::Incoming => Self::Incoming,
            engine::ChatState::Active => Self::Active,
            engine::ChatState::Declined => Self::Declined,
            engine::ChatState::PeerLeft => Self::PeerLeft,
        }
    }
}

impl From<engine::ChatAlert> for ChatAlert {
    fn from(alert: engine::ChatAlert) -> Self {
        match alert {
            engine::ChatAlert::ExtraAccount => Self::ExtraAccount,
            engine::ChatAlert::IdentityChanged => Self::IdentityChanged,
            engine::ChatAlert::IdentityUpdating => Self::IdentityUpdating,
            engine::ChatAlert::IdentityRefused => Self::IdentityRefused,
            engine::ChatAlert::PeerChoiceNeeded => Self::PeerChoiceNeeded,
            engine::ChatAlert::PeerUnconfirmed => Self::PeerUnconfirmed,
        }
    }
}

impl From<Block> for BlockedAccount {
    fn from(block: Block) -> Self {
        Self {
            block_id: block.id,
            name: block.name,
            user_id: block.shown.then(|| block.user.into_string()),
        }
    }
}

impl From<ListChange<ChatSummary>> for ChatListDiff {
    fn from(change: ListChange<ChatSummary>) -> Self {
        match change {
            ListChange::Reset { items } => Self::Reset { items },
            ListChange::Insert { index, item } => Self::Insert { index, item },
            ListChange::Update { index, item } => Self::Update { index, item },
            ListChange::Remove { index } => Self::Remove { index },
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use usir_types::Timestamp;

    use super::*;

    /// A chat that goes on.
    pub(crate) fn active_chat() -> ChatView {
        ChatView {
            id: ConversationId::new("dm/!room"),
            peer: Some(UserId::new("@bob:peer.test")),
            name: None,
            display_name: None,
            state: engine::ChatState::Active,
            server_blocked: false,
            request: None,
            blocked: false,
            alerts: Vec::new(),
            identity_changed: None,
            others: Vec::new(),
            unread: 0,
            settings: view::ChatSettings {
                never_server: None,
                never_server_on: false,
                hide_ip: None,
                hide_ip_on: false,
                peer_never_server: None,
            },
            last_activity: Timestamp::from_millis(1),
        }
    }

    #[test]
    fn a_message_is_marked_by_the_way_that_shows_the_most() {
        for (paths, marked) in [
            (&[][..], None),
            (&[Path::Direct], Some(MessagePath::Direct)),
            (&[Path::Relayed, Path::Direct], Some(MessagePath::Relayed)),
            (&[Path::Server, Path::Direct], Some(MessagePath::Server)),
        ] {
            assert_eq!(mark(&paths.iter().copied().collect()), marked);
        }
    }

    #[test]
    fn what_waits_in_a_chat_is_a_notice() {
        use engine::ChatState::{Active, Declined, Incoming, PeerLeft, Requested};
        let is_notice = |state, blocked, changed: Option<i64>| {
            let request = matches!(state, Requested | Incoming | Declined).then(|| engine::ChatRequest {
                note: None,
                source: None,
                at: Timestamp::from_millis(5),
            });
            let notice = notice(&ChatView {
                state,
                request,
                blocked,
                identity_changed: changed.map(Timestamp::from_millis),
                ..active_chat()
            });
            notice.map(|notice| {
                assert_eq!(notice.subject_id, "dm/!room");
                (notice.id, notice.kind, notice.created_at_ms)
            })
        };
        let request = Some(("request/dm/!room".to_owned(), NoticeKind::DmRequest, 5));
        let changed = Some(("identity/dm/!room".to_owned(), NoticeKind::IdentityChanged, 7));
        for (state, still, after_a_change) in [
            (Requested, None, &changed),
            // Who asks can have been a contact before. This is one question.
            (Incoming, request.clone(), &request),
            (Active, None, &changed),
            (Declined, None, &None),
            (PeerLeft, None, &None),
        ] {
            assert_eq!(is_notice(state, false, None), still, "{state:?}");
            assert_eq!(is_notice(state, false, Some(7)), *after_a_change, "{state:?}");
            assert_eq!(is_notice(state, true, Some(7)), None, "{state:?}");
        }
    }

    #[test]
    fn the_app_learns_who_ended_a_chat() {
        let ended = |server_blocked| {
            let chat = ChatView {
                state: engine::ChatState::PeerLeft,
                server_blocked,
                ..active_chat()
            };
            summary(ChatRow { chat, latest: None }, &QuietRooms::default()).ended
        };
        assert_eq!(ended(false), None);
        assert_eq!(ended(true), Some(ChatEnd::ServerBlocked));
    }
}
