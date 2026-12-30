// SPDX-License-Identifier: AGPL-3.0-only

//! The private chats. The messages are in the archive; how far those of this
//! account are says the engine, or the last thing that the phone has kept of
//! that.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::{pending, ready};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use futures::future::BoxFuture;
use futures::stream::{BoxStream, iter, once, select_all};
use futures::{FutureExt, StreamExt};
use serde_json::{Map, Value};
use usir_core::online::{Kept, Modules, Present, QuietRooms, changes_only, together};
use usir_dm::Engine;
use usir_dm::delivery::{DM_KEY, Delivery, OutgoingState, RECORD_MODULE};
use usir_dm::engine::{self, ChatState, FileState, MessageProgress, OtherAccount, Progress, WaitsFor};
use usir_dm::view::{self, ChatView};
use usir_store::SqlArchive;
use usir_types::archive::{self, Archive, ArchiveChange, MessageRecord};
use usir_types::error::codes;
use usir_types::{Clock, ConversationId, MessageId, UserId, UsirError};

use super::content::{content, quoted, text_to_send, unproven};
use super::files::{Origin, ToSend, Whereabouts, has_place, locate};
use super::on_screen::Page;
use super::timeline::{Anew, Shown, Timeline};
use super::window::Window;
use super::{Backend, draft};
use crate::api::chats::ChatAlert;
use crate::api::conversation::{
    AttachmentState, ConversationState, Draft, FileRoute, HistoryStart, Mention, MessageAction, MessageContent,
    MessageSender, MessageView, MuteState, NoSendReason, Quote, RoomAccount, SendState, TimelineItem, TimelineNote,
    WaitReason, WindowStart,
};
use crate::chats::{is_muted, mark};
use crate::core::{Core, Working};

pub(crate) mod files;

/// What the app calls the two in a chat. Nobody else writes there.
const ME: &str = "me";
const PEER: &str = "peer";

/// A private chat.
pub(crate) struct Chat {
    core: Arc<Core>,
    id: ConversationId,
    /// For the engine and for [`Core::is_on_screen`] the chat is on the screen
    /// for as long as this is here.
    on_screen: Mutex<Option<(Working, Page)>>,
}

impl Chat {
    /// The chat `chat_id`, if there is one, for whoever does something there
    /// that the app does not show.
    pub(crate) async fn find(core: Arc<Core>, chat_id: String) -> Result<Self, UsirError> {
        let id = ConversationId::new(chat_id);
        let present = core.online.present().await?;
        let archive = present.archive().ok_or_else(UsirError::no_session)?;
        let chat = view::read_chat(&**archive, &id).await?;
        chat.ok_or_else(|| UsirError::not_found("no such private chat"))?;
        Ok(Self {
            core,
            id,
            on_screen: Mutex::default(),
        })
    }

    /// The chat `chat_id`, if there is one, for the page that shows it: it is
    /// on the screen until that closes.
    pub(crate) async fn open(core: Arc<Core>, chat_id: String) -> Result<Self, UsirError> {
        let chat = Self::find(core, chat_id).await?;
        let id = chat.id.clone();
        let on_screen = chat.core.online.follow(move |present| {
            let id = id.clone();
            let shows = async move {
                let Present::AtWork(Modules { chats, .. }) = present else {
                    return;
                };
                let _open = chats.open(&id).await;
                pending::<()>().await;
            };
            shows.into_stream()
        });
        let on_screen = chat.core.runtime.spawn(on_screen.for_each(async |()| {}));
        let page = chat.core.on_screen.open(&chat.id);
        *lock(&chat.on_screen) = Some((Working(on_screen.abort_handle()), page));
        Ok(chat)
    }

    /// Has the engine do `what` with the chat.
    async fn call<T, F>(&self, what: impl FnOnce(Engine, ConversationId) -> F) -> Result<T, UsirError>
    where
        F: Future<Output = Result<T, UsirError>>,
    {
        let id = self.id.clone();
        self.core.online.with(|modules| what(modules.chats, id)).await
    }

    /// The messages by what there is of the account right now.
    async fn now(&self) -> Result<Messages, UsirError> {
        let messages = self.messages()(self.core.online.present().await?).await;
        messages.ok_or_else(UsirError::no_session)
    }

