// SPDX-License-Identifier: AGPL-3.0-only

//! Two phones in one direct chat, each with its archive and a [`Delivery`],
//! a channel that loses what is in flight when it breaks, and a server with
//! the direct-chat room (kept for the retention period) and to-device
//! messages. Everything runs on one simulated clock, driven by [`Op`]s.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use futures::executor::block_on;
use serde_json::{Value, json};
use usir_dm::delivery::{
    Action, Chat, Delivery, DeliveryConfig, IncomingMsg, MSG, OutgoingState, OutgoingStatus, Path, Post, RECORD_MODULE,
    ServerUse, Step, Unconfirmed, ack_from_content,
};
use usir_dm::frame::{Body, Hello, Summary};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::platform::SeededRng;
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::{Archive, ConversationId, DeviceId, EventId, MessageId, RoomId, Timestamp, UserId};

/// The epoch of the simulated clock.
pub const T0: i64 = 1_797_465_600_000;
/// The server's retention period for direct-chat messages.
const RETENTION_MS: i64 = 3 * 24 * 60 * 60 * 1000;

/// One thing that happens.
#[derive(Clone, Debug)]
pub enum Op {
    /// The user of phone `i` sends a message.
    Send(usize),
    /// A channel comes up on this path.
    Connect(Path),
    /// The channel breaks; what is in flight is lost.
    Disconnect,
    /// Up to `n` frames from phone `i` arrive.
    Deliver(usize, u8),
    /// Phone `i` fetches from the server.
    Sync(usize),
    /// The oldest post of phone `i` in flight ends.
    CompletePost(usize, PostOutcome),
    /// Time passes.
    Advance(i64),
    /// Phone `i`'s process dies.
    Kill(usize),
    /// Phone `i` dies after committing its next step, before its actions.
    CrashAfterCommit(usize),
    /// Phone `i` dies while handling its next input, before committing.
    CrashBeforeCommit(usize),
    /// Phone `i` starts again.
    Restart(usize),
    /// Phone `i` backs up its archive.
    Backup(usize),
    /// Phone `i` moves to a new device: from its last backup if `stale`
    /// (nothing at all without one), otherwise with everything it has.
    Restore(usize, bool),
    /// Phone `i` sees its peer's identity change.
    IdentityChange(usize),
    /// The user of phone `i` confirms the peer's new identity.
    IdentityConfirm(usize),
    /// Phone `i` looks for messages the server dropped.
    Retention(usize),
    /// Phone `i` retries what waits.
    Retry(usize),
    /// The user of phone `i` turns "never through the server" on or off; the
    /// peer's phone hears of it at once.
    Never(usize, bool),
    /// The user of phone `i` lets the unconfirmed message `n` go through the
    /// server all the same, or not.
    Except(usize, u8, bool),
}

/// How a post ends.
#[derive(Clone, Copy, Debug)]
pub enum PostOutcome {
    /// Stored on the server and reported.
    Stored,
    /// Not stored, reported as failed.
    Failed,
    /// Stored, but reported as failed (the reply was lost).
    StoredButFailed,
}

/// A room event waiting on the server for one phone.
struct Stored {
    posted: i64,
    /// The device the sender encrypted it for; another one cannot read it.
    for_device: DeviceId,
    event: RoomEvent,
}

#[derive(Default)]
struct Server {
    /// The peer's events each phone has not fetched yet.
    room: [VecDeque<Stored>; 2],
    /// To-device messages for each phone, with the device they are for.
    to_device: [VecDeque<(DeviceId, Value)>; 2],
    events: u64,
}

struct Link {
    path: Path,
    /// Frames in flight from each phone.
    queues: [VecDeque<Body>; 2],
}

enum Crash {
    AfterCommit,
    BeforeCommit,
}

struct Phone {
    user: UserId,
    device: DeviceId,
    devices: u32,
    archive: MemoryArchive,
    delivery: Option<Delivery>,
    crash: Option<Crash>,
    /// Posts in flight, with the device each is encrypted for.
    posts: VecDeque<(Post, DeviceId)>,
    backup: Option<Snapshot>,
    /// The peer's messages this phone lost by moving to an older backup.
    lost_by_restore: BTreeSet<MessageId>,
    /// When this phone last moved to an older backup.
    stale_restore_at: Option<i64>,
    /// The peer's device as this phone knows it.
    peer_device: Option<DeviceId>,
    /// Its messages it has seen confirmed.
    confirmed: BTreeSet<MessageId>,
    /// What it may use the server for, as far as it heard.
    server: ServerUse,
    /// The messages that its user let through the server, and whether the
    /// user still does.
    exceptions: BTreeMap<MessageId, bool>,
    /// Something of the peer came through the server, and no receipt went
    /// since.
    server_brought: bool,
}

