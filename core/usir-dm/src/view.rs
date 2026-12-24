// SPDX-License-Identifier: AGPL-3.0-only

//! What the app shows of the direct chats, read from the archive.
//!
//! The engine saves what it does before it tells anybody, so the archive has
//! all of it, and showing it takes no engine: the list is there on a phone
//! that is not logged in any more, and while another phone still has the
//! account.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::future::{pending, ready};
use std::sync::Arc;
use std::time::Duration;

use futures::stream::{BoxStream, ReadyChunks, unfold};
use futures::{FutureExt, StreamExt, select_biased};
use usir_types::archive::{Archive, ArchiveChange, ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::matrix::KeyRule;
use usir_types::{Clock, ConversationId, MessageId, Result, Timestamp, UserId, UsirError};

use crate::chat::{Chat, Place};
use crate::delivery::{Delivery, OutgoingStatus, Path, RECORD_MODULE};
use crate::engine::{Block, ChatAlert, ChatRequest, ChatState, Entry, OtherAccount};

/// How many commits are looked at together when there are many.
const AT_ONCE: usize = 64;
/// How long after a failure to read the archive it is read again.
const READ_AGAIN: Duration = Duration::from_secs(5);
/// How many messages are read at once to count them.
const COUNT_AT_ONCE: usize = 100;

/// A direct chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatView {
    /// The conversation in the archive.
    pub id: ConversationId,
    /// The peer; `None` while the user has to say which of the
    /// [`ChatView::others`] it is ([`ChatAlert::PeerChoiceNeeded`]).
    pub peer: Option<UserId>,
    /// The name that the app gave when it sent the request, or the one that
    /// the sender of the request has in the community which that names.
    pub name: Option<String>,
    /// The peer's display name in the room.
    pub display_name: Option<String>,
    /// Where the chat stands.
    pub state: ChatState,
    /// With [`ChatState::Declined`] and [`ChatState::PeerLeft`]: that was not
    /// the peer but the server of this account, whose operator has blocked the
    /// server of the peer.
    pub server_blocked: bool,
    /// The request, while it waits or after it was declined.
    pub request: Option<ChatRequest>,
    /// The user blocked the peer.
    pub blocked: bool,
    /// What the user should know, in the order of [`ChatAlert`].
    pub alerts: Vec<ChatAlert>,
    /// With [`ChatAlert::IdentityChanged`]: when this phone found that.
    pub identity_changed: Option<Timestamp>,
    /// The accounts in the room that do not belong there, up to twenty of
    /// them; or, without a [`ChatView::peer`], those that can be the peer.
    pub others: Vec<OtherAccount>,
    /// How many messages of the peer the user has not read.
    pub unread: u32,
    /// How its messages go.
    pub settings: ChatSettings,
    /// The time of the last activity.
    pub last_activity: Timestamp,
}

/// The delivery settings of a chat. Either side alone can keep its messages
/// off the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatSettings {
    /// The chat's own choice for "never through the server"; `None` follows
    /// the default.
    pub never_server: Option<bool>,
    /// Whether it is on, by that choice or by the default.
    pub never_server_on: bool,
    /// The choice for "hide IP" from this peer, the same in every chat with
    /// it; `None` follows the default.
    pub hide_ip: Option<bool>,
    /// Whether it is on, by that choice or by the default. It can be on
    /// without a relay, when the default is or when the relay went away. The
    /// chat has no channel then.
    pub hide_ip_on: bool,
    /// Whether the peer has "never through the server" on; `None` until its
    /// phone told, and nothing goes through the server before.
    pub peer_never_server: Option<bool>,
}

impl ChatView {
    /// Whether all that this account knows of the peer is from a community's
    /// member list: the request came through that, and nobody has accepted it.
    pub fn is_through_community(&self) -> bool {
        let request = self.request.as_ref();
        request.is_some_and(|request| request.source.is_some())
    }

    /// The name that the app shows for the peer.
    pub fn peer_name(&self) -> Option<&String> {
        match self.is_through_community() {
            true => self.name.as_ref(),
            false => self.display_name.as_ref(),
        }
    }

