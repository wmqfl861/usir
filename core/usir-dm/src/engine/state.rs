// SPDX-License-Identifier: AGPL-3.0-only

//! The engine's state: how it is kept in the archive, and how the steps it
//! owes the network start and end.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::FutureExt;
use futures::channel::{mpsc, oneshot};
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use usir_types::archive::Mutation;
use usir_types::content::files_of;
use usir_types::error::codes::NOT_FOUND;
use usir_types::identity::IdentityCheck;
use usir_types::lifecycle::LifecycleState;
use usir_types::matrix::{Session, codes as matrix_codes};
use usir_types::{
    Clock, ConversationId, DeviceId, ErrorKind, EventId, MessageId, NetworkState, Result, RoomId, Timestamp, UserId,
    UsirError,
};

use super::channels::{Connection, Happened};
use super::clock::{Lead, Reading};
use super::fetching::{Fetch, Look};
use super::files::{FileState, Key, Turn, Want};
use super::found::{FoundRoom, RecordKey, ThisDevice};
use super::ignoring::IgnoreList;
use super::incoming::{Declined, Invite, Waiting};
use super::jobs::{Done, Finding, Outcome, Remote, is_refusal, may_have_arrived};
use super::messages::{Later, Phones, Settings, Stranger};
use super::moving::Moving;
use super::peers::Known;
use super::progress::{Follower, MessageProgress};
use super::rooms::Leaving;
use super::route::Asks;
use super::slow::Way;
use super::taking::News;
use super::tasks::{Failed, Run, Task, Tasks};
use super::{Block, Deps, Job, Registered, Reply};
use crate::chat::{Chat, ChatState, Watch};
use crate::codes;
use crate::delivery::{Delivery, RECORD_MODULE, ServerUse};
use crate::events::{PolicyMessage, Request};

/// How long after a failure to save the engine tries again.
const SAVE_AGAIN: Duration = Duration::from_secs(5);
/// How often a waiting request looks for a new phone of the peer. This phone
/// shares no room with the peer yet, so nothing tells it.
const LOOK_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
/// How often a task that was given up is tried once more, such as finding out
/// the account's record key, which may not have come to this phone yet.
const ONCE_MORE: Duration = Duration::from_secs(60 * 60);

/// Something that the archive keeps as a record of the module.
pub(crate) trait Entry: Serialize + for<'de> Deserialize<'de> {
    /// How the keys of these records begin.
    const PREFIX: &'static str;

    /// The rest of the key.
    fn suffix(&self) -> String;

    /// The value.
    fn to_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("the record serializes")
    }

    /// Reads a value; `None` for one that a later version of the app wrote.
    fn from_bytes(value: &[u8]) -> Option<Self> {
        serde_json::from_slice(value).ok()
    }
}

impl Entry for Invite {
    const PREFIX: &'static str = "invite/";

    fn suffix(&self) -> String {
        self.room_id.to_string()
    }
}

impl Entry for Waiting {
    const PREFIX: &'static str = "request/";

    fn suffix(&self) -> String {
        format!("{}/{}", self.room_id, self.sender)
    }
}

impl Entry for Leaving {
    const PREFIX: &'static str = "leaving/";

    fn suffix(&self) -> String {
        self.room_id.to_string()
    }
}

impl Entry for Block {
    const PREFIX: &'static str = "block/";

    fn suffix(&self) -> String {
        self.user.to_string()
    }
}

impl Entry for Declined {
    const PREFIX: &'static str = "declined/";

    fn suffix(&self) -> String {
        self.user.to_string()
    }
}

impl Entry for Known {
    const PREFIX: &'static str = "known/";

    fn suffix(&self) -> String {
        self.user.to_string()
    }
}

impl Entry for Later {
    const PREFIX: &'static str = "later/";

    fn suffix(&self) -> String {
        format!("{}/{}", self.chat, self.event)
    }
}

/// Something the archive keeps.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kept {
    Chat(ConversationId),
    Invite(RoomId),
    Request(RoomId, UserId),
    Leaving(RoomId),
    Block(UserId),
    Declined(UserId),
    Known(UserId),
    Later(ConversationId, EventId),
    Want(ConversationId, MessageId),
    /// This event shows the files of the message that the server has.
    Shown(ConversationId, MessageId, EventId),
    /// The peer has the files of this message, which were noted until then.
    Given(ConversationId, MessageId),
    Found(RoomId),
    /// [`ThisDevice`].
    Device,
    RecordKey,
    Lead,
}

/// The answer to a call, given once what it did is saved.
pub(super) enum Answer {
    Chat(Reply<ConversationId>, Result<ConversationId>),
    Unit(Reply<()>, Result<()>),
}

