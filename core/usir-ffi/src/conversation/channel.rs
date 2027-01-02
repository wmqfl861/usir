// SPDX-License-Identifier: AGPL-3.0-only

//! The channels of the communities. The messages are in the archive; who
//! somebody is and what the user may do says the community engine, or what the
//! phone has kept of it.

use std::collections::{BTreeSet, HashMap};
use std::future::{Future, pending, ready};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use futures::channel::mpsc;
use futures::future::{BoxFuture, try_join};
use futures::stream::{BoxStream, iter, once, select, select_all};
use futures::{FutureExt, StreamExt};
use serde_json::{Map, Value, json};
use tokio::runtime::Handle;
use tokio::sync::watch;
use usir_community::view::{Hint, opaque};
use usir_community::{
    Action, ChannelAccess, ChannelKind, ChannelView, CommunityState, CommunityView, FileUploaders, KeptCommunities,
    Update,
};
use usir_core::channels::{self, Channels, Outgoing, OutgoingState, Start};
use usir_core::content::{names, names_everyone};
use usir_core::online::{Communities, Connection, InUse, Kept, Modules, Present, QuietRooms, changes_only};
use usir_media::{Media, State};
use usir_store::SqlArchive;
use usir_types::archive::{self, Archive, ArchiveChange, MessageRecord, Window as Part};
use usir_types::error::codes;
use usir_types::server_api::Deletion;
use usir_types::{
    Clock, CommunityRef, ConversationId, ErrorKind, EventId, MessageId, RoomId, ServerApi, Timestamp, UserId, UsirError,
};

use super::content::{content, quoted, text_to_send, unproven, unvouched};
use super::files::{Chosen, ToSend, Whereabouts, locate};
use super::mentions::{self, Target};
use super::on_screen::Page;
use super::timeline::{Anew, Shown, Timeline, each_unread, none_if_gone};
use super::window::Window;
use super::{Backend, draft};
use crate::api::community::CommunityRole;
use crate::api::conversation::{
    ConversationState, Draft, FileRoute, GapState, HistoryStart, MemberChange, Mention, MentionTarget, MessageAction,
    MessageContent, MessageDeletion, MessageSender, MessageView, MuteState, NoSendReason, Quote, RecalledBy, SendState,
    TimelineItem, TimelineNote, UnreadableReason, WaitReason, WindowStart,
};
use crate::communities;
use crate::core::{Core, Working};

/// The field of a message's content that says which one it answers.
const RELATES: &str = "m.relates_to";

/// How many changes are looked at together at most.
const AT_ONCE: usize = 64;

/// How many messages are read at a time.
const BATCH: usize = 100;

/// How long after this device came into a channel somebody may send something
/// there without having heard of it.
const COMING: Duration = Duration::from_mins(1);

/// How long until an archive is read again that could not be.
const READ_AGAIN: Duration = Duration::from_secs(5);

/// How many quoted messages the server is asked for at a time.
const ASKED_AT_ONCE: usize = 4;

/// How long until the server is asked again for one that it did not give.
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// How many of those in a line between the messages are looked at to find one
/// whose name is known.
const NAMES_TRIED: usize = 10;

/// Where a channel is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    pub(super) community: CommunityRef,
    pub(super) key: String,
    pub(super) room: RoomId,
    pub(super) id: ConversationId,
}

impl Place {
    /// The channel `key` of `community`, which is in `room`.
    pub(crate) fn new(community: CommunityRef, key: String, room: RoomId) -> Self {
        let id = ConversationId::of_channel(&room);
        Self {
            community,
            key,
            room,
            id,
        }
    }
}

/// What else there is on the phone.
#[derive(Clone)]
pub(crate) struct Phone {
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) connection: watch::Receiver<Connection>,
    runtime: Handle,
}

impl Phone {
    pub(crate) fn of(core: &Core) -> Self {
        Self {
            clock: core.clock.clone(),
            connection: core.online.connection(),
            runtime: core.runtime.clone(),
        }
    }

    /// What comes of `work`, which asks the server. It goes on by itself, also
    /// while whoever waits for it is at something else, and ends when this is
    /// dropped. `None` when it broke down.
    ///
    /// For what a stream has going on that waits for other things as well: a
    /// request that nobody polls for a while can have its turn at the stores
    /// of matrix-sdk, and then everything else of the account waits for it.
    pub(crate) async fn has_go_on<T>(&self, work: impl Future<Output = T> + Send + 'static) -> Option<T>
    where
        T: Send + 'static,
    {
        let work = self.runtime.spawn(work);
        let _ends_with_this = Working(work.abort_handle());
        work.await.ok()
    }
}

/// A channel of a community.
pub(crate) struct Channel {
    core: Arc<Core>,
    place: Place,
    /// For as long as the app shows it.
    page: Mutex<Option<Page>>,
}

impl Channel {
    /// The channel `key` of `community`, once it has a room, for whoever does
    /// something there that the app does not show.
    pub(crate) async fn find(core: Arc<Core>, community: CommunityRef, key: String) -> Result<Self, UsirError> {
        let view = communities::known(&core, &community).await;
        let mut channels = view.map(|view| view.channels).unwrap_or_default().into_iter();
        let room = channels
            .find(|channel| channel.key == key)
            .and_then(|channel| channel.room_id);
        let room = RoomId::new(room.ok_or_else(|| UsirError::not_found("no such channel"))?);
        let place = Place::new(community, key, room);
        let page = Mutex::default();
        Ok(Self { core, place, page })
    }

