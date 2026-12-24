// SPDX-License-Identifier: AGPL-3.0-only

//! The channels of the communities. The messages are in the archive; who
//! somebody is and what the user may do says the community engine, or what the
//! phone has kept of it.

use std::future::{pending, ready};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use futures::future::BoxFuture;
use futures::stream::{BoxStream, once, select};
use futures::{FutureExt, StreamExt};
use serde_json::Value;
use usir_community::view::{Hint, opaque};
use usir_community::{
    Action, ChannelAccess, ChannelKind, ChannelView, CommunityState, CommunityView, FileUploaders, HistoryAccess,
    KeptCommunities, Update,
};
use usir_core::online::{Communities, InUse, Kept, Modules, Present, changes_only};
use usir_store::SqlArchive;
use usir_types::archive::{Archive, ArchiveChange, MessageRecord};
use usir_types::{Clock, CommunityRef, ConversationId, MessageId, RoomId, UserId, UsirError};

use super::content::{content, quoted};
use super::mentions::{self, Target};
use super::timeline::{Anew, Shown, Timeline, each_unread};
use super::window::Window;
use super::{Backend, draft};
use crate::api::community::CommunityRole;
use crate::api::conversation::{
    ConversationState, Draft, GapState, HistoryStart, Mention, MentionTarget, MessageAction, MessageContent,
    MessageSender, MessageView, MuteState, NoSendReason, Quote, SendState, TimelineItem, UnprovenReason, WaitReason,
    WindowStart,
};
use crate::communities;
use crate::core::Core;

/// The field of the messages that stand for some that are missing. Nobody
/// else can write one.
const GAP: &str = "org.usir.gap";

/// The field of those that are a line between the others.
const NOTE: &str = "org.usir.note";

/// How many changes are looked at together at most.
const AT_ONCE: usize = 64;

/// How many messages are read at a time.
const BATCH: usize = 100;

/// How long until an archive is read again that could not be.
const READ_AGAIN: Duration = Duration::from_secs(5);

/// Where a channel is.
#[derive(Clone)]
pub(super) struct Place {
    pub(super) community: CommunityRef,
    pub(super) key: String,
    pub(super) id: ConversationId,
}

/// A channel that the app has open.
pub(crate) struct Channel {
    core: Arc<Core>,
    place: Place,
}

impl Channel {
    /// The channel `key` of `community`, once it has a room.
    pub(crate) async fn open(core: Arc<Core>, community: CommunityRef, key: String) -> Result<Self, UsirError> {
        let view = communities::known(&core, &community).await;
        let mut channels = view.map(|view| view.channels).unwrap_or_default().into_iter();
        let room = channels
            .find(|channel| channel.key == key)
            .and_then(|channel| channel.room_id);
        let room = RoomId::new(room.ok_or_else(|| UsirError::not_found("no such channel"))?);
        let id = ConversationId::of_channel(&room);
        let place = Place { community, key, id };
        Ok(Self { core, place })
    }

    /// The messages by what there is of the account right now.
    async fn now(&self) -> Result<Messages, UsirError> {
        let messages = self.messages()(self.core.online.present().await?).await;
        messages.ok_or_else(UsirError::no_session)
    }

    /// Makes the messages out of whatever there is of the account.
    fn messages(&self) -> impl Fn(Present) -> BoxFuture<'static, Option<Messages>> + Send + use<> {
        let (place, clock) = (self.place.clone(), self.core.clock.clone());
        move |present| Messages::of(present, place.clone(), clock.clone()).boxed()
    }
}