/// Futures that the runner takes over.
///
/// The state is shared between threads while the runner waits for the
/// archive, which a future does not allow and a lock around it does. Whoever
/// puts something in or takes it out has the state for itself, so nobody ever
/// waits for the lock.
pub(super) struct Steps<T>(Mutex<Vec<BoxFuture<'static, T>>>);

impl<T> Steps<T> {
    fn new() -> Self {
        Self(Mutex::default())
    }

    pub fn push(&mut self, step: impl Future<Output = T> + Send + 'static) {
        self.all().push(step.boxed());
    }

    pub fn take(&mut self) -> Vec<BoxFuture<'static, T>> {
        std::mem::take(self.all())
    }

    fn all(&mut self) -> &mut Vec<BoxFuture<'static, T>> {
        self.0.get_mut().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The engine's state. Handlers change it and note what to save;
/// [`Core::settle`] then writes that in one transaction and answers the
/// calls.
pub(super) struct Core {
    pub deps: Deps,
    pub me: UserId,
    /// This phone, as one of the account's devices.
    pub device: DeviceId,
    pub chats: BTreeMap<ConversationId, Chat>,
    pub invites: BTreeMap<RoomId, Invite>,
    /// The rooms of the chats, the invitations and those to leave that this
    /// device does not know, as on a new phone before its first sync.
    pub unknown_rooms: BTreeSet<RoomId>,
    pub requests: BTreeMap<(RoomId, UserId), Waiting>,
    /// The accounts whose requests this phone declined by itself lately.
    pub declined: BTreeMap<UserId, Declined>,
    pub leaving: BTreeMap<RoomId, Leaving>,
    pub blocks: BTreeMap<UserId, Block>,
    /// The accounts whose identity the user goes by without a chat.
    pub known: BTreeMap<UserId, Known>,
    /// Accounts in the middle of changing their identity, and since when
    /// this phone sees that.
    pub updating: BTreeMap<UserId, Timestamp>,
    /// Chats that need their key rule set. The gateway takes none for a
    /// room that it does not know yet.
    pub rules_due: BTreeSet<ConversationId>,
    pub tasks: Tasks,
    /// The deliveries of the chats that are or were active.
    pub lines: BTreeMap<ConversationId, Delivery>,
    /// What the deliveries changed and the archive does not have yet, in
    /// order.
    pub writes: BTreeMap<ConversationId, Vec<Mutation>>,
    /// The devices of the peers, as this phone last asked for them.
    pub phones: BTreeMap<UserId, Phones>,
    /// Messages on the server that wait for something.
    pub later: BTreeMap<(ConversationId, EventId), Later>,
    /// Devices of the peers that sent receipts or settings and that this
    /// phone cannot place.
    pub strangers: BTreeMap<UserId, Vec<Stranger>>,
    /// How many syncs are over since the engine started.
    pub syncs: u64,
    /// How long the phone had been running when the last one was.
    pub heard: Option<Duration>,
    /// Those who wait until the archive has everything that the syncs which
    /// are over brought.
    pub synced: Vec<oneshot::Sender<()>>,
    /// The rooms that the sync brings from their beginning on, and those that
    /// it has a peer record of.
    pub brought: BTreeSet<RoomId>,
    pub recorded: BTreeSet<RoomId>,
    pub settings: Settings,
    /// The settings have to be read, again if they were.
    pub settings_due: bool,
    /// Calls that wait for a new chat, by peer.
    pub opening: BTreeMap<UserId, Vec<Reply<ConversationId>>>,
    /// New chats that the user started and the archive does not have yet.
    pub started: BTreeSet<ConversationId>,
    /// Calls that wait for joining the room of an accepted request.
    pub accepting: BTreeMap<ConversationId, Vec<Reply<()>>>,
    pub unsaved: BTreeSet<Kept>,
    pub answers: Vec<Answer>,
    /// Steps of calls, which no task stands for.
    pub jobs: Steps<Done>,
    /// Who follows the messages of which chat.
    pub followers: Vec<Follower<Vec<MessageProgress>>>,
    /// And who the files that are to come.
    pub file_followers: Vec<Follower<BTreeMap<MessageId, FileState>>>,
    /// The messages of which something is not here that is to come.
    pub wants: BTreeMap<Key, Want>,
    /// The messages whose files are coming from the server.
    pub fetches: BTreeMap<Key, Fetch>,
    /// How many attempts to have a file come from there there were.
    pub fetched: u64,
    /// Who waits for the image that a list shows for a message.
    pub looks: Vec<Look>,
    /// Who asks how a file would go to the peer of a chat.
    pub asks: Vec<Asks>,
    /// How much of the files has gone over the channels.
    pub moving: Moving,
    /// Where what carries the files says what happens to them.
    pub news: mpsc::UnboundedSender<News>,
    /// The clock as it was when the engine looked last.
    pub reading: Reading,
    /// Which channel writes the files of a chat.
    pub turns: BTreeMap<ConversationId, Turn>,
    pub connections: BTreeMap<ConversationId, Connection>,
    /// How many attempts to set up a channel there were.
    pub attempts: u64,
    /// Steps of channels that do not wait for the archive.
    pub loose_ends: Steps<Option<Happened>>,
    /// The chats that the user has open, and how often.
    pub on_screen: BTreeMap<ConversationId, usize>,
    /// The app is open.
    pub foreground: bool,
    pub network: NetworkState,
    /// Rooms that may be chats of the user which this phone does not have.
    pub found: BTreeMap<RoomId, FoundRoom>,
    /// The first sync of this device is not over, so this phone does not know
    /// yet which rooms the account is in.
    pub awaits_first_sync: bool,
    /// What the server has of whom the user blocks.
    pub ignoring: IgnoreList,
    /// The first sync has shown whether the server's push rule for nudges is
    /// as the user wants it.
    pub saw_nudge_rule: bool,
    /// The record key that the peer records are sealed with, as far as this
    /// phone knows.
    pub record_key: Option<RecordKey>,
    /// By how much the clock was ahead when the server last said the time.
    pub lead: Lead,
    /// This phone has the account's record key, or found that there is none.
    pub reads_records: bool,
    /// How often this account has replaced its key, as far as there is a
    /// notice of that for the peers.
    pub rotations: u32,
}

impl Core {
    pub fn new(deps: Deps, session: Session, news: mpsc::UnboundedSender<News>, moving: Moving) -> Self {
        Self {
            connections: BTreeMap::new(),
            attempts: 0,
            loose_ends: Steps::new(),
            on_screen: BTreeMap::new(),
            foreground: deps.lifecycle.current() == LifecycleState::Foreground,
            network: deps.connectivity.current(),
            reading: Reading::of(&*deps.clock),
            deps,
            me: session.user_id,
            device: session.device_id,
            chats: BTreeMap::new(),
            invites: BTreeMap::new(),
            unknown_rooms: BTreeSet::new(),
            requests: BTreeMap::new(),
            declined: BTreeMap::new(),
            leaving: BTreeMap::new(),
            blocks: BTreeMap::new(),
            known: BTreeMap::new(),
            updating: BTreeMap::new(),
            rules_due: BTreeSet::new(),
            tasks: Tasks::default(),
            lines: BTreeMap::new(),
            writes: BTreeMap::new(),
            phones: BTreeMap::new(),
            later: BTreeMap::new(),
            strangers: BTreeMap::new(),
            syncs: 0,
            heard: None,
            synced: Vec::new(),
            brought: BTreeSet::new(),
            recorded: BTreeSet::new(),
            settings: Settings::default(),
            settings_due: true,
            opening: BTreeMap::new(),
            started: BTreeSet::new(),
            accepting: BTreeMap::new(),
            unsaved: BTreeSet::new(),
            answers: Vec::new(),
            jobs: Steps::new(),
            followers: Vec::new(),
            file_followers: Vec::new(),
            wants: BTreeMap::new(),
            fetches: BTreeMap::new(),
            fetched: 0,
            looks: Vec::new(),
            asks: Vec::new(),
            moving,
            news,
            turns: BTreeMap::new(),
            found: BTreeMap::new(),
            awaits_first_sync: true,
            ignoring: IgnoreList::default(),
            saw_nudge_rule: false,
            record_key: None,
            lead: Lead::default(),
            reads_records: false,
            rotations: 0,
        }
    }

    pub fn clock(&self) -> Arc<dyn Clock> {
        self.deps.clock.clone()
    }

    // --- The archive -------------------------------------------------------

    /// Reads everything back and takes up what was under way.
    pub async fn load(&mut self) -> Result<()> {
        let conversations = self.deps.archive.conversations().await?;
        for record in &conversations {
            if let Some(chat) = Chat::from_record(record) {
                self.chats.insert(chat.id(), chat);
            }
        }
        for invite in self.read::<Invite>().await? {
            self.invites.insert(invite.room_id.clone(), invite);
        }
        for waiting in self.read::<Waiting>().await? {
            self.requests.insert(waiting.key(), waiting);
        }
        for declined in self.read::<Declined>().await? {
            self.declined.insert(declined.user.clone(), declined);
        }
        for leaving in self.read::<Leaving>().await? {
            self.leaving.insert(leaving.room_id.clone(), leaving);
        }
        for block in self.read::<Block>().await? {
            self.blocks.insert(block.user.clone(), block);
        }
        for known in self.read::<Known>().await? {
            self.known.insert(known.user.clone(), known);
        }
        self.record_key = self.read::<RecordKey>().await?.pop();
        self.lead = self.read::<Lead>().await?.pop().unwrap_or_default();
        self.cap_times();
        self.fit_together();
        for chat in self.chats.values() {
            if let Some(since) = chat.updating {
                let first = self.updating.entry(chat.peer.clone()).or_insert(since);
                *first = since.min(*first);
            }
        }
        for later in self.read::<Later>().await? {
            self.later.insert(later.key(), later);
        }
        self.read_settings().await?;
        self.load_found(&conversations).await?;
        self.compare_ignore_list().await;
        self.count_rotations().await;

        self.load_lines(&conversations).await?;
        self.load_files().await?;
        for id in self.chats.keys().cloned().collect::<Vec<_>>() {
            // Keys may have come while nobody listened.
            self.look_back(&id);
            self.take_up_later(&id);
            self.rules_due.insert(id.clone());
            self.refresh(&id).await;
            self.request_from_here(&id);
            self.resume(&id);
        }
        // The app may have ended before the engine heard of a check.
        for peer in self.peers() {
            self.recall(&peer).await;
        }
        for room in self.invites.keys().cloned().collect::<Vec<_>>() {
            self.look_for(&room).await;
            self.match_halves(&room).await;
        }
        let now = self.now();
        for room in self.leaving.keys().cloned().collect::<Vec<_>>() {
            self.look_for(&room).await;
            self.tasks.schedule(Task::Leave(room), now);
        }
        Ok(())
    }

    pub async fn read<T: Entry>(&self) -> Result<Vec<T>> {
        let records = self.deps.archive.records(RECORD_MODULE, T::PREFIX).await?;
        // What a later version of the app wrote is left for that version.
        Ok(records
            .into_iter()
            .filter_map(|(_, value)| T::from_bytes(&value))
            .collect())
    }

    /// Whether the archive has everything.
    pub fn is_saved(&self) -> bool {
        self.unsaved.is_empty() && self.writes.is_empty()
    }

    /// Writes what changed, in one transaction. What could not be written
    /// stays noted for the next time.
    pub async fn save(&mut self) -> Result<()> {
        if self.is_saved() {
            return Ok(());
        }
        let mut mutations = Vec::new();
        for kept in &self.unsaved {
            match kept {
                Kept::Chat(id) => match self.chats.get(id) {
                    Some(chat) => mutations.push(Mutation::PutConversation(chat.to_record())),
                    None => {
                        mutations.push(Mutation::DeleteConversation(id.clone()));
                        mutations.extend(self.forget_delivery(id).await?);
                    }
                },
                Kept::Invite(room) => mutations.push(record(room, self.invites.get(room))),
                Kept::Request(room, sender) => {
                    let key = (room.clone(), sender.clone());
                    let name = format!("{room}/{sender}");
                    mutations.push(record(&name, self.requests.get(&key)));
                }
                Kept::Leaving(room) => mutations.push(record(room, self.leaving.get(room))),
                Kept::Block(user) => mutations.push(record(user, self.blocks.get(user))),
                Kept::Declined(user) => mutations.push(record(user, self.declined.get(user))),
                Kept::Known(user) => mutations.push(record(user, self.known.get(user))),
                Kept::Later(id, event) => {
                    let key = (id.clone(), event.clone());
                    let name = format!("{id}/{event}");
                    mutations.push(record(&name, self.later.get(&key)));
                }
                Kept::Want(id, message) => {
                    let key = (id.clone(), message.clone());
                    let name = format!("{id}/{message}");
                    mutations.push(record(&name, self.wants.get(&key).filter(|want| want.is_open())));
                    mutations.extend(self.note_coming(&key).await?);
                }
                Kept::Shown(id, message, event) => mutations.extend(self.note_shown(id, message, event).await?),
                Kept::Given(id, message) => mutations.extend(self.note_given(id, message).await?),
                Kept::Found(room) => mutations.push(record(room, self.found.get(room))),
                Kept::Device => {
                    let this = ThisDevice {
                        device: self.device.clone(),
                        has_synced: !self.awaits_first_sync,
                        ignoring: self.ignoring.clone(),
                    };
                    mutations.push(record("", Some(&this)));
                }
                Kept::RecordKey => mutations.push(record("", self.record_key.as_ref())),
                Kept::Lead => mutations.push(record("", Some(&self.lead))),
            }
        }
        // A chat has to be there before its messages.
        mutations.extend(self.writes.values().flatten().cloned());
        self.deps.archive.commit(mutations).await?;
        self.unsaved.clear();
        self.writes.clear();
        Ok(())
    }

    /// Removes what the delivery of a deleted chat kept.
    async fn forget_delivery(&self, id: &ConversationId) -> Result<Vec<Mutation>> {
        let mut keys = vec![Delivery::record_key(id)];
        for prefix in [Delivery::outgoing_prefix(id), format!("in/{id}/")] {
            let records = self.deps.archive.records(RECORD_MODULE, &prefix).await?;
            keys.extend(records.into_iter().map(|(key, _)| key));
        }
        Ok(keys
            .into_iter()
            .map(|key| Mutation::SetRecord {
                module: RECORD_MODULE.to_owned(),
                key,
                value: None,
            })
            .collect())
    }

    /// Saves what changed, sets the key rules that follow from it, then
    /// answers the calls: with the failure when it could not be saved.
    pub async fn settle(&mut self) {
        self.drop_old_requests();
        self.drop_old_later();
        let saved = self.bring_up_to_date().await;
        match &saved {
            Ok(()) => {
                self.set_rules().await;
                // What that changed can wait when it cannot be saved now.
                drop(self.bring_up_to_date().await);
                for synced in self.synced.drain(..) {
                    // Nobody has to wait for it.
                    let _ = synced.send(());
                }
            }
            Err(error) => self.stop_accepting(error),
        }
        self.show_progress();
        self.show_looks();
        self.show_routes();
        for answer in std::mem::take(&mut self.answers) {
            // Nobody waits any more when the caller gave up.
            match answer {
                Answer::Chat(reply, result) => drop(reply.send(saved.clone().and(result))),
                Answer::Unit(reply, result) => drop(reply.send(saved.clone().and(result))),
            }
        }
    }

    /// Reads the settings when they are due, and saves what changed with what
    /// follows from it.
    async fn bring_up_to_date(&mut self) -> Result<()> {
        let ready = if self.settings_due {
            self.read_settings().await
        } else {
            Ok(())
        };
        self.align();
        let saved = match ready {
            Ok(()) => self.save().await,
            Err(error) => Err(error),
        };
        let started = std::mem::take(&mut self.started);
        if saved.is_err() {
            // The user hears that the chat did not start, so it does not
            // start later either.
            for id in started {
                self.leave(&id);
            }
        }
        saved
    }

    // --- Steps on the network ----------------------------------------------

    pub fn remote(&self) -> Remote {
        Remote {
            matrix: self.deps.matrix.clone(),
            identity: self.deps.identity.clone(),
            signaling: self.deps.signaling.clone(),
            push_rules: self.deps.push_rules.clone(),
            uploads: self.deps.uploads.clone(),
        }
    }

    /// When the engine has something to do again without being asked.
    pub fn next_due(&self) -> Option<Timestamp> {
        if !self.is_saved() || self.settings_due {
            return Some(self.now().saturating_add(SAVE_AGAIN));
        }
        let others = [self.tasks.next_due(), self.requests_until(), self.next_channel_due()];
        [self.next_expiry()].into_iter().chain(others).flatten().min()
    }

    /// The steps to begin now. Tasks wait until everything is saved: the
    /// archive knows a decision before the network does.
    pub async fn start_jobs(&mut self) -> Vec<Job> {
        let mut jobs = self.jobs.take();
        while self.is_saved()
            && let Some(mut run) = self.tasks.start_next(self.now())
        {
            match self.take_up(&mut run).await {
                Ok(Some(step)) => jobs.push(step.map(move |outcome| Done::Task(run, outcome)).boxed()),
                Ok(None) => {}
                Err(error) => drop(self.tasks.failed(&run, &error, self.now())),
            }
        }
        jobs
    }

    /// Gives what `run` does; `None` when there is nothing to do for it now.
    async fn take_up(&mut self, run: &mut Run) -> Result<Option<BoxFuture<'static, Outcome<Finding>>>> {
        if !self.goes_with_files(run).await? {
            return Ok(None);
        }
        let Some(step) = self.step(&run.task) else {
            // What it was for is gone.
            self.tasks.cancel(&run.task);
            return Ok(None);
        };
        self.post_begins(run).await?;
        Ok(Some(self.tasks.follow(run, step)))
    }

    /// Whether the server has the files of the message that goes there with
    /// `run`, if it is for one. When it has not, `run` is over: they go there
    /// again, and the message after that.
    async fn goes_with_files(&mut self, run: &Run) -> Result<bool> {
        let Task::Post(id) = &run.task else {
            return Ok(true);
        };
        if self.has_its_files_there(id).await? {
            return Ok(true);
        }
        self.tasks.cancel(&run.task);
        self.schedule_due(id);
        // What cannot be saved now is tried again soon.
        drop(self.save().await);
        Ok(false)
    }

    /// Notes in the archive that the server may have a message from now on:
    /// when the app ends before the answer comes, nobody can tell any more.
    async fn post_begins(&mut self, run: &mut Run) -> Result<()> {
        let (id, attempt) = match &run.task {
            Task::Post(id) => (id, self.lines[id].posting().map(|post| post.attempt)),
            Task::SendRecall(id) => (id, self.lines[id].recalling().map(|recall| recall.attempt)),
            _ => return Ok(()),
        };
        run.attempt = attempt;
        let Some(attempt) = attempt else {
            return Ok(());
        };
        self.deliver(id, |line, _| line.post_begins(attempt));
        let saved = self.save().await;
        if saved.is_err() {
            self.deliver(id, |line, _| line.post_failed(attempt, false));
        }
        self.show_progress();
        saved
    }

    /// What the task does; `None` when there is nothing to do for it now.
    fn step(&self, task: &Task) -> Option<BoxFuture<'static, Outcome<Finding>>> {
        let remote = self.remote();
        Some(match task {
            Task::SendRequest(id) => {
                // What a request said that this phone only found on the
                // server, nobody can say again.
                let is_known = |chat: &&Chat| chat.state == ChatState::Requested && !chat.is_found;
                let chat = self.chats.get(id).filter(is_known)?;
                // The user may have withdrawn it on another phone: the first
                // sync says so.
                let is_unknown = self.unknown_rooms.contains(&chat.room_id);
                if self.deps.suspended || self.blocks.contains_key(&chat.peer) || is_unknown {
                    return None;
                }
                let sent = chat.request.as_ref()?;
                let request = Request {
                    room_id: chat.room_id.clone(),
                    note: sent.note.clone(),
                    source: sent.source.clone(),
                    policy: Some(chat.policy.clone()),
                };
                let registered = chat.master_key()?.clone();
                remote
                    .send_request(request, chat.peer.clone(), registered, chat.requested.clone())
                    .boxed()
            }
            Task::CheckRequest(room, sender) => {
                // The rest of the first sync may show that the user knew the
                // sender. Its end has the request checked.
                if self.awaits_first_sync {
                    return None;
                }
                let waiting = self.requests.get(&(room.clone(), sender.clone()))?;
                remote.check_requester(waiting.clone(), self.me.clone()).boxed()
            }
            Task::Accept(id) => {
                let may = !self.deps.suspended;
                let chat = self.chats.get(id).filter(|chat| may && chat.accepted)?;
                let registered = chat.master_key().cloned().map_or(Registered::Lost, Registered::Key);
                let overdue = self.is_overdue(&chat.peer);
                remote
                    .accept(chat.room_id.clone(), chat.peer.clone(), registered, overdue)
                    .boxed()
            }
            Task::Rejoin(id) => self.step_back_in(id)?,
            Task::CheckPeer(peer) => {
                self.with_peer(peer).first()?;
                if self.blocks.contains_key(peer) {
                    return None;
                }
                remote.check_peer(peer.clone()).boxed()
            }
            Task::WriteRecord(id) => {
                let is_due = |chat: &&Chat| chat.record_due && !chat.record_unread;
                let chat = self.chats.get(id).filter(is_due)?;
                let (registration, record) = (chat.registration.clone()?, chat.peer_record()?);
                remote
                    .write_record(chat.room_id.clone(), registration, record, chat.reseal)
                    .boxed()
            }
            Task::ReadRecord(id) => {
                let chat = self.chats.get(id).filter(|chat| chat.waits_for_record())?;
                remote.read_record(chat.room_id.clone()).boxed()
            }
            Task::FindRecordKey => remote.find_record_key().boxed(),
            Task::LookInto(room) => {
                self.found.get(room)?;
                remote.look_into(room.clone(), self.me.clone()).boxed()
            }
            Task::Leave(room) => {
                // Before the first sync of a device its gateway takes every
                // room for one that the account is not in.
                let known = !self.unknown_rooms.contains(room);
                let leaving = self.leaving.get(room).filter(|_| known)?;
                // The server lets nobody take an invitation back whose account
                // is suspended. Without this one the peer would be left with it.
                let waits = self.deps.suspended && leaving.invited.is_some();
                if waits || leaving.unanswered.is_some() {
                    return None;
                }
                if let Some(server) = leaving.way_back.clone() {
                    return Some(remote.come_back_to_leave(room.clone(), self.me.clone(), server).boxed());
                }
                let first = leaving.taken_back.as_ref();
                if let Some(step) = first.and_then(|taken_back| taken_back.step(remote.clone(), room)) {
                    return Some(step);
                }
                remote.leave(room.clone(), leaving.invited.clone()).boxed()
            }
            Task::FindPhones(peer) => {
                if !self.looks_for(peer) {
                    return None;
                }
                let registered = self.registered(peer)?.master_key;
                remote.find_phones(peer.clone(), registered).boxed()
            }
            Task::Upload(id, message) => remote.upload(id.clone(), message.clone()).boxed(),
            Task::Post(id) => {
                let line = self.lines.get(id)?;
                let post = line.posting()?;
                let may = line.server_use() <= self.server_use(id);
                let chat = self.chats.get(id).filter(|_| may)?;
                remote.post(chat.room_id.clone(), post).boxed()
            }
            Task::SendRecall(id) => {
                let recall = self.lines.get(id)?.recalling()?;
                let may = self.server_use(id) >= ServerUse::Recalls;
                let chat = self.chats.get(id).filter(|_| may)?;
                let (_, phone) = self.phone(id)?;
                let registered = chat.master_key()?.clone();
                remote.send_recall(phone.clone(), registered, recall.content).boxed()
            }
            Task::Redact(id) => {
                let copy = self.lines.get(id)?.owed_redaction()?;
                let chat = self.chats.get(id)?;
                // A device that does not know the room yet takes the message
                // for one that is gone.
                if self.unknown_rooms.contains(&chat.room_id) || chat.room_lost.is_some() {
                    return None;
                }
                remote
                    .redact(chat.room_id.clone(), copy.clone(), self.me_if_way_back(id))
                    .boxed()
            }
            Task::SendReceipt(id) => {
                let receipt = self.due_receipt(id)?;
                let chat = self.chats.get(id)?;
                let (_, phone) = self.phone(id)?;
                let registered = chat.master_key()?.clone();
                remote.send_receipt(phone.clone(), registered, receipt).boxed()
            }
            Task::SendPolicy(id) => {
                let chat = self.chats.get(id).filter(|chat| self.talks_in(chat))?;
                let asks = chat.state == ChatState::Active && chat.peer_policy.is_none();
                if !asks && !self.tells_settings(id) {
                    return None;
                }
                let (key, phone) = self.phone(id)?;
                let message = PolicyMessage {
                    room_id: chat.room_id.clone(),
                    policy: chat.policy.clone(),
                    have: chat.peer_policy.as_ref().map(|policy| policy.clock),
                };
                let registered = chat.master_key()?.clone();
                let phone = (key.clone(), phone.clone());
                remote.send_policy(phone, registered, message).boxed()
            }
            Task::SendWatch(id) => {
                let (key, phone) = self.sends_watch(id)?;
                let chat = &self.chats[id];
                let (registered, room) = (chat.master_key()?.clone(), chat.room_id.clone());
                remote
                    .send_watch((key.clone(), phone.clone()), registered, room)
                    .boxed()
            }
            Task::SendOnline(id) => {
                let (watcher, phone) = self.answers_watch(id)?;
                let chat = &self.chats[id];
                let (registered, room) = (chat.master_key()?.clone(), chat.room_id.clone());
                remote
                    .send_online(watcher.clone(), phone.clone(), registered, room)
                    .boxed()
            }
            Task::SendRotation(peer) => {
                let mut chats = self.with_peer(peer).into_iter().map(|id| &self.chats[&id]);
                let registered = chats.find(|chat| self.owes_rotation(chat))?.master_key()?.clone();
                remote.send_rotation(peer.clone(), registered).boxed()
            }
            Task::FillGap(id, gap) => {
                let gap = self.next_gap(id).filter(|next| *next == gap)?;
                remote.fill_gap(self.chats[id].room_id.clone(), gap.clone()).boxed()
            }
            Task::Fetch(id, event) => {
                self.later.get(&(id.clone(), event.clone()))?;
                let chat = self.chats.get(id).filter(|chat| chat.state != ChatState::Incoming)?;
                remote.fetch(chat.room_id.clone(), event.clone()).boxed()
            }
            Task::KeepNudgeRule => remote.keep_nudge_rule(self.settings.nudges).boxed(),
            Task::KeepIgnoreList => remote.keep_ignore_list(self.due_ignore_list()?).boxed(),
        })
    }

    pub async fn on_done(&mut self, done: Done) {
        let check = match &done {
            Done::Opened(_, outcome) => &outcome.check,
            Done::Task(_, outcome) | Done::Chosen(_, _, outcome, _) => &outcome.check,
            Done::Nudged(..) | Done::Downloaded(..) => &None,
        };
        if let Some(check) = check {
            self.checked(&check.user_id).await;
        }
        match done {
            Done::Opened(start, outcome) => self.opened(start, outcome).await,
            Done::Nudged(nudge, result) => self.nudged(nudge, result),
            Done::Downloaded(which, number, result) => self.on_downloaded(which, number, result).await,
            Done::Chosen(id, peer, outcome, reply) => self.chosen(id, peer, outcome, reply).await,
            Done::Task(run, Outcome { check, result }) => match result {
                Ok(Finding::Page(page)) => self.on_page(&run, page).await,
                Ok(Finding::Message(event)) if self.is_sealed(&event).await => {
                    self.on_failure(&run, &sealed()).await;
                }
                Ok(finding) if self.tasks.done(&run) => {
                    self.on_finding(&run, finding, check).await;
                }
                Ok(finding) => self.on_late_finding(finding),
                Err(error) => self.on_failure(&run, &error).await,
            },
        }
    }

    async fn on_finding(&mut self, run: &Run, finding: Finding, check: Option<IdentityCheck>) {
        match (&run.task, finding) {
            (Task::SendRequest(id), Finding::Request { sent, policy }) => {
                if let Some((phone, clock)) = sent.first().cloned().zip(policy) {
                    self.told_settings(id, phone, clock);
                }
                if let Some(chat) = self.chats.get_mut(id) {
                    chat.requested.extend(sent);
                }
                self.looked(id);
            }
            (Task::CheckRequest(..), Finding::Requester { request, member }) => {
                if let Some(check) = check {
                    self.requested(*request, member, &check).await;
                }
            }
            (Task::Accept(id), Finding::Joined(_)) => self.joined(id),
            (Task::Rejoin(id), Finding::Room(room)) => self.looked_for_room(id, room),
            // What the check found is all it was for.
            (Task::CheckPeer(_), Finding::Peer) => {}
            (Task::WriteRecord(id), Finding::Record(registration, kid)) => {
                self.record_written(id, &registration, &kid);
            }
            (Task::ReadRecord(id), Finding::OnServer(record)) => self.on_record(id, record).await,
            (Task::FindRecordKey, Finding::RecordKey(kid)) => self.on_record_key(kid),
            (Task::LookInto(room), Finding::Chat(chat)) => {
                self.looked_into(room, chat.map(|chat| *chat)).await;
            }
            (Task::Leave(room), Finding::Left) => {
                self.leaving.remove(room);
                self.unsaved.insert(Kept::Leaving(room.clone()));
            }
            (Task::Leave(room), Finding::Room(_) | Finding::Recalled | Finding::Redacted(_)) => {
                self.go_on_leaving(room);
            }
            (Task::FindPhones(peer), Finding::Phones(phones)) => self.found_phones(peer, phones).await,
            (Task::Upload(id, message), Finding::Uploaded(content)) => {
                let bytes = files_of(&content).iter().map(|file| file.size).sum();
                self.has_gone_beside(id, message, Way::Leaves, bytes);
                self.deliver(id, |line, _| line.uploaded(message, &content));
            }
            (Task::Post(id), Finding::Posted { message, event }) => {
                let begun = |attempt: &u64| self.lines.get(id).is_some_and(|line| line.has_begun(*attempt));
                match run.attempt.filter(begun) {
                    Some(attempt) => self.on_posted(id, attempt, message, event),
                    // The user took it back meanwhile, for example.
                    None => self.on_copy(id, &message, &event).await,
                }
            }
            (Task::SendRecall(id), Finding::Recalled) => {
                if let Some(attempt) = run.attempt {
                    self.deliver(id, |line, now| line.recall_sent(attempt, now.on_server()));
                }
            }
            (Task::Redact(id), Finding::Redacted(copy)) => self.deliver(id, |line, _| line.redacted(&copy)),
            (Task::SendReceipt(id), Finding::Receipt(receipt)) => {
                self.deliver(id, |line, _| line.receipt_sent(&receipt));
            }
            (Task::SendPolicy(id), Finding::Policy(phone, clock)) => self.told_settings(id, phone, clock),
            (Task::SendWatch(id), Finding::Watched(phone)) => {
                let (from, at) = (self.device.clone(), self.now());
                self.set_watch(id, Some(Watch { from, phone, at }));
            }
            (Task::SendOnline(id), Finding::Online(watcher)) => {
                // It may have asked again since.
                let waiting = self.chats.get_mut(id).and_then(|chat| chat.watcher.as_mut());
                if let Some(waiting) = waiting.filter(|waiting| **waiting == watcher) {
                    waiting.answered = true;
                }
            }
            (Task::SendRotation(peer), Finding::Rotation(rotations)) => self.told_rotation(peer, rotations),
            (Task::Fetch(..), Finding::Message(event)) => self.on_message(&event).await,
            (Task::KeepNudgeRule, Finding::NudgeRule) => {}
            (Task::KeepIgnoreList, Finding::IgnoreList(list)) => self.on_ignore_list(&list),
            _ => debug_assert!(false, "every task has its own finding"),
        }
    }

    /// A step of a task that was cancelled meanwhile went through.
    fn on_late_finding(&mut self, finding: Finding) {
        // The user deleted the chat while this account joined its room, and
        // the server may have heard of leaving first.
        if let Finding::Joined(room) = finding
            && !self.chats.contains_key(&Chat::id_of(&room))
        {
            self.leave_room(room, None);
        }
    }

    async fn on_failure(&mut self, run: &Run, error: &UsirError) {
        if error.is_suspended() && !self.deps.suspended {
            (self.deps.on_suspended)();
        }
        let now = self.now();
        let failed = self.tasks.failed(run, error, now);
        // Without a network nobody noticed that it was tried.
        let unnoticed = error.kind == ErrorKind::Network && !self.network.is_online();
        match (&run.task, failed) {
            (_, Failed::Cancelled) => {}
            (Task::CheckRequest(room, sender), _) if !unnoticed => {
                self.tasks.cancel(&run.task);
                self.not_checked(room, sender, error.retry_after_ms);
            }
            // The user did not ask for this account: one try has to do.
            (Task::CheckPeer(peer), Failed::Again) if !unnoticed && !self.listens_to(peer) => {
                self.tasks.cancel(&run.task);
            }
            // The server has let go of it; what the peer gets no receipt for
            // it sends again.
            (Task::Fetch(id, event), failed) => {
                if failed == Failed::GivenUp || error.kind == ErrorKind::NotFound {
                    self.forget_later(id, event);
                }
            }
            (Task::FillGap(id, gap), failed) if failed == Failed::GivenUp || error.kind == ErrorKind::NotFound => {
                self.tasks.cancel(&run.task);
                self.keep_gap(id, gap, None);
            }
            // The user hears why and decides anew. After a restart nobody
            // waits for the answer, and the engine goes on trying.
            (Task::Accept(id), _) if self.accepting.contains_key(id) || !error.is_retryable() => {
                self.tasks.cancel(&run.task);
                self.not_joined(id, error);
            }
            (Task::Rejoin(id), failed) => self.not_back(id, error, failed),
            // None of the peer's devices took it; maybe tomorrow.
            (Task::SendRequest(id), Failed::GivenUp) => self.looked(id),
            // It does not keep this account in the room. An invitation that
            // the server does not let a suspended account take back stays to
            // be taken back.
            (Task::Leave(room), Failed::GivenUp) if !error.is_suspended() => self.go_on_leaving(room),
            (Task::SendRecall(id), Failed::GivenUp) if self.is_blocked(id) => {
                self.deliver(id, |line, _| line.give_up_recalls());
            }
            (task, Failed::GivenUp) if stays_owed(task) => self.once_more(task.clone(), error),
            (_, Failed::Again | Failed::GivenUp) => {}
        }
        if let Some(id) = run.task.sends_in() {
            if let Some(attempt) = run.attempt {
                self.deliver(id, |line, _| line.post_failed(attempt, may_have_arrived(error)));
            }
            self.on_refusal(id, error);
        }
        if let Some(id) = run.task.needs_room_of().filter(|_| is_refusal(error)) {
            self.look_for_room(id);
        }
    }

    /// Tries a task that was given up for `error` once more much later.
    pub fn once_more(&mut self, task: Task, error: &UsirError) {
        let due = self.now().saturating_add(ONCE_MORE);
        self.tasks.once_more(task, error.clone(), due);
    }

    /// Looks into why something did not go to the peer of a chat.
    fn on_refusal(&mut self, id: &ConversationId, error: &UsirError) {
        let Some(chat) = self.chats.get(id) else {
            return;
        };
        let (peer, now) = (chat.peer.clone(), self.now());
        match error.code.as_str() {
            matrix_codes::PEER_KEY_CHANGED => self.tasks.schedule(Task::CheckPeer(peer), now),
            codes::PEER_UNAVAILABLE => self.tasks.schedule(Task::FindPhones(peer), now),
            _ => {}
        }
    }

    /// A request that waits comes from this phone from now on. When another
    /// one sent it, and is gone before the peer's phone saw it, nobody
    /// vouches for that one any more, so the request goes out again.
    pub fn request_from_here(&mut self, id: &ConversationId) {
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        if chat.state == ChatState::Requested && chat.requested_from.as_ref() != Some(&self.device) {
            chat.requested_from = Some(self.device.clone());
            chat.requested.clear();
            chat.looked = None;
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// This phone looked for devices of the peer that lack the request.
    fn looked(&mut self, id: &ConversationId) {
        let now = self.now();
        if let Some(chat) = self.chats.get_mut(id) {
            chat.looked = Some(now);
            self.unsaved.insert(Kept::Chat(id.clone()));
            let next = now.saturating_add(LOOK_AGAIN);
            self.tasks.schedule(Task::SendRequest(id.clone()), next);
        }
    }

    /// Schedules what a chat still owes the network.
    pub fn resume(&mut self, id: &ConversationId) {
        let now = self.now();
        let Some(chat) = self.chats.get(id) else {
            return;
        };
        if chat.state == ChatState::Requested {
            let due = chat.looked.map_or(now, |looked| looked.saturating_add(LOOK_AGAIN));
            self.tasks.schedule(Task::SendRequest(id.clone()), due);
        }
        if chat.accepted {
            self.tasks.schedule(Task::Accept(id.clone()), now);
        }
        if chat.record_due {
            self.tasks.schedule(Task::WriteRecord(id.clone()), now);
        }
        if chat.room_lost.is_some() {
            self.tasks.schedule(Task::Rejoin(id.clone()), now);
        }
    }
}

/// The record whose key ends in `suffix` with `value`, or its removal.
fn record<T: Entry>(suffix: impl Display, value: Option<&T>) -> Mutation {
    Mutation::SetRecord {
        module: RECORD_MODULE.to_owned(),
        key: format!("{}{suffix}", T::PREFIX),
        value: value.map(Entry::to_bytes),
    }
}

/// Whether what a task is for stays owed when it was given up.
fn stays_owed(task: &Task) -> bool {
    let others = matches!(
        task,
        Task::Leave(_)
            | Task::Upload(..)
            | Task::Redact(_)
            | Task::WriteRecord(_)
            | Task::ReadRecord(_)
            | Task::FindRecordKey
            | Task::LookInto(_)
            | Task::FindPhones(_)
            | Task::SendRotation(_)
            | Task::KeepNudgeRule
            | Task::KeepIgnoreList
    );
    others || task.sends_in().is_some()
}

/// Why this phone gets a message again later.
fn sealed() -> UsirError {
    let message = "the key of the message is not here yet";
    UsirError::new(ErrorKind::Unavailable, NOT_FOUND, message)
}

/// The keys of the entries that match.
pub(super) fn keys_where<K: Clone + Ord, T>(entries: &BTreeMap<K, T>, matches: impl Fn(&T) -> bool) -> Vec<K> {
    entries
        .iter()
        .filter(|(_, entry)| matches(entry))
        .map(|(key, _)| key.clone())
        .collect()
}
