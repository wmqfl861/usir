// SPDX-License-Identifier: AGPL-3.0-only

//! Messages: the delivery of each chat, when it may use the server, what
//! comes in through the server, and the delivery settings that the two sides
//! tell each other.
//!
//! A [`Delivery`] decides what is to be sent; [`Core::align`] tells it what
//! it may use and turns what it asks for into tasks. A message of the peer
//! counts when a device sent it that the registered identity of the peer
//! vouches for. One that this phone cannot open yet, or cannot tell the
//! writer of, is noted and fetched again: the server keeps it for some days,
//! and what the peer gets no receipt for it sends again.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use usir_types::archive::{ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::content::{files_of, has_place};
use usir_types::matrix::{DeviceTarget, EventEncryption, RoomEvent, ToDeviceEvent, check_encryptable};
use usir_types::signaling::IncomingSignal;
use usir_types::{
    ConversationId, DeviceKey, ErrorKind, EventId, MasterKey, MessageId, Moment, Result, RoomId, Timestamp, UserId,
    UsirError,
};

use super::calls::peer_blocked;
use super::files::{Files, with_notes};
use super::incoming::surplus;
use super::recalls::no_such_message;
use super::state::{Core, Kept, keys_where};
use super::tasks::Task;
use super::{ACCEPT_NUDGES, COMMUNITY_REQUESTS, HIDE_IP, NEVER_SERVER};
use crate::chat::{Chat, ChatState, Place, Standing, Told, Watch, Watcher, wrong_state};
use crate::codes;
use crate::delivery::{
    self, DELIVERY_PREFIX, Delivery, Found, IncomingMsg, MSG, OutgoingState, OutgoingStatus, Path, RECORD_MODULE,
    ServerUse, Step, ack_from_content,
};
use crate::events::{POLICY, Policy, PolicyMessage, RECALL, RECEIPT, clock_after};
use crate::frame::Body;
use crate::view;

/// How often this phone asks again for what only the peer can give: a phone,
/// while it has none, and its delivery settings, until it tells them.
const ASK_AGAIN: Duration = Duration::from_secs(60 * 60);
/// How long a message that does not open waits before it is fetched again.
/// Its key may be right behind it.
const FETCH_AFTER: Duration = Duration::from_secs(5);
/// How many messages of each chat wait to be fetched again.
const LATER_KEPT: usize = 200;
/// How many devices of a peer that this phone cannot place it remembers, and
/// how much of what each sent. An account has one phone.
const STRANGERS_KEPT: usize = 5;
const NOTES_KEPT: usize = 5;
/// When a watch goes to the peer's phone again while messages still wait. It
/// is valid for a day.
const WATCH_AGAIN: Duration = Duration::from_secs(23 * 60 * 60);
/// How many messages of a chat are read at once.
const READ_AT_ONCE: usize = 100;

/// The settings of the user that the engine goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Settings {
    /// The delivery settings of the chats that have no choice of their own.
    pub never_server: bool,
    pub hide_ip: bool,
    /// Members of the same communities may send requests.
    pub community_requests: bool,
    /// The peers may ask the user to come online.
    pub nudges: bool,
}

impl Default for Settings {
    /// Until the user changes them.
    fn default() -> Self {
        Self {
            never_server: false,
            hide_ip: false,
            community_requests: true,
            nudges: true,
        }
    }
}

/// The devices of a peer that its identity vouches for, as the server last
/// listed them. An account has one phone; while it moves to another there
/// can be none, or two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Phones {
    /// The master key of that identity.
    pub identity: MasterKey,
    pub devices: BTreeMap<DeviceKey, DeviceTarget>,
}

/// A message of the peer on the server that was no use when it came.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Later {
    pub chat: ConversationId,
    pub event: EventId,
    /// When it came, by the clock of the server.
    pub at: Timestamp,
    #[serde(skip)]
    pub look: Look,
}

/// Whether this phone looked for the device that wrote a message, since the
/// app opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Look {
    #[default]
    NotYet,
    /// The look is on its way.
    Begun,
    Over,
}

impl Later {
    pub fn key(&self) -> (ConversationId, EventId) {
        (self.chat.clone(), self.event.clone())
    }

    /// The step that gets the message again.
    pub fn task(&self) -> Task {
        Task::Fetch(self.chat.clone(), self.event.clone())
    }
}

/// Something that a device of the peer sent to this one.
#[derive(Clone, Debug)]
pub(super) enum Note {
    /// A receipt or settings.
    Event(ToDeviceEvent),
    /// A signal, and when it came.
    Signal(Box<IncomingSignal>, Timestamp),
}

/// A device of a peer that sent a [`Note`] and that the peer's identity does
/// not vouch for, as far as this phone knows. It can be a new phone, or one
/// that a server made up.
#[derive(Clone, Debug)]
pub(super) struct Stranger {
    device: DeviceKey,
    /// How many syncs were over when this phone heard of it.
    since: u64,
    looks: Looks,
    /// What it sent, until the last look.
    notes: Vec<Note>,
}

/// How often this phone looked for a device. The gateway may answer from the
/// list of devices that it has, which a sync renews when it begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Looks {
    /// The first look is on its way.
    None,
    /// The second one waits for the end of a sync that began later.
    One,
    /// It is on its way.
    OneAndSync,
    /// There are no more, whatever the device sends.
    Two,
}

impl Core {
    // --- The deliveries ----------------------------------------------------

    /// Reads back the deliveries of the chats that have messages.
    /// `conversations` are all that the archive has.
    pub async fn load_lines(&mut self, conversations: &[ConversationRecord]) -> Result<()> {
        let records = self.deps.archive.records(RECORD_MODULE, DELIVERY_PREFIX).await?;
        let records = records.into_iter();
        let mut records: BTreeMap<_, _> = records
            .filter_map(|(key, record)| Some((Delivery::chat_of(&key)?, record)))
            .collect();
        let has_messages = |chat: &Chat| matches!(chat.state, ChatState::Active | ChatState::PeerLeft);
        for id in keys_where(&self.chats, has_messages) {
            self.load_line(&id, records.remove(&id));
            self.compare_line(&id).await?;
        }
        // Without a chat this is what the import of a backup left that ended
        // early, or that did not take the chat.
        for record in conversations {
            records.remove(&record.id);
        }
        self.unsaved.extend(records.into_keys().map(Kept::Chat));
        Ok(())
    }

    fn load_line(&mut self, id: &ConversationId, record: Option<Vec<u8>>) {
        let (of, config, now) = (self.delivery_of(&self.chats[id]), self.deps.delivery, self.now());
        let loaded = record.and_then(|record| Delivery::load(of.clone(), config, &record, now).ok());
        let (line, step) = loaded.unwrap_or_else(|| (Delivery::without_state(of, config, now), Step::default()));
        self.lines.insert(id.clone(), line);
        self.keep(id, step);
    }

