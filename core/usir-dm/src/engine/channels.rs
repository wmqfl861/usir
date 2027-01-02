// SPDX-License-Identifier: AGPL-3.0-only

//! The channels to the phones of the peers, direct or through relays: when
//! this phone sets one up, what goes over it, and when it closes.
//!
//! What a chat allows now ([`Core::goal`]), what it needs, and what this
//! phone knows of the way to the peer ([`Link`]) go together in
//! [`Core::align_link`], which alone sets channels up and closes them. The
//! inputs only note what happened. The calls of the connector and the frames
//! are steps apart from the engine's state, and nothing goes out before the
//! archive has everything: a message that is on its way, and one that a
//! receipt confirms, are in the archive.
//!
//! A signal counts when a device sent it that the registered identity of the
//! peer vouches for. Before both sides are in the chat, and for an account
//! that the user blocked, this phone answers none.

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use futures::future::{BoxFuture, select};
use usir_types::matrix::DeviceTarget;
use usir_types::signaling::{ByeReason, IncomingSignal, SessionId, SignalBody};
use usir_types::transport::{ConnectAttempt, ConnectRequest, codes};
use usir_types::{
    Clock, ConnectionKind, ConversationId, DeviceKey, ErrorKind, MasterKey, MessageId, NetworkState, Result, Timestamp,
    Transport, UsirError,
};

use super::clock::moved;
use super::files::Carriers;
use super::giving::Order;
use super::link::Link;
use super::messages::Note;
use super::state::{Core, Kept};
use super::tasks::Task;
use crate::chat::{Chat, Watcher};
use crate::delivery::{Action, IncomingMsg, IncomingRecall, Path};
use crate::events::Policy;
use crate::frame::{self, Body, Hello, PROTOCOL_VERSION};

/// How many chats that are not on the screen reach out to their peers at the
/// same time. An app that opens with many of them goes through them in turn.
const AT_ONCE: usize = 8;
/// How long a channel that this phone closes stays for its last frame.
const LAST_WORD: Duration = Duration::from_secs(1);

/// The way of one chat to a phone of the peer.
pub(super) struct Connection {
    /// That phone.
    phone: DeviceKey,
    pub link: Link,
    /// The attempt or the channel that `link` says there is.
    current: Option<Current>,
    /// The last offer of that phone, which has no answer yet.
    offer: Option<Offer>,
    /// This phone gave up a channel that one of the two had a use for, and
    /// owes the next one.
    resume: bool,
    /// One of the two hides its address, as far as this phone knew last.
    hides: bool,
    /// How large the files can be that go through the peer's relay, as its
    /// phone said on the last channel; `None` when it said that it has none,
    /// or nothing yet.
    relay_file_limit: Option<u64>,
}

struct Offer {
    signal: IncomingSignal,
    /// This phone may answer it until then, by its own clock.
    until: Timestamp,
}

/// An attempt, or the channel that came of it.
struct Current {
    number: u64,
    goal: Goal,
    /// `None` until the connector has begun.
    session: Option<SessionId>,
    stage: Stage,
}

enum Stage {
    /// This phone will send an offer.
    Offer,
    /// It will answer this one of the peer.
    Answer(Box<IncomingSignal>),
    /// The connector is at it.
    Begun,
    Attempt(Arc<dyn ConnectAttempt>),
    Channel(Channel),
}

struct Channel {
    transport: Arc<dyn Transport>,
    path: Path,
    /// The delivery of the chat knows of it.
    in_use: bool,
    /// What carries the files, if it takes some.
    carriers: Option<Carriers>,
    /// What to send, in order.
    frames: Vec<Vec<u8>>,
    sending: bool,
    receiving: bool,
}

/// What a channel has to be like.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Goal {
    /// The phone at the other end.
    phone: (DeviceKey, DeviceTarget),
    /// The identity that vouches for it.
    signed_by: MasterKey,
    /// One of the two sides hides its address.
    relay_only: bool,
}

/// Something that happened to an attempt or a channel.
pub(super) struct Happened {
    chat: ConversationId,
    number: u64,
    what: What,
}