    fn of(chat: &Chat, blocked: bool, unread: u32) -> Self {
        let alerts = chat.alerts();
        let is_changed = alerts.contains(&ChatAlert::IdentityChanged);
        Self {
            id: chat.id(),
            peer: chat.has_peer().then(|| chat.peer.clone()),
            name: chat.name.clone(),
            display_name: chat.display_name.clone(),
            state: chat.state,
            server_blocked: chat.server_blocked,
            request: chat.request.clone(),
            blocked,
            alerts,
            identity_changed: chat.asks_since.filter(|_| is_changed),
            others: chat.others.clone(),
            unread,
            settings: ChatSettings {
                never_server: chat.never_server,
                never_server_on: chat.policy.never_server,
                hide_ip: chat.hide_ip,
                hide_ip_on: chat.policy.hide_ip,
                peer_never_server: chat.peer_policy.as_ref().map(|policy| policy.never_server),
            },
            last_activity: chat.last_activity,
        }
    }
}

/// A direct chat with what the list shows beside it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatRow {
    /// The chat.
    pub chat: ChatView,
    /// Its latest message; `None` as long as nobody knows who the peer is.
    pub latest: Option<LatestMessage>,
}

/// The latest message of a chat.
#[derive(Clone, Debug, PartialEq)]
pub struct LatestMessage {
    /// The message.
    pub message: MessageRecord,
    /// This account sent it.
    pub is_own: bool,
    /// The paths that it took, in order of exposure; none while a message of
    /// this account waits on this phone.
    pub paths: BTreeSet<Path>,
}

/// The direct chats, the one with the latest activity first: all of them, and
/// all of them again whenever something in the list changes.
pub fn chats(archive: Arc<dyn Archive>, clock: Arc<dyn Clock>) -> BoxStream<'static, Vec<ChatRow>> {
    follow(archive, clock, List::default())
}

/// One direct chat, and again whenever something of it changes. Ends when the
/// chat is gone, and at once for one that is not there.
pub fn chat(archive: Arc<dyn Archive>, clock: Arc<dyn Clock>, id: ConversationId) -> BoxStream<'static, ChatView> {
    let states = follow(archive, clock, One { id });
    states
        .take_while(|chat| ready(chat.is_some()))
        .filter_map(ready)
        .boxed()
}

/// The accounts that the user blocked, and all of them again after every
/// change.
pub fn blocks(archive: Arc<dyn Archive>, clock: Arc<dyn Clock>) -> BoxStream<'static, Vec<Block>> {
    follow(archive, clock, Blocks)
}

/// One direct chat as it is now; `None` when it is not there.
pub async fn read_chat(archive: &dyn Archive, id: &ConversationId) -> Result<Option<ChatView>> {
    let record = archive.conversation(id).await?;
    let Some(chat) = record.as_ref().and_then(Chat::from_record) else {
        return Ok(None);
    };
    let is_blocked = is_blocked(archive, &chat.peer).await?;
    Ok(Some(ChatView::of(&chat, is_blocked, archive.unread(id).await?)))
}

/// Marks the messages of a direct chat up to `last` as read, for an account
/// whose login is over: no engine works for it that could do that
/// ([`crate::Engine::mark_read`]), and what waits to be read is in the archive.
pub async fn mark_read(archive: &dyn Archive, id: &ConversationId, last: &MessageId) -> Result<()> {
    let record = archive.conversation(id).await?;
    let chat = record.as_ref().and_then(Chat::from_record);
    let mut chat = chat.ok_or_else(|| UsirError::not_found("no such direct chat"))?;
    if chat.read_up_to(place_of(archive, id, last).await?) {
        let count = Mutation::SetUnread {
            conversation: id.clone(),
            count: count_unread(archive, &chat).await?,
        };
        archive
            .commit(vec![Mutation::PutConversation(chat.to_record()), count])
            .await?;
    }
    Ok(())
}

/// Where a chat has `message`.
pub(crate) async fn place_of(archive: &dyn Archive, id: &ConversationId, message: &MessageId) -> Result<Place> {
    let message = archive.message(id, message).await?;
    let message = message.ok_or_else(|| UsirError::not_found("no such message in the chat"))?;
    Ok(Place::of(&message))
}

/// Whether a message of the other side counts as unread until the user has
/// seen it. One that it took back does not, and neither does what was written
/// before the chat came to this phone: the user had another one then.
pub fn counts_as_unread(message: &MessageRecord) -> bool {
    !message.is_note() && message.recalled_by().is_none() && message.marks().doubt.is_none()
}