    /// The channel `key` of `community`, once it has a room, for the page that
    /// shows it.
    pub(crate) async fn open(core: Arc<Core>, community: CommunityRef, key: String) -> Result<Self, UsirError> {
        let channel = Self::find(core, community, key).await?;
        *lock(&channel.page) = Some(channel.core.on_screen.open(&channel.place.id));
        Ok(channel)
    }

    /// The messages by what there is of the account right now.
    async fn now(&self) -> Result<Messages, UsirError> {
        let messages = self.messages()(self.core.online.present().await?).await;
        messages.ok_or_else(UsirError::no_session)
    }

    /// Makes the messages out of whatever there is of the account.
    pub(crate) fn messages(&self) -> impl Fn(Present) -> BoxFuture<'static, Option<Messages>> + Send + use<> {
        let (place, phone) = (self.place.clone(), Phone::of(&self.core));
        move |present| Messages::of(present, place.clone(), phone.clone()).boxed()
    }

    /// Does something with the messages by what works for the account.
    async fn at_work<T, F>(&self, work: impl FnOnce(Messages, Channels) -> F) -> Result<T, UsirError>
    where
        F: Future<Output = Result<T, UsirError>>,
    {
        let (place, phone) = (self.place.clone(), Phone::of(&self.core));
        let works = |modules: Modules| async move {
            let channels = modules.channels.clone();
            work(Messages::at_work(modules, place, phone).await, channels).await
        };
        self.core.online.with(works).await
    }
}

#[async_trait]
impl Backend for Channel {
    fn state(&self) -> BoxStream<'static, ConversationState> {
        let messages = self.messages();
        let states = self.core.online.follow(move |present| {
            once(messages(present)).flat_map(|messages| match messages {
                Some(messages) => messages.states(),
                None => {
                    let nobody = state(None, Some(NoSendReason::NotInChannel), (0, 0), &QuietRooms::default());
                    once(ready(nobody)).boxed()
                }
            })
        });
        changes_only(states)
    }

    async fn open_window(&self, start: WindowStart) -> Result<Window, UsirError> {
        Window::open(&self.core, start, self.messages()).await
    }

    async fn message(&self, message_id: &str) -> Result<MessageRecord, UsirError> {
        let found = self.now().await?.find(message_id).await?;
        found.ok_or_else(no_such_message)
    }

    async fn draft(&self) -> Result<Option<Draft>, UsirError> {
        let now = self.now().await?;
        draft::read(now.archive(), &self.place.id, |user| now.handle(user)).await
    }

    fn close(&self) {
        lock(&self.page).take();
    }

    fn conversation(&self) -> &ConversationId {
        &self.place.id
    }

    async fn save_draft(&self, draft: Option<Draft>) -> Result<(), UsirError> {
        let saves = |messages: Messages, _| async move {
            let account = |handle: &str| messages.account(handle);
            draft::write(messages.archive(), &messages.place.id, draft, account).await
        };
        self.at_work(saves).await
    }

    async fn mark_read(&self, message_id: String) -> Result<(), UsirError> {
        let (room, message) = (&self.place.room, MessageId::new(message_id));
        let marks = async |modules: Modules| modules.channels.mark_read(room, &message).await;
        match self.core.online.with(marks).await {
            // What is on the phone can be read without a login too.
            Err(error) if error.code == codes::NO_SESSION => match self.core.online.present().await? {
                Present::Kept(kept) => channels::mark_read(&*kept.archive, &kept.user_id, room, &message).await,
                _ => Err(error),
            },
            marked => marked,
        }
    }

    async fn post(&self, what: ToSend, reply_to: Option<String>) -> Result<String, UsirError> {
        let sends = |messages: Messages, channels: Channels| async move {
            let Place { room, id, .. } = &messages.place;
            let (mut content, file) = messages.to_send(what, reply_to).await?;
            let Some(file) = file else {
                return Ok(channels.send(room, content.into()).await?.to_string());
            };
            let file = file
                .take_in(messages.media().ok_or_else(UsirError::no_session)?)
                .await?;
            content.extend(file.says());
            let files = |message: &MessageId| file.belongs_to(id, message);
            let sent = channels.send_with(room, content.into(), files).await;
            Ok(file.settle(messages.archive(), sent).await?.to_string())
        };
        self.at_work(sends).await
    }

    async fn file_route(&self) -> Result<FileRoute, UsirError> {
        let asks = |modules: Modules| async move {
            let server = modules.server_info.borrow();
            let max_bytes = server.as_ref().and_then(|server| server.limits.file_bytes);
            Ok(FileRoute { path: None, max_bytes })
        };
        self.core.online.with(asks).await
    }

    async fn send_now(&self, message_id: String) -> Result<(), UsirError> {
        let (room, message) = (self.place.room.clone(), MessageId::new(message_id));
        let sends = |modules: Modules| async move { modules.channels.send_again(&room, &message).await };
        self.core.online.with(sends).await
    }

    async fn recall(&self, message_id: String) -> Result<(), UsirError> {
        let recalls = |messages: Messages, channels: Channels| async move {
            match messages.to_take_back(message_id, MessageAction::Recall).await? {
                Some(id) => channels.recall(&messages.place.room, &id).await,
                None => Ok(()),
            }
        };
        self.at_work(recalls).await
    }

    async fn delete(&self, message_id: String) -> Result<(), UsirError> {
        let deletes = |messages: Messages, channels: Channels| async move {
            match messages.to_take_back(message_id, MessageAction::Delete).await? {
                Some(id) => channels.delete(&messages.place.room, &id).await,
                None => Ok(()),
            }
        };
        self.at_work(deletes).await
    }

    async fn deletion(&self, message_id: String) -> Result<Option<MessageDeletion>, UsirError> {
        let now = self.now().await?;
        let message = now.find(&message_id).await?.ok_or_else(no_such_message)?;
        let view = now.view(&message);
        let by = RecalledBy::Operator;
        let is_deleted = view.deleted_by_operator || view.content == MessageContent::Recalled { by };
        let Some(event) = message.event_id.filter(|_| view.outgoing && is_deleted) else {
            return Ok(None);
        };
        let room = self.place.room.clone();
        let request = |server: Arc<dyn ServerApi>| async move { server.deletion(&room, &event).await };
        Ok(self.core.ask_server(request).await?.map(Into::into))
    }

    async fn set_muted(&self, muted: bool) -> Result<(), UsirError> {
        let space = &self.place.community.space_id;
        self.core.online.mute_community(space, muted).await
    }

    async fn set_mention_alerts(&self, enabled: bool) -> Result<(), UsirError> {
        let space = &self.place.community.space_id;
        self.core.online.hear_of_mentions(space, enabled).await
    }
}