enum What {
    /// The offer or the answer is on its way, or it is not.
    Begun(Result<Arc<dyn ConnectAttempt>>),
    /// The peer answered the offer.
    Answered,
    Up(Result<Arc<dyn Transport>>),
    /// The frames went, or the channel closed.
    Sent,
    Received(Result<Option<Vec<u8>>>),
}

/// A step of an attempt or a channel. `None` once nobody waits for it.
pub(super) type ChannelStep = BoxFuture<'static, Option<Happened>>;

impl Connection {
    fn new(link: Link, phone: DeviceKey) -> Self {
        Self {
            phone,
            link,
            current: None,
            offer: None,
            resume: false,
            hides: false,
            relay_file_limit: None,
        }
    }

    /// The user set the clock ahead by so many milliseconds, or back.
    pub fn clock_was_set(&mut self, by: i64) {
        self.link.clock_was_set(by);
        if let Some(offer) = &mut self.offer {
            offer.until = moved(offer.until, by);
        }
    }

    /// How large the files can be that go through the peer's relay, as far
    /// as this phone knows.
    pub fn relay_file_limit(&self) -> Option<u64> {
        self.relay_file_limit
    }

    fn channel(&mut self) -> Option<&mut Channel> {
        match &mut self.current.as_mut()?.stage {
            Stage::Channel(channel) => Some(channel),
            _ => None,
        }
    }

    /// Whether what there is does for `goal`: goes to that phone, and hides
    /// the addresses if it has to.
    fn does_for(&self, goal: &Goal) -> bool {
        self.current.as_ref().is_none_or(|current| {
            let hides = match &current.stage {
                // Also when only the peer wanted that.
                Stage::Channel(channel) => channel.path == Path::Relayed,
                _ => current.goal.relay_only,
            };
            let same = current.goal.phone == goal.phone && current.goal.signed_by == goal.signed_by;
            same && (hides || !goal.relay_only)
        })
    }

    /// Whether there is a channel that goes through relays because one of the
    /// two hid its address, while `goal` does without that.
    fn is_detour(&self, goal: &Goal) -> bool {
        self.current.as_ref().is_some_and(|current| {
            let is_up = matches!(current.stage, Stage::Channel(_));
            is_up && current.goal.relay_only && !goal.relay_only
        })
    }
}

impl Core {
    // --- When there is a channel -------------------------------------------

    /// What the channel of a chat has to be like now; `None` when it may
    /// have none: the two are not in the chat, something stands against the
    /// peer, this phone does not know the peer's, or the account is
    /// suspended. An app that is not open has no channels, so that a peer who
    /// sees one knows that somebody is there.
    fn goal(&self, id: &ConversationId) -> Option<Goal> {
        let chat = self.chats.get(id)?;
        let may = self.is_live(chat) && !self.deps.suspended;
        if !may || !self.foreground || !self.network.is_online() || self.settings_due {
            return None;
        }
        let (key, phone) = self.phone(id)?;
        Some(Goal {
            phone: (key.clone(), phone.clone()),
            signed_by: chat.master_key()?.clone(),
            relay_only: chat.hides_ip(),
        })
    }

    /// Whether a chat wants a channel: it is on the screen, or messages or
    /// files wait in it, or somebody asks whether there is one.
    pub fn wants_channel(&self, id: &ConversationId) -> bool {
        let waits = self.lines.get(id).is_some_and(|line| line.has_waiting());
        let is_asked = || self.asks.iter().any(|(chat, _)| chat == id);
        waits || self.waits_for_giver(id) || self.on_screen.contains_key(id) || is_asked()
    }

    /// Whether the messages of a chat wait for the channel that is being
    /// set up. They go through the server if it takes too long.
    pub fn waits_for_channel(&self, id: &ConversationId) -> bool {
        let connection = self.connections.get(id);
        connection.is_some_and(|connection| connection.link.patience().is_some())
    }