    /// Makes the messages out of whatever there is of the account.
    fn messages(&self) -> impl Fn(Present) -> BoxFuture<'static, Option<Messages>> + Send + use<> {
        let (id, clock) = (self.id.clone(), self.core.clock.clone());
        move |present| Messages::of(present, id.clone(), clock.clone()).boxed()
    }
}

#[async_trait]
impl Backend for Chat {
    fn state(&self) -> BoxStream<'static, ConversationState> {
        let (id, clock) = (self.id.clone(), self.core.clock.clone());
        let chats = self.core.online.follow(move |present| {
            let may_write = matches!(&present, Present::AtWork(modules) if !modules.suspended);
            let archive = present.archive().cloned();
            let chats = archive.map(|archive| view::chat(archive, clock.clone(), id.clone()));
            // When they end, the chat is gone.
            let chats = iter(chats).flatten().map(Some).chain(once(ready(None)));
            chats.map(move |chat| (chat, may_write))
        });
        let states = together(chats, self.core.online.quiet_rooms());
        let states = states.map(|((chat, may_write), quiet)| state(chat.as_ref(), may_write, &quiet));
        changes_only(states.boxed())
    }

    async fn open_window(&self, start: WindowStart) -> Result<Window, UsirError> {
        Window::open(&self.core, start, self.messages()).await
    }

    async fn message(&self, message_id: &str) -> Result<MessageRecord, UsirError> {
        let found = self.now().await?.find(message_id).await?;
        found.ok_or_else(|| UsirError::not_found("no such message"))
    }

    async fn draft(&self) -> Result<Option<Draft>, UsirError> {
        // Nobody is mentioned in a private chat.
        let handle = |_: &UserId| PEER.to_owned();
        draft::read(&*self.now().await?.archive, &self.id, handle).await
    }

    fn close(&self) {
        lock(&self.on_screen).take();
    }

    fn conversation(&self) -> &ConversationId {
        &self.id
    }

    async fn save_draft(&self, draft: Option<Draft>) -> Result<(), UsirError> {
        let id = self.id.clone();
        let saves = |modules: Modules| async move {
            let archive = &*modules.archive;
            // The app may still save one while the user deletes the chat.
            if archive.conversation(&id).await?.is_none() {
                return Err(UsirError::not_found("the private chat is gone"));
            }
            draft::write(archive, &id, draft, |_| None).await
        };
        self.core.online.with(saves).await
    }

    async fn mark_read(&self, message_id: String) -> Result<(), UsirError> {
        let last = MessageId::new(message_id);
        let marked = self.call(async |engine, chat| engine.mark_read(&chat, &last).await);
        match marked.await {
            // What is on the phone can be read without a login too.
            Err(error) if error.code == codes::NO_SESSION => match self.core.online.present().await? {
                Present::Kept(kept) => view::mark_read(&*kept.archive, &self.id, &last).await,
                _ => Err(error),
            },
            marked => marked,
        }
    }

    fn origin(&self) -> Origin<'_> {
        Origin::Engine
    }

    async fn post(&self, what: ToSend, reply_to: Option<String>) -> Result<String, UsirError> {
        let (chat, reply_to) = (self.id.clone(), reply_to.map(MessageId::new));
        let sends = |modules: Modules| async move {
            let engine = modules.chats;
            let file = match what {
                ToSend::Text { text, mentions } => {
                    return engine.send(&chat, says(&text, mentions)?, reply_to).await;
                }
                ToSend::File(file) => file.take_in(&modules.media).await?,
            };
            let sent = engine
                .send_files(&chat, file.says(), reply_to, file.belongs_to_chat())
                .await;
            file.settle(&*modules.archive, sent).await
        };
        Ok(self.core.online.with(sends).await?.to_string())
    }

    async fn file_route(&self) -> Result<FileRoute, UsirError> {
        let route = self.call(async |engine, chat| engine.file_route(&chat).await);
        let engine::FileRoute { path, limit } = route.await?;
        Ok(FileRoute {
            path: path.and_then(|path| mark(&[path].into())),
            max_bytes: limit,
        })
    }

    async fn send_now(&self, message_id: String) -> Result<(), UsirError> {
        let message = MessageId::new(message_id);
        self.call(async |engine, chat| engine.send_now(&chat, &message).await)
            .await
    }

    async fn recall(&self, message_id: String) -> Result<(), UsirError> {
        let message = MessageId::new(message_id);
        self.call(async |engine, chat| engine.recall(&chat, &message).await)
            .await
    }

    async fn set_muted(&self, muted: bool) -> Result<(), UsirError> {
        self.core.online.mute_chat(&self.id, muted).await
    }

    async fn answer_server_question(&self, message_id: String, allow: bool) -> Result<(), UsirError> {
        let message = MessageId::new(message_id);
        let answers = async |engine: Engine, chat| engine.answer_server_question(&chat, &message, allow).await;
        self.call(answers).await
    }

    async fn choose_peer(&self, user_id: String) -> Result<(), UsirError> {
        let peer = UserId::new(user_id);
        self.call(async |engine, chat| engine.choose_peer(&chat, &peer).await)
            .await
    }
}

