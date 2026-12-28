// SPDX-License-Identifier: AGPL-3.0-only

//! Two phones in one direct chat, each with its archive and a [`Delivery`],
//! a channel that loses what is in flight when it breaks, and a server with
//! the direct-chat room (kept for the retention period, unless the sender
//! deletes a message) and to-device messages. Everything runs on one
//! simulated clock, driven by [`Op`]s. A message may have a file, which its
//! receiver fetches from its sender while a channel is up.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use futures::executor::block_on;
use serde_json::{Value, json};
use usir_dm::delivery::{
    Action, Chat, DM_KEY, Delivery, DeliveryConfig, IncomingMsg, IncomingRecall, MSG, OutgoingState, OutgoingStatus,
    Path, Post, RECORD_MODULE, RecallPost, ServerUse, Step, Unconfirmed, ack_from_content,
};
use usir_dm::frame::{Body, Hello, Summary};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::platform::SeededRng;
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord, Mutation, Window};
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::{Archive, ConversationId, DeviceId, EventId, MessageId, RoomId, RoomKeyId, Timestamp, UserId};

/// The epoch of the simulated clock.
pub const T0: i64 = 1_797_465_600_000;
/// The server's retention period for direct-chat messages.
const RETENTION_MS: i64 = 3 * 24 * 60 * 60 * 1000;
/// How large files a relayed channel takes.
pub const RELAY_LIMIT: u64 = 1000;

/// One thing that happens.
#[derive(Clone, Debug)]
pub enum Op {
    /// The user of phone `i` sends a message.
    Send(usize),
    /// The same with a file of so many bytes.
    SendFile(usize, u64),
    /// Phone `i` gets the file of the `n`th message that waits for one, if a
    /// channel is up. It does without when the peer does not have it any more.
    Fetch(usize, u8),
    /// A channel comes up on this path.
    Connect(Path),
    /// The channel breaks; what is in flight is lost.
    Disconnect,
    /// Up to `n` frames from phone `i` arrive.
    Deliver(usize, u8),
    /// Phone `i` fetches from the server.
    Sync(usize),
    /// Phone `i` begins to give the server what it has for it.
    Post(usize),
    /// The oldest post of phone `i` in flight ends; if there is none, the one
    /// that it can begin.
    CompletePost(usize, PostOutcome),
    /// The user of phone `i` takes back a message, the `n`th from the end of
    /// those that they can, or of the ones among them that the server got.
    Recall(usize, u8, bool),
    /// Phone `i` deletes one copy of a message from the server, if it has to.
    Redact(usize),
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
    /// Whatever the settings say, phone `i` gives the server no more than
    /// this: it waits for a channel, or the chat is over.
    Limit(usize, ServerUse),
    /// Both phones are online until nothing is left to do
    /// ([`World::settle`]), with a channel or without one.
    Settle(bool),
}

/// How a post ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostOutcome {
    /// Stored on the server and reported.
    Stored,
    /// Nothing left the phone.
    NotSent,
    /// Not stored: the server refused it.
    Refused,
    /// Stored, but the phone does not know (the answer was lost).
    AnswerLost,
}

/// A post under way.
#[derive(Clone, Debug)]
enum Posted {
    Message(Post),
    Recall(RecallPost),
}

impl Posted {
    fn attempt(&self) -> u64 {
        match self {
            Self::Message(post) => post.attempt,
            Self::Recall(post) => post.attempt,
        }
    }

    fn message(&self) -> Option<&MessageId> {
        match self {
            Self::Message(post) => Some(&post.id),
            Self::Recall(_) => None,
        }
    }
}

/// The message that a recall through the server names.
fn recalled_by(content: &Value) -> MessageId {
    MessageId::new(content["message_id"].as_str().expect("a message ID"))
}

/// What the phone is to post and has not begun with.
fn idle(delivery: &Delivery) -> BTreeSet<u64> {
    let message = delivery.posting().map(|post| post.attempt);
    let recall = delivery.recalling().map(|post| post.attempt);
    let posts = message.into_iter().chain(recall);
    posts.filter(|attempt| !delivery.has_begun(*attempt)).collect()
}

/// A message in the room on the server.
struct Stored {
    posted: i64,
    message: MessageId,
    /// The device the sender encrypted it for; another one cannot read it.
    for_device: DeviceId,
    event: RoomEvent,
}

/// What a to-device message says.
enum Note {
    Ack(Value),
    Recall(Value),
}

/// A to-device message on the server.
struct ToDevice {
    from: DeviceId,
    to: DeviceId,
    note: Note,
}

#[derive(Default)]
struct Server {
    /// The messages of each phone that are there.
    room: [Vec<Stored>; 2],
    /// Those of the peer that each phone has not fetched yet, and its own
    /// that it has not seen in a sync.
    unread: [VecDeque<EventId>; 2],
    unseen: [VecDeque<EventId>; 2],
    /// Those that a sync brought back to a phone that died of it. No later
    /// sync brings them.
    missed: BTreeSet<EventId>,
    /// To-device messages for each phone.
    to_device: [VecDeque<ToDevice>; 2],
    events: u64,
}

impl Server {
    /// The message `event` of phone `of`, if the server still has it.
    fn event(&self, of: usize, event: &EventId) -> Option<&Stored> {
        self.room[of].iter().find(|stored| stored.event.event_id == *event)
    }
}

