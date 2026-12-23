// SPDX-License-Identifier: AGPL-3.0-only

//! The engine's state: how it is kept in the archive and shown to the app,
//! and how the steps it owes the network start and end.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use futures::channel::mpsc;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use usir_types::archive::Mutation;
use usir_types::identity::IdentityCheck;
use usir_types::matrix::Session;
use usir_types::{
    Clock, ConversationId, DeviceId, ErrorKind, NetworkState, Result, RoomId, Timestamp, UserId, UsirError,
};

use super::incoming::{Invite, Waiting};
use super::jobs::{Done, Finding, Outcome, Remote};
use super::peers::Known;
use super::rooms::Leaving;
use super::tasks::{Failed, Run, Task, Tasks};
use super::{Block, ChatChange, ChatView, Deps, Job, Reply};
use crate::chat::{Chat, ChatState};
use crate::delivery::{Delivery, RECORD_MODULE};
use crate::events::Request;

/// How long after a failure to save the engine tries again.
const SAVE_AGAIN: Duration = Duration::from_secs(5);
/// How often a waiting request looks for a new phone of the peer. This phone
/// shares no room with the peer yet, so nothing tells it.
const LOOK_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
/// How often writing a peer record is tried once more after it was given up:
/// the account's record key may not have come to this phone yet.
const ONCE_MORE: Duration = Duration::from_secs(60 * 60);

const INVITE_PREFIX: &str = "invite/";
const REQUEST_PREFIX: &str = "request/";
const LEAVING_PREFIX: &str = "leaving/";
const BLOCK_PREFIX: &str = "block/";
const KNOWN_PREFIX: &str = "known/";

/// Something the archive keeps.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kept {
    Chat(ConversationId),
    Invite(RoomId),
    Request(RoomId, UserId),
    Leaving(RoomId),
    Block(UserId),
    Known(UserId),
}

/// The answer to a call, given once what it did is saved.
pub(super) enum Answer {
    Chat(Reply<ConversationId>, Result<ConversationId>),
    Unit(Reply<()>, Result<()>),
}

/// The engine's state. Handlers change it and note what to save;
/// [`Core::settle`] then writes that in one transaction, shows it, and
/// answers the calls.
pub(super) struct Core {
    pub deps: Deps,
    pub me: UserId,
    /// This phone, as one of the account's devices.
    pub device: DeviceId,
    pub chats: BTreeMap<ConversationId, Chat>,
    pub invites: BTreeMap<RoomId, Invite>,
    pub requests: BTreeMap<(RoomId, UserId), Waiting>,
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
    /// Calls that wait for a new chat, by peer.
    pub opening: BTreeMap<UserId, Vec<Reply<ConversationId>>>,
    /// New chats that the user started and the archive does not have yet.
    pub started: BTreeSet<ConversationId>,
    /// Calls that wait for joining the room of an accepted request.
    pub accepting: BTreeMap<ConversationId, Vec<Reply<()>>>,
    pub unsaved: BTreeSet<Kept>,
    pub answers: Vec<Answer>,
    /// Steps of calls, which no task stands for.
    pub jobs: Vec<Job>,
    pub chat_watchers: Vec<mpsc::UnboundedSender<ChatChange>>,
    pub block_watchers: Vec<mpsc::UnboundedSender<Vec<Block>>>,
    /// The chats as the watchers know them.
    pub shown: BTreeMap<ConversationId, ChatView>,
    pub online: bool,
    /// How often the account got another record key while the engine runs.
    pub record_keys: u64,
}

impl Core {
    pub fn new(deps: Deps, session: Session) -> Self {
        Self {
            online: deps.connectivity.current().is_online(),
            deps,
            me: session.user_id,
            device: session.device_id,
            chats: BTreeMap::new(),
            invites: BTreeMap::new(),
            requests: BTreeMap::new(),
            leaving: BTreeMap::new(),
            blocks: BTreeMap::new(),
            known: BTreeMap::new(),
            updating: BTreeMap::new(),
            rules_due: BTreeSet::new(),
            tasks: Tasks::default(),
            opening: BTreeMap::new(),
            started: BTreeSet::new(),
            accepting: BTreeMap::new(),
            unsaved: BTreeSet::new(),
            answers: Vec::new(),
            jobs: Vec::new(),
            chat_watchers: Vec::new(),
            block_watchers: Vec::new(),
            shown: BTreeMap::new(),
            record_keys: 0,
        }
    }

    pub fn clock(&self) -> Arc<dyn Clock> {
        self.deps.clock.clone()
    }

    pub fn now(&self) -> Timestamp {
        self.deps.clock.now()
    }

    // --- The archive -------------------------------------------------------