/// What a message with this text says.
fn says(text: &str, mentions: Vec<Mention>) -> Result<Map<String, Value>, UsirError> {
    if !mentions.is_empty() {
        return Err(UsirError::invalid_input("nobody is mentioned in a private chat"));
    }
    let (text, _) = text_to_send(text, mentions)?;
    Ok(Map::from_iter([
        ("msgtype".to_owned(), "m.text".into()),
        ("body".to_owned(), text.into()),
    ]))
}

/// How a chat is, with what the user has muted; `None` for one that is gone.
/// `may_write` unless the account can only be read.
fn state(chat: Option<&ChatView>, may_write: bool, quiet: &QuietRooms) -> ConversationState {
    let no_send = match chat {
        None => Some(NoSendReason::ChatNotActive),
        Some(_) if !may_write => Some(NoSendReason::AccountReadOnly),
        Some(chat) => no_send(chat),
    };
    let others = chat.map(|chat| &chat.others[..]).unwrap_or_default();
    ConversationState {
        no_send,
        unread: chat.map(|chat| chat.unread).unwrap_or_default(),
        unread_mentions: 0,
        mute: MuteState {
            muted: chat.is_some_and(|chat| is_muted(&chat.id, quiet)),
            mentions: None,
        },
        may_mention_everyone: false,
        other_accounts: others.iter().cloned().map(Into::into).collect(),
    }
}

/// Why the user cannot send in a chat.
fn no_send(chat: &ChatView) -> Option<NoSendReason> {
    if chat.blocked {
        return Some(NoSendReason::PeerBlocked);
    }
    if chat.state != ChatState::Active {
        return Some(NoSendReason::ChatNotActive);
    }
    let mut alerts = chat.alerts.iter().map(|alert| (*alert).into());
    alerts
        .find(|alert| !matches!(alert, ChatAlert::ExtraAccount | ChatAlert::IdentityUpdating))
        .map(|alert| NoSendReason::ChatAlert { alert })
}

/// How far a message of this account is: `kept` is what the phone has kept of
/// it, and `progress` what the engine says, of one that is under way. `goes`
/// when somebody is logged in.
fn sending(is_recalled: bool, kept: Option<OutgoingState>, progress: Option<Progress>, goes: bool) -> SendState {
    match (kept, progress) {
        (Some(OutgoingState::Delivered), _) => SendState::Delivered,
        // It goes nowhere any more.
        _ if is_recalled => SendState::Sent,
        (_, Some(progress)) => progress.into(),
        // Not all of it has left this phone.
        (Some(OutgoingState::Pending | OutgoingState::Transferring), None) if goes => SendState::Sending,
        (Some(OutgoingState::Pending | OutgoingState::Transferring), None) => SendState::Waiting {
            reason: WaitReason::Network,
        },
        (Some(OutgoingState::FromBackup), None) => SendState::Waiting {
            reason: WaitReason::FromBackup,
        },
        (Some(OutgoingState::NotReceived), None) => SendState::NotReceived,
        (Some(OutgoingState::Sent) | None, None) => SendState::Sent,
    }
}