    /// Compares what a backup brought of a chat with the messages in the
    /// archive.
    async fn compare_line(&mut self, id: &ConversationId) -> Result<()> {
        let line = &self.lines[id];
        let Some(written_at) = line.backup_written_at() else {
            return Ok(());
        };
        let mut open: BTreeSet<_> = line.unconfirmed_recalls().cloned().collect();
        let mut later = self.own_after(id, written_at).await?;
        let prefix = Delivery::outgoing_prefix(id);
        for (key, status) in self.deps.archive.records(RECORD_MODULE, &prefix).await? {
            let Some((_, message)) = Delivery::message_of(&key) else {
                continue;
            };
            later.remove(&message);
            let is_unconfirmed = |status: OutgoingStatus| status.state != OutgoingState::Delivered;
            if serde_json::from_slice(&status).is_ok_and(is_unconfirmed) {
                open.insert(message);
            }
        }
        open.append(&mut later);
        let mut found = Vec::new();
        for message in open {
            found.push(Found {
                message: self.message(id, &message).await?,
                status: self.outgoing_status(id, &message).await?,
                id: message,
            });
        }
        self.deliver(id, |line, _| line.compare(found));
        let (places, is_over) = (self.both_ends(id).await?, self.chats[id].state == ChatState::PeerLeft);
        self.deliver(id, |line, _| line.fit_lines(&places, is_over));
        self.see_whether_all_came(id).await?;
        self.count_anew(id).await
    }