#[async_trait]
impl Backend for Channel {
    fn state(&self) -> BoxStream<'static, ConversationState> {
        let messages = self.messages();
        let states = self.core.online.follow(move |present| {
            once(messages(present)).flat_map(|messages| match messages {
                Some(messages) => messages.states(),
                None => once(ready(state(None, Some(NoSendReason::NotInChannel), (0, 0)))).boxed(),
            })
        });
        changes_only(states)
    }

    async fn open_window(&self, start: WindowStart) -> Result<Window, UsirError> {
        Window::open(&self.core, start, self.messages()).await
    }

    async fn message(&self, message_id: &str) -> Result<MessageRecord, UsirError> {
        let found = self.now().await?.find(message_id).await?;
        found.ok_or_else(|| UsirError::not_found("no such message"))
    }

    async fn draft(&self) -> Result<Option<Draft>, UsirError> {
        let now = self.now().await?;
        draft::read(now.archive(), &self.place.id, |user| now.handle(user)).await
    }

    async fn save_draft(&self, draft: Option<Draft>) -> Result<(), UsirError> {
        let place = self.place.clone();
        let saves = |modules: Modules| async move {
            let engine = modules.communities.engine().await;
            let account = |handle: &str| engine.member(&place.community.space_id, handle);
            draft::write(&*modules.archive, &place.id, draft, account).await
        };
        self.core.online.with(saves).await
    }
}

/// The messages of a channel, by whatever there is of the account.
#[derive(Clone)]
pub(super) struct Messages {
    place: Place,
    archive: Arc<SqlArchive>,
    /// The account.
    me: UserId,
    known: Arc<Known>,
    /// As of the last look.
    may: Arc<Mutex<May>>,
    clock: Arc<dyn Clock>,
}

/// What is known of the communities.
enum Known {
    /// All, by what works for the account.
    AtWork(Communities, InUse),
    /// What the phone has kept; `None` when that cannot be read.
    Kept(Option<KeptCommunities>),
}

/// What the user may do with the messages.
#[derive(Clone, Copy, Default)]
struct May {
    /// Send some.
    send: bool,
    /// Take their own back.
    recall: bool,
    /// Report those of others.
    report: bool,
    /// Delete them.
    delete: bool,
}

impl Messages {
    pub(super) async fn of(present: Present, place: Place, clock: Arc<dyn Clock>) -> Option<Self> {
        let (me, archive, known) = match present {
            Present::Nothing => return None,
            Present::Kept(Kept { user_id, archive }) => {
                let kept = KeptCommunities::read(&*archive, user_id.clone()).await;
                (user_id, archive, Known::Kept(kept.ok()))
            }
            Present::AtWork(Modules {
                user_id,
                archive,
                communities,
                ..
            }) => {
                let engine = communities.engine().await;
                (user_id, archive, Known::AtWork(communities, engine))
            }
        };
        let messages = Self {
            place,
            archive,
            me,
            known: Arc::new(known),
            may: Arc::default(),
            clock,
        };
        messages.look();
        Some(messages)
    }

    /// The community as it is now, if it is in the list.
    fn community(&self) -> Option<CommunityView> {
        let space = &self.place.community.space_id;
        match &*self.known {
            Known::AtWork(_, engine) => engine.view(space),
            Known::Kept(kept) => kept.as_ref()?.view(space, self.clock.now()),
        }
    }

    /// Looks what the user may do now.
    fn look(&self) {
        let community = self.community();
        let actions = community.as_ref().map(|view| &view.actions[..]).unwrap_or_default();
        let no_send = self.no_send(community.as_ref());
        let may = May {
            send: no_send.is_none(),
            recall: match no_send {
                None => true,
                Some(NoSendReason::CommunityClosing { .. }) => !community.as_ref().is_some_and(is_muted),
                Some(_) => false,
            },
            report: actions.contains(&Action::Report),
            delete: community.as_ref().is_some_and(manages),
        };
        *self.may.lock().unwrap_or_else(PoisonError::into_inner) = may;
    }