/// The data of an archive, to put into a new one.
#[derive(Clone, Default)]
struct Snapshot {
    messages: Vec<MessageRecord>,
    records: Vec<(String, Vec<u8>)>,
    /// [`Phone::server_brought`] at that time: whoever restores it knows of
    /// no receipt since.
    server_brought: bool,
}

/// What the network did, for the properties.
#[derive(Default)]
pub struct Traffic {
    /// Posts handed to the server.
    pub posts: u64,
    /// To-device receipts handed to the server.
    pub to_device: u64,
    /// The paths each message was actually sent on.
    pub paths: BTreeMap<MessageId, BTreeSet<Path>>,
    /// When each message was first sent, for the restore exceptions.
    pub sent_at: BTreeMap<MessageId, i64>,
    /// How often each message was handed to a path.
    pub copies: BTreeMap<MessageId, u32>,
    /// What happened, for the coverage figures of the report.
    pub events: Events,
}

/// Counts of the faults and changes that actually happened.
#[derive(Clone, Debug, Default)]
pub struct Events {
    pub channels: u64,
    pub breaks: u64,
    pub deaths: u64,
    pub crashes_after_commit: u64,
    pub crashes_before_commit: u64,
    pub moves: u64,
    pub moves_to_older_backups: u64,
    pub purged: u64,
    pub unreadable: u64,
    pub failed_posts: u64,
    pub new_epochs: u64,
    pub identity_holds: u64,
    /// Holds that began with a channel up, which counts no more.
    pub channels_given_up: u64,
    /// Confirmations of the peer's new identity with messages the server
    /// dropped, which wait for the peer to show up.
    pub dropped_at_confirmations: u64,
    /// Messages that went to the server because the user made an exception
    /// for them.
    pub exceptions: u64,
    /// Receipts through the server although a side keeps its messages off
    /// it.
    pub receipts_all_the_same: u64,
}

impl Events {
    /// Adds the counts of another world.
    pub fn add(&mut self, other: &Self) {
        self.channels += other.channels;
        self.breaks += other.breaks;
        self.deaths += other.deaths;
        self.crashes_after_commit += other.crashes_after_commit;
        self.crashes_before_commit += other.crashes_before_commit;
        self.moves += other.moves;
        self.moves_to_older_backups += other.moves_to_older_backups;
        self.purged += other.purged;
        self.unreadable += other.unreadable;
        self.failed_posts += other.failed_posts;
        self.new_epochs += other.new_epochs;
        self.identity_holds += other.identity_holds;
        self.channels_given_up += other.channels_given_up;
        self.dropped_at_confirmations += other.dropped_at_confirmations;
        self.exceptions += other.exceptions;
        self.receipts_all_the_same += other.receipts_all_the_same;
    }
}

/// What kind of input a step answers, for the invariants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    /// Something on this phone: the user, a timer, a report of a post.
    Local,
    /// The peer shows up: a channel, or anything from it through the server.
    PeerShowsUp,
    /// A frame on the open channel.
    Channel,
}

/// The world.
pub struct World {
    now: i64,
    skew: [i64; 2],
    /// Who keeps their messages off the server.
    never: [bool; 2],
    conversation: ConversationId,
    room_id: RoomId,
    phones: [Phone; 2],
    server: Server,
    link: Option<Link>,
    rng: SeededRng,
    counter: u64,
    pub traffic: Traffic,
    /// Broken invariants, checked by the properties.
    pub violations: Vec<String>,
}

fn other(i: usize) -> usize {
    1 - i
}