/// The messages of a channel, by whatever there is of the account.
#[derive(Clone)]
pub(crate) struct Messages {
    place: Place,
    archive: Arc<SqlArchive>,
    /// The account.
    me: UserId,
    known: Arc<Known>,
    /// As of the last look.
    may: Arc<Mutex<May>>,
    /// How far the own messages are that the server has not confirmed, or
    /// would not delete, as far as the page has heard of it.
    outgoing: Arc<Mutex<HashMap<MessageId, OutgoingState>>>,
    quoted: Arc<Mutex<Elsewhere>>,
    phone: Phone,
}

/// What is known of the community and of what is not in the archive.
enum Known {
    /// All, by what works for the account.
    AtWork {
        communities: Communities,
        engine: InUse,
        channels: Channels,
        media: Media,
        /// The operator of the server has suspended the account.
        suspended: bool,
    },
    /// What the phone has kept; `None` when that cannot be read.
    Kept(Option<KeptCommunities>),
}

/// Messages that others quote and that the archive does not have.
struct Elsewhere {
    /// What the server gave; `None` when it has not, or does not have it.
    came: HashMap<EventId, Option<MessageRecord>>,
    /// Asks for one.
    asks: mpsc::UnboundedSender<EventId>,
    /// What it is asked for, until somebody waits for the answers.
    asked: Option<mpsc::UnboundedReceiver<EventId>>,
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
    /// Those at `place`, by what there is of the account.
    pub(crate) async fn of(present: Present, place: Place, phone: Phone) -> Option<Self> {
        match present {
            Present::Nothing => None,
            Present::Kept(Kept { user_id, archive }) => {
                let kept = KeptCommunities::read(&*archive, user_id.clone()).await;
                Some(Self::new(place, archive, user_id, Known::Kept(kept.ok()), phone))
            }
            Present::AtWork(modules) => Some(Self::at_work(modules, place, phone).await),
        }
    }

    async fn at_work(modules: Modules, place: Place, phone: Phone) -> Self {
        let Modules {
            user_id,
            archive,
            communities,
            channels,
            media,
            suspended,
            ..
        } = modules;
        let engine = communities.engine().await;
        let outgoing = channels.outgoing(&place.room).next().await;
        let known = Known::AtWork {
            communities,
            engine,
            channels,
            media,
            suspended,
        };
        let messages = Self::new(place, archive, user_id, known, phone);
        messages.are_on_their_way(outgoing.unwrap_or_default());
        messages
    }