    /// Sets up the channel of a chat, or closes it, when that is due.
    /// `wanted` says whether it is of use now.
    fn align_link(&mut self, id: &ConversationId, wanted: bool) {
        let now = self.now();
        if let Some(connection) = self.connections.get_mut(id) {
            connection.link.tick(now);
            connection.offer.take_if(|offer| offer.until <= now);
        }
        let Some(goal) = self.goal(id) else {
            return self.hang_up(id);
        };
        self.meet(id, &goal.phone.0);
        if !self.connections[id].does_for(&goal) {
            // Without a word, which may tell the address that is to be
            // hidden from now on. The next attempt follows.
            self.part(id);
        } else if self.connections[id].is_detour(&goal) && !self.chats[id].policy_due {
            // The next one may go directly, and take what the relays do not.
            // The peer has heard by now that this side does not insist on
            // them, or it would.
            self.hang_up(id);
        }
        if let Some(connection) = self.connections.get_mut(id)
            && std::mem::replace(&mut connection.hides, goal.relay_only)
            && !goal.relay_only
        {
            // There may be a way now where the relays led nowhere.
            connection.link.afresh(now);
        }
        let connection = &self.connections[id];
        let answers = |offer: &Offer| connection.link.yields(offer.signal.signal.expires, now);
        if connection.offer.as_ref().is_some_and(answers) {
            self.answer_offer(id, goal);
        } else if (wanted || connection.resume) && connection.link.may_offer(now) && self.has_turn(id) {
            self.begin(id, goal, Stage::Offer);
        }
    }

    /// Whether a chat may reach out to its peer beside the others that do.
    fn has_turn(&self, id: &ConversationId) -> bool {
        let others = self
            .connections
            .values()
            .filter(|other| other.link.patience().is_some());
        self.on_screen.contains_key(id) || others.count() < AT_ONCE
    }

    /// The way of a chat goes to `phone`, and begins anew with another one.
    fn meet(&mut self, id: &ConversationId, phone: &DeviceKey) {
        if self.connections.get(id).is_some_and(|known| known.phone == *phone) {
            return;
        }
        self.hang_up(id);
        let first = self.chats.get(id).is_some_and(|chat| self.me < chat.peer);
        let link = Link::new(self.deps.link, first);
        self.connections
            .insert(id.clone(), Connection::new(link, phone.clone()));
    }

    fn answer_offer(&mut self, id: &ConversationId, mut goal: Goal) {
        let connection = self.connections.get_mut(id);
        let Some((offer, before)) = connection.and_then(|c| Some((c.offer.take()?, c.current.take()))) else {
            return;
        };
        self.end(before, ByeReason::SUPERSEDED);
        if let SignalBody::Offer(description) = &offer.signal.signal.body {
            // Then this side does the same, whatever it knew of the peer.
            goal.relay_only |= description.relay_only;
        }
        self.begin(id, goal, Stage::Answer(Box::new(offer.signal)));
    }

    fn begin(&mut self, id: &ConversationId, goal: Goal, stage: Stage) {
        let now = self.now();
        self.attempts += 1;
        let number = self.attempts;
        let Some(connection) = self.connections.get_mut(id) else {
            return;
        };
        match &stage {
            Stage::Answer(_) => connection.link.answers(number, now),
            _ => connection.link.offers(number, now),
        }
        connection.resume = false;
        connection.current = Some(Current {
            number,
            goal,
            session: None,
            stage,
        });
    }

    /// This phone gives up every attempt and every channel.
    pub fn hang_up_all(&mut self) {
        for id in self.connections.keys().cloned().collect::<Vec<_>>() {
            self.hang_up(&id);
        }
    }

    /// This phone gives up the attempt or the channel of a chat.
    pub fn hang_up(&mut self, id: &ConversationId) {
        if let Some(connection) = self.connections.get_mut(id) {
            connection.resume |= connection.link.hang_up();
            let current = connection.current.take();
            self.end(current, ByeReason::CANCELLED);
        }
    }

    /// This phone gives up the attempt or the channel of a chat, and no
    /// attempt that there was says another word to the peer: the user has
    /// nothing more to do with it, or another attempt is due.
    pub fn part(&mut self, id: &ConversationId) {
        if let Some(chat) = self.chats.get(id) {
            self.deps.connector.forget(&chat.room_id);
        }
        self.hang_up(id);
    }