    fn may(&self) -> May {
        *self.may.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn no_send(&self, community: Option<&CommunityView>) -> Option<NoSendReason> {
        match (&*self.known, community) {
            (Known::Kept(_), _) => Some(NoSendReason::AccountReadOnly),
            (Known::AtWork(..), Some(community)) => no_send(community, &self.place.key),
            (Known::AtWork(..), None) => Some(NoSendReason::NotInChannel),
        }
    }

    /// Whether the community is another one after `updates`.
    fn concerns(&self, updates: &[Update]) -> bool {
        let space = &self.place.community.space_id;
        updates
            .iter()
            .any(|update| matches!(update, Update::Changed(changed) if changed == space))
    }

    /// How the channel is now, and after every change.
    fn states(self) -> BoxStream<'static, ConversationState> {
        // From before the first look, which so misses nothing.
        let (in_archive, in_community) = (self.clone(), self.clone());
        let counts = self.archive.changes().filter_map(move |changes| {
            let ours = &in_archive.place.id;
            ready(changes.iter().any(|change| may_count_anew(change, ours)).then_some(()))
        });
        let views = match &*self.known {
            Known::AtWork(communities, _) => {
                let updates = communities.updates();
                let is_another = move |updates: Vec<Update>| ready(in_community.concerns(&updates).then_some(()));
                updates.filter_map(is_another).boxed()
            }
            Known::Kept(_) => pending().into_stream().boxed(),
        };
        let news = select(counts, views).ready_chunks(AT_ONCE).map(drop);
        let looks = once(ready(())).chain(news);
        looks
            .then(move |()| {
                let messages = self.clone();
                async move { messages.state().await }
            })
            .boxed()
    }

    async fn state(&self) -> ConversationState {
        let counts = loop {
            match self.unread().await {
                Ok(counts) => break counts,
                Err(_) => self.clock.sleep(READ_AGAIN).await,
            }
        };
        let community = self.community();
        state(community.as_ref(), self.no_send(community.as_ref()), counts)
    }

    /// How many messages the user has not read, and how many of them mention
    /// the user.
    async fn unread(&self) -> Result<(u32, u32), UsirError> {
        let unread = self.archive.unread(&self.place.id).await?;
        let mut mentions = 0;
        each_unread(self, BATCH, |message| mentions += u32::from(self.mentions_me(&message))).await?;
        Ok((unread, mentions))
    }

    fn sender(&self, user: &UserId) -> MessageSender {
        let space = &self.place.community.space_id;
        let known = match &*self.known {
            Known::AtWork(_, engine) => engine.sender(space, user),
            Known::Kept(kept) => kept.as_ref().and_then(|kept| kept.sender(space, user)),
        };
        match known {
            Some(sender) => MessageSender {
                member_id: sender.handle,
                name: sender.display_name,
                avatar: sender.avatar,
                role: sender.role.map(Into::into),
            },
            None => MessageSender {
                member_id: opaque(user),
                name: None,
                avatar: None,
                role: None,
            },
        }
    }

    /// Whom a text mentions, as the app shows it.
    fn mentions(&self, record: &MessageRecord, text: &str) -> Vec<Mention> {
        let entries = mentions::read(&record.content, text).into_iter();
        let shown = entries.filter_map(|entry| match &entry.target {
            Target::Room(_) if !self.is_from_admin(record) => None,
            Target::UserId(user) if *user == self.me => Some(Mention {
                start: entry.start,
                end: entry.end,
                target: MentionTarget::Me,
            }),
            _ => Some(entry.show(|user| self.handle(user))),
        });
        shown.collect()
    }

    fn handle(&self, user: &UserId) -> String {
        self.sender(user).member_id
    }

    fn is_from_admin(&self, record: &MessageRecord) -> bool {
        let role = self.sender(&record.sender).role;
        matches!(role, Some(CommunityRole::Owner | CommunityRole::Admin))
    }

    /// What the answer to the message `id` shows of it.
    async fn quote(&self, id: &MessageId) -> Result<Quote, UsirError> {
        let message = self.archive.message(&self.place.id, id).await?;
        let message = message.filter(|message| !is_line(message));
        Ok(Quote {
            message_id: id.to_string(),
            quoted: message.map(|message| {
                let outgoing = message.sender == self.me;
                quoted(&message, self.sender(&message.sender).name, outgoing)
            }),
        })
    }