struct Link {
    path: Path,
    /// Frames in flight from each phone.
    queues: [VecDeque<Body>; 2],
}

/// How large the files of a message on a channel of this kind may be.
fn file_limit(path: Path) -> u64 {
    match path {
        Path::Relayed => RELAY_LIMIT,
        _ => u64::MAX,
    }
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
    posts: VecDeque<(Posted, DeviceId)>,
    backup: Option<Snapshot>,
    /// The peer's messages this phone lost by moving to an older backup.
    lost_by_restore: BTreeSet<MessageId>,
    /// When this phone last moved to an older backup.
    stale_restore_at: Option<i64>,
    /// The peer's device as this phone knows it.
    peer_device: Option<DeviceId>,
    /// Its messages it has seen confirmed.
    confirmed: BTreeSet<MessageId>,
    /// Those that its user took back, and those of them for which it has seen
    /// that confirmed.
    recalled: BTreeSet<MessageId>,
    recalls_confirmed: BTreeSet<MessageId>,
    /// Its messages that may be anywhere else, as far as it can know.
    left: BTreeSet<MessageId>,
    /// What it may use the server for, as far as it heard.
    server: ServerUse,
    /// [`Op::Limit`].
    limit: ServerUse,
    /// The messages that its user let through the server, and whether the
    /// user still does.
    exceptions: BTreeMap<MessageId, bool>,
    /// Something of the peer came through the server, and no receipt went
    /// since.
    server_brought: bool,
    /// The messages whose files this phone has.
    files: BTreeSet<MessageId>,
}

/// The data of an archive, to put into a new one.
#[derive(Clone, Default)]
struct Snapshot {
    messages: Vec<MessageRecord>,
    records: Vec<(String, Vec<u8>)>,
    /// [`Phone::server_brought`] at that time: whoever restores it knows of
    /// no receipt since.
    server_brought: bool,
    /// [`Phone::files`]; a backup leaves them out.
    files: BTreeSet<MessageId>,
}

/// What the network did, for the properties.
#[derive(Default)]
pub struct Traffic {
    /// The paths each message was actually sent on.
    pub paths: BTreeMap<MessageId, BTreeSet<Path>>,
    /// When each message was first sent, for the restore exceptions.
    pub sent_at: BTreeMap<MessageId, i64>,
    /// What each message says.
    pub bodies: BTreeMap<MessageId, String>,
    /// Whose messages were taken back, and when, for those that may have left
    /// the phone.
    pub recalled: BTreeMap<MessageId, (usize, i64)>,
    /// The same for those that went away without a trace.
    pub gone: BTreeMap<MessageId, (usize, i64)>,
    /// How often each message was handed to a path.
    pub copies: BTreeMap<MessageId, u32>,
    /// The messages with files, and how large those are.
    pub files: BTreeMap<MessageId, u64>,
    /// Those of them whose receiver had the file at some time, and those for
    /// which nobody had it any more.
    pub files_there: BTreeSet<MessageId>,
    pub files_gone: BTreeSet<MessageId>,
    /// Those of them that had to wait while a channel was up.
    pub files_too_large: BTreeSet<MessageId>,
    /// What each number of a device's epoch stood for, once it left.
    numbers: BTreeMap<(DeviceId, u64, u64), (MessageId, bool)>,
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
    /// Messages that their user took back once they may have left the phone,
    /// and before.
    pub recalls: u64,
    pub recalls_without_a_trace: u64,
    /// Recalls that arrived where the message had not.
    pub recalls_first: u64,
    /// Recalls through the server although a message could not have gone.
    pub recalls_all_the_same: u64,
    /// Copies deleted from the server, and those that a phone knew only from
    /// a sync.
    pub redactions: u64,
    pub copies_from_syncs: u64,
    /// Posts that never began: a channel came first, or a new epoch.
    pub posts_withdrawn: u64,
    /// Files that arrived, those that nobody had any more, and messages that
    /// came once more while their files were still to come.
    pub files: u64,
    pub files_gone: u64,
    pub again_without_files: u64,
    /// Messages whose files were too large for a channel that was up.
    pub files_too_large: u64,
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
        self.recalls += other.recalls;
        self.recalls_without_a_trace += other.recalls_without_a_trace;
        self.recalls_first += other.recalls_first;
        self.recalls_all_the_same += other.recalls_all_the_same;
        self.redactions += other.redactions;
        self.copies_from_syncs += other.copies_from_syncs;
        self.posts_withdrawn += other.posts_withdrawn;
        self.files += other.files;
        self.files_gone += other.files_gone;
        self.again_without_files += other.again_without_files;
        self.files_too_large += other.files_too_large;
    }
}

/// What kind of input a step answers, for the invariants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Input {
    /// Something on this phone: the user, a timer, a report of a post.
    Local,
    /// The user takes a message back.
    Recall,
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