    fn new(place: Place, archive: Arc<SqlArchive>, me: UserId, known: Known, phone: Phone) -> Self {
        let (asks, asked) = mpsc::unbounded();
        let quoted = Elsewhere {
            came: HashMap::new(),
            asks,
            asked: Some(asked),
        };
        let messages = Self {
            place,
            archive,
            me,
            known: Arc::new(known),
            may: Arc::default(),
            outgoing: Arc::default(),
            quoted: Arc::new(Mutex::new(quoted)),
            phone,
        };
        messages.look();
        messages
    }

    /// What brings the messages.
    fn channels(&self) -> Result<&Channels, UsirError> {
        match &*self.known {
            Known::AtWork { channels, .. } => Ok(channels),
            Known::Kept(_) => Err(UsirError::no_session()),
        }
    }

    /// What brings the files of the messages.
    fn media(&self) -> Option<&Media> {
        match &*self.known {
            Known::AtWork { media, .. } => Some(media),
            Known::Kept(_) => None,
        }
    }

    /// Whether the operator of the server has suspended the account, which
    /// then can still take back what it said.
    fn is_suspended(&self) -> bool {
        matches!(&*self.known, Known::AtWork { suspended: true, .. })
    }

    /// The community as it is now, if it is in the list.
    fn community(&self) -> Option<CommunityView> {
        let space = &self.place.community.space_id;
        match &*self.known {
            Known::AtWork { engine, .. } => engine.view(space),
            Known::Kept(kept) => kept.as_ref()?.view(space, self.phone.clock.now()),
        }
    }

    /// Looks what the user may do now.
    fn look(&self) {
        let community = self.community();
        let may = May {
            send: self.no_send(community.as_ref()).is_none(),
            recall: match self.no_send_there(community.as_ref()) {
                None => true,
                Some(NoSendReason::CommunityClosing { .. }) => !community.as_ref().is_some_and(is_muted),
                Some(_) => false,
            },
            report: community.as_ref().is_some_and(|view| self.may_report_in(view)),
            delete: community.as_ref().is_some_and(manages),
        };
        *lock(&self.may) = may;
    }

    /// Whether somebody hears of what the user reports in `community`: its
    /// owner and admins, and the operators once the user is out of it.
    fn may_report_in(&self, community: &CommunityView) -> bool {
        match community.state {
            CommunityState::Member => community.actions.contains(&Action::Report),
            _ => matches!(*self.known, Known::AtWork { .. }),
        }
    }

    fn may(&self) -> May {
        *lock(&self.may)
    }

    /// Notes how far the own messages are, and gives those for which that is
    /// new.
    fn are_on_their_way(&self, outgoing: Vec<Outgoing>) -> Vec<Anew> {
        let now = outgoing.into_iter().map(|message| (message.id, message.state));
        let mut known = lock(&self.outgoing);
        let before = std::mem::replace(&mut *known, now.collect());
        let all: BTreeSet<&MessageId> = before.keys().chain(known.keys()).collect();
        let is_new = |id: &&MessageId| before.get(id) != known.get(id);
        all.into_iter().filter(is_new).cloned().map(Anew::Message).collect()
    }

    /// Why the user cannot send there.
    fn no_send(&self, community: Option<&CommunityView>) -> Option<NoSendReason> {
        match self.is_suspended() {
            true => Some(NoSendReason::AccountReadOnly),
            false => self.no_send_there(community),
        }
    }