/// How many unread messages the archive has of a chat.
pub(crate) async fn count_unread(archive: &dyn Archive, chat: &Chat) -> Result<u32> {
    let (id, read_to, limit) = (chat.id(), chat.read_to.as_ref(), COUNT_AT_ONCE);
    let counts = |message: &MessageRecord| message.sender == chat.peer && counts_as_unread(message);
    let is_behind = |message: &MessageRecord| read_to < Some(&Place::of(message));
    let mut count = 0_u32;
    for late in chat.came_late.keys() {
        // A backup that ended too early did not bring it.
        let message = archive.message(&id, late).await?;
        count += u32::from(message.is_some_and(|message| counts(&message)));
    }
    // Those of the same time, too: one can be behind the last one that the
    // user has seen.
    let position = read_to.map_or(i64::MIN, |place| place.at.as_millis().saturating_sub(1));
    let position = Timestamp::from_millis(position);
    let mut window = Window::Since { position, limit };
    loop {
        let messages = archive.messages(&id, window).await?;
        let unread = messages.iter().filter(|message| counts(message) && is_behind(message));
        count = unread.fold(count, |count, _| count.saturating_add(1));
        match messages.last().filter(|_| messages.len() == limit) {
            Some(last) => {
                let anchor = last.id.clone();
                window = Window::After { anchor, limit };
            }
            None => return Ok(count),
        }
    }
}

/// Whether the user has blocked `user`.
async fn is_blocked(archive: &dyn Archive, user: &UserId) -> Result<bool> {
    let key = format!("{}{user}", Block::PREFIX);
    let block = archive.record(RECORD_MODULE, &key).await?;
    Ok(block.and_then(|block| Block::from_bytes(&block)).is_some())
}

/// Whether this phone hides from `user` that it is in use: the user has
/// blocked the account, or has not answered its request and has no other chat
/// with it. Whoever would ask a server about it leaves that out then: its own
/// server could tell from the question.
pub async fn hides_from(archive: &dyn Archive, user: &UserId) -> Result<bool> {
    if is_blocked(archive, user).await? {
        return Ok(true);
    }
    let records = archive.conversations().await?;
    let chats = records.iter().filter_map(Chat::from_record);
    let states: Vec<_> = chats.filter(|chat| chat.peer == *user).map(|chat| chat.state).collect();
    Ok(states.contains(&ChatState::Incoming) && !states.iter().any(|state| state.is_wanted()))
}

/// The rule that the engine has set for the room keys of a chat, for whoever
/// reads one of its messages while the app is not open. `None` when it has
/// not set any: there is no such chat, the user has not accepted it, this
/// phone has not seen yet that the room is the chat's, or nobody knows who the
/// peer is.
pub async fn read_key_rule(archive: &dyn Archive, id: &ConversationId) -> Result<Option<KeyRule>> {
    let record = archive.conversation(id).await?;
    let chat = record.as_ref().and_then(Chat::from_record);
    let has_one = |chat: &Chat| chat.room_checked && chat.state != ChatState::Incoming;
    Ok(chat.filter(has_one).and_then(|chat| chat.key_rule()))
}

/// The accounts that the user has blocked now.
pub async fn read_blocks(archive: &dyn Archive) -> Result<Vec<Block>> {
    let records = archive.records(RECORD_MODULE, Block::PREFIX).await?;
    let blocks = records.iter().filter_map(|(_, block)| Block::from_bytes(block));
    Ok(blocks.collect())
}

/// Something that the archive has, as the app shows it.
trait Shown: Send + 'static {
    type Value: Clone + PartialEq + Send + Sync + 'static;

    /// Takes note of a change in the archive, and says whether the value can
    /// be another one now.
    fn note(&mut self, change: &ArchiveChange) -> bool;

    /// The value now.
    fn read(&mut self, archive: &dyn Archive) -> impl Future<Output = Result<Self::Value>> + Send;
}

/// The value of `shown`, and again whenever it is another one.
fn follow<S: Shown>(archive: Arc<dyn Archive>, clock: Arc<dyn Clock>, shown: S) -> BoxStream<'static, S::Value> {
    let following = Following {
        // From before the first look, which so misses nothing.
        changes: archive.changes().ready_chunks(AT_ONCE),
        archive,
        clock,
        shown,
        is_due: true,
        last: None,
    };
    let next = |mut following: Following<S>| async {
        let value = following.next().await?;
        Some((value, following))
    };
    unfold(following, next).boxed()
}