    /// What the user may do with a message that says `says`.
    fn actions(&self, record: &MessageRecord, says: &MessageContent) -> Vec<MessageAction> {
        let (may, outgoing) = (self.may(), record.sender == self.me);
        let is_sent = record.event_id.is_some();
        let is_there = !matches!(says, MessageContent::Recalled { .. });
        let is_known = matches!(
            says,
            MessageContent::Text { .. }
                | MessageContent::Image { .. }
                | MessageContent::Voice { .. }
                | MessageContent::File { .. }
        );
        let is_at_work = matches!(*self.known, Known::AtWork(..));
        [
            (MessageAction::Quote, is_known && is_sent && may.send),
            (MessageAction::Forward, is_known && is_at_work),
            (MessageAction::Recall, is_there && outgoing && (may.recall || !is_sent)),
            (MessageAction::Delete, is_there && !outgoing && may.delete),
            (MessageAction::Report, is_known && !outgoing && may.report),
        ]
        .into_iter()
        .filter_map(|(action, may)| may.then_some(action))
        .collect()
    }
}

impl Timeline for Messages {
    fn archive(&self) -> &dyn Archive {
        &*self.archive
    }

    fn conversation(&self) -> &ConversationId {
        &self.place.id
    }

    async fn show(&self, record: &MessageRecord) -> Result<Option<Shown>, UsirError> {
        let id = record.id.to_string();
        if is_line(record) {
            // Of the lines between the messages this version knows only one.
            let state = GapState::Open;
            let gap = Shown {
                item: TimelineItem::Gap { id, state },
                quotes: None,
            };
            return Ok(record.content.get(GAP).map(|_| gap));
        }
        let mut content = content(record);
        if let MessageContent::Text { text, mentions } = &mut content {
            *mentions = self.mentions(record, text);
        }
        let quotes = answered(&record.content);
        let quote = match &quotes {
            Some(quoted) => Some(self.quote(quoted).await?),
            None => None,
        };
        let outgoing = record.sender == self.me;
        let sending = match record.event_id {
            Some(_) => SendState::Sent,
            None => SendState::Waiting {
                reason: WaitReason::Network,
            },
        };
        let message = MessageView {
            message_id: id,
            sender: Some(self.sender(&record.sender)),
            outgoing,
            sent_at_ms: record.timestamp.as_millis(),
            actions: self.actions(record, &content),
            content,
            quote,
            mentions_me: self.mentions_me(record),
            unproven: record.is_from_old_backup().then_some(UnprovenReason::OldBackup),
            sending: outgoing.then_some(sending),
            path: None,
        };
        let item = TimelineItem::Message { message };
        Ok(Some(Shown { item, quotes }))
    }

    fn is_unread_at_first(&self, record: &MessageRecord) -> bool {
        record.sender != self.me && !is_line(record)
    }

    fn mentions_me(&self, record: &MessageRecord) -> bool {
        let content = &record.content;
        record.sender != self.me
            && (mentions::names(content, &self.me) || (mentions::names_everyone(content) && self.is_from_admin(record)))
    }

    fn news(&self) -> BoxStream<'static, Anew> {
        let Known::AtWork(communities, _) = &*self.known else {
            return pending().into_stream().boxed();
        };
        // From before the look, which so misses nothing.
        let updates = communities.updates();
        self.look();
        let messages = self.clone();
        let news = updates.filter_map(move |updates| {
            let is_another = messages.concerns(&updates);
            if is_another {
                messages.look();
            }
            // Somebody may have another name or role.
            ready(is_another.then_some(Anew::All))
        });
        news.boxed()
    }

    async fn start(&self) -> Result<Option<HistoryStart>, UsirError> {
        Ok(Some(start(self.community().as_ref(), &self.place.key)))
    }
}

/// Why the messages of the channel `key` begin where they do.
fn start(community: Option<&CommunityView>, key: &str) -> HistoryStart {
    let channel = community.and_then(|community| channel(community, key));
    match channel.map(|channel| channel.access) {
        Some(ChannelAccess::Joined {
            history: HistoryAccess::SinceJoined { reason, .. },
        }) => HistoryStart::Joined { reason: reason.into() },
        _ => HistoryStart::Beginning,
    }
}