    /// The same, whether or not the account is suspended.
    fn no_send_there(&self, community: Option<&CommunityView>) -> Option<NoSendReason> {
        match (&*self.known, community) {
            (Known::Kept(_), _) => Some(NoSendReason::AccountReadOnly),
            (Known::AtWork { .. }, Some(community)) => no_send(community, &self.place.key),
            (Known::AtWork { .. }, None) => Some(NoSendReason::NotInChannel),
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
        let kept = self.archive.changes().filter_map(move |changes| {
            let ours = &in_archive.place.id;
            let is_news = |change: &ArchiveChange| may_count_anew(change, ours) || QuietRooms::are_in(change);
            ready(changes.iter().any(is_news).then_some(()))
        });
        let views = match &*self.known {
            Known::AtWork { communities, .. } => {
                let updates = communities.updates();
                let is_another = move |updates: Vec<Update>| ready(in_community.concerns(&updates).then_some(()));
                updates.filter_map(is_another).boxed()
            }
            Known::Kept(_) => pending().into_stream().boxed(),
        };
        let news = select(kept, views).ready_chunks(AT_ONCE).map(drop);
        let looks = once(ready(())).chain(news);
        looks
            .then(move |()| {
                let messages = self.clone();
                async move { messages.state().await }
            })
            .boxed()
    }

    async fn state(&self) -> ConversationState {
        let (counts, quiet) = loop {
            match try_join(self.unread(), QuietRooms::read(&*self.archive)).await {
                Ok(kept) => break kept,
                Err(_) => self.phone.clock.sleep(READ_AGAIN).await,
            }
        };
        let community = self.community();
        state(community.as_ref(), self.no_send(community.as_ref()), counts, &quiet)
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
            Known::AtWork { engine, .. } => engine.sender(space, user),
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

    /// The account of the member that the app calls `handle`.
    fn account(&self, handle: &str) -> Option<UserId> {
        match &*self.known {
            Known::AtWork { engine, .. } => engine.member(&self.place.community.space_id, handle),
            Known::Kept(_) => None,
        }
    }

    fn is_from_admin(&self, record: &MessageRecord) -> bool {
        let role = self.sender(&record.sender).role;
        matches!(role, Some(CommunityRole::Owner | CommunityRole::Admin))
    }

    /// The message that is `event`, whether or not the archive has it. If not,
    /// it is there once [`Timeline::news`] says so.
    pub(crate) async fn of_event(&self, event: &EventId) -> Result<Option<MessageRecord>, UsirError> {
        let kept = self.archive.message_of_event(&self.place.id, event).await?;
        Ok(kept.or_else(|| self.elsewhere(event)))
    }

    /// What the answer to `event` shows of it, and which message that is.
    async fn quote(&self, event: &EventId) -> Result<(Quote, MessageId), UsirError> {
        let message = self.of_event(event).await?;
        let id = match &message {
            Some(message) => message.id.clone(),
            None => MessageId::of_event(event),
        };
        let message = message.filter(|message| {
            let is_readable = message.marks().unreadable.is_none();
            !is_line(message) && is_readable && unvouched(message).is_none()
        });
        let quote = Quote {
            message_id: id.to_string(),
            quoted: message.map(|message| {
                let outgoing = message.sender == self.me;
                quoted(&message, self.sender(&message.sender).name, outgoing)
            }),
        };
        Ok((quote, id))
    }

    /// A quoted message that the archive does not have. It comes from the
    /// server, a little later when this is the first that asks for it.
    fn elsewhere(&self, event: &EventId) -> Option<MessageRecord> {
        let mut quoted = lock(&self.quoted);
        if let Some(came) = quoted.came.get(event) {
            return came.clone();
        }
        quoted.came.insert(event.clone(), None);
        // Nobody asks when there is nobody to answer.
        let _ = quoted.asks.unbounded_send(event.clone());
        None
    }

    /// Asks the server for a quoted message.
    async fn ask_for(&self, event: EventId) -> Option<Anew> {
        let channels = self.channels().ok()?;
        let asks = || channels.message(&self.place.room, &event);
        let message = until_answered(&self.phone, asks).await??;
        let is_there = Anew::Message(MessageId::of_event(&event));
        lock(&self.quoted).came.insert(event, Some(message));
        Some(is_there)
    }

    /// How far a message of this account is.
    fn sending(&self, record: &MessageRecord) -> SendState {
        if record.recalled_by().is_some() {
            return SendState::Sent;
        }
        let is_there = record.event_id.is_some();
        let Ok(channels) = self.channels() else {
            // The next login goes on with it.
            return send_state((!is_there).then_some(OutgoingState::Waiting));
        };
        // As the page has heard: only of what is new after that it hears
        // again. What it has not heard of has just come, or has gone.
        let heard = lock(&self.outgoing).get(&record.id).cloned();
        let state = heard.or_else(|| channels.state_of(&self.place.room, record));
        // Once the server has it, nothing from before that counts.
        let state = state.filter(|state| !is_there || matches!(state, OutgoingState::NotRecalled(_)));
        let file = self.media().and_then(|media| media.state(record));
        match (state, file) {
            // It waited after the last attempt, but its file is on its way
            // again, which can take a while.
            (Some(OutgoingState::Waiting), Some(State::Leaving)) => SendState::Sending,
            (state, _) => send_state(state),
        }
    }

    /// How messages show, but for what they quote.
    pub(crate) async fn views(&self, records: &[&MessageRecord]) -> Result<Vec<MessageView>, UsirError> {
        let mut views: Vec<_> = records.iter().map(|record| self.view(record)).collect();
        let contents = views.iter_mut().map(|view| &mut view.content);
        let shown = records.iter().copied().zip(contents).collect();
        let whereabouts = |record: &MessageRecord| Whereabouts::of(self.media(), record);
        locate(&*self.archive, &self.place.id, shown, whereabouts).await?;
        self.name_the_early(records, &mut views).await?;
        Ok(views)
    }

    /// Says why the key is missing for what was sent before others could know
    /// that this device is in the channel.
    async fn name_the_early(&self, records: &[&MessageRecord], views: &mut [MessageView]) -> Result<(), UsirError> {
        let sealed = |reason| MessageContent::Unreadable { reason };
        let without_key = sealed(UnreadableReason::KeyMissing);
        if views.iter().all(|view| view.content != without_key) {
            return Ok(());
        }
        let Ok(channels) = self.channels() else {
            return Ok(());
        };
        let Some(since) = channels.there_since(&self.place.room).await? else {
            return Ok(());
        };
        for (record, view) in records.iter().zip(views) {
            if view.content == without_key && record.timestamp <= since.saturating_add(COMING) {
                view.content = sealed(UnreadableReason::NotThereYet);
            }
        }
        Ok(())
    }

    /// How a message shows, but for what it quotes and where its file is.
    fn view(&self, record: &MessageRecord) -> MessageView {
        let is_vouched = unvouched(record).is_none();
        let outgoing = is_vouched && record.sender == self.me;
        let mut content = content(record);
        if let MessageContent::Text { text, mentions } = &mut content {
            *mentions = self.mentions(record, text);
        }
        let sending = outgoing.then(|| self.sending(record));
        MessageView {
            message_id: record.id.to_string(),
            sender: is_vouched.then(|| self.sender(&record.sender)),
            outgoing,
            sent_at_ms: record.sent_at().as_millis(),
            actions: self.actions(record, &content, sending.as_ref()),
            content,
            quote: None,
            mentions_me: self.mentions_me(record),
            unproven: unproven(record),
            deleted_by_operator: record.marks().deleted_by_operator,
            sending,
            path: None,
        }
    }

    /// A line between the messages; `None` for one that only private chats
    /// have.
    fn line(&self, note: archive::TimelineNote) -> Option<TimelineNote> {
        match note {
            archive::TimelineNote::Members {
                users,
                change,
                by_operator,
            } => {
                let others = users.len().checked_sub(1)?;
                let name = users.iter().take(NAMES_TRIED).find_map(|user| self.sender(user).name);
                Some(TimelineNote::Member {
                    name,
                    others: u32::try_from(others).unwrap_or(u32::MAX),
                    change: change.into(),
                    by_operator,
                })
            }
            archive::TimelineNote::Renamed { name } => Some(TimelineNote::ChannelRenamed { name }),
            archive::TimelineNote::Encrypted => Some(TimelineNote::Encrypted),
            archive::TimelineNote::ChatStarted
            | archive::TimelineNote::PeerLeft
            | archive::TimelineNote::ServerBlocked
            | archive::TimelineNote::PeerConfirmed => None,
        }
    }

    /// What the user may do with a message that says `says`, and that is so
    /// far on its way if it is an own one.
    fn actions(
        &self,
        record: &MessageRecord,
        says: &MessageContent,
        sending: Option<&SendState>,
    ) -> Vec<MessageAction> {
        let (may, outgoing) = (self.may(), sending.is_some());
        let is_sent = record.event_id.is_some();
        let is_there = !matches!(says, MessageContent::Recalled { .. });
        let is_known = matches!(
            says,
            MessageContent::Text { .. }
                | MessageContent::Image { .. }
                | MessageContent::Voice { .. }
                | MessageContent::File { .. }
        );
        let is_up_to_the_user = matches!(
            sending,
            Some(
                SendState::Failed { .. }
                    | SendState::Waiting {
                        reason: WaitReason::FromBackup
                    }
            )
        );
        let is_at_work = self.channels().is_ok();
        [
            (MessageAction::SendNow, is_there && is_up_to_the_user && may.send),
            (MessageAction::Quote, is_known && is_sent && may.send),
            (MessageAction::Forward, is_known && is_at_work),
            (
                MessageAction::Recall,
                is_there && outgoing && (may.recall || (is_at_work && !is_sent)),
            ),
            (MessageAction::Delete, is_there && !outgoing && may.delete),
            (MessageAction::Report, is_known && !outgoing && may.report),
        ]
        .into_iter()
        // The others would say something to somebody.
        .filter(|(action, _)| !self.is_suspended() || *action == MessageAction::Recall)
        .filter_map(|(action, may)| may.then_some(action))
        .collect()
    }

    /// The content of a new message as it goes out, and the file that belongs
    /// to it, about which the content does not say anything yet.
    async fn to_send(
        &self,
        what: ToSend,
        reply_to: Option<String>,
    ) -> Result<(Map<String, Value>, Option<Chosen>), UsirError> {
        let may = self.may();
        if !may.send {
            return Err(self.refusal());
        }
        let mut content = Map::new();
        let (mentions, file) = match what {
            ToSend::Text { text, mentions } => {
                let (text, mentions) = text_to_send(&text, mentions)?;
                let names_everyone = mentions.iter().any(|mention| mention.target == MentionTarget::Everyone);
                if names_everyone && !may.delete {
                    return Err(not_allowed());
                }
                content.insert("msgtype".to_owned(), "m.text".into());
                content.insert("body".to_owned(), text.into());
                (mentions, None)
            }
            ToSend::File(file) => (Vec::new(), Some(file)),
        };
        mentions::write(&mut content, mentions, |handle| self.account(handle))?;
        if let Some(id) = reply_to {
            let event = self.find(&id).await?.and_then(|message| message.event_id);
            let event = event.ok_or_else(no_such_message)?;
            content.insert(RELATES.to_owned(), json!({ "m.in_reply_to": { "event_id": event } }));
        }
        Ok((content, file))
    }

    /// The message `id` to be taken back in this way; `None` when it was
    /// already.
    async fn to_take_back(&self, id: String, way: MessageAction) -> Result<Option<MessageId>, UsirError> {
        let message = self.archive.message(&self.place.id, &MessageId::new(id)).await?;
        let message = message.ok_or_else(no_such_message)?;
        let view = self.view(&message);
        if matches!(view.content, MessageContent::Recalled { .. }) {
            return Ok(None);
        }
        match view.actions.contains(&way) {
            true => Ok(Some(message.id)),
            false => Err(self.refusal()),
        }
    }

    /// What a call for something fails with that the user may not do now.
    fn refusal(&self) -> UsirError {
        match self.is_suspended() {
            true => UsirError::suspended(),
            false => not_allowed(),
        }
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
        if record.is_note() {
            let (id, at_ms) = (record.id.to_string(), record.sent_at().as_millis());
            // A later version may have written one that this one does not
            // know.
            let note = record.note().and_then(|note| self.line(note));
            let item = note.map(|note| TimelineItem::Note { id, at_ms, note });
            return Ok(item.map(|item| Shown { item, quotes: None }));
        }
        if self.is_gap(record) {
            // One before all messages stands for all that is older, which the
            // app hears of as the edge.
            let (anchor, limit) = (record.id.clone(), 1);
            let before = self.archive.messages(&self.place.id, Part::Before { anchor, limit });
            let item = TimelineItem::Gap {
                id: record.id.to_string(),
                state: GapState::Open,
            };
            let is_between = !none_if_gone(before.await)?.is_empty();
            return Ok(is_between.then_some(Shown { item, quotes: None }));
        }
        let Some(mut message) = self.views(&[record]).await?.pop() else {
            return Ok(None);
        };
        let answered = answered(&record.content).filter(|_| message.sender.is_some());
        let mut quotes = None;
        if let Some(event) = answered {
            let (quote, id) = self.quote(&event).await?;
            message.quote = Some(quote);
            quotes = Some(id);
        }
        let item = TimelineItem::Message { message };
        Ok(Some(Shown { item, quotes }))
    }

    fn is_unread_at_first(&self, record: &MessageRecord) -> bool {
        channels::counts_as_unread(record, &self.me)
    }

    async fn read_up_to(&self) -> Result<Option<Timestamp>, UsirError> {
        channels::read_up_to(&*self.archive, &self.place.room).await
    }

    fn is_gap(&self, record: &MessageRecord) -> bool {
        record.marks().gap.is_some()
    }

    fn mentions_me(&self, record: &MessageRecord) -> bool {
        let content = &record.content;
        record.sender != self.me
            && unvouched(record).is_none()
            && (names(content, &self.me) || (names_everyone(content) && self.is_from_admin(record)))
    }

    fn news(&self) -> BoxStream<'static, Anew> {
        let Known::AtWork {
            communities,
            channels,
            media,
            ..
        } = &*self.known
        else {
            return pending().into_stream().boxed();
        };
        // From before the look, which so misses nothing.
        let updates = communities.updates();
        self.look();
        let messages = self.clone();
        let of_community = updates.filter_map(move |updates| {
            let is_another = messages.concerns(&updates);
            if is_another {
                messages.look();
            }
            // Somebody may have another name or role.
            ready(is_another.then_some(Anew::All))
        });
        let messages = self.clone();
        let outgoing = channels.outgoing(&self.place.room);
        let of_sending = outgoing.flat_map(move |outgoing| iter(messages.are_on_their_way(outgoing)));
        let messages = self.clone();
        let asked = lock(&self.quoted).asked.take();
        let of_quotes = iter(asked).flatten().map(move |event| {
            let (messages, phone) = (messages.clone(), messages.phone.clone());
            async move {
                let asks = async move { messages.ask_for(event).await };
                phone.has_go_on(asks).await.flatten()
            }
        });
        let of_quotes = of_quotes.buffer_unordered(ASKED_AT_ONCE).filter_map(ready);
        let of_files = media.news(&self.place.id).map(Anew::Message);
        let news = [
            of_community.boxed(),
            of_sending.boxed(),
            of_quotes.boxed(),
            of_files.boxed(),
        ];
        select_all(news).boxed()
    }

    async fn find(&self, message_id: &str) -> Result<Option<MessageRecord>, UsirError> {
        let ours = &self.place.id;
        let kept = self.archive.message(ours, &MessageId::new(message_id)).await?;
        // The others only this phone has ever had.
        if kept.is_some() || !message_id.starts_with('$') {
            return Ok(kept);
        }
        let event = EventId::new(message_id);
        match self.channels() {
            Ok(channels) => channels.fetch(&self.place.room, &event).await,
            Err(_) => self.archive.message_of_event(ours, &event).await,
        }
    }

    async fn start(&self) -> Result<Option<HistoryStart>, UsirError> {
        let start = channels::start(&*self.archive, &self.place.room).await?;
        Ok(start.map(Into::into))
    }

    async fn fetch_older(&self) -> Result<(), UsirError> {
        let channels = self.channels()?;
        // The latest ones come first, with the sync that brings the channel.
        let mut changes = self.archive.changes();
        while self.archive.conversation(&self.place.id).await?.is_none() {
            changes.next().await;
        }
        channels.fetch_older(&self.place.room).await
    }

    async fn fill_gap(&self, gap_id: &str) -> Result<(), UsirError> {
        let gap = MessageId::new(gap_id);
        self.channels()?.fill_gap(&self.place.room, &gap).await
    }
}

impl From<Start> for HistoryStart {
    fn from(start: Start) -> Self {
        match start {
            Start::Beginning => Self::Beginning,
            Start::Deleted => Self::Deleted,
            Start::Joined(reason) => Self::Joined { reason: reason.into() },
        }
    }
}

impl From<Deletion> for MessageDeletion {
    fn from(deletion: Deletion) -> Self {
        Self {
            at_ms: deletion.at.as_millis(),
            reason: deletion.reason.map(Into::into),
            message: deletion.message,
        }
    }
}

impl From<archive::MemberChange> for MemberChange {
    fn from(change: archive::MemberChange) -> Self {
        match change {
            archive::MemberChange::Invited => Self::Invited,
            archive::MemberChange::Removed => Self::Removed,
            archive::MemberChange::Banned => Self::Banned,
        }
    }
}

fn lock<T>(one: &Mutex<T>) -> MutexGuard<'_, T> {
    one.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the server answers to what `asks`, however long it takes until it can
/// be reached; `None` when it refuses.
pub(crate) async fn until_answered<T, F>(phone: &Phone, asks: impl Fn() -> F) -> Option<T>
where
    F: Future<Output = Result<T, UsirError>>,
{
    let mut connection = phone.connection.clone();
    loop {
        let is_there = connection.wait_for(|now| *now == Connection::Connected);
        is_there.await.ok()?;
        match asks().await {
            Ok(answer) => return Some(answer),
            Err(error) if error.is_retryable() => phone.clock.sleep(ASK_AGAIN).await,
            Err(_) => return None,
        }
    }
}

fn no_such_message() -> UsirError {
    UsirError::not_found("no such message")
}

fn not_allowed() -> UsirError {
    let message = "the account may not do this in the channel";
    UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, message)
}