impl World {
    /// Two phones that both have the chat; `never` says who keeps their
    /// messages off the server, and `skew` shifts each phone's clock.
    pub fn new(never: [bool; 2], skew: [i64; 2], seed: u64) -> Self {
        let conversation = ConversationId::new("dm-alice-bob");
        let room_id = RoomId::new("!dm:example.org");
        let phone = |name: &str| Phone {
            user: UserId::new(format!("@{name}:example.org")),
            device: DeviceId::new(format!("{name}-1")),
            devices: 1,
            archive: MemoryArchive::new(),
            delivery: None,
            crash: None,
            posts: VecDeque::new(),
            backup: None,
            lost_by_restore: BTreeSet::new(),
            stale_restore_at: None,
            peer_device: None,
            confirmed: BTreeSet::new(),
            server: ServerUse::Nothing,
            exceptions: BTreeMap::new(),
            server_brought: false,
        };
        let mut world = Self {
            now: 0,
            skew,
            never,
            conversation,
            room_id,
            phones: [phone("alice"), phone("bob")],
            server: Server::default(),
            link: None,
            rng: SeededRng::new(seed),
            counter: 0,
            traffic: Traffic::default(),
            violations: Vec::new(),
        };
        for i in 0..2 {
            let conversation = world.conversation_record();
            block_on(
                world.phones[i]
                    .archive
                    .commit(vec![Mutation::PutConversation(conversation)]),
            )
            .unwrap();
            world.start(i);
        }
        world
    }

    fn conversation_record(&self) -> ConversationRecord {
        ConversationRecord {
            id: self.conversation.clone(),
            kind: ConversationKind::Direct,
            room_id: Some(self.room_id.clone()),
            last_activity: Timestamp::from_millis(T0),
            data: Value::Null,
        }
    }

    fn time(&self, i: usize) -> Timestamp {
        Timestamp::from_millis(T0 + self.now + self.skew[i])
    }

    fn chat(&self, i: usize) -> Chat {
        Chat {
            conversation: self.conversation.clone(),
            room_id: self.room_id.clone(),
            me: self.phones[i].user.clone(),
            device: self.phones[i].device.clone(),
            peer: self.phones[other(i)].user.clone(),
        }
    }

    fn alive(&self, i: usize) -> bool {
        self.phones[i].delivery.is_some()
    }

    /// What phone `i` may use the server for.
    fn server_use(&self, i: usize) -> ServerUse {
        match (self.never[i], self.never[other(i)]) {
            (_, true) => ServerUse::Receipts,
            (true, false) => ServerUse::Exceptions,
            (false, false) => ServerUse::Everything,
        }
    }

    fn set_never(&mut self, i: usize, never: bool) {
        self.never[i] = never;
        for i in 0..2 {
            self.tell_server_use(i);
        }
    }

    fn tell_server_use(&mut self, i: usize) {
        let server = self.server_use(i);
        self.phones[i].server = server;
        self.with(i, Input::Local, |d| d.set_server_use(server));
    }

    fn except(&mut self, i: usize, id: &MessageId, allowed: bool) {
        let phone = &mut self.phones[i];
        if !matches!(phone.crash, Some(Crash::BeforeCommit)) {
            phone.exceptions.insert(id.clone(), allowed);
        }
        self.with(i, Input::Local, |d| d.set_exception(id, allowed));
    }

    /// Runs one operation.
    pub fn run(&mut self, op: &Op) {
        match *op {
            Op::Send(i) => self.send(i),
            Op::Connect(path) => self.connect(path),
            Op::Disconnect => self.disconnect(),
            Op::Deliver(i, n) => {
                for _ in 0..n {
                    self.deliver_one(i);
                }
            }
            Op::Sync(i) => self.sync(i),
            Op::CompletePost(i, outcome) => self.complete_post(i, outcome),
            Op::Advance(ms) => self.now += ms,
            Op::Kill(i) => self.kill(i),
            Op::CrashAfterCommit(i) => self.phones[i].crash = Some(Crash::AfterCommit),
            Op::CrashBeforeCommit(i) => self.phones[i].crash = Some(Crash::BeforeCommit),
            Op::Restart(i) => {
                if !self.alive(i) {
                    self.start(i);
                }
            }
            Op::Backup(i) => self.phones[i].backup = Some(self.snapshot(i)),
            Op::Restore(i, stale) => self.restore(i, stale),
            // The channel that is up counts no more for this phone, but
            // closes only later; the peer still sends on it.
            Op::IdentityChange(i) => self.with(i, Input::Local, Delivery::peer_identity_changed),
            Op::IdentityConfirm(i) => {
                let now = self.time(i);
                self.with(i, Input::Local, |d| d.peer_identity_confirmed(now));
            }
            Op::Retention(i) => {
                let now = self.time(i);
                self.with(i, Input::Local, |d| d.check_retention(now));
            }
            Op::Retry(i) => self.with(i, Input::Local, Delivery::retry),
            Op::Never(i, never) => self.set_never(i, never),
            Op::Except(i, n, allowed) => {
                let unconfirmed = self.phones[i].delivery.as_ref();
                let id = unconfirmed.and_then(|d| Some(d.unconfirmed().nth(n.into())?.id));
                if let Some(id) = id {
                    self.except(i, &id, allowed);
                }
            }
        }
    }