    /// Looks for the last message that the user had seen by the time of a
    /// backup. When it came along, so did all before it: a backup brings them
    /// in their order.
    async fn see_whether_all_came(&mut self, id: &ConversationId) -> Result<()> {
        let past = self.chats[id].past.as_ref();
        let Some(last) = past.and_then(|past| past.read_to.clone()) else {
            return Ok(());
        };
        // One that came from the server has a mark. When the other phone had it
        // from there as well, nobody can say whether the backup brought it, and
        // what comes late in front of it is taken for seen.
        let last = self.message(id, &last.id).await?.filter(|last| !last.is_unproven());
        let past = self.chats.get_mut(id).and_then(|chat| chat.past.as_mut());
        if let (Some(_), Some(past)) = (last, past) {
            past.read_to = None;
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        Ok(())
    }

    /// The places of the first and of the last message of a chat behind the
    /// note of the request, if there is any.
    async fn both_ends(&self, id: &ConversationId) -> Result<Vec<Timestamp>> {
        let (limit, earliest) = (READ_AT_ONCE, self.lines[id].earliest());
        let places = async |window| {
            let messages = self.deps.archive.messages(id, window).await?;
            let messages = messages.iter().filter(|message| !message.is_note());
            let places = messages.map(|message| message.timestamp);
            Ok::<_, UsirError>(places.filter(|place| *place >= earliest).collect::<Vec<_>>())
        };
        let position = earliest.saturating_sub(Duration::from_millis(1));
        let first = places(Window::Since { position, limit }).await?;
        let last = places(Window::Latest { limit }).await?;
        Ok(first.first().into_iter().chain(last.last()).copied().collect())
    }

    /// The messages of this account after `time`.
    async fn own_after(&self, id: &ConversationId, time: Timestamp) -> Result<BTreeSet<MessageId>> {
        let is_own = |message: &MessageRecord| message.sender == self.me;
        let limit = READ_AT_ONCE;
        let (mut own, mut window) = (BTreeSet::new(), Window::Latest { limit });
        loop {
            let mut messages = self.deps.archive.messages(id, window).await?;
            messages.retain(|message| message.timestamp > time);
            let goes_on = messages.len() == limit;
            let first = messages.first().map(|message| message.id.clone());
            own.extend(messages.into_iter().filter(is_own).map(|message| message.id));
            match first.filter(|_| goes_on) {
                Some(anchor) => window = Window::Before { anchor, limit },
                None => return Ok(own),
            }
        }
    }

    /// Gives a chat its delivery, unless it has one.
    pub fn open_line(&mut self, id: &ConversationId) {
        let Some(chat) = self.chats.get(id).filter(|_| !self.lines.contains_key(id)) else {
            return;
        };
        let line = Delivery::new(self.delivery_of(chat), self.deps.delivery, self.now());
        self.lines.insert(id.clone(), line);
    }

    fn delivery_of(&self, chat: &Chat) -> delivery::Chat {
        delivery::Chat {
            conversation: chat.id(),
            room_id: chat.room_id.clone(),
            me: self.me.clone(),
            device: self.device.clone(),
            peer: chat.peer.clone(),
        }
    }

    /// Gives an input to the delivery of a chat.
    pub fn deliver(&mut self, id: &ConversationId, input: impl FnOnce(&mut Delivery, Moment) -> Step) {
        let now = self.moment();
        if let Some(line) = self.lines.get_mut(id) {
            let step = input(line, now);
            self.keep(id, step);
        }
    }

    /// Notes what a step of a delivery changed, and what goes on the
    /// channel. What the server gets, [`Core::align`] finds in the delivery
    /// itself.
    fn keep(&mut self, id: &ConversationId, step: Step) {
        self.write(id, step.mutations);
        self.send_frames(id, step.actions);
    }

    /// Notes `mutations` for the next time that something is saved.
    pub fn write(&mut self, id: &ConversationId, mutations: impl IntoIterator<Item = Mutation>) {
        self.writes.entry(id.clone()).or_default().extend(mutations);
    }

    /// Brings every delivery in line with its chat and with the time, and
    /// schedules what the chats owe the network. Whether messages may go
    /// through the server is decided here alone, so that nothing it depends
    /// on is forgotten.
    pub fn align(&mut self) {
        // This phone does not hear of new devices of an account that it does
        // not listen to.
        for peer in self.strangers.keys().cloned().collect::<Vec<_>>() {
            if !self.listens_to(&peer) {
                self.strangers.remove(&peer);
            }
        }
        for (peer, phones) in std::mem::take(&mut self.phones) {
            if !self.looks_for(&peer) {
                continue;
            }
            let registered = self.registered(&peer).map(|registered| registered.master_key);
            if registered.is_some_and(|master_key| master_key != phones.identity) {
                // They belong to the identity before, and the next look, which
                // can be an hour away, is for those as well.
                self.tasks.start_over(&Task::FindPhones(peer), self.now());
                continue;
            }
            self.phones.insert(peer, phones);
        }
        for id in self.chats.keys().cloned().collect::<Vec<_>>() {
            self.align_told(&id);
            self.align_ways(&id, self.wants_channel(&id));
            self.align_phone(&id);
            self.schedule_due(&id);
        }
        self.stop_uploads();
        self.fetch_files();
    }

    pub fn align_line(&mut self, id: &ConversationId) {
        let proceeds = self.chats[id].standing == Standing::Proceed;
        let server = self.server_use(id);
        if !proceeds && !self.lines[id].is_held() {
            self.deliver(id, |line, _| line.peer_identity_changed());
        }
        if server < self.lines[id].server_use() {
            self.deliver(id, |line, _| line.set_server_use(server));
        }
        if proceeds && let Some(phone) = self.phone(id).map(|(_, phone)| phone.device_id.clone()) {
            if self.lines[id].peer_device() != Some(&phone) {
                self.deliver(id, |line, now| line.set_peer_device(phone, now.phone));
            }
            if self.lines[id].is_held() {
                self.deliver(id, |line, now| line.peer_identity_confirmed(now.phone));
            }
        }
        // To the device above, and before the server gets what waits.
        self.align_channel(id);
        if server > self.lines[id].server_use() {
            self.open_server(id, server);
        }
        // Until the server has said what time it is, it still has everything.
        if let (Some(expiry), Some(now)) = (self.lines[id].next_expiry(), self.server_said())
            && expiry <= now
        {
            self.deliver(id, |line, _| line.check_retention(now));
        }
    }

    /// When the server lets go of the next message that the peer did not get,
    /// by the clock of this phone.
    pub fn next_expiry(&self) -> Option<Timestamp> {
        let expiry = self.lines.values().filter_map(Delivery::next_expiry).min()?;
        let left = expiry.saturating_duration_since(self.server_said()?);
        Some(self.now().saturating_add(left))
    }

    /// Settings from a device that this phone could not place count once it
    /// finds the device.
    fn align_told(&mut self, id: &ConversationId) {
        let chat = &self.chats[id];
        let looks = self.talks_in(chat) && self.listens_to(&chat.peer);
        let Some(Told { by, policy }) = chat.told.clone().filter(|_| looks) else {
            return;
        };
        let (peer, room_id) = (chat.peer.clone(), chat.room_id.clone());
        let phones = self.phones_of(chat);
        if phones.is_some_and(|phones| phones.devices.contains_key(&by)) {
            let have = None;
            let message = PolicyMessage { room_id, policy, have };
            self.on_policy(id, by, message);
        } else if self.stranger(&peer, &by).looks == Looks::Two {
            self.forget_told(&peer, &by);
        }
    }

    /// Another phone than the one that got this side's settings may not have
    /// them, nor the watch. That one also has to know this phone.
    fn align_phone(&mut self, id: &ConversationId) {
        let chat = &self.chats[id];
        let is_other = |known: &DeviceKey| self.phone(id).is_some_and(|(key, _)| key != known);
        let watch = chat.watch.as_ref();
        let watched = watch.is_some_and(|watch| watch.from != self.device || is_other(&watch.phone));
        if !chat.policy_due && chat.policy_at.as_ref().is_some_and(is_other) {
            self.tell_settings(id);
        }
        if watched {
            self.set_watch(id, None);
        }
    }

    /// Notes what the peer's phone knows of a watch now.
    pub fn set_watch(&mut self, id: &ConversationId, watch: Option<Watch>) {
        if let Some(chat) = self.chats.get_mut(id).filter(|chat| chat.watch != watch) {
            chat.watch = watch;
            self.unsaved.insert(Kept::Chat(id.clone()));
            self.tasks.cancel(&Task::SendWatch(id.clone()));
        }
    }

    /// More of a chat goes through the server from now on.
    fn open_server(&mut self, id: &ConversationId, server: ServerUse) {
        self.deliver(id, |line, _| line.set_server_use(server));
        let now = self.now();
        let sends = [Task::Post, Task::SendRecall, Task::SendReceipt];
        for task in sends.map(|task| task(id.clone())) {
            // It may have failed for what kept the server closed since.
            if !self.tasks.is_running(&task) {
                self.tasks.start_over(&task, now);
            }
        }
    }

    /// Schedules what a chat owes the network, unless it is scheduled.
    pub fn schedule_due(&mut self, id: &ConversationId) {
        let now = self.now();
        if let Some(gap) = self.next_gap(id).cloned() {
            self.tasks.ensure(Task::FillGap(id.clone(), gap), now);
        }
        self.schedule_recalls(id);
        let chat = &self.chats[id];
        if self.owes_rotation(chat) {
            self.tasks.ensure(Task::SendRotation(chat.peer.clone()), now);
        }
        let tells = self.tells_settings(id);
        if !self.talks_in(chat) || !(tells || chat.state == ChatState::Active) {
            return;
        }
        let some_time = now.saturating_add(ASK_AGAIN);
        let watch_due = chat
            .watch
            .as_ref()
            .map_or(now, |watch| watch.at.saturating_add(WATCH_AGAIN));
        match self.phones_of(chat) {
            None => {
                let look = Task::FindPhones(chat.peer.clone());
                if self.phones.remove(&chat.peer).is_some() {
                    // Those of another identity count no more. When that had
                    // none, the next look was not to be soon.
                    self.tasks.start_over(&look, now);
                }
                self.tasks.ensure(look, now);
            }
            Some(phones) if phones.devices.is_empty() => {
                self.tasks.ensure(Task::FindPhones(chat.peer.clone()), some_time);
            }
            Some(_) if tells => self.tasks.ensure(Task::SendPolicy(id.clone()), now),
            // Its answer tells the peer's.
            Some(_) if chat.peer_policy.is_none() => {
                self.tasks.ensure(Task::SendPolicy(id.clone()), some_time);
            }
            Some(_) => {}
        }
        if self.answers_watch(id).is_some() {
            self.tasks.ensure(Task::SendOnline(id.clone()), now);
        }
        if self.sends_watch(id).is_some() {
            self.tasks.ensure(Task::SendWatch(id.clone()), watch_due);
        }
        if self.lines.get(id).is_some_and(|line| line.posting().is_some()) {
            self.tasks.ensure(Task::Post(id.clone()), now);
        }
        if self.due_receipt(id).is_some() {
            self.tasks.ensure(Task::SendReceipt(id.clone()), now);
        }
        self.schedule_uploads(id);
    }

    /// The phone that has to say when the app of the peer opens: messages or
    /// files wait for that, and no channel is on its way. Once there is one,
    /// nothing waits.
    pub fn sends_watch(&self, id: &ConversationId) -> Option<(&DeviceKey, &DeviceTarget)> {
        let chat = self.chats.get(id)?;
        // With the settings, messages may turn out to go through the server.
        let may = self.is_live(chat) && !self.settings_due && !self.deps.suspended;
        let line = self.lines.get(id)?;
        let has_files = || self.waits_for_giver(id) || self.tasks.has_refused_upload(id);
        let waits = line.waits_for_peer() || (line.channel().is_none() && has_files());
        self.phone(id).filter(|_| may && waits && !self.waits_for_channel(id))
    }

    /// The phone of the peer that has to hear that this app is open: it
    /// asked for that, and did not hear it yet. It would set up a channel.
    pub fn answers_watch(&self, id: &ConversationId) -> Option<(&Watcher, &DeviceTarget)> {
        let chat = self.chats.get(id)?;
        let may = self.foreground && self.is_live(chat) && !self.deps.suspended;
        let watcher = chat
            .watcher
            .as_ref()
            .filter(|watcher| may && !watcher.answered && self.now() < watcher.until)?;
        let phone = self.phones_of(chat)?.devices.get(&watcher.phone)?;
        Some((watcher, phone))
    }

    /// The receipt that goes through the server now. While messages are on
    /// their way that it would not name yet, it waits for them.
    pub fn due_receipt(&self, id: &ConversationId) -> Option<Value> {
        let receipt = self.lines.get(id)?.owed_receipt()?;
        (self.server_use(id) >= ServerUse::Receipts && !self.is_filling(id)).then_some(receipt)
    }

    /// Whether this phone sends the peer anything at all.
    pub fn talks_in(&self, chat: &Chat) -> bool {
        chat.standing == Standing::Proceed && !self.blocks.contains_key(&chat.peer)
    }

    /// Whether both are in the chat and nothing stands against the peer.
    pub fn is_live(&self, chat: &Chat) -> bool {
        chat.is_open() && self.talks_in(chat)
    }

    /// What of a chat may go through the server now: nothing while it waits
    /// for a channel.
    pub fn server_use(&self, id: &ConversationId) -> ServerUse {
        if self.waits_for_channel(id) {
            return ServerUse::Nothing;
        }
        self.server_use_without_channel(id)
    }

    /// The same, whether or not there may soon be a channel. Nothing, unless
    /// the peer may have the chat and this phone knows whom it sends to; and
    /// only that the user took a message back, unless both are in the chat,
    /// nothing stands against the peer and this phone knows what both sides
    /// want. No messages while the account is suspended, or while its server
    /// has lost the room.
    pub fn server_use_without_channel(&self, id: &ConversationId) -> ServerUse {
        let Some(chat) = self.hears_recalls(id) else {
            return ServerUse::Nothing;
        };
        if self.phone(id).is_none() {
            return ServerUse::Nothing;
        }
        let ready = self.is_live(chat) && !self.settings_due && !self.rules_due.contains(id);
        let Some(peer_never) = peer_never_server(chat).filter(|_| ready) else {
            return ServerUse::Recalls;
        };
        if self.deps.suspended || chat.room_lost.is_some() {
            return ServerUse::Receipts;
        }
        match (chat.policy.never_server, peer_never) {
            (_, true) => ServerUse::Receipts,
            (true, false) => ServerUse::Exceptions,
            (false, false) => ServerUse::Everything,
        }
    }

    // --- The peer's phone --------------------------------------------------

    /// The devices that the registered identity of the peer vouches for;
    /// `None` when this phone has to ask for them.
    pub fn phones_of(&self, chat: &Chat) -> Option<&Phones> {
        let phones = self.phones.get(&chat.peer)?;
        (Some(&phones.identity) == chat.master_key()).then_some(phones)
    }

    /// The phone that a chat sends to: the one it knows, as long as the
    /// peer's identity vouches for it.
    pub fn phone(&self, id: &ConversationId) -> Option<(&DeviceKey, &DeviceTarget)> {
        let devices = &self.phones_of(self.chats.get(id)?)?.devices;
        let known = self.lines.get(id).and_then(Delivery::peer_device);
        let same = devices.iter().find(|(_, phone)| Some(&phone.device_id) == known);
        same.or_else(|| devices.first_key_value())
    }

    /// The registered identity of the peer vouches for `device`. When that
    /// is a new one, the one before it may be gone.
    pub fn know_phone(&mut self, id: &ConversationId, device: &DeviceKey, phone: DeviceTarget) {
        let chat = &self.chats[id];
        let known = self.phones_of(chat);
        let is_known = known.is_some_and(|phones| phones.devices.contains_key(device));
        let Some(identity) = chat.master_key().filter(|_| !is_known) else {
            return;
        };
        let peer = chat.peer.clone();
        let mut phones = known.cloned().unwrap_or_else(|| Phones {
            identity: identity.clone(),
            devices: BTreeMap::new(),
        });
        phones.devices.insert(device.clone(), phone);
        self.phones.insert(peer.clone(), phones);
        self.tasks.schedule(Task::FindPhones(peer), self.now());
    }

    /// The peer is at the phone `device`, one of those that this phone knows:
    /// the chat goes there from now on.
    pub fn turn_to(&mut self, id: &ConversationId, device: &DeviceKey) {
        let phone = self
            .phones_of(&self.chats[id])
            .and_then(|phones| phones.devices.get(device));
        if let Some(phone) = phone.map(|phone| phone.device_id.clone()) {
            self.deliver(id, |line, now| line.set_peer_device(phone, now.phone));
        }
    }

    /// The peer's app is open: something of it came through the server.
    fn peer_wrote(&mut self, id: &ConversationId) {
        if let Some(connection) = self.connections.get_mut(id) {
            connection.link.seen();
        }
    }

    /// This phone asked for the devices of `peer`.
    pub async fn found_phones(&mut self, peer: &UserId, phones: Phones) {
        // The next look may already be on its way, for something that came
        // since this one began.
        let last = !self.tasks.has(&Task::FindPhones(peer.clone()));
        let changed = self.phones.get(peer) != Some(&phones);
        let gives_up = phones.devices.is_empty() && !self.listens_to(peer);
        self.phones.insert(peer.clone(), phones);
        let now = self.now();
        if changed {
            self.tell_rotation_now(peer);
        }
        for id in self.with_peer(peer) {
            if changed {
                // What goes to the old phone is of no use.
                for task in [Task::SendRecall, Task::SendReceipt, Task::SendPolicy] {
                    self.tasks.start_over(&task(id.clone()), now);
                }
            }
            if gives_up {
                self.deliver(&id, |line, _| line.give_up_recalls());
            }
            if last {
                self.look_is_over(&id);
            }
        }
        for mut stranger in self.strangers.remove(peer).unwrap_or_default() {
            if self.phones[peer].devices.contains_key(&stranger.device) {
                for note in stranger.notes {
                    match note {
                        Note::Event(event) => self.on_note(event).await,
                        Note::Signal(signal, at) => self.take_signal(*signal, at).await,
                    }
                }
                continue;
            }
            stranger.looks = match stranger.looks {
                looks if !last => looks,
                Looks::None | Looks::One => Looks::One,
                Looks::OneAndSync | Looks::Two => {
                    stranger.notes.clear();
                    Looks::Two
                }
            };
            self.strangers.entry(peer.clone()).or_default().push(stranger);
        }
    }

    /// A sync is over.
    pub fn look_for_strangers(&mut self) {
        self.syncs += 1;
        let now = self.now();
        for (peer, strangers) in &mut self.strangers {
            for stranger in strangers {
                // The sync that was under way when it came does not count.
                if stranger.looks == Looks::One && self.syncs > stranger.since + 1 {
                    stranger.looks = Looks::OneAndSync;
                    self.tasks.schedule(Task::FindPhones(peer.clone()), now);
                }
            }
        }
    }

    // --- Messages of the user ----------------------------------------------

    /// Sends a message. It is in the archive before this answers, so that
    /// the user knows whether it will go.
    pub async fn send(
        &mut self,
        id: &ConversationId,
        content: Map<String, Value>,
        reply_to: Option<MessageId>,
        files: Files,
    ) -> Result<MessageId> {
        self.may_send(id)?;
        let content = Value::Object(content);
        check_encryptable(MSG, &content)?;
        let said = files_of(&content);
        let Value::Object(content) = content else {
            unreachable!("it was made from an object");
        };
        // Before the delivery gives the message to the server: whether it
        // waits for a channel.
        self.align_ways(id, true);
        self.check_file_sizes(id, &said)?;
        // What still waits to be saved is older and must not come later.
        self.save().await?;
        let (mut chat, mut line) = (self.chats[id].clone(), self.lines[id].clone());
        let (message, step) = line.send(content, reply_to, self.moment(), self.deps.rng.as_ref())?;
        chat.last_activity = self.time();
        let mut mutations = step.mutations;
        mutations.extend(with_notes(files(id, &message), &said)?);
        mutations.push(Mutation::PutConversation(chat.to_record()));
        self.deps.archive.commit(mutations).await?;
        self.chats.insert(id.clone(), chat);
        self.lines.insert(id.clone(), line);
        self.send_frames(id, step.actions);
        Ok(message)
    }

    /// Whether the user can send something in a chat.
    pub fn may_send(&self, id: &ConversationId) -> Result<&Chat> {
        let chat = self.chat(id)?;
        chat.require(ChatState::Active)?;
        if self.blocks.contains_key(&chat.peer) {
            return Err(peer_blocked());
        }
        self.unless_suspended()?;
        Ok(chat)
    }

    /// Fails while the operator of the account's server has suspended the
    /// account.
    pub fn unless_suspended(&self) -> Result<()> {
        if self.deps.suspended {
            return Err(UsirError::suspended());
        }
        Ok(())
    }

    /// Whether the peer's phone still has to confirm a message. Fails when it
    /// is none of this side's.
    async fn is_under_way(&self, id: &ConversationId, message: &MessageId) -> Result<bool> {
        self.chat(id)?;
        let mut unconfirmed = self.lines.get(id).into_iter().flat_map(Delivery::unconfirmed);
        if unconfirmed.any(|sent| sent.id == *message) {
            return Ok(true);
        }
        match self.outgoing_status(id, message).await? {
            Some(_) => Ok(false),
            None => Err(no_such_message()),
        }
    }

    /// The user says whether a message may go through the server although
    /// this side keeps its messages off it.
    pub async fn answer_server_question(
        &mut self,
        id: &ConversationId,
        message: &MessageId,
        allow: bool,
    ) -> Result<()> {
        if !self.is_under_way(id, message).await? {
            return Ok(());
        }
        // An exception widens this side's limits, not the peer's.
        if allow && peer_never_server(self.may_send(id)?) == Some(true) {
            return Err(wrong_state());
        }
        self.deliver(id, |line, _| line.set_exception(message, allow));
        Ok(())
    }

    /// The user wants a message to go now that did not.
    pub async fn send_now(&mut self, id: &ConversationId, message: &MessageId) -> Result<()> {
        if !self.is_under_way(id, message).await? {
            return Ok(());
        }
        let (peer, now) = (self.may_send(id)?.peer.clone(), self.now());
        self.deliver(id, |line, _| line.let_go(message));
        let upload = Task::Upload(id.clone(), message.clone());
        for task in [Task::FindPhones(peer), upload, Task::Post(id.clone())] {
            if !self.tasks.is_running(&task) {
                self.tasks.start_over(&task, now);
            }
        }
        Ok(())
    }

    /// The user has seen the messages of a chat up to `last`. What is behind
    /// it stays unread.
    pub async fn mark_read(&mut self, id: &ConversationId, last: &MessageId) -> Result<()> {
        self.chat(id)?;
        // The archive has to have them.
        self.save().await?;
        let place = view::place_of(&*self.deps.archive, id, last).await?;
        if self.chats.get_mut(id).is_some_and(|chat| chat.read_up_to(place)) {
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        self.count_anew(id).await
    }

    /// `message` is about to go away without a trace. When the user has seen
    /// nothing behind it, they have seen the one before it.
    pub async fn read_no_further(&mut self, id: &ConversationId, message: &MessageId) -> Result<()> {
        let is_last = |chat: &&mut Chat| chat.read_to.as_ref().is_some_and(|last| last.id == *message);
        if let Some(chat) = self.chats.get_mut(id).filter(is_last) {
            let (anchor, limit) = (message.clone(), 1);
            let before = self.deps.archive.messages(id, Window::Before { anchor, limit }).await?;
            chat.read_to = before.last().map(Place::of);
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        Ok(())
    }

    /// Counts the unread messages of a chat anew, by what the archive has:
    /// the user has read some, or a backup brought some.
    async fn count_anew(&mut self, id: &ConversationId) -> Result<()> {
        let count = view::count_unread(&*self.deps.archive, &self.chats[id]).await?;
        if self.unread(id).await? != count {
            self.set_unread(id, count);
        }
        Ok(())
    }

    /// The peer takes `message` back. When the user has not read it, there is
    /// nothing left to read.
    pub async fn unread_no_more(&mut self, id: &ConversationId, message: &MessageRecord) {
        let gone = |chat: &mut Chat| chat.note_gone(&Place::of(message));
        if !self.chats.get_mut(id).is_some_and(gone) {
            return;
        }
        self.unsaved.insert(Kept::Chat(id.clone()));
        // When the archive cannot tell, the next message that the user reads
        // makes up for that.
        if let Ok(unread) = self.unread(id).await {
            self.set_unread(id, unread.saturating_sub(1));
        }
    }

    /// The unread messages of a chat, those that wait to be saved included.
    async fn unread(&self, id: &ConversationId) -> Result<u32> {
        let mut latest = self.writes.get(id).into_iter().flatten().rev();
        let waiting = latest.find_map(|mutation| match mutation {
            Mutation::SetUnread { count, .. } => Some(*count),
            _ => None,
        });
        match waiting {
            Some(count) => Ok(count),
            None => self.deps.archive.unread(id).await,
        }
    }

    fn set_unread(&mut self, id: &ConversationId, count: u32) {
        let conversation = id.clone();
        self.write(id, [Mutation::SetUnread { conversation, count }]);
    }

    // --- Messages of the peer ----------------------------------------------

    /// An event of the room's timeline, or one that this phone fetched
    /// because it was no use the first time.
    pub async fn on_message(&mut self, event: &RoomEvent) {
        let id = Chat::id_of(&event.room_id);
        let again = self.seen_again(event).await;
        let event = again.as_ref().unwrap_or(event);
        if self.is_past(event) {
            return self.on_past(&id, event).await;
        }
        if event.sender == self.me {
            return self.on_own_message(&id, event).await;
        }
        let Some(chat) = self.chats.get(&id).filter(|chat| chat.peer == event.sender) else {
            return;
        };
        if self.blocks.contains_key(&chat.peer) {
            return;
        }
        let Some(registered) = chat.master_key() else {
            // It comes with all the others once the user confirms the peer.
            return;
        };
        match &event.encryption {
            // The server can write such a one itself.
            EventEncryption::Plain => return,
            _ if self.is_sealed(event).await => {
                self.wait_for(&id, &event.event_id);
                let task = Task::Fetch(id, event.event_id.clone());
                return self.tasks.ensure(task, self.now().saturating_add(FETCH_AFTER));
            }
            EventEncryption::Decrypted {
                sender_master_key: Some(master_key),
                ..
            } if event.event_type == MSG => {
                if master_key != registered {
                    // Once the user confirms that identity.
                    return self.wait_for(&id, &event.event_id);
                }
            }
            _ => return self.forget_later(&id, &event.event_id),
        }
        self.take_as_accepted(&id);
        let (Some(chat), Some(line)) = (self.chats.get(&id), self.lines.get(&id)) else {
            // Once the user accepts the request.
            return self.wait_for(&id, &event.event_id);
        };
        let Ok(msg) = IncomingMsg::from_room_event(event) else {
            return self.forget_later(&id, &event.event_id);
        };
        if msg.device.as_ref() != line.peer_device() && chat.state.is_wanted() {
            // The peer may have another phone. When this one is not it, the
            // message is kept all the same, without a receipt.
            let (key, peer) = ((id.clone(), event.event_id.clone()), chat.peer.clone());
            if self.later.get(&key).is_none_or(|later| later.look != Look::Over) {
                return self.wait_for_phones(&id, &event.event_id, peer);
            }
        }
        self.forget_later(&id, &event.event_id);
        self.peer_wrote(&id);
        self.receive(&id, msg, Path::Server).await;
    }

    /// The peer's phone sent something that it sends only in a chat. So the
    /// peer accepted the request, or saw that the user did, also when the
    /// server did not say so yet. When the request counts as declined, the chat
    /// is over since, unless it only seemed so because the server had lost the
    /// room.
    pub fn take_as_accepted(&mut self, id: &ConversationId) {
        let Some(chat) = self.chats.get(id) else {
            return;
        };
        if chat.state == ChatState::Incoming && chat.accepted {
            self.tasks.cancel(&Task::Accept(id.clone()));
            return self.joined(id);
        }
        let (state, server_blocked, is_lost) = (chat.state, chat.server_blocked, chat.room_lost.is_some());
        if matches!(state, ChatState::Requested | ChatState::Declined) {
            self.activate(id, self.time());
        }
        if state != ChatState::Declined {
            return;
        }
        if is_lost && self.way_back(id).is_some() {
            return self.lose(id);
        }
        self.over(id, ChatState::PeerLeft, self.time());
        if is_lost {
            self.over_by_loss(id);
        }
        if server_blocked {
            self.ended_by_server(id, self.time());
        }
    }

    /// Takes in a message that the peer sent.
    pub async fn receive(&mut self, id: &ConversationId, msg: IncomingMsg, path: Path) {
        let known = self.message(id, &msg.id).await.ok().flatten();
        let stands = known.as_ref().filter(|known| known.recalled_by().is_none());
        // Nobody vouches for that one. This one takes its place.
        let is_replaced = stands.is_some_and(MessageRecord::is_unproven);
        if is_replaced {
            self.forget_want(id, &msg.id);
            let (conversation, message) = (id.clone(), msg.id.clone());
            self.write(
                id,
                [Mutation::DeleteMessage {
                    conversation,
                    id: message,
                }],
            );
        }
        let (is_news, message) = (self.is_news(id, &msg, known.as_ref()), msg.id.clone());
        let known = known.filter(|_| !is_replaced);
        if path == Path::Server {
            // Its files are where the last copy says.
            let anew = known.as_ref().and_then(|known| msg.with_its_places(known));
            self.write(id, anew.map(Mutation::PutMessage));
            self.came_from_server(id, &msg);
        }
        let on_server = known.as_ref().is_some_and(|known| has_place(&known.content));
        let files = self.comes_without(id, &msg, path, known.as_ref()).await;
        if files.is_empty() {
            self.deliver(id, |line, now| line.on_msg(msg, path, now));
        } else {
            self.deliver(id, |line, now| line.on_msg_without_files(msg, path, now));
            self.want(id, &message, files, on_server);
        }
        if !is_news {
            return;
        }
        let unread = self.unread(id).await.unwrap_or_default();
        self.set_unread(id, unread.saturating_add(1));
        self.note_unread(id, &message).await;
        let now = self.time();
        if let Some(chat) = self.chats.get_mut(id) {
            chat.last_activity = now;
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// The user has not seen `message`, which has just come.
    pub async fn note_unread(&mut self, id: &ConversationId, message: &MessageId) {
        let record = self.message(id, message).await.ok().flatten();
        if let (Some(chat), Some(record)) = (self.chats.get_mut(id), record) {
            chat.note_unread(Place::of(&record));
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// Whether a message of the peer is news to the user, which this phone has
    /// as `known` so far.
    pub fn is_news(&self, id: &ConversationId, msg: &IncomingMsg, known: Option<&MessageRecord>) -> bool {
        let Some(chat) = self.chats.get(id) else {
            return false;
        };
        if let Some(known) = known {
            // The one that the server had does not count. But the peer never
            // heard that anybody has the message, and the user may not have
            // seen it here either.
            return known.marks().doubt.is_some() && !chat.has_read(&Place::of(known));
        }
        // The user may have seen it on the phone before this one, when a
        // backup did not bring all of that, and does not say otherwise.
        let place = Place {
            at: Timestamp::from_millis(i64::try_from(msg.clock).unwrap_or(i64::MAX)),
            id: msg.id.clone(),
        };
        let seen_before = chat.past.as_ref().and_then(|past| past.read_to.as_ref());
        seen_before < Some(&place) || chat.came_late.contains_key(&msg.id)
    }

    /// Whether an event of the peer is no use yet: this phone cannot open it
    /// or does not know the device that wrote it, and it may be a message
    /// that this phone does not have.
    pub async fn is_sealed(&self, event: &RoomEvent) -> bool {
        let id = Chat::id_of(&event.room_id);
        if self.chats.get(&id).is_none_or(|chat| chat.peer != event.sender) || self.is_past(event) {
            return false;
        }
        match &event.encryption {
            EventEncryption::UnableToDecrypt => true,
            // The key came from the backup, which does not say whose it is,
            // or the device is new.
            EventEncryption::Decrypted {
                sender_master_key: None,
                ..
            } => match IncomingMsg::from_room_event(event) {
                Ok(msg) => !self.has_message(&id, &msg.id).await,
                Err(_) => false,
            },
            EventEncryption::Decrypted { .. } | EventEncryption::Plain => false,
        }
    }

    async fn has_message(&self, id: &ConversationId, message: &MessageId) -> bool {
        matches!(self.message(id, message).await, Ok(Some(_)))
    }

    // --- Messages for later ------------------------------------------------

    /// The messages of a chat that wait.
    pub fn later_of(&self, id: &ConversationId) -> impl Iterator<Item = &Later> {
        let from = (id.clone(), EventId::new(""));
        let of_chat = self.later.range(from..).map(|(_, later)| later);
        of_chat.take_while(move |later| later.chat == *id)
    }

    fn wait_for(&mut self, id: &ConversationId, event: &EventId) {
        let later = Later {
            chat: id.clone(),
            event: event.clone(),
            at: self.server_now(),
            look: Look::NotYet,
        };
        let key = later.key();
        if self.later.contains_key(&key) {
            return;
        }
        self.later.insert(key, later);
        self.unsaved.insert(Kept::Later(id.clone(), event.clone()));
        let same = |later: &Later| later.chat == *id;
        for (chat, event) in surplus(&self.later, |later| later.at, same, LATER_KEPT, usize::MAX) {
            self.forget_later(&chat, &event);
        }
    }

    /// The same until this phone looked for the devices of `peer`, who wrote
    /// the message.
    fn wait_for_phones(&mut self, id: &ConversationId, event: &EventId, peer: UserId) {
        self.wait_for(id, event);
        let now = self.now();
        if let Some(later) = self.later.get_mut(&(id.clone(), event.clone())) {
            // One that is under way may have begun before the peer wrote.
            later.look = Look::Begun;
            self.tasks.schedule(Task::FindPhones(peer), now);
        }
    }

    pub fn forget_later(&mut self, id: &ConversationId, event: &EventId) {
        if let Some(later) = self.later.remove(&(id.clone(), event.clone())) {
            self.tasks.cancel(&later.task());
            self.unsaved.insert(Kept::Later(id.clone(), event.clone()));
        }
    }

    /// Forgets the messages that the server has deleted by now. Until it has
    /// said what time it is, that can be none.
    pub fn drop_old_later(&mut self) {
        let Some(now) = self.server_said() else {
            return;
        };
        let kept = self.deps.delivery.server_retention;
        for (id, event) in keys_where(&self.later, |later| later.at.saturating_add(kept) < now) {
            self.forget_later(&id, &event);
        }
    }

    /// The peer's phones are known as of now.
    fn look_is_over(&mut self, id: &ConversationId) {
        let begun = |later: &&mut Later| later.chat == *id && later.look == Look::Begun;
        for later in self.later.values_mut().filter(begun) {
            later.look = Look::Over;
        }
        self.take_up_later(id);
    }

    /// Something changed that the messages of a chat may have waited for.
    pub fn take_up_later(&mut self, id: &ConversationId) {
        let now = self.now();
        for task in self.later_of(id).map(Later::task).collect::<Vec<_>>() {
            self.tasks.schedule(task, now);
        }
    }

    // --- Receipts and settings ---------------------------------------------

    /// A receipt or the settings of the peer, or a message that it took back.
    pub async fn on_note(&mut self, note: ToDeviceEvent) {
        let Some(id) = self.chat_of(&note) else {
            return self.amend_request(&note);
        };
        if self.blocks.contains_key(&note.sender) && note.event_type != POLICY {
            // Settings count for the time after the user unblocks the peer.
            return;
        }
        let (device, vouched_by) = (note.sender_key.as_ref(), note.sender_master_key.as_ref());
        if self.is_from_phone(&self.chats[&id], device, vouched_by) {
            self.heed(&id, &note).await;
        } else {
            self.on_stranger(&id, note);
        }
    }

    /// Keeps what came from a device that this phone cannot place, and looks
    /// for the device, unless it did.
    fn on_stranger(&mut self, id: &ConversationId, note: ToDeviceEvent) {
        let (Some(device), peer) = (note.sender_key.clone(), note.sender.clone()) else {
            return;
        };
        let mut strangers = self.strangers.get(&peer).into_iter().flatten();
        if strangers.any(|stranger| stranger.device == device && stranger.looks == Looks::Two) {
            return;
        }
        if let (Some(message), Some(chat)) = (settings_in(&note), self.chats.get_mut(id)) {
            let earlier = [chat.peer_policy.as_ref(), chat.told.as_ref().map(|told| &told.policy)];
            let policy = message.policy;
            if earlier.into_iter().flatten().all(|known| known.clock < policy.clock) {
                let by = device.clone();
                chat.told = Some(Told { by, policy });
                self.unsaved.insert(Kept::Chat(id.clone()));
            }
        }
        if note.sender_master_key.is_none() && self.listens_to(&peer) {
            self.look_for_sender(&peer, device, Note::Event(note));
        }
    }

    /// Keeps what `device` sent, which this phone cannot place, until it
    /// has looked for the device.
    pub fn look_for_sender(&mut self, peer: &UserId, device: DeviceKey, note: Note) {
        let stranger = self.stranger(peer, &device);
        stranger.notes.push(note);
        if stranger.notes.len() > NOTES_KEPT {
            stranger.notes.remove(0);
        }
    }

    /// What this phone knows of a device that it cannot place. It looks for
    /// a new one at once.
    fn stranger(&mut self, peer: &UserId, device: &DeviceKey) -> &mut Stranger {
        let is_known = |stranger: &Stranger| stranger.device == *device;
        let now = self.now();
        if !self.strangers.get(peer).into_iter().flatten().any(is_known) {
            self.tasks.schedule(Task::FindPhones(peer.clone()), now);
            let strangers = self.strangers.entry(peer.clone()).or_default();
            strangers.push(Stranger {
                device: device.clone(),
                since: self.syncs,
                looks: Looks::None,
                notes: Vec::new(),
            });
            if strangers.len() > STRANGERS_KEPT {
                let oldest = strangers.remove(0);
                self.forget_told(peer, &oldest.device);
            }
        }
        let mut strangers = self.strangers.get_mut(peer).into_iter().flatten();
        strangers.find(|stranger| is_known(stranger)).expect("it is known now")
    }

    /// This phone did not find `device`: what it told as the settings of
    /// `peer` does not count.
    fn forget_told(&mut self, peer: &UserId, device: &DeviceKey) {
        for id in self.with_peer(peer) {
            let told = self.chats.get_mut(&id).map(|chat| &mut chat.told);
            if told.is_some_and(|told| told.take_if(|told| told.by == *device).is_some()) {
                self.unsaved.insert(Kept::Chat(id));
            }
        }
    }

    /// The device that sent a request changed its settings before the request
    /// shows here.
    fn amend_request(&mut self, note: &ToDeviceEvent) {
        let Some(message) = settings_in(note) else {
            return;
        };
        let (room, sender) = (message.room_id, note.sender.clone());
        let Some(waiting) = self.requests.get_mut(&(room.clone(), sender.clone())) else {
            return;
        };
        let known = waiting.policy.as_ref().map(|policy| policy.clock);
        if note.sender_key.as_ref() != Some(&waiting.device) || known >= Some(message.policy.clock) {
            return;
        }
        waiting.policy = Some(message.policy);
        self.unsaved.insert(Kept::Request(room, sender));
    }

    /// The chat that a receipt or settings are about, when they may be the
    /// peer's.
    fn chat_of(&self, note: &ToDeviceEvent) -> Option<ConversationId> {
        let room = note.content.get("room_id")?.as_str()?;
        let id = Chat::id_of(&RoomId::new(room));
        let chat = self.chats.get(&id)?;
        // The phone that asked may still change its settings, whoever it is.
        let is_known = chat.registration.is_some() || chat.state == ChatState::Incoming;
        (chat.peer == note.sender && is_known).then_some(id)
    }

    /// Whether the registered identity of the peer vouches for `device`,
    /// which `vouched_by` vouches for as far as the gateway knows, or the
    /// device sent the request that the user has not answered yet.
    pub fn is_from_phone(&self, chat: &Chat, device: Option<&DeviceKey>, vouched_by: Option<&MasterKey>) -> bool {
        let Some(device) = device else {
            return false;
        };
        let asks = chat.state == ChatState::Incoming && chat.requested.contains(device);
        let is_vouched_for = || match vouched_by {
            Some(master_key) => Some(master_key) == chat.master_key(),
            None => {
                let phones = self.phones_of(chat);
                phones.is_some_and(|phones| phones.devices.contains_key(device))
            }
        };
        asks || is_vouched_for()
    }

    async fn heed(&mut self, id: &ConversationId, note: &ToDeviceEvent) {
        self.peer_wrote(id);
        match note.event_type.as_str() {
            RECALL => self.on_recall_note(id, note).await,
            RECEIPT => {
                if let Ok(ack) = ack_from_content(&self.chats[id].room_id, &note.content) {
                    self.deliver(id, |line, now| line.on_ack(&ack, Path::Server, now.on_server()));
                }
            }
            _ => {
                if let Some((phone, message)) = note.sender_key.clone().zip(settings_in(note)) {
                    self.on_policy(id, phone, message);
                    self.accepted_after_all(id);
                }
            }
        }
    }

    /// `phone` of the peer told its settings, and which version of this
    /// side's it has.
    fn on_policy(&mut self, id: &ConversationId, phone: DeviceKey, message: PolicyMessage) {
        let now = self.now();
        // An older version is one that the peer went back to: it learns from
        // the answer that a later one is known.
        let outdated = !self.take_settings(id, message.policy);
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        let own = chat.policy.clock;
        if let Some(have) = message.have.filter(|have| *have > own) {
            // This phone is the one that went back.
            chat.policy.clock = clock_after(have, now);
        }
        if message.have == Some(own) && !outdated {
            self.told_settings(id, phone, own);
        } else {
            self.tell_settings(id);
        }
        self.deliver(id, |line, _| line.peer_told_settings());
    }

    /// Takes over the settings that the peer told, unless this phone knows
    /// later ones. `false` when it does.
    pub fn take_settings(&mut self, id: &ConversationId, told: Policy) -> bool {
        let Some(chat) = self.chats.get_mut(id) else {
            return false;
        };
        if chat.told.take_if(|other| other.policy.clock <= told.clock).is_some() {
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        let known = chat.peer_policy.as_ref();
        if known.is_some_and(|known| known.clock > told.clock) {
            return false;
        }
        if known != Some(&told) {
            chat.peer_policy = Some(told);
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        true
    }

    /// Whether the peer has to learn this side's settings now.
    pub fn tells_settings(&self, id: &ConversationId) -> bool {
        let told = |chat: &Chat| matches!(chat.state, ChatState::Requested | ChatState::Active);
        self.chats.get(id).is_some_and(|chat| chat.policy_due && told(chat))
    }

    /// Has the peer learn this side's settings, again if it did before.
    pub fn tell_settings(&mut self, id: &ConversationId) {
        if let Some(chat) = self.chats.get_mut(id) {
            chat.policy_due = true;
            self.unsaved.insert(Kept::Chat(id.clone()));
            self.tasks.schedule(Task::SendPolicy(id.clone()), self.now());
        }
    }

    /// `phone` of the peer got the version `clock` of this side's settings.
    pub fn told_settings(&mut self, id: &ConversationId, phone: DeviceKey, clock: Timestamp) {
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        if chat.policy.clock != clock {
            // A request that was on its way when they changed may arrive
            // after the change.
            self.tell_settings(id);
        } else if chat.policy_due || chat.policy_at.as_ref() != Some(&phone) {
            chat.policy_due = false;
            chat.policy_at = Some(phone);
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    // --- The settings of this side -----------------------------------------

    /// Sets the choice of one chat for "never through the server"; `None`
    /// follows the default.
    pub fn set_never_server(&mut self, id: &ConversationId, choice: Option<bool>) -> Result<()> {
        self.choose(id, |chat| chat.never_server = choice)
    }

    /// The same for "hide IP", but for every chat with the peer: the two have
    /// more than one when both asked at the same time, and each of them could
    /// show the address.
    pub fn set_hide_ip(&mut self, id: &ConversationId, choice: Option<bool>) -> Result<()> {
        let peer = self.chat(id)?.peer.clone();
        if choice == Some(true) && (self.deps.relay_file_limit)().is_none() {
            return Err(UsirError::new(
                ErrorKind::Forbidden,
                codes::NO_RELAY,
                "the server of the account has no relay",
            ));
        }
        let mut chats = BTreeSet::from_iter(self.with_peer(&peer));
        chats.insert(id.clone());
        for id in chats {
            self.choose(&id, |chat| chat.hide_ip = choice)?;
        }
        Ok(())
    }

    fn choose(&mut self, id: &ConversationId, choice: impl FnOnce(&mut Chat)) -> Result<()> {
        self.chat(id)?;
        if let Some(chat) = self.chats.get_mut(id) {
            choice(chat);
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        self.apply_settings(id);
        Ok(())
    }

    /// Reads the settings and applies them. Until it went through nothing
    /// goes through the server.
    pub async fn read_settings(&mut self) -> Result<()> {
        let mut settings = Settings::default();
        for (setting, key) in [
            (&mut settings.never_server, NEVER_SERVER),
            (&mut settings.hide_ip, HIDE_IP),
            (&mut settings.community_requests, COMMUNITY_REQUESTS),
            (&mut settings.nudges, ACCEPT_NUDGES),
        ] {
            let value = self.deps.archive.setting(key).await?;
            *setting = value.and_then(|value| value.as_bool()).unwrap_or(*setting);
        }
        let before = std::mem::replace(&mut self.settings, settings);
        self.settings_due = false;
        if settings.community_requests && !before.community_requests {
            self.wanted_again();
        }
        if settings.nudges != before.nudges && self.saw_nudge_rule {
            self.tasks.schedule(Task::KeepNudgeRule, self.now());
        }
        for id in self.chats.keys().cloned().collect::<Vec<_>>() {
            self.apply_settings(&id);
        }
        Ok(())
    }

    /// The settings of a new chat.
    pub fn new_policy(&self) -> Policy {
        Policy {
            never_server: self.settings.never_server,
            hide_ip: self.settings.hide_ip,
            clock: self.now(),
        }
    }

    /// Works out the settings of a chat anew.
    pub fn apply_settings(&mut self, id: &ConversationId) {
        let (now, settings) = (self.now(), self.settings);
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        let never_server = chat.never_server.unwrap_or(settings.never_server);
        let hide_ip = chat.hide_ip.unwrap_or(settings.hide_ip);
        if (chat.policy.never_server, chat.policy.hide_ip) != (never_server, hide_ip) {
            chat.policy = Policy {
                never_server,
                hide_ip,
                clock: clock_after(chat.policy.clock, now),
            };
            let policy = chat.policy.to_frame();
            self.tell_settings(id);
            self.send_frame(id, Body::Policy(policy));
        }
    }
}

/// Whether the peer keeps its messages off the server; `None` while this
/// phone cannot tell.
pub(super) fn peer_never_server(chat: &Chat) -> Option<bool> {
    let known = chat.peer_policy.as_ref().filter(|_| chat.told.is_none());
    known.map(|policy| policy.never_server)
}

/// Whether a message of a chat may go through the server, as far as this
/// phone knows what both sides want. `exception` is what the user said to
/// that.
pub(super) fn may_use_server(chat: &Chat, exception: Option<bool>) -> bool {
    let own = !chat.policy.never_server || exception == Some(true);
    own && peer_never_server(chat) != Some(true)
}

/// The settings that `note` tells, if it does.
fn settings_in(note: &ToDeviceEvent) -> Option<PolicyMessage> {
    let is_policy = note.event_type == POLICY;
    is_policy
        .then(|| PolicyMessage::from_content(&note.content).ok())
        .flatten()
}