/// How a channel of `community` is, with so many messages that the user has
/// not read and that mention the user.
fn state(
    community: Option<&CommunityView>,
    no_send: Option<NoSendReason>,
    (unread, unread_mentions): (u32, u32),
) -> ConversationState {
    ConversationState {
        may_mention_everyone: no_send.is_none() && community.is_some_and(manages),
        no_send,
        unread,
        unread_mentions,
        // Nothing mutes a community yet.
        mute: MuteState {
            muted: false,
            mentions: None,
        },
        other_accounts: Vec::new(),
    }
}

/// Whether the user manages it, as the owner or an admin. Nobody does any
/// more while it is being closed.
fn manages(community: &CommunityView) -> bool {
    community.state == CommunityState::Member && community.role.is_admin() && community.dissolves.is_none()
}

/// Whether the user is muted, which goes for taking messages back as well.
fn is_muted(community: &CommunityView) -> bool {
    community.hints.iter().any(|hint| matches!(hint, Hint::Muted { .. }))
}

fn channel<'a>(community: &'a CommunityView, key: &str) -> Option<&'a ChannelView> {
    community.channels.iter().find(|channel| channel.key == key)
}

fn is_in(channel: &ChannelView) -> bool {
    matches!(channel.access, ChannelAccess::Joined { .. })
}

/// Why the user cannot send in the channel `key`.
fn no_send(community: &CommunityView, key: &str) -> Option<NoSendReason> {
    let Some(channel) =
        channel(community, key).filter(|channel| community.state == CommunityState::Member && is_in(channel))
    else {
        return Some(NoSendReason::NotInChannel);
    };
    if let Some(dissolves) = community.dissolves {
        return Some(NoSendReason::CommunityClosing {
            dissolves_at_ms: dissolves.as_millis(),
        });
    }
    let sends = match channel.kind {
        ChannelKind::Announcement => Action::PostAnnouncement,
        ChannelKind::Files => Action::UploadFile,
        ChannelKind::Chat => Action::PostInChat,
    };
    if community.actions.contains(&sends) {
        return None;
    }
    let settings = community.settings.as_ref();
    let is_for_members = match channel.kind {
        ChannelKind::Announcement => false,
        ChannelKind::Files => settings.is_none_or(|settings| settings.file_uploaders == FileUploaders::Members),
        ChannelKind::Chat => true,
    };
    let of_hint = |hint: &Hint| match hint {
        Hint::Muted { until } => Some(NoSendReason::Muted {
            until_ms: until.as_millis(),
        }),
        _ => None,
    };
    Some(match is_for_members {
        true => community
            .hints
            .iter()
            .find_map(of_hint)
            .unwrap_or(NoSendReason::MutedAll),
        false => NoSendReason::AdminsOnly,
    })
}

/// Whether it stands for no message, but for a line between the others.
fn is_line(record: &MessageRecord) -> bool {
    [GAP, NOTE].iter().any(|line| record.content.get(line).is_some())
}

/// The message that one with this content answers.
fn answered(content: &Value) -> Option<MessageId> {
    let event = content["m.relates_to"]["m.in_reply_to"]["event_id"].as_str()?;
    Some(MessageId::new(event))
}

/// Whether the counts of unread messages in `ours` can be others after
/// `change`.
fn may_count_anew(change: &ArchiveChange, ours: &ConversationId) -> bool {
    match change {
        ArchiveChange::MessageAdded { conversation, .. }
        | ArchiveChange::MessageUpdated { conversation, .. }
        | ArchiveChange::MessageDeleted { conversation, .. }
        | ArchiveChange::UnreadChanged { conversation, .. } => conversation == ours,
        ArchiveChange::ConversationDeleted { id } => id == ours,
        ArchiveChange::ConversationPut { .. }
        | ArchiveChange::SettingChanged { .. }
        | ArchiveChange::RecordChanged { .. } => false,
    }
}

#[cfg(test)]
mod tests;