    /// Ends an attempt or a channel that the link does without.
    fn end(&mut self, current: Option<Current>, reason: ByeReason) {
        let step = match current.map(|current| current.stage) {
            // What the connector gives for one that begins now ends when it
            // comes.
            None | Some(Stage::Offer | Stage::Answer(_) | Stage::Begun) => return,
            Some(Stage::Attempt(attempt)) => async move { attempt.cancel(reason).await }.boxed(),
            Some(Stage::Channel(channel)) => say_goodbye(channel.transport, self.clock()).boxed(),
        };
        self.loose_ends.push(step.map(|()| None));
    }

    /// When a channel needs attention next.
    pub fn next_channel_due(&self) -> Option<Timestamp> {
        let now = self.now();
        let links = self.connections.values().map(|connection| &connection.link);
        // An offer that may go now waits for something else.
        let next_offer = |link: &Link| link.next_offer().filter(|next| *next > now);
        let of = |link: &Link| link.patience().or(link.receipt_due()).or(next_offer(link));
        let looks = self.connections.keys().filter_map(|id| self.next_look(id));
        links.filter_map(of).chain(looks).min()
    }

    // --- The steps ---------------------------------------------------------

    /// The steps to begin now.
    pub fn channel_steps(&mut self) -> Vec<ChannelStep> {
        let mut steps = self.loose_ends.take();
        if !self.is_saved() {
            return steps;
        }
        self.order_files();
        for (id, connection) in &mut self.connections {
            let (Some(current), Some(chat)) = (&mut connection.current, self.chats.get(id)) else {
                continue;
            };
            let room_id = &chat.room_id;
            let (chat, number) = (id.clone(), current.number);
            let happened = move |what| Some(Happened { chat, number, what });
            let connector = self.deps.connector.clone();
            let goal = &current.goal;
            match &mut current.stage {
                Stage::Offer => {
                    let request = ConnectRequest {
                        room_id: room_id.clone(),
                        peer: goal.phone.1.clone(),
                        master_key: goal.signed_by.clone(),
                        relay_only: goal.relay_only,
                    };
                    steps.push(async move { happened(What::Begun(connector.connect(request).await)) }.boxed());
                    current.stage = Stage::Begun;
                }
                Stage::Answer(offer) => {
                    let (offer, signed_by, relay_only) = (offer.clone(), goal.signed_by.clone(), goal.relay_only);
                    steps.push(
                        async move {
                            let accepted = connector.accept(&offer, &signed_by, relay_only);
                            happened(What::Begun(accepted.await))
                        }
                        .boxed(),
                    );
                    current.stage = Stage::Begun;
                }
                Stage::Begun | Stage::Attempt(_) => {}
                Stage::Channel(channel) => {
                    if !channel.sending && !channel.frames.is_empty() {
                        channel.sending = true;
                        let (transport, frames) = (channel.transport.clone(), std::mem::take(&mut channel.frames));
                        let happened = happened.clone();
                        steps.push(
                            async move {
                                for frame in frames {
                                    // One that is closed says so to its reader too.
                                    let _ = transport.send(frame).await;
                                }
                                happened(What::Sent)
                            }
                            .boxed(),
                        );
                    }
                    if !channel.receiving {
                        channel.receiving = true;
                        let transport = channel.transport.clone();
                        steps.push(async move { happened(What::Received(transport.recv().await)) }.boxed());
                    }
                }
            }
        }
        steps
    }

    pub async fn on_channel(&mut self, happened: Happened) {
        let Happened { chat, number, what } = happened;
        let connection = self.connections.get_mut(&chat);
        let Some(connection) = connection.filter(|connection| connection.link.number() == Some(number)) else {
            // It is over; what the connector brings now is one too many.
            let stage = match what {
                What::Begun(Ok(attempt)) => give_up(attempt).boxed(),
                What::Up(Ok(transport)) => async move { transport.close().await }.boxed(),
                _ => return,
            };
            return self.loose_ends.push(stage.map(|()| None));
        };
        match what {
            What::Begun(Ok(attempt)) => self.begun(&chat, number, attempt),
            What::Begun(Err(error)) if never_left(&error) => self.close(&chat, Link::unsent),
            What::Begun(Err(error)) => {
                self.lost(&chat);
                self.on_no_way(&chat, &error);
            }
            What::Answered => {
                connection.link.answered();
                // It crossed this one, which the peer took.
                connection.offer = None;
            }
            What::Up(Ok(transport)) => self.up(&chat, transport),
            What::Up(Err(_)) | What::Received(Ok(None) | Err(_)) => self.lost(&chat),
            What::Sent => {
                if let Some(channel) = connection.channel() {
                    channel.sending = false;
                }
            }
            What::Received(Ok(Some(frame))) => {
                if let Some(channel) = connection.channel() {
                    channel.receiving = false;
                }
                self.on_frame(&chat, &frame).await;
            }
        }
    }