    /// Applies `input` to phone `i`'s delivery, if it runs, checks the
    /// invariants of the step and handles it.
    fn with(&mut self, i: usize, kind: Input, input: impl FnOnce(&mut Delivery) -> Step) {
        let Some(delivery) = self.phones[i].delivery.as_mut() else {
            return;
        };
        let before: BTreeMap<MessageId, OutgoingState> = delivery
            .unconfirmed()
            .map(|message| (message.id, message.status.state))
            .collect();
        let held_before = delivery.is_held();
        let had_channel = delivery.channel().is_some();
        let epoch_before = delivery.epoch();
        let step = input(delivery);
        let held = delivery.is_held();
        let events = &mut self.traffic.events;
        if delivery.epoch() != epoch_before {
            events.new_epochs += 1;
        }
        if held && !held_before {
            events.identity_holds += 1;
            events.channels_given_up += u64::from(had_channel);
        }
        if held_before && !held && before.values().any(|state| *state == OutgoingState::NotReceived) {
            events.dropped_at_confirmations += 1;
        }
        if held && delivery.channel().is_some() {
            self.violations
                .push(format!("phone {i} counts on a channel while holding for an identity"));
        }
        if held && !step.actions.is_empty() {
            self.violations.push(format!(
                "phone {i} sent {:?} while holding for an identity",
                step.actions
            ));
        }
        let after: BTreeSet<MessageId> = delivery.unconfirmed().map(|message| message.id).collect();
        for action in &step.actions {
            let resent = match action {
                Action::Frame(Body::Msg(msg)) => Some(MessageId::new(msg.message_id.clone())),
                Action::Post(post) => Some(post.id.clone()),
                _ => None,
            };
            if let Some(id) = resent
                && self.phones[i].confirmed.contains(&id)
            {
                self.violations
                    .push(format!("phone {i} sent {id} again after it was confirmed"));
            }
            if let Action::Post(Post { id, .. }) = action
                && before.get(id) == Some(&OutgoingState::NotReceived)
                && kind != Input::PeerShowsUp
            {
                self.violations.push(format!(
                    "phone {i} posted {id} again before the peer showed up ({kind:?})"
                ));
            }
        }
        if !matches!(self.phones[i].crash, Some(Crash::BeforeCommit)) {
            let confirmed = before.into_keys().filter(|id| !after.contains(id));
            self.phones[i].confirmed.extend(confirmed);
        }
        self.apply(i, step);
    }

    /// Commits a step and carries out its actions, or crashes on the way.
    fn apply(&mut self, i: usize, step: Step) {
        match self.phones[i].crash.take() {
            Some(Crash::BeforeCommit) => {
                self.traffic.events.crashes_before_commit += 1;
                self.kill(i);
                return;
            }
            Some(Crash::AfterCommit) => {
                self.traffic.events.crashes_after_commit += 1;
                block_on(self.phones[i].archive.commit(step.mutations)).expect("the archive takes the step");
                self.kill(i);
                return;
            }
            None => {}
        }
        block_on(self.phones[i].archive.commit(step.mutations)).expect("the archive takes the step");
        for action in step.actions {
            self.act(i, action);
        }
    }