/// How a channel of `community` is, with so many messages that the user has
/// not read and that mention the user, and with what they have muted.
fn state(
    community: Option<&CommunityView>,
    no_send: Option<NoSendReason>,
    (unread, unread_mentions): (u32, u32),
    quiet: &QuietRooms,
) -> ConversationState {
    let mute = community.and_then(|community| communities::mute_of(community, quiet));
    ConversationState {
        may_mention_everyone: no_send.is_none() && community.is_some_and(manages),
        no_send,
        unread,
        unread_mentions,
        // Nobody can mute one that they are not a member of.
        mute: mute.unwrap_or(MuteState {
            muted: false,
            mentions: None,
        }),
        other_accounts: Vec::new(),
    }
}

/// How the page says how far an own message is; `None` when the server has it.
fn send_state(state: Option<OutgoingState>) -> SendState {
    let waits = |reason| SendState::Waiting { reason };
    match state {
        None => SendState::Sent,
        Some(OutgoingState::Sending) => SendState::Sending,
        Some(OutgoingState::Waiting) => waits(WaitReason::Network),
        Some(OutgoingState::FromBackup) => waits(WaitReason::FromBackup),
        Some(OutgoingState::Failed(error)) => SendState::Failed { error },
        Some(OutgoingState::NotRecalled(error)) => SendState::NotRecalled { error },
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
    record.is_note() || record.marks().gap.is_some()
}

/// The message that one with this content answers.
fn answered(content: &Value) -> Option<EventId> {
    let event = content[RELATES]["m.in_reply_to"]["event_id"].as_str()?;
    Some(EventId::new(event))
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