    /// Reads everything back and takes up what was under way.
    pub async fn load(&mut self) -> Result<()> {
        for record in self.deps.archive.conversations().await? {
            if let Some(chat) = Chat::from_record(&record) {
                self.chats.insert(chat.id(), chat);
            }
        }
        for invite in self.read::<Invite>(INVITE_PREFIX).await? {
            self.invites.insert(invite.room_id.clone(), invite);
        }
        for waiting in self.read::<Waiting>(REQUEST_PREFIX).await? {
            self.requests.insert(waiting.key(), waiting);
        }
        for leaving in self.read::<Leaving>(LEAVING_PREFIX).await? {
            self.leaving.insert(leaving.room_id.clone(), leaving);
        }
        for block in self.read::<Block>(BLOCK_PREFIX).await? {
            self.blocks.insert(block.user.clone(), block);
        }
        for known in self.read::<Known>(KNOWN_PREFIX).await? {
            self.known.insert(known.user.clone(), known);
        }
        for chat in self.chats.values() {
            if let Some(since) = chat.updating {
                let first = self.updating.entry(chat.peer.clone()).or_insert(since);
                *first = since.min(*first);
            }
        }

        for id in self.chats.keys().cloned().collect::<Vec<_>>() {
            self.rules_due.insert(id.clone());
            self.refresh(&id).await;
            self.request_from_here(&id);
            self.resume(&id);
        }
        // The app may have ended before the engine heard of a check.
        let peers: BTreeSet<_> = self.chats.values().map(|chat| chat.peer.clone()).collect();
        for peer in peers {
            self.recall(&peer).await;
        }
        for room in self.invites.keys().cloned().collect::<Vec<_>>() {
            self.match_halves(&room).await;
        }
        let now = self.now();
        for room in self.leaving.keys() {
            self.tasks.schedule(Task::Leave(room.clone()), now);
        }
        self.shown = self
            .chats
            .iter()
            .map(|(id, chat)| (id.clone(), self.view(chat)))
            .collect();
        Ok(())
    }

    async fn read<T: for<'de> Deserialize<'de>>(&self, prefix: &str) -> Result<Vec<T>> {
        let records = self.deps.archive.records(RECORD_MODULE, prefix).await?;
        // What a later version of the app wrote is left for that version.
        Ok(records
            .into_iter()
            .filter_map(|(_, bytes)| serde_json::from_slice(&bytes).ok())
            .collect())
    }