/// What the user may do with a message that says `says`, and is `sending`
/// when it is one of this account. `may_send` when nothing about the chat
/// keeps the user from that.
fn actions(says: &MessageContent, sending: Option<&SendState>, may_send: bool) -> Vec<MessageAction> {
    if matches!(says, MessageContent::Recalled { .. }) {
        return Vec::new();
    }
    let has_left = match sending {
        None
        | Some(SendState::Sent | SendState::Delivered | SendState::NotReceived | SendState::NotRecalled { .. }) => true,
        Some(SendState::Sending | SendState::Waiting { .. } | SendState::AsksForServer | SendState::Failed { .. }) => {
            false
        }
    };
    let is_known = matches!(
        says,
        MessageContent::Text { .. }
            | MessageContent::Image { .. }
            | MessageContent::Voice { .. }
            | MessageContent::File { .. }
    );
    let can_go_now = matches!(
        sending,
        Some(
            SendState::Failed { .. }
                | SendState::Waiting {
                    reason: WaitReason::FromBackup
                }
        )
    );
    let can_go_through_server = matches!(
        sending,
        Some(
            SendState::AsksForServer
                | SendState::Waiting {
                    reason: WaitReason::MyChoice
                }
        )
    );
    [
        (MessageAction::Quote, is_known && has_left && may_send),
        (MessageAction::Forward, is_known && has_left),
        (MessageAction::SendNow, can_go_now && may_send),
        (MessageAction::AllowServer, can_go_through_server),
        (MessageAction::Recall, sending.is_some()),
        (MessageAction::Report, is_known && sending.is_none()),
    ]
    .into_iter()
    .filter_map(|(action, may)| may.then_some(action))
    .collect()
}

/// The messages of a chat, by whatever there is of the account.
#[derive(Clone)]
pub(super) struct Messages {
    id: ConversationId,
    /// The account.
    me: UserId,
    archive: Arc<SqlArchive>,
    clock: Arc<dyn Clock>,
    engine: Option<Engine>,
    /// The operator of the server has suspended the account.
    suspended: bool,
    known: Arc<Mutex<Known>>,
}

/// What the messages show besides themselves, as of the last news.
#[derive(Default)]
struct Known {
    of_chat: OfChat,
    /// How far those of this account are that the peer's phone has not
    /// confirmed.
    progress: HashMap<MessageId, Progress>,
    /// The files that are to come, or that did not.
    files: BTreeMap<MessageId, FileState>,
}

/// What they show of the chat.
#[derive(Clone, Debug, Default, PartialEq)]
struct OfChat {
    /// The name of the peer.
    peer_name: Option<String>,
    /// Nothing about the chat keeps the user from sending.
    may_send: bool,
    /// The two are in the chat, so the peer's phone gives the files of the
    /// peer's messages.
    is_active: bool,
}

impl Messages {
    pub(super) async fn of(present: Present, id: ConversationId, clock: Arc<dyn Clock>) -> Option<Self> {
        let (me, archive, engine, suspended) = match present {
            Present::Nothing => return None,
            Present::Kept(Kept { user_id, archive }) => (user_id, archive, None, false),
            Present::AtWork(Modules {
                user_id,
                archive,
                chats,
                suspended,
                ..
            }) => (user_id, archive, Some(chats), suspended),
        };
        let messages = Self {
            id,
            me,
            archive,
            clock,
            engine,
            suspended,
            known: Arc::default(),
        };
        // What cannot be read now comes with the news.
        if let Ok(Some(chat)) = view::read_chat(&*messages.archive, &messages.id).await {
            messages.lock().of_chat = messages.of_chat(&chat);
        }
        Some(messages)
    }