    fn act(&mut self, i: usize, action: Action) {
        self.check_server(i, &action);
        match action {
            Action::Frame(body) => {
                if let Body::Msg(msg) = &body {
                    let path = self.link.as_ref().expect("frames only while a channel is up").path;
                    self.note_path(&MessageId::new(msg.message_id.clone()), path);
                }
                self.link.as_mut().expect("frames only while a channel is up").queues[i].push_back(body);
            }
            Action::Hello(summary) => {
                let hello = Hello {
                    epoch: summary.epoch,
                    summary: Some(summary),
                    ..Hello::default()
                };
                self.link.as_mut().expect("a channel is up").queues[i].push_back(Body::Hello(hello));
            }
            Action::Post(post) => {
                self.traffic.posts += 1;
                self.note_path(&post.id, Path::Server);
                let for_device = self.phones[i].peer_device.clone().expect("the peer's device is known");
                self.phones[i].posts.push_back((post, for_device));
            }
            Action::SendAck(content) => {
                self.traffic.to_device += 1;
                let peer = other(i);
                let for_device = self.phones[i].peer_device.clone().expect("the peer's device is known");
                self.server.to_device[peer].push_back((for_device, content.clone()));
                self.with(i, Input::Local, |d| d.receipt_sent(&content));
            }
        }
    }

    /// The server gets nothing against the settings of the two.
    fn check_server(&mut self, i: usize, action: &Action) {
        let phone = &mut self.phones[i];
        let server = phone.server;
        match action {
            Action::Post(Post { id, .. }) if server < ServerUse::Everything => {
                self.traffic.events.exceptions += 1;
                if server < ServerUse::Exceptions || phone.exceptions.get(id) != Some(&true) {
                    self.violations
                        .push(format!("phone {i} gave {id} to the server ({server:?})"));
                }
            }
            Action::SendAck(_) if server < ServerUse::Everything => {
                self.traffic.events.receipts_all_the_same += 1;
                if !phone.server_brought {
                    self.violations
                        .push(format!("phone {i} gave the server a receipt that it need not"));
                }
            }
            _ => {}
        }
        if matches!(action, Action::SendAck(_) | Action::Frame(Body::Ack(_))) {
            phone.server_brought = false;
        }
    }

    fn note_path(&mut self, id: &MessageId, path: Path) {
        *self.traffic.copies.entry(id.clone()).or_default() += 1;
        self.traffic.paths.entry(id.clone()).or_default().insert(path);
    }

    fn send(&mut self, i: usize) {
        if !self.alive(i) {
            return;
        }
        self.counter += 1;
        let Value::Object(content) = json!({ "msgtype": "m.text", "body": format!("message {}", self.counter) }) else {
            unreachable!()
        };
        let now = self.time(i);
        let delivery = self.phones[i].delivery.as_mut().unwrap();
        let held = delivery.is_held();
        let (id, step) = delivery.send(content, None, now, &self.rng).expect("valid content");
        if held && !step.actions.is_empty() {
            self.violations
                .push(format!("phone {i} sent {id} while holding for an identity"));
        }
        self.traffic.sent_at.entry(id).or_insert(self.now);
        self.apply(i, step);
    }

    fn connect(&mut self, path: Path) {
        if self.link.is_some() || !self.alive(0) || !self.alive(1) {
            return;
        }
        self.traffic.events.channels += 1;
        self.link = Some(Link {
            path,
            queues: [VecDeque::new(), VecDeque::new()],
        });
        for i in 0..2 {
            self.with(i, Input::PeerShowsUp, |d| d.channel_opened(path));
            if self.link.is_none() {
                // A crash on the way broke it again.
                return;
            }
        }
    }

    fn disconnect(&mut self) {
        if self.link.take().is_none() {
            return;
        }
        self.traffic.events.breaks += 1;
        for i in 0..2 {
            self.with(i, Input::Local, Delivery::channel_closed);
        }
    }

    fn deliver_one(&mut self, from: usize) {
        let to = other(from);
        let Some(link) = self.link.as_mut() else {
            return;
        };
        let path = link.path;
        let Some(body) = link.queues[from].pop_front() else {
            return;
        };
        let now = self.time(to);
        match body {
            Body::Hello(hello) => {
                let summary = hello.summary.unwrap_or_default();
                self.with(to, Input::PeerShowsUp, |d| d.on_summary(&summary, now));
            }
            Body::Summary(summary) => self.with(to, Input::PeerShowsUp, |d| d.on_summary(&summary, now)),
            Body::Msg(msg) => {
                let device = self.phones[from].device.clone();
                let msg = IncomingMsg::from_frame(&msg, &device).expect("a valid Msg");
                self.with(to, Input::Channel, |d| d.on_msg(msg, path, now));
            }
            Body::Ack(ack) => self.with(to, Input::Channel, |d| d.on_ack(&ack, path, now)),
            other => panic!("unexpected frame {other:?}"),
        }
    }