fn has_files(message: &Unconfirmed) -> bool {
    message.largest_file.is_some()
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
            recalled: BTreeSet::new(),
            recalls_confirmed: BTreeSet::new(),
            left: BTreeSet::new(),
            server: ServerUse::Nothing,
            limit: ServerUse::Everything,
            exceptions: BTreeMap::new(),
            server_brought: false,
            files: BTreeSet::new(),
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
        let by_settings = match (self.never[i], self.never[other(i)]) {
            (_, true) => ServerUse::Receipts,
            (true, false) => ServerUse::Exceptions,
            (false, false) => ServerUse::Everything,
        };
        by_settings.min(self.phones[i].limit)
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
            Op::Send(i) => self.send(i, None),
            Op::SendFile(i, size) => self.send(i, Some(size)),
            Op::Fetch(i, n) => {
                self.fetch(i, n.into());
            }
            Op::Connect(path) => self.connect(path),
            Op::Disconnect => self.disconnect(),
            Op::Deliver(i, n) => {
                for _ in 0..n {
                    self.deliver_one(i);
                }
            }
            Op::Sync(i) => self.sync(i),
            Op::Post(i) => self.begin_posts(i),
            Op::CompletePost(i, outcome) => {
                if self.phones[i].posts.is_empty() {
                    self.begin_posts(i);
                }
                self.complete_post(i, outcome);
            }
            Op::Recall(i, n, on_server) => self.recall(i, n.into(), on_server),
            Op::Settle(channel) => self.settle(channel),
            Op::Redact(i) => {
                self.redact(i);
            }
            Op::Advance(ms) => self.now += ms,
            Op::Kill(i) => self.kill(i),
            Op::CrashAfterCommit(i) => self.phones[i].crash = Some(Crash::AfterCommit),
            Op::CrashBeforeCommit(i) => self.phones[i].crash = Some(Crash::BeforeCommit),
            Op::Restart(i) => {
                if !self.alive(i) {
                    self.start(i);
                }
            }
            Op::Backup(i) => {
                let files = BTreeSet::new();
                self.phones[i].backup = Some(Snapshot {
                    files,
                    ..self.snapshot(i)
                });
            }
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
            Op::Limit(i, limit) => {
                self.phones[i].limit = limit;
                self.tell_server_use(i);
            }
            Op::Except(i, n, allowed) => {
                let unconfirmed = self.phones[i].delivery.as_ref();
                let id = unconfirmed.and_then(|d| Some(d.unconfirmed().nth(n.into())?.id));
                if let Some(id) = id {
                    self.except(i, &id, allowed);
                }
            }
        }
        self.note_too_large();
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
        let recalls_before: BTreeSet<MessageId> = delivery.unconfirmed_recalls().cloned().collect();
        let held_before = delivery.is_held();
        let had_channel = delivery.channel().is_some();
        let epoch_before = delivery.epoch();
        let idle_before = idle(delivery);
        let step = input(delivery);
        let held = delivery.is_held();
        let events = &mut self.traffic.events;
        let idle_after = idle(delivery);
        let withdrawn = |attempt: &&u64| !idle_after.contains(attempt) && !delivery.has_begun(**attempt);
        events.posts_withdrawn += idle_before.iter().filter(withdrawn).count() as u64;
        if delivery.epoch() != epoch_before {
            events.new_epochs += 1;
            // Nobody will say what became of these.
            let posts = self.phones[i].posts.iter();
            let under_way: Vec<MessageId> = posts.filter_map(|(posted, _)| posted.message().cloned()).collect();
            self.phones[i].left.extend(under_way);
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
        // That one stays here.
        let mut sent = step.actions.iter().filter(|a| !matches!(a, Action::FilesArrived(_)));
        if let Some(sent) = sent.next().filter(|_| held) {
            self.violations
                .push(format!("phone {i} sent {sent:?} while holding for an identity"));
        }
        let after: BTreeSet<MessageId> = delivery.unconfirmed().map(|message| message.id).collect();
        let recalls_after: BTreeSet<MessageId> = delivery.unconfirmed_recalls().cloned().collect();
        for action in &step.actions {
            let phone = &self.phones[i];
            let (id, done) = match action {
                Action::Frame(Body::Msg(msg)) => (MessageId::new(msg.message_id.clone()), &phone.confirmed),
                Action::Post(post) => (post.id.clone(), &phone.confirmed),
                Action::Frame(Body::Recall(recall)) => {
                    (MessageId::new(recall.message_id.clone()), &phone.recalls_confirmed)
                }
                Action::SendRecall(post) => (recalled_by(&post.content), &phone.recalls_confirmed),
                _ => continue,
            };
            if done.contains(&id) {
                self.violations
                    .push(format!("phone {i} sent {action:?} after the peer confirmed it"));
            }
            let is_message = matches!(action, Action::Frame(Body::Msg(_)) | Action::Post(_));
            if is_message && phone.recalled.contains(&id) {
                self.violations
                    .push(format!("phone {i} sent {id} after its user took it back"));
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
            let confirmed: Vec<MessageId> = confirmed.filter(|id| !recalls_after.contains(id)).collect();
            let recalls = recalls_before.difference(&recalls_after).cloned();
            self.phones[i].recalls_confirmed.extend(recalls);
            if kind != Input::Recall {
                self.check_confirmed(i, &confirmed, &step);
                self.phones[i].confirmed.extend(confirmed);
            }
        }
        self.apply(i, step);
    }

    /// Phone `i` takes a message for confirmed only when the peer has its
    /// file, or does without, and says that nobody needs it here any more.
    fn check_confirmed(&mut self, i: usize, confirmed: &[MessageId], step: &Step) {
        let traffic = &self.traffic;
        let with_files: Vec<_> = confirmed.iter().filter(|id| traffic.files.contains_key(*id)).collect();
        for id in &with_files {
            if !traffic.files_there.contains(*id) && !traffic.files_gone.contains(*id) {
                self.violations
                    .push(format!("phone {i} saw {id} confirmed before the peer had its file"));
            }
        }
        let arrived = step.actions.iter().filter_map(|action| match action {
            Action::FilesArrived(id) => Some(id),
            _ => None,
        });
        let (arrived, with_files): (BTreeSet<_>, BTreeSet<_>) = (arrived.collect(), with_files.into_iter().collect());
        if arrived != with_files {
            self.violations.push(format!(
                "phone {i} saw {with_files:?} confirmed, and says so of {arrived:?}"
            ));
        }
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
                // The phone will not know that these never went.
                let frames = step.actions.iter().filter_map(|action| match action {
                    Action::Frame(Body::Msg(msg)) => Some(MessageId::new(msg.message_id.clone())),
                    _ => None,
                });
                self.phones[i].left.extend(frames);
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
        match action {
            Action::Frame(body) => {
                let path = self.link.as_ref().expect("frames only while a channel is up").path;
                match &body {
                    Body::Msg(msg) => {
                        let id = MessageId::new(msg.message_id.clone());
                        self.note_number(i, msg.epoch, msg.seq, &id, true);
                        self.note_path(i, &id, path);
                    }
                    Body::Recall(recall) => {
                        let id = MessageId::new(recall.message_id.clone());
                        self.note_number(i, recall.epoch, recall.seq, &id, false);
                    }
                    Body::Ack(_) => self.phones[i].server_brought = false,
                    _ => {}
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
            // They begin later, see `begin_posts`.
            Action::Post(post) => {
                let offered = self.phones[i].delivery.as_ref().and_then(Delivery::posting);
                assert!(offered.is_none_or(|offered| offered == post), "one post at a time");
            }
            Action::SendRecall(post) => {
                let offered = self.phones[i].delivery.as_ref().and_then(Delivery::recalling);
                assert!(offered.is_none_or(|offered| offered == post), "one recall at a time");
            }
            Action::FilesArrived(_) => {}
            Action::SendAck(content) => {
                let phone = &mut self.phones[i];
                let server = phone.server;
                let through_server = std::mem::take(&mut phone.server_brought);
                if server < ServerUse::Everything {
                    self.traffic.events.receipts_all_the_same += 1;
                    if server < ServerUse::Receipts || !through_server {
                        self.violations.push(format!(
                            "phone {i} gave the server a receipt that it need not ({server:?})"
                        ));
                    }
                }
                let to = self.peer_device(i);
                self.send_note(i, to, Note::Ack(content.clone()));
                self.with(i, Input::Local, |d| d.receipt_sent(&content));
            }
        }
    }

    fn peer_device(&self, i: usize) -> DeviceId {
        let device = self.phones[i].peer_device.clone();
        device.expect("the peer's device is known")
    }

    fn send_note(&mut self, i: usize, to: DeviceId, note: Note) {
        let from = self.phones[i].device.clone();
        self.server.to_device[other(i)].push_back(ToDevice { from, to, note });
    }

    /// Phone `i` begins to give the server the message and the recall that it
    /// has for it.
    fn begin_posts(&mut self, i: usize) {
        for recall in [false, true] {
            let Some(delivery) = &self.phones[i].delivery else {
                return;
            };
            let posted = if recall {
                delivery.recalling().map(Posted::Recall)
            } else {
                delivery.posting().map(Posted::Message)
            };
            if let Some(posted) = posted.filter(|posted| !delivery.has_begun(posted.attempt())) {
                self.begin(i, posted);
            }
        }
    }

    fn begin(&mut self, i: usize, posted: Posted) {
        self.check_server(i, &posted);
        if matches!(self.phones[i].crash, Some(Crash::AfterCommit)) {
            // The phone will not know that it never went.
            self.phones[i].left.extend(posted.message().cloned());
        }
        let attempt = posted.attempt();
        self.with(i, Input::Local, |d| d.post_begins(attempt));
        if self.alive(i) {
            let for_device = self.peer_device(i);
            self.phones[i].posts.push_back((posted, for_device));
        }
    }

    /// The server gets nothing against the settings of the two.
    fn check_server(&mut self, i: usize, posted: &Posted) {
        let phone = &self.phones[i];
        let server = phone.server;
        let allowed = match posted {
            Posted::Message(_) if server == ServerUse::Everything => return,
            Posted::Message(Post { id, .. }) => {
                self.traffic.events.exceptions += 1;
                server == ServerUse::Exceptions && phone.exceptions.get(id) == Some(&true)
            }
            Posted::Recall(_) => {
                self.traffic.events.recalls_all_the_same += u64::from(server < ServerUse::Everything);
                server >= ServerUse::Recalls
            }
        };
        if !allowed {
            self.violations
                .push(format!("phone {i} gave the server {posted:?} ({server:?})"));
        }
    }

    /// The message `id` of phone `i` leaves on `path`.
    fn note_path(&mut self, i: usize, id: &MessageId, path: Path) {
        let file = self.traffic.files.get(id).copied();
        if file.is_some_and(|size| path == Path::Server || size > file_limit(path)) {
            self.violations
                .push(format!("phone {i} sent {id} with a file of {file:?} bytes on {path:?}"));
        }
        self.phones[i].left.insert(id.clone());
        *self.traffic.copies.entry(id.clone()).or_default() += 1;
        self.traffic.paths.entry(id.clone()).or_default().insert(path);
    }

    /// Something with the number `seq` leaves phone `i`: the message `id`, or
    /// its recall. The number is taken for good.
    fn note_number(&mut self, i: usize, epoch: u64, seq: u64, id: &MessageId, message: bool) {
        let number = (self.phones[i].device.clone(), epoch, seq);
        let what = (id.clone(), message);
        let first = self.traffic.numbers.entry(number).or_insert_with(|| what.clone());
        if *first != what {
            self.violations.push(format!(
                "phone {i} numbered {what:?} {seq} in epoch {epoch}, like {first:?}"
            ));
        }
    }

    /// The user of phone `i` sends a message, with a file of `file` bytes.
    fn send(&mut self, i: usize, file: Option<u64>) {
        if !self.alive(i) {
            return;
        }
        self.counter += 1;
        let body = format!("message {}", self.counter);
        let content = match file {
            None => json!({ "msgtype": "m.text", "body": body }),
            Some(size) => {
                let hash = "n4bQgYhMfWWaL+qgxVrQFaO/TxsrC4Is0V1sFbDwCgg";
                json!({ "msgtype": "m.file", "body": body, "info": { "size": size, "org.usir.sha256": hash } })
            }
        };
        let Value::Object(content) = content else {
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
        self.traffic.bodies.insert(id.clone(), body);
        if let Some(size) = file {
            self.traffic.files.insert(id.clone(), size);
            self.phones[i].files.insert(id.clone());
        }
        self.traffic.sent_at.entry(id).or_insert(self.now);
        self.apply(i, step);
    }

    /// Phone `i` gets the file of the `n`th message that waits for one, or
    /// hears that there is none. Says whether there was such a message.
    fn fetch(&mut self, i: usize, n: usize) -> bool {
        let delivery = self.phones[i].delivery.as_ref().filter(|d| d.channel().is_some());
        let Some(id) = delivery.and_then(|d| d.coming().nth(n).cloned()) else {
            return false;
        };
        let peer = &self.phones[other(i)];
        if self.link.is_none() || peer.delivery.as_ref().is_none_or(Delivery::is_held) {
            return false; // it answers nobody
        }
        if peer.files.contains(&id) {
            self.traffic.events.files += 1;
            self.traffic.files_there.insert(id.clone());
            self.phones[i].files.insert(id.clone());
        } else {
            self.traffic.events.files_gone += 1;
            self.traffic.files_gone.insert(id.clone());
        }
        self.with(i, Input::Channel, |d| d.on_files(&id));
        true
    }

    /// The user of phone `i` takes back the `n`th message from the end of
    /// those that they can, or of the ones among them that the server got.
    fn recall(&mut self, i: usize, n: usize, on_server: bool) {
        if !self.alive(i) {
            return;
        }
        let me = self.phones[i].user.clone();
        let mut own = self.timeline(i);
        own.retain(|message| message.sender == me && message.recalled_by().is_none());
        if on_server {
            let paths = &self.traffic.paths;
            own.retain(|message| paths.get(&message.id).is_some_and(|used| used.contains(&Path::Server)));
        }
        let Some(record) = own.into_iter().rev().nth(n) else {
            return;
        };
        let id = record.id.clone();
        let under_way = self.phones[i]
            .posts
            .iter()
            .any(|(posted, _)| posted.message() == Some(&id));
        let may_have_left = under_way || self.phones[i].left.contains(&id);
        let status = self.status(i, &id);
        self.with(i, Input::Recall, |d| d.recall(&record, status));
        match self.message(i, &id) {
            None => {
                self.traffic.events.recalls_without_a_trace += 1;
                self.traffic.gone.insert(id.clone(), (i, self.now));
                if may_have_left {
                    self.violations
                        .push(format!("phone {i} forgot {id}, which the peer may have"));
                }
            }
            // The phone died before it noted anything.
            Some(message) if message.recalled_by().is_none() => return,
            Some(_) => {
                self.traffic.events.recalls += 1;
                self.traffic.recalled.insert(id.clone(), (i, self.now));
                if !may_have_left {
                    self.violations
                        .push(format!("phone {i} shows that {id} was taken back, which never left"));
                }
            }
        }
        self.phones[i].recalled.insert(id);
    }

    /// Phone `i` deletes a copy from the server, if it has to. Says whether
    /// there was one.
    fn redact(&mut self, i: usize) -> bool {
        let delivery = self.phones[i].delivery.as_ref();
        let Some(event) = delivery.and_then(Delivery::owed_redaction).cloned() else {
            return false;
        };
        self.traffic.events.redactions += 1;
        self.server.room[i].retain(|stored| stored.event.event_id != event);
        self.with(i, Input::Local, |d| d.redacted(&event));
        true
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
            if path == Path::Direct {
                self.with(i, Input::PeerShowsUp, |d| d.set_file_limit(file_limit(path)));
            }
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
                // It says how large the files on a relay may be.
                if path == Path::Relayed {
                    self.with(to, Input::PeerShowsUp, |d| d.set_file_limit(file_limit(path)));
                }
                let summary = hello.summary.unwrap_or_default();
                self.with(to, Input::PeerShowsUp, |d| d.on_summary(&summary, now));
            }
            Body::Summary(summary) => self.with(to, Input::PeerShowsUp, |d| d.on_summary(&summary, now)),
            Body::Msg(msg) => {
                let device = self.phones[from].device.clone();
                let msg = IncomingMsg::from_frame(&msg, &device).expect("a valid Msg");
                let phone = &self.phones[to];
                if self.traffic.files.contains_key(&msg.id) && !phone.files.contains(&msg.id) {
                    let known = phone.delivery.as_ref();
                    let again = known.is_some_and(|d| d.coming().any(|id| *id == msg.id));
                    self.traffic.events.again_without_files += u64::from(again);
                    self.with(to, Input::Channel, |d| d.on_msg_without_files(msg, path, now));
                } else {
                    self.with(to, Input::Channel, |d| d.on_msg(msg, path, now));
                }
            }
            Body::Recall(recall) => {
                let device = self.phones[from].device.clone();
                let recall = IncomingRecall::from_frame(&recall, &device).expect("a valid Recall");
                self.take_recall(to, Input::Channel, &recall, path);
            }
            Body::Ack(ack) => self.with(to, Input::Channel, |d| d.on_ack(&ack, path, now)),
            other => panic!("unexpected frame {other:?}"),
        }
    }

    fn take_recall(&mut self, to: usize, kind: Input, recall: &IncomingRecall, path: Path) {
        let now = self.time(to);
        let known = self.message(to, &recall.id);
        self.traffic.events.recalls_first += u64::from(known.is_none());
        self.with(to, kind, |d| d.on_recall(recall, path, known.as_ref(), now));
    }

    fn sync(&mut self, i: usize) {
        self.purge();
        // Those come first, as from a real server.
        while self.alive(i)
            && let Some(ToDevice { from, to, note }) = self.server.to_device[i].pop_front()
        {
            if to != self.phones[i].device {
                continue; // for an earlier phone
            }
            let now = self.time(i);
            match note {
                Note::Ack(content) => {
                    let ack = ack_from_content(&self.room_id, &content).expect("a valid receipt");
                    self.with(i, Input::PeerShowsUp, |d| d.on_ack(&ack, Path::Server, now));
                }
                Note::Recall(content) => {
                    let recall = IncomingRecall::from_content(&self.room_id, &content, &from);
                    self.phones[i].server_brought = true;
                    self.take_recall(i, Input::PeerShowsUp, &recall.expect("a valid recall"), Path::Server);
                }
            }
        }
        while self.alive(i)
            && let Some(event) = self.server.unread[i].pop_front()
        {
            let Some(stored) = self.server.event(other(i), &event) else {
                continue; // deleted
            };
            if stored.for_device != self.phones[i].device {
                self.traffic.events.unreadable += 1;
                continue; // encrypted for another device
            }
            let msg = IncomingMsg::from_room_event(&stored.event).expect("a valid event");
            let now = self.time(i);
            self.phones[i].server_brought = true;
            self.with(i, Input::PeerShowsUp, |d| d.on_msg(msg, Path::Server, now));
        }
        while self.alive(i)
            && let Some(event) = self.server.unseen[i].pop_front()
        {
            let Some(stored) = self.server.event(i, &event) else {
                continue; // deleted
            };
            let id = stored.message.clone();
            self.note_copy(i, &id, &event, true);
            if !self.alive(i) {
                self.server.missed.insert(event);
            }
        }
    }

    /// Phone `i` learns of the copy `event` of its message `id`.
    fn note_copy(&mut self, i: usize, id: &MessageId, event: &EventId, from_sync: bool) {
        let Some(message) = self.message(i, id) else {
            return; // from after the backup that it moved to
        };
        let status = self.status(i, id);
        let mut new = false;
        self.with(i, Input::Local, |d| {
            let step = d.on_copy(&message, status, event);
            new = step != Step::default();
            step
        });
        self.traffic.events.copies_from_syncs += u64::from(from_sync && new);
    }

    /// The server drops what is older than its retention period.
    fn purge(&mut self) {
        for i in 0..2 {
            let (now, dropped) = (self.now, &mut self.traffic.events.purged);
            let unread = &self.server.unread[other(i)];
            self.server.room[i].retain(|stored| {
                let kept = stored.posted + RETENTION_MS >= now;
                *dropped += u64::from(!kept && unread.contains(&stored.event.event_id));
                kept
            });
        }
    }

    fn complete_post(&mut self, i: usize, outcome: PostOutcome) {
        let Some((posted, for_device)) = self.phones[i].posts.pop_front() else {
            return;
        };
        let attempt = posted.attempt();
        let now = self.time(i);
        self.traffic.events.failed_posts += u64::from(outcome != PostOutcome::Stored);
        let stored = matches!(outcome, PostOutcome::Stored | PostOutcome::AnswerLost);
        let event = match posted {
            _ if outcome == PostOutcome::NotSent => None,
            Posted::Message(Post { id, content, .. }) => {
                let number = |name: &str| content[DM_KEY][name].as_u64().expect("a number");
                self.note_number(i, number("epoch"), number("seq"), &id, true);
                self.note_path(i, &id, Path::Server);
                stored.then(|| (id.clone(), self.store(i, id, content, for_device)))
            }
            Posted::Recall(RecallPost { content, .. }) => {
                let number = |name: &str| content[name].as_u64().expect("a number");
                self.note_number(i, number("epoch"), number("seq"), &recalled_by(&content), false);
                if stored {
                    self.send_note(i, for_device, Note::Recall(content));
                }
                None
            }
        };
        match (outcome, event) {
            (PostOutcome::Stored, None) => self.with(i, Input::Local, |d| d.recall_sent(attempt, now)),
            (PostOutcome::Stored, Some((id, event))) => {
                // The user took it back meanwhile, or a new epoch began.
                if self.phones[i].delivery.as_ref().is_some_and(|d| !d.has_begun(attempt)) {
                    self.note_copy(i, &id, &event, false);
                } else {
                    self.with(i, Input::Local, |d| d.server_sent(attempt, &event, now));
                }
            }
            (outcome, _) => {
                let reached = outcome != PostOutcome::NotSent;
                self.with(i, Input::Local, |d| d.post_failed(attempt, reached));
            }
        }
    }

    /// The server takes a message of phone `i`.
    fn store(&mut self, i: usize, message: MessageId, content: Value, for_device: DeviceId) -> EventId {
        self.server.events += 1;
        let event_id = EventId::new(format!("$event{}", self.server.events));
        self.server.room[i].push(Stored {
            posted: self.now,
            message,
            for_device,
            event: RoomEvent {
                room_id: self.room_id.clone(),
                event_id: event_id.clone(),
                sender: self.phones[i].user.clone(),
                event_type: MSG.to_owned(),
                state_key: None,
                origin_server_ts: Timestamp::from_millis(self.now),
                content,
                encryption: EventEncryption::Decrypted {
                    sender_device: Some(self.phones[i].device.clone()),
                    sender_master_key: None,
                    room_key: RoomKeyId::new("session"),
                },
                replaces: None,
                sent_as: None,
            },
        });
        self.server.unread[other(i)].push_back(event_id.clone());
        self.server.unseen[i].push_back(event_id.clone());
        event_id
    }

    fn kill(&mut self, i: usize) {
        if self.phones[i].delivery.take().is_none() {
            return;
        }
        self.traffic.events.deaths += 1;
        let phone = &mut self.phones[i];
        let under_way = phone.posts.drain(..);
        phone
            .left
            .extend(under_way.filter_map(|(posted, _)| posted.message().cloned()));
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
        // It died between the last piece of these and the receipt.
        let coming = self.phones[i].delivery.iter().flat_map(Delivery::coming);
        let whole: Vec<MessageId> = coming.filter(|id| self.phones[i].files.contains(id)).cloned().collect();
        for id in whole {
            self.with(i, Input::Local, |d| d.on_files(&id));
        }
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
            files: self.phones[i].files.clone(),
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
        self.phones[i].files = snapshot.files;
        if stale {
            self.phones[i].stale_restore_at = Some(self.now);
            // An older state does not know what was confirmed since, nor
            // which exceptions the user took back,
            // nor what the user took back.
            let phone = &mut self.phones[i];
            phone.confirmed.clear();
            phone.recalled.clear();
            phone.recalls_confirmed.clear();
            for allowed in phone.exceptions.values_mut() {
                *allowed = true;
            }
        }
        // The other phone may have sent any of these.
        let me = &self.phones[i].user;
        let own = snapshot.messages.iter().filter(|message| message.sender == *me);
        let own: Vec<MessageId> = own.map(|message| message.id.clone()).collect();
        self.phones[i].left.extend(own);
        // Its first sync brings all of the room.
        let room = self.server.room[i].iter();
        self.server.unseen[i] = room.map(|stored| stored.event.event_id.clone()).collect();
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
    /// Whatever the sides keep off the server, without a channel the recalls
    /// come across. Then a side that keeps its messages off it, while the
    /// peer does not, makes an exception for each, which has to be enough. In
    /// the end both let everything through. Then only messages with files are
    /// left, and a channel comes up for them.
    pub fn settle(&mut self, channel: bool) {
        if !channel {
            self.disconnect();
        }
        for i in 0..2 {
            self.phones[i].crash = None;
            self.phones[i].limit = ServerUse::Everything;
            self.tell_server_use(i);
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
        if self.server_use(0) < ServerUse::Everything {
            self.confirm(false, |world| world.recalls().iter().all(BTreeSet::is_empty));
            let recalls = self.recalls();
            if recalls.iter().any(|recalls| !recalls.is_empty()) {
                self.violations
                    .push(format!("the settings kept these recalls from the peer: {recalls:?}"));
            }
        }
        if let Some(i) = (0..2).find(|i| self.server_use(*i) == ServerUse::Exceptions) {
            for id in self.unconfirmed()[i].clone().into_iter().map(|message| message.id) {
                self.except(i, &id, true);
            }
            self.confirm_all(false);
            if let Some(message) = self.unconfirmed()[i].iter().find(|message| !has_files(message)) {
                self.violations
                    .push(format!("phone {i}: the exception did not bring {message:?} across"));
            }
        }
        for i in 0..2 {
            self.set_never(i, false);
        }
        self.confirm_all(false);
        let unconfirmed = self.unconfirmed().into_iter().flatten();
        let (with_files, others): (Vec<_>, Vec<_>) = unconfirmed.partition(has_files);
        if !others.is_empty() {
            self.violations
                .push(format!("the server did not bring these across: {others:?}"));
        }
        if !with_files.is_empty() {
            self.confirm_all(true);
        }
    }

    /// See [`World::settle`]: until everything is confirmed, without a channel
    /// all but the messages with files.
    fn confirm_all(&mut self, channel: bool) {
        self.confirm(channel, |world| {
            let mut unconfirmed = world.unconfirmed().into_iter().flatten();
            unconfirmed.all(|message| !channel && has_files(&message)) && world.recalls().iter().all(BTreeSet::is_empty)
        });
    }

    /// The same until `done`, or for six retention periods.
    fn confirm(&mut self, channel: bool, done: impl Fn(&Self) -> bool) {
        for round in 0..6 {
            self.quiesce(channel);
            if round == 0 && channel {
                self.check_first_round();
            }
            if done(self) {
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
                self.begin_posts(i);
                while !self.phones[i].posts.is_empty() {
                    self.complete_post(i, PostOutcome::Stored);
                    self.begin_posts(i);
                    moved = true;
                }
                while self.redact(i) {
                    moved = true;
                }
                let server = &self.server;
                moved |=
                    !(server.unread[i].is_empty() && server.unseen[i].is_empty() && server.to_device[i].is_empty());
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
                while self.fetch(i, 0) {
                    moved = true;
                }
            }
            moved |= self.find_a_better_channel();
            if !moved {
                return;
            }
        }
        self.violations.push("the network did not settle".to_owned());
    }

    /// Counts the messages whose files the channel that is up does not take.
    fn note_too_large(&mut self) {
        if self.link.as_ref().is_none_or(|link| link.path != Path::Relayed) {
            return;
        }
        for message in self.unconfirmed().into_iter().flatten() {
            let too_large = message.largest_file.is_some_and(|size| size > RELAY_LIMIT);
            if too_large && self.traffic.files_too_large.insert(message.id) {
                self.traffic.events.files_too_large += 1;
            }
        }
    }

    /// Replaces a channel that does not take the files that wait. Says whether
    /// it did.
    fn find_a_better_channel(&mut self) -> bool {
        let Some(limit) = self.link.as_ref().map(|link| file_limit(link.path)) else {
            return false;
        };
        let unconfirmed = self.unconfirmed().into_iter().flatten();
        let largest = unconfirmed.filter_map(|message| message.largest_file).max();
        let too_large = largest.is_some_and(|size| size > limit);
        if too_large {
            self.disconnect();
            self.connect(Path::Direct);
        }
        too_large
    }

    fn check_first_round(&mut self) {
        for (i, unconfirmed) in self.unconfirmed().into_iter().enumerate() {
            for message in unconfirmed {
                self.violations
                    .push(format!("phone {i}: unconfirmed with both phones online: {message:?}"));
            }
        }
        for (i, recalls) in self.recalls().into_iter().enumerate() {
            for id in recalls {
                self.violations.push(format!(
                    "phone {i}: the recall of {id} is unconfirmed with both phones online"
                ));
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

    /// The messages of each phone that its user took back, without the peer
    /// having confirmed that.
    pub fn recalls(&self) -> [BTreeSet<MessageId>; 2] {
        [0, 1].map(|i| {
            let delivery = self.phones[i].delivery.as_ref();
            let recalls = delivery.into_iter().flat_map(Delivery::unconfirmed_recalls);
            recalls.cloned().collect()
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

    /// What phone `i` has of the message `id`.
    fn message(&self, i: usize, id: &MessageId) -> Option<MessageRecord> {
        block_on(self.phones[i].archive.message(&self.conversation, id)).unwrap()
    }

    /// Everything that phone `i` has stored of the chat, as text.
    pub fn stored(&self, i: usize) -> String {
        let records = block_on(self.phones[i].archive.records(RECORD_MODULE, "")).unwrap();
        let records = records
            .iter()
            .map(|(key, value)| format!("{key} {}", String::from_utf8_lossy(value)));
        let messages = self.timeline(i);
        let messages = messages.iter().map(|message| message.content.to_string());
        records.chain(messages).collect::<Vec<_>>().join("\n")
    }

    /// The copies on the server of the message `id` of phone `i`, without
    /// those that the phone could not hear of: the answer to the post got
    /// lost, and the phone died when a sync brought the copy.
    pub fn copies_on_the_server(&self, i: usize, id: &MessageId) -> usize {
        let copies = self.server.room[i].iter().filter(|stored| stored.message == *id);
        let missed = &self.server.missed;
        copies.filter(|stored| !missed.contains(&stored.event.event_id)).count()
    }

    /// The user of phone `i`.
    pub fn user(&self, i: usize) -> &UserId {
        &self.phones[i].user
    }

    /// Whether phone `i` has the file of a message, if it has one.
    pub fn has_file(&self, i: usize, id: &MessageId) -> bool {
        !self.traffic.files.contains_key(id) || self.phones[i].files.contains(id)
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