    fn lock(&self) -> MutexGuard<'_, Known> {
        lock(&self.known)
    }

    fn of_chat(&self, chat: &ChatView) -> OfChat {
        OfChat {
            peer_name: chat.peer_name().cloned(),
            may_send: no_send(chat).is_none(),
            is_active: chat.state == ChatState::Active,
        }
    }

    /// Takes in how the chat is now.
    fn take_chat(&self, chat: &ChatView) -> Vec<Anew> {
        let now = self.of_chat(chat);
        let before = std::mem::replace(&mut self.lock().of_chat, now.clone());
        match before == now {
            true => Vec::new(),
            false => vec![Anew::All],
        }
    }

    /// Takes in how far the messages are now. When one is not among them any
    /// more, the archive says why: it has arrived, or was taken back.
    fn take_progress(&self, messages: Vec<MessageProgress>) -> Vec<Anew> {
        let now: HashMap<_, _> = messages.into_iter().map(|it| (it.id, it.progress)).collect();
        let before = std::mem::replace(&mut self.lock().progress, now.clone());
        let others = now
            .into_iter()
            .filter(|(id, progress)| before.get(id) != Some(progress));
        others.map(|(id, _)| Anew::Message(id)).collect()
    }

    /// Takes in how the files are now that are to come, or that did not. One
    /// that is not among them any more is here, or nobody wants it now.
    fn take_files(&self, files: BTreeMap<MessageId, FileState>) -> Vec<Anew> {
        let before = std::mem::replace(&mut self.lock().files, files.clone());
        let ids: BTreeSet<_> = before.keys().chain(files.keys()).collect();
        let others = ids.into_iter().filter(|id| before.get(id) != files.get(id));
        others.cloned().map(Anew::Message).collect()
    }

    /// How the file of a message is, as far as the archive does not say so.
    /// The message is `sending` when it is one of this account.
    fn whereabouts(&self, record: &MessageRecord, sending: Option<&SendState>) -> Whereabouts {
        if sending == Some(&SendState::Sending) {
            return Whereabouts::Leaves;
        }
        let known = self.lock();
        let peer_gives = sending.is_none() && known.of_chat.is_active;
        Whereabouts::UnlessHere(match known.files.get(&record.id) {
            Some(state) => files::is_now(state.clone()),
            None if peer_gives || has_place(&record.content) => AttachmentState::Remote,
            None => AttachmentState::Gone,
        })
    }

    fn sender(&self, is_own: bool) -> MessageSender {
        let (member_id, name) = match is_own {
            true => (ME, None),
            false => (PEER, self.lock().of_chat.peer_name.clone()),
        };
        MessageSender {
            member_id: member_id.to_owned(),
            name,
            avatar: None,
            role: None,
        }
    }

    /// What the answer to the message `id` shows of it.
    async fn quote(&self, id: &MessageId) -> Result<Quote, UsirError> {
        let message = self.archive.message(&self.id, id).await?;
        let message = message.filter(|message| !message.is_note());
        Ok(Quote {
            message_id: id.to_string(),
            quoted: message.map(|message| {
                let is_own = message.sender == self.me;
                quoted(&message, self.sender(is_own).name, is_own)
            }),
        })
    }
}

impl Timeline for Messages {
    fn archive(&self) -> &dyn Archive {
        &*self.archive
    }

    fn conversation(&self) -> &ConversationId {
        &self.id
    }

    async fn show(&self, record: &MessageRecord) -> Result<Option<Shown>, UsirError> {
        let id = record.id.to_string();
        if record.is_note() {
            let at_ms = record.timestamp.as_millis();
            // A later version may have written one that this one does not
            // know.
            let note = record.note().and_then(line);
            let item = note.map(|note| TimelineItem::Note { id, at_ms, note });
            return Ok(item.map(|item| Shown { item, quotes: None }));
        }
        let is_own = record.sender == self.me;
        let is_logged_in = self.engine.is_some();
        let (paths, sending) = if is_own {
            let status = view::read_status(self.archive(), &self.id, &record.id).await?;
            let kept = status.as_ref().map(|status| status.state);
            let progress = self.lock().progress.get(&record.id).cloned();
            let sending = sending(record.recalled_by().is_some(), kept, progress, is_logged_in);
            (status.map(|status| status.paths).unwrap_or_default(), Some(sending))
        } else {
            let paths = view::read_paths(self.archive(), &self.id, &record.id, false).await?;
            (paths, None)
        };
        let mut content = content(record);
        let shown = vec![(record, &mut content)];
        let whereabouts = |record: &MessageRecord| self.whereabouts(record, sending.as_ref());
        locate(self.archive(), &self.id, shown, whereabouts).await?;
        let mut actions = match is_logged_in {
            true => actions(&content, sending.as_ref(), self.lock().of_chat.may_send),
            false => Vec::new(),
        };
        if self.suspended {
            // The others would say something to somebody.
            actions.retain(|action| *action == MessageAction::Recall);
        }
        let quotes = answered(&record.content);
        let quote = match &quotes {
            Some(quoted) => Some(self.quote(quoted).await?),
            None => None,
        };
        let message = MessageView {
            message_id: id,
            sender: Some(self.sender(is_own)),
            outgoing: is_own,
            sent_at_ms: record.timestamp.as_millis(),
            actions,
            content,
            quote,
            mentions_me: false,
            unproven: unproven(record),
            deleted_by_operator: false,
            sending,
            path: mark(&paths),
        };
        let item = TimelineItem::Message { message };
        Ok(Some(Shown { item, quotes }))
    }