    fn sync(&mut self, i: usize) {
        if !self.alive(i) {
            return;
        }
        self.purge();
        while let Some(stored) = self.server.room[i].pop_front() {
            if stored.for_device != self.phones[i].device {
                self.traffic.events.unreadable += 1;
                continue; // encrypted for another device
            }
            let msg = IncomingMsg::from_room_event(&stored.event).expect("a valid event");
            let now = self.time(i);
            self.phones[i].server_brought = true;
            self.with(i, Input::PeerShowsUp, |d| d.on_msg(msg, Path::Server, now));
            if !self.alive(i) {
                return;
            }
        }
        while let Some((device, content)) = self.server.to_device[i].pop_front() {
            if device != self.phones[i].device {
                continue;
            }
            let ack = ack_from_content(&self.room_id, &content).expect("a valid receipt");
            let now = self.time(i);
            self.with(i, Input::PeerShowsUp, |d| d.on_ack(&ack, Path::Server, now));
            if !self.alive(i) {
                return;
            }
        }
    }

    /// The server drops what the peer did not fetch within the retention.
    fn purge(&mut self) {
        let now = self.now;
        for queue in &mut self.server.room {
            let before = queue.len();
            queue.retain(|stored| stored.posted + RETENTION_MS >= now);
            self.traffic.events.purged += (before - queue.len()) as u64;
        }
    }

    fn complete_post(&mut self, i: usize, outcome: PostOutcome) {
        if !self.alive(i) {
            return;
        }
        let Some((post, for_device)) = self.phones[i].posts.pop_front() else {
            return;
        };
        let Post {
            id, attempt, content, ..
        } = post;
        if matches!(outcome, PostOutcome::Stored | PostOutcome::StoredButFailed) {
            self.purge();
            self.server.events += 1;
            let event = RoomEvent {
                room_id: self.room_id.clone(),
                event_id: EventId::new(format!("$event{}", self.server.events)),
                sender: self.phones[i].user.clone(),
                event_type: MSG.to_owned(),
                state_key: None,
                origin_server_ts: Timestamp::from_millis(self.now),
                content,
                encryption: EventEncryption::Decrypted {
                    sender_device: Some(self.phones[i].device.clone()),
                    sender_master_key: None,
                },
                replaces: None,
            };
            self.server.room[other(i)].push_back(Stored {
                posted: self.now,
                for_device,
                event,
            });
        }
        let now = self.time(i);
        match outcome {
            PostOutcome::Stored => self.with(i, Input::Local, |d| d.server_sent(&id, attempt, now)),
            PostOutcome::Failed | PostOutcome::StoredButFailed => {
                self.traffic.events.failed_posts += 1;
                self.with(i, Input::Local, |d| d.server_send_failed(&id, attempt));
            }
        }
    }

    fn kill(&mut self, i: usize) {
        if self.phones[i].delivery.take().is_none() {
            return;
        }
        self.traffic.events.deaths += 1;
        self.phones[i].posts.clear();
        if self.link.take().is_some() {
            self.with(other(i), Input::Local, Delivery::channel_closed);
        }
    }

    /// Starts phone `i` from its archive.
    fn start(&mut self, i: usize) {
        let now = self.time(i);
        let chat = self.chat(i);
        let key = Delivery::record_key(&self.conversation);
        let record = block_on(self.phones[i].archive.record(RECORD_MODULE, &key)).unwrap();
        let (delivery, step) = match record {
            Some(bytes) => Delivery::load(chat, DeliveryConfig::default(), &bytes, now).expect("the state loads"),
            None => (Delivery::new(chat, DeliveryConfig::default(), now), Step::default()),
        };
        self.phones[i].delivery = Some(delivery);
        // The start itself does not crash: a pending crash hits a later step.
        let crash = self.phones[i].crash.take();
        self.apply(i, step);
        self.tell_server_use(i);
        let peer_device = self.phones[other(i)].device.clone();
        self.phones[i].peer_device = Some(peer_device.clone());
        self.with(i, Input::Local, |d| d.set_peer_device(peer_device, now));
        self.phones[i].crash = crash;
    }

    fn snapshot(&self, i: usize) -> Snapshot {
        let archive = &self.phones[i].archive;
        let messages = block_on(archive.messages(&self.conversation, Window::Latest { limit: usize::MAX })).unwrap();
        let records = block_on(archive.records(RECORD_MODULE, "")).unwrap();
        Snapshot {
            messages,
            records,
            server_brought: self.phones[i].server_brought,
        }
    }