struct Following<S: Shown> {
    changes: ReadyChunks<BoxStream<'static, Vec<ArchiveChange>>>,
    archive: Arc<dyn Archive>,
    clock: Arc<dyn Clock>,
    shown: S,
    /// It has to be read.
    is_due: bool,
    last: Option<S::Value>,
}

impl<S: Shown> Following<S> {
    async fn next(&mut self) -> Option<S::Value> {
        loop {
            if self.is_due
                && let Ok(now) = self.shown.read(&*self.archive).await
            {
                self.is_due = false;
                if self.last.as_ref() != Some(&now) {
                    self.last = Some(now.clone());
                    return Some(now);
                }
            }
            let again = async {
                match self.is_due {
                    true => self.clock.sleep(READ_AGAIN).await,
                    false => pending().await,
                }
            };
            select_biased! {
                commits = self.changes.next().fuse() => {
                    for change in commits?.iter().flatten() {
                        self.is_due |= self.shown.note(change);
                    }
                }
                () = again.fuse() => {}
            }
        }
    }
}

fn is_block(change: &ArchiveChange) -> bool {
    matches!(change, ArchiveChange::RecordChanged { module, key }
        if module == RECORD_MODULE && key.starts_with(Block::PREFIX))
}

struct Blocks;

impl Shown for Blocks {
    type Value = Vec<Block>;

    fn note(&mut self, change: &ArchiveChange) -> bool {
        is_block(change)
    }

    async fn read(&mut self, archive: &dyn Archive) -> Result<Vec<Block>> {
        read_blocks(archive).await
    }
}

struct One {
    id: ConversationId,
}

impl Shown for One {
    type Value = Option<ChatView>;

    fn note(&mut self, change: &ArchiveChange) -> bool {
        match change {
            ArchiveChange::ConversationPut { id }
            | ArchiveChange::ConversationDeleted { id }
            | ArchiveChange::UnreadChanged { conversation: id, .. } => *id == self.id,
            change => is_block(change),
        }
    }

    async fn read(&mut self, archive: &dyn Archive) -> Result<Option<ChatView>> {
        read_chat(archive, &self.id).await
    }
}

/// The list. It keeps what does not change.
struct List {
    rows: BTreeMap<ConversationId, ChatRow>,
    blocked: BTreeSet<UserId>,
    /// Nothing was read yet.
    is_new: bool,
    /// The chats to be read again.
    due: BTreeSet<ConversationId>,
    /// The blocked accounts have to be read.
    blocks_due: bool,
}

impl Default for List {
    fn default() -> Self {
        Self {
            rows: BTreeMap::new(),
            blocked: BTreeSet::new(),
            is_new: true,
            due: BTreeSet::new(),
            blocks_due: true,
        }
    }
}

impl Shown for List {
    type Value = Vec<ChatRow>;

    fn note(&mut self, change: &ArchiveChange) -> bool {
        let chat = match change {
            // It may be a new chat, or something else than a direct chat.
            ArchiveChange::ConversationPut { id } => Some(id.clone()),
            ArchiveChange::ConversationDeleted { id }
            | ArchiveChange::MessageAdded { conversation: id, .. }
            | ArchiveChange::MessageUpdated { conversation: id, .. }
            | ArchiveChange::MessageDeleted { conversation: id, .. }
            | ArchiveChange::UnreadChanged { conversation: id, .. } => self.rows.contains_key(id).then(|| id.clone()),
            change if is_block(change) => {
                self.blocks_due = true;
                return true;
            }
            ArchiveChange::RecordChanged { module, key } if module == RECORD_MODULE => {
                let of = Delivery::message_of(key);
                of.map(|(chat, _)| chat).filter(|chat| self.rows.contains_key(chat))
            }
            ArchiveChange::RecordChanged { .. } | ArchiveChange::SettingChanged { .. } => None,
        };
        let is_due = chat.is_some();
        self.due.extend(chat);
        is_due
    }