    fn begun(&mut self, id: &ConversationId, number: u64, attempt: Arc<dyn ConnectAttempt>) {
        let current = self.connections.get_mut(id).and_then(|c| c.current.as_mut());
        let Some(current) = current else {
            return;
        };
        current.session = Some(attempt.session_id());
        current.stage = Stage::Attempt(attempt.clone());
        let (chat, waits) = (id.clone(), attempt.clone());
        let answered = async move {
            // Without an answer there is no channel either.
            waits.answered().await.ok()?;
            let what = What::Answered;
            Some(Happened { chat, number, what })
        };
        let chat = id.clone();
        let up = async move {
            let what = What::Up(attempt.connected().await);
            Some(Happened { chat, number, what })
        };
        self.loose_ends.push(answered);
        self.loose_ends.push(up);
    }

    fn up(&mut self, id: &ConversationId, transport: Arc<dyn Transport>) {
        let files = transport.files();
        let carriers = files.map(|files| self.carry(id, &transport, files));
        let Some(connection) = self.connections.get_mut(id) else {
            return;
        };
        let Some(current) = &mut connection.current else {
            return;
        };
        connection.link.up();
        current.stage = Stage::Channel(Channel {
            path: match transport.connection_kind() {
                ConnectionKind::Direct => Path::Direct,
                ConnectionKind::Relayed => Path::Relayed,
            },
            transport,
            in_use: false,
            carriers,
            frames: Vec::new(),
            sending: false,
            receiving: false,
        });
    }

    /// The attempt failed, or the channel broke.
    fn lost(&mut self, id: &ConversationId) {
        let now = self.now();
        self.close(id, |link| link.over(now));
    }

    fn close(&mut self, id: &ConversationId, over: impl FnOnce(&mut Link)) {
        let Some(connection) = self.connections.get_mut(id) else {
            return;
        };
        over(&mut connection.link);
        if let Some(Stage::Channel(channel)) = connection.current.take().map(|current| current.stage) {
            let close = async move { channel.transport.close().await };
            self.loose_ends.push(close.map(|()| None));
        }
    }

    /// Looks into why no offer went.
    fn on_no_way(&mut self, id: &ConversationId, error: &UsirError) {
        let Some(chat) = self.chats.get(id) else {
            return;
        };
        if error.code == codes::UNREACHABLE {
            // The peer may have another phone.
            self.tasks.schedule(Task::FindPhones(chat.peer.clone()), self.now());
        }
    }

    // --- What goes over a channel ------------------------------------------

    /// Tells the delivery of a chat what became of the channel.
    pub fn align_channel(&mut self, id: &ConversationId) {
        let known = self.lines[id].channel().is_some();
        let channel = self.connections.get_mut(id).and_then(Connection::channel);
        let new = channel.map(|channel| (std::mem::replace(&mut channel.in_use, true), channel.path));
        match new {
            Some((true, _)) => {}
            Some((false, path)) => {
                self.deliver(id, |line, _| line.channel_opened(path));
                // Relays have a limit, which waits for the peer's word.
                if path == Path::Direct {
                    self.deliver(id, |line, _| line.set_file_limit(u64::MAX));
                }
            }
            None if known => self.deliver(id, |line, _| line.channel_closed()),
            None => {}
        }
        self.heed_silence(id);
        self.look_beside(id);
    }

    /// The channel of a chat may be dead when the peer confirms nothing on it
    /// for a while. What the server may have goes there too then.
    fn heed_silence(&mut self, id: &ConversationId) {
        let (now, awaits) = (self.now(), self.lines[id].awaits_receipt());
        let Some(connection) = self.connections.get_mut(id) else {
            return;
        };
        connection.link.expects_receipt(awaits, now);
        if awaits && connection.link.is_silent() {
            self.deliver(id, |line, _| line.channel_silent());
        }
    }