    fn is_unread_at_first(&self, record: &MessageRecord) -> bool {
        record.sender != self.me && view::counts_as_unread(record)
    }

    fn about(&self, change: &ArchiveChange) -> Anew {
        let ArchiveChange::RecordChanged { module, key } = change else {
            return Anew::Nothing;
        };
        let of = Delivery::message_of(key).filter(|_| module == RECORD_MODULE);
        match of {
            Some((chat, message)) if chat == self.id => Anew::Message(message),
            _ => Anew::Nothing,
        }
    }

    fn news(&self) -> BoxStream<'static, Anew> {
        let chats = view::chat(self.archive.clone(), self.clock.clone(), self.id.clone());
        let messages = self.clone();
        let mut news = vec![chats.map(move |chat| messages.take_chat(&chat)).boxed()];
        if let Some(engine) = &self.engine {
            let (messages, progress) = (self.clone(), engine.progress(&self.id));
            news.push(progress.map(move |progress| messages.take_progress(progress)).boxed());
            let (messages, files) = (self.clone(), engine.files(&self.id));
            news.push(files.map(move |files| messages.take_files(files)).boxed());
        }
        // They end with the chat.
        let news = select_all(news).flat_map(iter);
        news.chain(pending().into_stream()).boxed()
    }

    async fn find(&self, message_id: &str) -> Result<Option<MessageRecord>, UsirError> {
        let found = self.archive.message(&self.id, &MessageId::new(message_id)).await?;
        Ok(found.filter(|message| !message.is_note()))
    }

    async fn start(&self) -> Result<Option<HistoryStart>, UsirError> {
        Ok(Some(match view::begins_here(self.archive(), &self.id).await? {
            true => HistoryStart::Beginning,
            false => HistoryStart::Deleted,
        }))
    }
}

fn lock<T>(one: &Mutex<T>) -> MutexGuard<'_, T> {
    one.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The message that one with this content answers.
fn answered(content: &Value) -> Option<MessageId> {
    content[DM_KEY]["reply_to"].as_str().map(MessageId::new)
}

/// A line between the messages as the app shows it; `None` for one that only
/// channels have.
fn line(note: archive::TimelineNote) -> Option<TimelineNote> {
    match note {
        archive::TimelineNote::ChatStarted => Some(TimelineNote::ChatStarted),
        archive::TimelineNote::PeerLeft => Some(TimelineNote::PeerLeft),
        archive::TimelineNote::ServerBlocked => Some(TimelineNote::ServerBlocked),
        archive::TimelineNote::PeerConfirmed => Some(TimelineNote::PeerConfirmed),
        archive::TimelineNote::Members { .. }
        | archive::TimelineNote::Renamed { .. }
        | archive::TimelineNote::Encrypted => None,
    }
}

impl From<OtherAccount> for RoomAccount {
    fn from(account: OtherAccount) -> Self {
        let OtherAccount { user_id, name } = account;
        Self {
            user_id: user_id.into_string(),
            name,
        }
    }
}

impl From<Progress> for SendState {
    fn from(progress: Progress) -> Self {
        match progress {
            Progress::Leaving => Self::Sending,
            Progress::Waits(what) => Self::Waiting { reason: what.into() },
            Progress::AsksForServer => Self::AsksForServer,
            Progress::Sent => Self::Sent,
            Progress::NotReceived => Self::NotReceived,
            Progress::Failed(error) => Self::Failed { error },
        }
    }
}

impl From<WaitsFor> for WaitReason {
    fn from(what: WaitsFor) -> Self {
        match what {
            WaitsFor::Network => Self::Network,
            WaitsFor::MyChoice => Self::MyChoice,
            WaitsFor::PeerChoice => Self::PeerChoice,
            WaitsFor::BothChoices => Self::BothChoices,
            WaitsFor::PeerChoiceUnknown => Self::PeerChoiceUnknown,
            WaitsFor::PeerIdentity => Self::PeerIdentity,
            WaitsFor::LargeFile => Self::LargeFile,
            WaitsFor::PeerToAsk => Self::PeerDownload,
            WaitsFor::FromBackup => Self::FromBackup,
        }
    }
}

#[cfg(test)]
mod tests;