    fn restore(&mut self, i: usize, stale: bool) {
        self.traffic.events.moves += 1;
        if stale {
            self.traffic.events.moves_to_older_backups += 1;
        }
        self.kill(i);
        let snapshot = if stale {
            self.phones[i].backup.clone().unwrap_or_default()
        } else {
            self.snapshot(i)
        };
        let before: BTreeSet<MessageId> = self.snapshot(i).messages.into_iter().map(|m| m.id).collect();
        let after: BTreeSet<MessageId> = snapshot.messages.iter().map(|m| m.id.clone()).collect();
        let peer = self.phones[other(i)].user.clone();
        let lost: Vec<MessageId> = self
            .snapshot(i)
            .messages
            .into_iter()
            .filter(|m| m.sender == peer && !after.contains(&m.id))
            .map(|m| m.id)
            .collect();
        debug_assert!(lost.iter().all(|id| before.contains(id)));
        self.phones[i].lost_by_restore.extend(lost);
        self.phones[i].server_brought = snapshot.server_brought;
        if stale {
            self.phones[i].stale_restore_at = Some(self.now);
            // An older state does not know what was confirmed since, nor
            // which exceptions the user took back.
            self.phones[i].confirmed.clear();
            for allowed in self.phones[i].exceptions.values_mut() {
                *allowed = true;
            }
        }
        let archive = MemoryArchive::new();
        let mut mutations = vec![Mutation::PutConversation(self.conversation_record())];
        mutations.extend(snapshot.messages.into_iter().map(Mutation::PutMessage));
        mutations.extend(snapshot.records.into_iter().map(|(key, value)| Mutation::SetRecord {
            module: RECORD_MODULE.to_owned(),
            key,
            value: Some(value),
        }));
        block_on(archive.commit(mutations)).unwrap();
        let phone = &mut self.phones[i];
        phone.archive = archive;
        phone.devices += 1;
        let name = phone
            .user
            .as_str()
            .trim_start_matches('@')
            .split(':')
            .next()
            .unwrap_or("x")
            .to_owned();
        phone.device = DeviceId::new(format!("{name}-{}", phone.devices));
        phone.crash = None;
        self.start(i);
        // The peer sees the new device.
        let peer = other(i);
        let device = self.phones[i].device.clone();
        self.phones[peer].peer_device = Some(device.clone());
        let now = self.time(peer);
        self.with(peer, Input::Local, |d| d.set_peer_device(device, now));
    }

    /// Brings both phones online with a good network until nothing moves,
    /// with a channel or through the server only. With a channel, after the
    /// first round, without any time passing, everything must be confirmed:
    /// the summaries bring back what the server lost. Through the server
    /// only, what the server lost waits for the retention period, then goes
    /// again when the peer answers a watch.
    ///
    /// A side that keeps its messages off the server, while the peer does
    /// not, first makes an exception for each, which has to be enough. Then
    /// both let everything through.
    pub fn settle(&mut self, channel: bool) {
        if !channel {
            self.disconnect();
        }
        for i in 0..2 {
            self.phones[i].crash = None;
            if !self.alive(i) {
                self.start(i);
            }
            let now = self.time(i);
            self.with(i, Input::Local, |d| d.peer_identity_confirmed(now));
        }
        if (0..2).any(|i| self.phones[i].delivery.as_ref().is_some_and(|d| d.channel().is_none())) {
            // A phone that gave up the channel sets up another one now.
            self.disconnect();
        }
        if channel {
            return self.confirm_all(true);
        }
        if let Some(i) = (0..2).find(|i| self.server_use(*i) == ServerUse::Exceptions) {
            for id in self.unconfirmed()[i].clone().into_iter().map(|message| message.id) {
                self.except(i, &id, true);
            }
            self.confirm_all(false);
            if let [message, ..] = self.unconfirmed()[i].as_slice() {
                self.violations
                    .push(format!("phone {i}: the exception did not bring {message:?} across"));
            }
        }
        for i in 0..2 {
            self.set_never(i, false);
        }
        self.confirm_all(false);
    }