    /// Writes what changed, in one transaction. What could not be written
    /// stays noted for the next time.
    async fn save(&mut self) -> Result<()> {
        if self.unsaved.is_empty() {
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
                Kept::Invite(room) => mutations.push(record(INVITE_PREFIX, room, self.invites.get(room))),
                Kept::Request(room, sender) => {
                    let key = (room.clone(), sender.clone());
                    let name = format!("{room}/{sender}");
                    mutations.push(record(REQUEST_PREFIX, &name, self.requests.get(&key)));
                }
                Kept::Leaving(room) => mutations.push(record(LEAVING_PREFIX, room, self.leaving.get(room))),
                Kept::Block(user) => mutations.push(record(BLOCK_PREFIX, user, self.blocks.get(user))),
                Kept::Known(user) => mutations.push(record(KNOWN_PREFIX, user, self.known.get(user))),
            }
        }
        self.deps.archive.commit(mutations).await?;
        self.unsaved.clear();
        Ok(())
    }

    /// Removes what the delivery of a deleted chat kept.
    async fn forget_delivery(&self, id: &ConversationId) -> Result<Vec<Mutation>> {
        let mut keys = vec![Delivery::record_key(id)];
        for prefix in [format!("out/{id}/"), format!("in/{id}/")] {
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

    /// Saves and shows what changed, sets the key rules that follow from it,
    /// then answers the calls: with the failure when it could not be saved.
    pub async fn settle(&mut self) {
        self.drop_old_requests();
        let saved = self.save_and_show().await;
        match &saved {
            Ok(()) => {
                self.set_rules().await;
                // What that changed can wait when it cannot be saved now.
                drop(self.save_and_show().await);
            }
            Err(error) => self.stop_accepting(error),
        }
        for answer in std::mem::take(&mut self.answers) {
            // Nobody waits any more when the caller gave up.
            match answer {
                Answer::Chat(reply, result) => drop(reply.send(saved.clone().and(result))),
                Answer::Unit(reply, result) => drop(reply.send(saved.clone().and(result))),
            }
        }
    }

    async fn save_and_show(&mut self) -> Result<()> {
        let mut changed = self.unsaved.clone();
        let saved = self.save().await;
        let started = std::mem::take(&mut self.started);
        if saved.is_err() {
            // The user hears that the chat did not start, so it does not
            // start later either.
            for id in started {
                self.leave(&id);
            }
            changed.extend(self.unsaved.iter().cloned());
        }
        self.show(&changed);
        saved
    }

    // --- What the app sees -------------------------------------------------

    fn view(&self, chat: &Chat) -> ChatView {
        ChatView {
            id: chat.id(),
            peer: chat.peer.clone(),
            name: chat.name.clone(),
            display_name: chat.display_name.clone(),
            state: chat.state,
            request: chat.request.clone(),
            blocked: self.blocks.contains_key(&chat.peer),
            alerts: chat.alerts(),
            last_activity: chat.last_activity,
        }
    }

    /// Tells the watchers about `changed`.
    fn show(&mut self, changed: &BTreeSet<Kept>) {
        let mut ids = BTreeSet::new();
        let mut blocks = false;
        for kept in changed {
            match kept {
                Kept::Chat(id) => drop(ids.insert(id.clone())),
                Kept::Block(user) => {
                    blocks = true;
                    ids.extend(self.with_peer(user));
                }
                Kept::Invite(_) | Kept::Request(..) | Kept::Leaving(_) | Kept::Known(_) => {}
            }
        }
        for id in ids {
            let view = self.chats.get(&id).map(|chat| self.view(chat));
            if view.as_ref() == self.shown.get(&id) {
                continue;
            }
            let change = match view {
                Some(view) => {
                    self.shown.insert(id, view.clone());
                    ChatChange::Put(view)
                }
                None => {
                    self.shown.remove(&id);
                    ChatChange::Removed(id)
                }
            };
            self.chat_watchers
                .retain(|watcher| watcher.unbounded_send(change.clone()).is_ok());
        }
        if blocks {
            let list: Vec<_> = self.blocks.values().cloned().collect();
            self.block_watchers
                .retain(|watcher| watcher.unbounded_send(list.clone()).is_ok());
        }
    }

    // --- Steps on the network ----------------------------------------------

    pub fn remote(&self) -> Remote {
        Remote {
            matrix: self.deps.matrix.clone(),
            identity: self.deps.identity.clone(),
        }
    }

    /// When the engine has something to do again without being asked.
    pub fn next_due(&self) -> Option<Timestamp> {
        if self.unsaved.is_empty() {
            self.tasks.next_due().into_iter().chain(self.requests_until()).min()
        } else {
            Some(self.now().saturating_add(SAVE_AGAIN))
        }
    }

    /// The steps to begin now. Tasks wait until everything is saved: the
    /// archive knows a decision before the network does.
    pub fn start_jobs(&mut self) -> Vec<Job> {
        let mut jobs = std::mem::take(&mut self.jobs);
        if self.unsaved.is_empty() {
            while let Some(run) = self.tasks.start_next(self.now()) {
                match self.step(&run.task) {
                    Some(step) => jobs.push(step.map(move |outcome| Done::Task(run, outcome)).boxed()),
                    // What it was for is gone.
                    None => self.tasks.cancel(&run.task),
                }
            }
        }
        jobs
    }

    /// What the task does; `None` when there is nothing to do for it now.
    fn step(&self, task: &Task) -> Option<BoxFuture<'static, Outcome<Finding>>> {
        let remote = self.remote();
        Some(match task {
            Task::SendRequest(id) => {
                let chat = self.chats.get(id).filter(|chat| chat.state == ChatState::Requested)?;
                if self.blocks.contains_key(&chat.peer) {
                    return None;
                }
                let sent = chat.request.as_ref()?;
                let request = Request {
                    room_id: chat.room_id.clone(),
                    note: sent.note.clone(),
                    source: sent.source.clone(),
                };
                let registered = chat.registration.master_key.clone();
                remote
                    .send_request(request, chat.peer.clone(), registered, chat.requested.clone())
                    .boxed()
            }
            Task::CheckRequest(room, sender) => {
                let waiting = self.requests.get(&(room.clone(), sender.clone()))?;
                remote.check_requester(waiting.clone()).boxed()
            }
            Task::Accept(id) => {
                let chat = self.chats.get(id).filter(|chat| chat.accepted)?;
                let registered = chat.registration.master_key.clone();
                let overdue = self.is_overdue(&chat.peer);
                remote
                    .accept(chat.room_id.clone(), chat.peer.clone(), registered, overdue)
                    .boxed()
            }
            Task::CheckPeer(peer) => {
                self.with_peer(peer).first()?;
                if self.blocks.contains_key(peer) {
                    return None;
                }
                remote.check_peer(peer.clone()).boxed()
            }
            Task::WriteRecord(id) => {
                let chat = self.chats.get(id).filter(|chat| chat.record_due)?;
                let record = chat.peer_record().to_value();
                remote
                    .write_record(
                        chat.room_id.clone(),
                        chat.registration.clone(),
                        record,
                        self.record_keys,
                    )
                    .boxed()
            }
            Task::Leave(room) => {
                let leaving = self.leaving.get(room).filter(|leaving| leaving.unanswered.is_none())?;
                remote.leave(room.clone(), leaving.invited.clone()).boxed()
            }
        })
    }

    pub async fn on_done(&mut self, done: Done) {
        let check = match &done {
            Done::Opened(_, outcome) => &outcome.check,
            Done::Task(_, outcome) => &outcome.check,
        };
        if let Some(check) = check {
            self.checked(&check.user_id).await;
        }
        match done {
            Done::Opened(start, outcome) => self.opened(start, outcome).await,
            Done::Task(run, Outcome { check, result }) => match result {
                Ok(finding) if self.tasks.done(&run) => {
                    self.on_finding(&run.task, finding, check).await;
                }
                Ok(finding) => self.on_late_finding(finding),
                Err(error) => self.on_failure(&run, error),
            },
        }
    }

    async fn on_finding(&mut self, task: &Task, finding: Finding, check: Option<IdentityCheck>) {
        match (task, finding) {
            (Task::SendRequest(id), Finding::Request(sent)) => {
                if let Some(chat) = self.chats.get_mut(id) {
                    chat.requested.extend(sent);
                }
                self.looked(id);
            }
            (Task::CheckRequest(..), Finding::Requester(waiting)) => {
                if let Some(check) = check {
                    self.requested(*waiting, &check).await;
                }
            }
            (Task::Accept(id), Finding::Joined(_)) => self.joined(id),
            // What the check found is all it was for.
            (Task::CheckPeer(_), Finding::Peer) => {}
            (Task::WriteRecord(id), Finding::Record(registration, record_keys)) => {
                if let Some(chat) = self.chats.get_mut(id) {
                    if chat.registration == registration && self.record_keys == record_keys {
                        chat.record_due = false;
                        self.unsaved.insert(Kept::Chat(id.clone()));
                    } else {
                        self.tasks.schedule(Task::WriteRecord(id.clone()), self.now());
                    }
                }
            }
            (Task::Leave(room), Finding::Left) => {
                self.leaving.remove(room);
                self.unsaved.insert(Kept::Leaving(room.clone()));
            }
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

    fn on_failure(&mut self, run: &Run, error: UsirError) {
        let failed = self.tasks.failed(run, &error, self.now());
        // Without a network nobody noticed that it was tried.
        let unnoticed = error.kind == ErrorKind::Network && !self.online;
        match (&run.task, failed) {
            (_, Failed::Cancelled) => {}
            (Task::CheckRequest(room, sender), _) if !unnoticed => {
                self.tasks.cancel(&run.task);
                self.not_checked(room, sender, &error);
            }
            // The user did not ask for this account: one try has to do.
            (Task::CheckPeer(peer), Failed::Again) if !unnoticed && !self.listens_to(peer) => {
                self.tasks.cancel(&run.task);
            }
            // The user hears why and decides anew. After a restart nobody
            // waits for the answer, and the engine goes on trying.
            (Task::Accept(id), _) if self.accepting.contains_key(id) || !error.is_retryable() => {
                self.tasks.cancel(&run.task);
                self.not_joined(id, error);
            }
            // None of the peer's devices took it; maybe tomorrow.
            (Task::SendRequest(id), Failed::GivenUp) => self.looked(id),
            (Task::WriteRecord(_), Failed::GivenUp) => {
                self.tasks
                    .once_more(run.task.clone(), self.now().saturating_add(ONCE_MORE));
            }
            (_, Failed::Again | Failed::GivenUp) => {}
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
    }

    pub fn on_network(&mut self, state: NetworkState) {
        let online = state.is_online();
        if online && !self.online {
            self.tasks.back_online(self.now());
        }
        self.online = online;
    }
}

/// The record `prefix` + `name` with `value`, or its removal.
fn record<T: Serialize>(prefix: &str, name: impl std::fmt::Display, value: Option<&T>) -> Mutation {
    Mutation::SetRecord {
        module: RECORD_MODULE.to_owned(),
        key: format!("{prefix}{name}"),
        value: value.map(|value| serde_json::to_vec(value).expect("the record serializes")),
    }
}

/// The keys of the entries that match.
pub(super) fn keys_where<K: Clone + Ord, T>(entries: &BTreeMap<K, T>, matches: impl Fn(&T) -> bool) -> Vec<K> {
    entries
        .iter()
        .filter(|(_, entry)| matches(entry))
        .map(|(key, _)| key.clone())
        .collect()
}