    async fn read(&mut self, archive: &dyn Archive) -> Result<Vec<ChatRow>> {
        if self.blocks_due {
            let blocks = read_blocks(archive).await?;
            self.blocked = blocks.into_iter().map(|block| block.user).collect();
            for ChatRow { chat, .. } in self.rows.values_mut() {
                chat.blocked = chat.peer.as_ref().is_some_and(|peer| self.blocked.contains(peer));
            }
            self.blocks_due = false;
        }
        if self.is_new {
            for record in archive.conversations().await? {
                if let Some(row) = self.row(archive, &record).await? {
                    self.rows.insert(record.id, row);
                }
            }
            self.is_new = false;
        }
        while let Some(id) = self.due.first().cloned() {
            let row = match archive.conversation(&id).await? {
                Some(record) => self.row(archive, &record).await?,
                None => None,
            };
            match row {
                Some(row) => drop(self.rows.insert(id.clone(), row)),
                None => drop(self.rows.remove(&id)),
            }
            self.due.remove(&id);
        }
        let mut rows: Vec<_> = self.rows.values().cloned().collect();
        // Those of the same time stay in the order of their IDs.
        rows.sort_by_key(|row| Reverse(row.chat.last_activity));
        Ok(rows)
    }
}

impl List {
    /// What the list shows of a conversation; `None` for one that is no direct
    /// chat.
    async fn row(&self, archive: &dyn Archive, record: &ConversationRecord) -> Result<Option<ChatRow>> {
        let Some(chat) = Chat::from_record(record) else {
            return Ok(None);
        };
        let latest = latest_message(archive, &record.id).await?;
        let latest = match latest.filter(|_| chat.has_peer()) {
            Some(message) => {
                let is_own = message.sender != chat.peer;
                Some(LatestMessage {
                    paths: read_paths(archive, &record.id, &message.id, is_own).await?,
                    message,
                    is_own,
                })
            }
            None => None,
        };
        let (is_blocked, unread) = (self.blocked.contains(&chat.peer), archive.unread(&record.id).await?);
        Ok(Some(ChatRow {
            chat: ChatView::of(&chat, is_blocked, unread),
            latest,
        }))
    }
}

/// The latest message of a chat, but not a line between the messages.
async fn latest_message(archive: &dyn Archive, chat: &ConversationId) -> Result<Option<MessageRecord>> {
    // Few lines are behind the latest message.
    let mut limit = 4;
    loop {
        let messages = archive.messages(chat, Window::Latest { limit }).await?;
        let is_all = messages.len() < limit;
        let latest = messages.into_iter().rfind(|message| !message.is_note());
        if latest.is_some() || is_all {
            return Ok(latest);
        }
        limit *= 4;
    }
}

/// Whether the archive has all of a chat from its beginning on. It does not
/// after a change of phones without a backup of the messages: those from
/// before, which the servers have deleted, are nowhere.
pub async fn begins_here(archive: &dyn Archive, chat: &ConversationId) -> Result<bool> {
    let record = archive.conversation(chat).await?;
    let has_messages = |chat: Chat| matches!(chat.state, ChatState::Active | ChatState::PeerLeft);
    if !record.as_ref().and_then(Chat::from_record).is_some_and(has_messages) {
        return Ok(true);
    }
    Ok(archive.message(chat, &Delivery::started_id()).await?.is_some())
}

/// How far a message of this account is, as of its last step; `None` when
/// nothing is known of it.
pub async fn read_status(
    archive: &dyn Archive,
    chat: &ConversationId,
    message: &MessageId,
) -> Result<Option<OutgoingStatus>> {
    let status = archive
        .record(RECORD_MODULE, &Delivery::outgoing_key(chat, message))
        .await?;
    Ok(status.and_then(|status| serde_json::from_slice(&status).ok()))
}

/// The paths that a message took.
pub async fn read_paths(
    archive: &dyn Archive,
    chat: &ConversationId,
    message: &MessageId,
    is_own: bool,
) -> Result<BTreeSet<Path>> {
    if is_own {
        let status = read_status(archive, chat, message).await?;
        return Ok(status.map(|status| status.paths).unwrap_or_default());
    }
    let prefix = Delivery::incoming_prefix(chat, message);
    let came = archive.records(RECORD_MODULE, &prefix).await?;
    let paths = came
        .iter()
        .filter_map(|(key, _)| Path::named(key.strip_prefix(&prefix)?));
    Ok(paths.collect())
}