    /// See [`World::settle`]: until everything is confirmed, or for six
    /// retention periods.
    fn confirm_all(&mut self, channel: bool) {
        for round in 0..6 {
            self.quiesce(channel);
            if round == 0 && channel {
                self.check_first_round();
            }
            if self.unconfirmed().iter().all(Vec::is_empty) {
                return;
            }
            // Something still waits for the server's retention to pass.
            self.disconnect();
            self.now += RETENTION_MS + 60_000;
            for i in 0..2 {
                let now = self.time(i);
                self.with(i, Input::Local, |d| d.check_retention(now));
            }
            // Both answer the other's watch.
            for i in 0..2 {
                self.with(i, Input::PeerShowsUp, Delivery::peer_online);
            }
        }
    }

    /// Completes every post, syncs and delivers every frame, with a channel
    /// up if `channel`, until nothing moves.
    fn quiesce(&mut self, channel: bool) {
        for _ in 0..50 {
            let mut moved = false;
            for i in 0..2 {
                while !self.phones[i].posts.is_empty() {
                    self.complete_post(i, PostOutcome::Stored);
                    moved = true;
                }
                moved |= !self.server.room[i].is_empty() || !self.server.to_device[i].is_empty();
                self.sync(i);
                self.with(i, Input::Local, Delivery::retry);
            }
            if channel && self.link.is_none() {
                self.connect(Path::Direct);
                moved = true;
            }
            for i in 0..2 {
                while self.link.as_ref().is_some_and(|link| !link.queues[i].is_empty()) {
                    self.deliver_one(i);
                    moved = true;
                }
            }
            if !moved {
                return;
            }
        }
        self.violations.push("the network did not settle".to_owned());
    }

    fn check_first_round(&mut self) {
        for (i, unconfirmed) in self.unconfirmed().into_iter().enumerate() {
            for message in unconfirmed {
                self.violations
                    .push(format!("phone {i}: unconfirmed with both phones online: {message:?}"));
            }
        }
    }

    /// What each phone has not seen confirmed.
    pub fn unconfirmed(&self) -> [Vec<Unconfirmed>; 2] {
        [0, 1].map(|i| {
            let delivery = self.phones[i].delivery.as_ref();
            delivery.into_iter().flat_map(Delivery::unconfirmed).collect()
        })
    }

    /// Phone `i`'s timeline, in archive order.
    pub fn timeline(&self, i: usize) -> Vec<MessageRecord> {
        block_on(
            self.phones[i]
                .archive
                .messages(&self.conversation, Window::Latest { limit: usize::MAX }),
        )
        .unwrap()
    }

    /// The user of phone `i`.
    pub fn user(&self, i: usize) -> &UserId {
        &self.phones[i].user
    }

    /// The status record of one of phone `i`'s messages.
    pub fn status(&self, i: usize, id: &MessageId) -> Option<OutgoingStatus> {
        let key = Delivery::outgoing_key(&self.conversation, id);
        let bytes = block_on(self.phones[i].archive.record(RECORD_MODULE, &key)).unwrap()?;
        Some(serde_json::from_slice(&bytes).expect("a status"))
    }

    /// The paths phone `i` received a message on.
    pub fn arrival_paths(&self, i: usize, id: &MessageId) -> BTreeSet<Path> {
        let prefix = Delivery::incoming_prefix(&self.conversation, id);
        block_on(self.phones[i].archive.records(RECORD_MODULE, &prefix))
            .unwrap()
            .into_iter()
            .map(|(key, _)| match key.strip_prefix(&prefix) {
                Some("direct") => Path::Direct,
                Some("relayed") => Path::Relayed,
                Some("server") => Path::Server,
                other => panic!("unknown path record {other:?}"),
            })
            .collect()
    }

    /// The peer's messages phone `i` lost by moving to an older backup.
    pub fn lost_by_restore(&self, i: usize) -> &BTreeSet<MessageId> {
        &self.phones[i].lost_by_restore
    }

    /// When phone `i` last moved to an older backup.
    pub fn stale_restore_at(&self, i: usize) -> Option<i64> {
        self.phones[i].stale_restore_at
    }

    /// Whether `status` says delivered.
    pub fn delivered(status: Option<&OutgoingStatus>) -> bool {
        status.is_some_and(|s| s.state == OutgoingState::Delivered)
    }

    /// The `Summary` both phones would send now, for failure messages.
    pub fn summaries(&self) -> [Option<Summary>; 2] {
        [0, 1].map(|i| self.phones[i].delivery.as_ref().map(Delivery::summary))
    }
}