    /// What a step of a delivery has to send on the channel. The rest, which
    /// goes through the server, [`Core::align`] finds in the delivery.
    pub fn send_frames(&mut self, id: &ConversationId, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Frame(body) => self.send_frame(id, body),
                Action::Hello(summary) => {
                    let session = self
                        .connections
                        .get(id)
                        .and_then(|c| c.current.as_ref()?.session.clone());
                    let (Some(session), Some(chat)) = (session, self.chats.get(id)) else {
                        continue;
                    };
                    let hello = Hello {
                        protocol_version: PROTOCOL_VERSION,
                        session_id: session.into_string(),
                        epoch: summary.epoch,
                        policy: Some(chat.policy.to_frame()),
                        relay_file_limit: (self.deps.relay_file_limit)(),
                        summary: Some(summary),
                    };
                    self.send_frame(id, Body::Hello(hello));
                }
                Action::FilesArrived(message) => drop(self.unsaved.insert(Kept::Given(id.clone(), message))),
                Action::Post(_) | Action::SendRecall(_) | Action::SendAck(_) => {}
            }
        }
    }

    /// What carries the files of a chat, if there is a channel that does.
    pub fn carriers(&mut self, id: &ConversationId) -> Option<&mut Carriers> {
        self.connections.get_mut(id)?.channel()?.carriers.as_mut()
    }

    /// The same, to look at.
    pub fn carriers_of(&self, id: &ConversationId) -> Option<&Carriers> {
        match &self.connections.get(id)?.current.as_ref()?.stage {
            Stage::Channel(channel) => channel.carriers.as_ref(),
            _ => None,
        }
    }

    /// Whether the peer has a message of this side and has not asked for its
    /// file, as its phone said on the channel that there is.
    pub fn is_left(&self, id: &ConversationId, message: &MessageId) -> bool {
        self.carriers_of(id).is_some_and(|carriers| carriers.is_left(message))
    }

    /// Sends a frame, if there is a channel.
    pub fn send_frame(&mut self, id: &ConversationId, body: Body) {
        if let Some(channel) = self.connections.get_mut(id).and_then(Connection::channel) {
            channel.frames.push(frame::encode(body));
        }
    }

    /// The peer sent a frame. One that this version does not know is
    /// skipped.
    async fn on_frame(&mut self, id: &ConversationId, bytes: &[u8]) {
        let Some(connection) = self.connections.get_mut(id) else {
            return;
        };
        let Some(path) = connection.channel().map(|channel| channel.path) else {
            return;
        };
        let Some(phone) = connection.current.as_ref().map(|current| current.goal.phone.1.clone()) else {
            return;
        };
        let Ok(body) = frame::decode(bytes) else {
            return;
        };
        if matches!(
            &body,
            Body::Ack(_) | Body::Summary(_) | Body::Hello(Hello { summary: Some(_), .. })
        ) {
            connection.link.hears();
        }
        match body {
            Body::Hello(hello) => {
                connection.relay_file_limit = hello.relay_file_limit;
                if path == Path::Relayed {
                    let limit = self.relay_file_limit(hello.relay_file_limit).unwrap_or(0);
                    self.deliver(id, |line, _| line.set_file_limit(limit));
                }
                // The two have found each other.
                self.set_watch(id, None);
                self.set_watcher(id, None);
                self.on_told(id, hello.policy);
                if let Some(summary) = hello.summary {
                    self.deliver(id, |line, now| line.on_summary(&summary, now.phone));
                }
            }
            Body::Summary(summary) => self.deliver(id, |line, now| line.on_summary(&summary, now.phone)),
            Body::Msg(msg) => {
                if let Ok(msg) = IncomingMsg::from_frame(&msg, &phone.device_id) {
                    self.receive(id, msg, path).await;
                }
            }
            Body::Ack(ack) => self.deliver(id, |line, now| line.on_ack(&ack, path, now.on_server())),
            Body::Policy(policy) => self.on_told(id, Some(policy)),
            Body::Ping(ping) => self.send_frame(id, Body::Pong(frame::Pong { nonce: ping.nonce })),
            Body::Bye(_) => {
                let now = self.now();
                self.close(id, |link| link.left(now));
            }
            Body::Recall(recall) => {
                if let Ok(recall) = IncomingRecall::from_frame(&recall, &phone.device_id) {
                    self.on_recall(id, &recall, path).await;
                }
            }
            Body::FileGet(get) => self.on_file_get(id, get).await,
            Body::FileStop(stop) => self.on_file_stop(id, stop).await,
            Body::FilesTaken(taken) => self.order(id, Order::Taken(taken.frames)),
            // The pieces of files have a channel of their own.
            Body::FileChunk(_) | Body::Pong(_) => {}
        }
    }

    /// The peer told its settings over the channel.
    fn on_told(&mut self, id: &ConversationId, policy: Option<frame::Policy>) {
        let Some(policy) = policy.as_ref().and_then(Policy::from_frame) else {
            return;
        };
        if !self.take_settings(id, policy) {
            // The peer learns from the answer that a later one is known.
            self.tell_settings(id);
        }
    }

    // --- Signals -----------------------------------------------------------

    /// Whether a signal is about a chat that the user wants, and from its
    /// peer. What comes of an attempt is up to the connector.
    fn heeds(&self, signal: &IncomingSignal) -> bool {
        let chat = self.chats.get(&Chat::id_of(&signal.signal.room_id));
        let is_theirs = |chat: &Chat| {
            let is_wanted = chat.state.is_wanted() || chat.accepted;
            chat.peer == signal.sender && is_wanted && chat.registration.is_some()
        };
        chat.is_some_and(is_theirs)
            && !self.blocks.contains_key(&signal.sender)
            && !matches!(signal.signal.body, SignalBody::Candidates(_))
    }

    pub async fn on_signal(&mut self, signal: IncomingSignal) {
        self.take_signal(signal, self.now()).await;
    }

    /// Takes in a signal that came at `at`. This phone may have looked for
    /// its sender since, and the user may have ended the chat.
    pub async fn take_signal(&mut self, mut signal: IncomingSignal, at: Timestamp) {
        let id = Chat::id_of(&signal.signal.room_id);
        if !self.heeds(&signal) {
            return;
        }
        let chat = &self.chats[&id];
        if !self.is_from_phone(chat, Some(&signal.sender_key), signal.sender_master_key.as_ref()) {
            if signal.sender_master_key.is_none() {
                let (peer, device) = (signal.sender.clone(), signal.sender_key.clone());
                self.look_for_sender(&peer, device, Note::Signal(Box::new(signal), at));
            }
            return;
        }
        signal.sender_master_key = chat.master_key().cloned();
        let (key, phone) = (signal.sender_key.clone(), signal.sender_target());
        self.know_phone(&id, &key, phone);
        match &signal.signal.body {
            SignalBody::Offer(_) => self.on_offer(&id, signal, at.saturating_add(self.deps.link.offer_valid)),
            SignalBody::Answer(_) => {
                // To an offer that is over: the app of the peer opened too
                // late for it.
                if let Some(connection) = self.connections.get_mut(&id)
                    && connection.link.number().is_none()
                {
                    connection.link.showed_up();
                }
            }
            SignalBody::Bye(bye) => {
                // The connector tells of an attempt that the peer ended, but
                // does not know of an offer that this phone did not answer.
                let is_it = |signal: &IncomingSignal| signal.signal.body.session_id() == Some(&bye.session_id);
                if let Some(connection) = self.connections.get_mut(&id) {
                    connection.offer.take_if(|offer| is_it(&offer.signal));
                }
            }
            SignalBody::Watch => {
                let (until, answered) = (signal.signal.expires, false);
                let watcher = Watcher {
                    phone: key,
                    until,
                    answered,
                };
                self.set_watcher(&id, Some(watcher));
            }
            SignalBody::Online => {
                if let Some(connection) = self.connections.get_mut(&id) {
                    connection.link.showed_up();
                }
                self.deliver(&id, |line, _| line.peer_online());
            }
            SignalBody::Candidates(_) => {}
        }
    }

    /// The peer wants a channel. Whether this phone answers, and when,
    /// [`Core::align_link`] decides.
    fn on_offer(&mut self, id: &ConversationId, signal: IncomingSignal, until: Timestamp) {
        let key = signal.sender_key.clone();
        self.turn_to(id, &key);
        self.meet(id, &key);
        if let Some(connection) = self.connections.get_mut(id) {
            connection.offer = Some(Offer { signal, until });
        }
    }

    // --- The app and the network -------------------------------------------

    /// The user opens a chat.
    pub fn show_chat(&mut self, id: &ConversationId) {
        *self.on_screen.entry(id.clone()).or_default() += 1;
        if let Some(chat) = self.chats.get_mut(id).filter(|chat| chat.unasked > 0) {
            chat.unasked = 0;
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        let now = self.now();
        if let Some(connection) = self.connections.get_mut(id) {
            connection.link.afresh(now);
        }
    }

    /// The user leaves it.
    pub fn hide_chat(&mut self, id: &ConversationId) {
        if let Some(times) = self.on_screen.get_mut(id) {
            *times -= 1;
            if *times == 0 {
                self.on_screen.remove(id);
            }
        }
    }

    /// The app opens, or the user puts it away.
    pub fn on_foreground(&mut self, foreground: bool) {
        self.foreground = foreground;
        if foreground {
            for chat in self.chats.values_mut() {
                if let Some(watcher) = &mut chat.watcher {
                    watcher.answered = false;
                }
            }
            return self.afresh();
        }
        self.hang_up_all();
        for connection in self.connections.values_mut() {
            connection.resume = false;
        }
    }

    pub fn on_network(&mut self, state: NetworkState) {
        let before = std::mem::replace(&mut self.network, state);
        if state == before {
            return;
        }
        if !before.is_online() {
            self.tasks.back_online(self.now());
        }
        // The channels went over the other network.
        self.hang_up_all();
        self.afresh();
    }

    fn afresh(&mut self) {
        let now = self.now();
        for connection in self.connections.values_mut() {
            connection.link.afresh(now);
        }
    }

    /// Brings the ways of a chat in line with what it may and, in `wanted`,
    /// whether a channel is of use now. The channel comes first, since the
    /// server waits for it.
    pub fn align_ways(&mut self, id: &ConversationId, wanted: bool) {
        self.align_link(id, wanted);
        if self.lines.contains_key(id) {
            self.align_line(id);
        }
    }

    // --- Who waits for whose app -------------------------------------------

    /// Notes that a phone of the peer waits to hear that this app is open.
    fn set_watcher(&mut self, id: &ConversationId, watcher: Option<Watcher>) {
        if let Some(chat) = self.chats.get_mut(id).filter(|chat| chat.watcher != watcher) {
            chat.watcher = watcher;
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }
}

/// Whether an offer did not even get to the server of this account, for
/// which the peer and the ways to it are not to blame.
fn never_left(error: &UsirError) -> bool {
    let is_about_peer = [codes::CONNECT_FAILED, codes::UNREACHABLE].contains(&error.code.as_str());
    matches!(error.kind, ErrorKind::Network | ErrorKind::Unavailable) && !is_about_peer
}

/// Ends an attempt that nobody waits for any more. Its channel can be up
/// already when the connector took its time to say that the attempt began.
async fn give_up(attempt: Arc<dyn ConnectAttempt>) {
    attempt.cancel(ByeReason::CANCELLED).await;
    if let Ok(transport) = attempt.connected().await {
        transport.close().await;
    }
}

/// Tells the peer that this phone closes the channel, so that it need not
/// find out, and closes it. The peer closes it when it hears so; one that is
/// closed earlier can lose the frame on the way.
async fn say_goodbye(transport: Arc<dyn Transport>, clock: Arc<dyn Clock>) {
    let goodbye = frame::encode(Body::Bye(frame::Bye {
        reason: ByeReason::CANCELLED.as_str().to_owned(),
    }));
    let heard = async {
        if transport.send(goodbye).await.is_ok() {
            while let Ok(Some(_)) = transport.recv().await {}
        }
    };
    select(pin!(heard), clock.sleep(LAST_WORD)).await;
    transport.close().await;
}
