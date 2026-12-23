// SPDX-License-Identifier: AGPL-3.0-only

//! The delivery protocol of direct chats (C5): one message ID on the three
//! paths, sequence numbers per epoch, a hybrid logical clock for the order,
//! receipts, and resending what the peer never confirmed.
//!
//! [`Delivery`] is the state of one direct chat on one phone, without any
//! I/O. Every input returns a [`Step`]: first commit its archive mutations
//! in one transaction, then carry out its actions in order. A crash between
//! the two loses the actions, never a message: what was not confirmed is
//! sent again, and the archive keeps a message once by its ID.
//!
//! The rules, in `docs/protocol/wp5-delivery.md`:
//!
//! - A message goes out on one path at a time: the open channel (direct or
//!   relayed), otherwise the server if both sides' transport settings allow
//!   it or this side's alone do not and the user made an exception for the
//!   message, otherwise it waits. It is sent again only when that path failed:
//!   the channel closed before the receipt, the post failed, the server
//!   dropped it after its retention period, or the phone restarted before the
//!   channel or the post confirmed it.
//! - The server gets one message at a time, and the next one once it took
//!   this one: the room has them in their order, and those that still wait
//!   can go on a channel that opens, unseen by the server.
//! - Receipts go back on the channel when it is open, otherwise as an
//!   encrypted to-device message once the server may be used, otherwise with
//!   the summary of the next channel. What came through the server gets its
//!   receipt there even when a side keeps its messages off it: without one
//!   the sender would take the message for one that the server dropped.
//! - On every channel set-up both sides send a summary (in `Hello`). When the
//!   peer shows up again (a channel, or anything from it through the server)
//!   what the server dropped is sent again. What is on the server and missing
//!   from the peer's summary goes on the channel too, and so does, through
//!   the best path, a copy on the server that a receipt skips a minute after
//!   the post: the copy may have been lost on the peer's side.
//! - Once the peer's identity changed, nothing is sent until the user
//!   confirms the new one, and there is no channel: the open one, to a device
//!   of the old identity, counts as closed, and none that opens counts.
//! - A new epoch starts when the peer changes device, when the user confirmed
//!   the peer's new identity, when this phone's state moved to another device
//!   (a restore), and when the peer's summary shows that it lost what it had
//!   confirmed. A receipt about an epoch this phone never started, or about
//!   numbers it never sent, means this phone lost its state: it starts an
//!   epoch above. Messages the peer never confirmed get new sequence numbers
//!   in the new epoch and are sent once more, with their IDs and clocks.

mod seqs;
mod wire;

use std::collections::BTreeSet;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use usir_types::archive::{MessageRecord, Mutation};
use usir_types::{ConversationId, DeviceId, MessageId, Result, Rng, RoomId, Timestamp, UserId, UsirError};

pub use seqs::{MAX_GAPS, SeqSet, ack_covers, ack_is_valid};
pub use wire::{IncomingMsg, ack_content, ack_from_content};

use crate::frame::{Ack, Body, Summary};
use wire::{MAX_JSON_INT, check_content, check_reply_to, dm_fields, msg_frame, room_content};

/// The module name of the archive records of direct chats.
pub const RECORD_MODULE: &str = "dm";

/// The type of the room events that carry messages through the server (C4).
pub const MSG: &str = "org.usir.dm.msg";

/// The key in [`MSG`] that carries the delivery fields.
pub const DM_KEY: &str = "org.usir.dm";

/// The longest content of a message, as JSON: 40 KiB. With the delivery
/// fields it fits in one frame ([`MAX_FRAME_LEN`]), and encrypted in one
/// room event, for which Matrix allows 65,536 bytes: whatever path a message
/// takes, it can still take the others.
///
/// [`MAX_FRAME_LEN`]: usir_types::transport::MAX_FRAME_LEN
pub const MAX_CONTENT_LEN: usize = 40 * 1024;

/// The tunable values of the protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryConfig {
    /// How far ahead of the local time a received clock may be before the
    /// message is ordered by its receive time instead: 5 minutes.
    pub max_clock_lead: Duration,
    /// How long the server keeps a message the peer has not fetched, from
    /// `server_info` (`retention.dm_days`): 3 days.
    pub server_retention: Duration,
    /// How long after its post a message on the server may be missing from
    /// a receipt that confirms later ones before it is sent again: 1 minute.
    pub resend_after: Duration,
}

impl Default for DeliveryConfig {
    fn default() -> Self {
        Self {
            max_clock_lead: Duration::from_secs(5 * 60),
            server_retention: Duration::from_secs(3 * 24 * 60 * 60),
            resend_after: Duration::from_secs(60),
        }
    }
}

/// What of a chat may go through the server now, from the least to the most.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServerUse {
    /// Nothing.
    #[default]
    Nothing,
    /// The receipt for what came through it. The peer keeps its messages off
    /// the server, and this side cannot make an exception from that.
    Receipts,
    /// That, and the messages that the user made an exception for: this side
    /// keeps its messages off the server, and the peer does not.
    Exceptions,
    /// Everything: neither side keeps its messages off the server.
    Everything,
}

impl ServerUse {
    /// Whether a message may go; `exception` when the user made one for it.
    pub fn takes(self, exception: bool) -> bool {
        self == Self::Everything || (self == Self::Exceptions && exception)
    }
}

/// The direct chat a [`Delivery`] belongs to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chat {
    /// The conversation in the archive.
    pub conversation: ConversationId,
    /// The direct-chat room.
    pub room_id: RoomId,
    /// This account.
    pub me: UserId,
    /// This phone's device.
    pub device: DeviceId,
    /// The peer.
    pub peer: UserId,
}

/// A path a message took.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Path {
    /// The direct channel between the phones.
    Direct,
    /// The channel through a relay.
    Relayed,
    /// The direct-chat room on the server.
    Server,
}

impl Path {
    /// The name in archive record keys.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Relayed => "relayed",
            Self::Server => "server",
        }
    }
}

/// What became of one of this phone's messages, for the delivery marker:
/// the archive record [`Delivery::outgoing_key`], as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingStatus {
    /// Where it is.
    pub state: OutgoingState,
    /// Every path it was handed to, in order of exposure: the marker shows
    /// the last one. A post that failed counts, because the server may have
    /// seen it.
    pub paths: BTreeSet<Path>,
}

/// Where one of this phone's messages is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutgoingState {
    /// Waiting for a path: no channel, and the server may not be used or the
    /// post has not completed.
    Pending,
    /// On its way; not confirmed yet.
    Sent,
    /// The server dropped it before the peer fetched it ("not received by the
    /// peer"); it is sent again once the peer shows up.
    NotReceived,
    /// The peer confirmed it.
    Delivered,
}

/// One of this phone's messages that the peer has not confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unconfirmed {
    /// The message.
    pub id: MessageId,
    /// Where it is.
    pub status: OutgoingStatus,
    /// What the user said to whether this one may go through the server
    /// although this side keeps its messages off it
    /// ([`Delivery::set_exception`]).
    pub exception: Option<bool>,
}

/// A message on its way to the server.
#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    /// The message.
    pub id: MessageId,
    /// The user made an exception for it.
    pub exception: bool,
    /// Names this post in the report.
    pub attempt: u64,
    /// The decrypted content of the room event.
    pub content: Value,
}

/// What a [`Step`] asks the caller to do, after committing its mutations.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Send this frame on the open channel.
    Frame(Body),
    /// Send `Hello` on the new channel with this summary, filling in the
    /// session, the transport settings and the relay limit.
    Hello(Summary),
    /// Post this content (`org.usir.dm.msg`) to the direct-chat room, then
    /// report the outcome with [`Delivery::server_sent`] or
    /// [`Delivery::server_send_failed`]. There is one post at a time, which
    /// [`Delivery::posting`] gives as well.
    Post(Post),
    /// Send this receipt to the peer's device as the encrypted to-device
    /// message `org.usir.dm.ack`, then report it with
    /// [`Delivery::receipt_sent`]. Until then [`Delivery::owed_receipt`]
    /// gives it as well.
    SendAck(Value),
}

/// The outcome of one input.
#[derive(Clone, Debug, Default, PartialEq)]
#[must_use = "commit the mutations, then carry out the actions"]
pub struct Step {
    /// Commit these first, as one transaction.
    pub mutations: Vec<Mutation>,
    /// Then do these, in order.
    pub actions: Vec<Action>,
}

/// The persisted state of one direct chat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct State {
    /// The device that wrote this state; another one loading it means a
    /// restore.
    device: DeviceId,
    /// This phone's current epoch and the next sequence number in it.
    epoch: u64,
    next_seq: u64,
    /// The hybrid logical clock: the last clock sent or merged.
    clock: u64,
    /// Sending stopped until the user confirms the peer's new identity.
    hold: bool,
    /// The highest cumulative receipt of the peer for the current epoch.
    peer_acked: u64,
    /// The peer's device, and its latest epoch with what this phone
    /// received of it.
    peer_device: Option<DeviceId>,
    peer_epoch: Option<u64>,
    received: SeqSet,
    /// The peer does not have the receipt for all of that yet.
    #[serde(default)]
    owes_receipt: bool,
    /// Some of what it is for came through the server.
    #[serde(default)]
    server_brought: bool,
    /// This phone's messages that the peer has not confirmed, in sending
    /// order.
    outgoing: Vec<Outgoing>,
    /// Counters that name channels and posts; kept across restarts, so that
    /// nothing from an earlier run is taken for the current channel or post.
    channels: u64,
    posts: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Outgoing {
    pub(crate) id: MessageId,
    pub(crate) clock: u64,
    pub(crate) content: Map<String, Value>,
    pub(crate) reply_to: Option<MessageId>,
    /// The current assignment; a new epoch gives it a new one.
    pub(crate) epoch: u64,
    pub(crate) seq: u64,
    slot: Slot,
    paths: BTreeSet<Path>,
    /// When the current server copy was posted.
    posted: Option<Timestamp>,
    /// [`Unconfirmed::exception`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    exception: Option<bool>,
}

impl Outgoing {
    fn is_exception(&self) -> bool {
        self.exception == Some(true)
    }
}

/// Where an unconfirmed message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Slot {
    Pending,
    /// Handed to the caller as this post, which has not completed.
    Posting(u64),
    /// Sent on this channel.
    OnChannel(u64),
    OnServer,
    NotReceived,
}

/// The open channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Channel {
    id: u64,
    path: Path,
    /// The peer's summary arrived on it: a post that lands on the server
    /// after that is not in the summary.
    peer_summary: bool,
}

/// The delivery state of one direct chat on this phone.
#[derive(Clone, Debug)]
pub struct Delivery {
    chat: Chat,
    config: DeliveryConfig,
    state: State,
    channel: Option<Channel>,
    server: ServerUse,
    /// The messages whose status record the current step rewrites.
    touched: BTreeSet<MessageId>,
}

impl Delivery {
    /// A direct chat this phone has no state for: nothing sent or received
    /// yet. Its first epoch is the current time, so that a reinstalled phone
    /// does not reuse the numbers of its earlier install. Nothing goes through
    /// the server before [`Delivery::set_server_use`].
    pub fn new(chat: Chat, config: DeliveryConfig, now: Timestamp) -> Self {
        let state = State {
            device: chat.device.clone(),
            epoch: millis(now),
            next_seq: 1,
            clock: 0,
            hold: false,
            peer_acked: 0,
            peer_device: None,
            peer_epoch: None,
            received: SeqSet::default(),
            owes_receipt: false,
            server_brought: false,
            outgoing: Vec::new(),
            channels: 0,
            posts: 0,
        };
        Self::with_state(chat, config, state)
    }

    /// The state saved in the archive record [`Delivery::record_key`], after
    /// a restart or a restore. No channel is open; what was on a channel or
    /// being posted waits again. State written by another device was
    /// restored: a new epoch starts. Commit the step before sending anything.
    pub fn load(chat: Chat, config: DeliveryConfig, record: &[u8], now: Timestamp) -> Result<(Self, Step)> {
        let mut state: State = serde_json::from_slice(record)
            .map_err(|err| UsirError::internal(format!("direct-chat delivery state does not parse: {err}")))?;
        let mut touched = BTreeSet::new();
        for message in &mut state.outgoing {
            if matches!(message.slot, Slot::Posting(_) | Slot::OnChannel(_)) {
                message.slot = Slot::Pending;
                touched.insert(message.id.clone());
            }
        }
        let restored = state.device != chat.device;
        let mut delivery = Self::with_state(chat, config, state);
        delivery.touched = touched;
        if restored {
            delivery.state.device = delivery.chat.device.clone();
            delivery.start_epoch(now, 0);
        }
        let mut step = Step::default();
        delivery.finish(&mut step);
        Ok((delivery, step))
    }

    fn with_state(chat: Chat, config: DeliveryConfig, state: State) -> Self {
        Self {
            chat,
            config,
            state,
            channel: None,
            server: ServerUse::Nothing,
            touched: BTreeSet::new(),
        }
    }

    /// The key of the record that holds this chat's state, in module
    /// [`RECORD_MODULE`].
    pub fn record_key(conversation: &ConversationId) -> String {
        format!("delivery/{conversation}")
    }

    /// The key of the record with the [`OutgoingStatus`] of one of this
    /// phone's messages.
    pub fn outgoing_key(conversation: &ConversationId, id: &MessageId) -> String {
        format!("out/{conversation}/{id}")
    }

    /// The prefix of the records that name the paths a message of the peer
    /// arrived on: one empty record per path, [`Delivery::incoming_key`].
    pub fn incoming_prefix(conversation: &ConversationId, id: &MessageId) -> String {
        format!("in/{conversation}/{id}/")
    }

    /// The record that says a message of the peer arrived on `path`.
    pub fn incoming_key(conversation: &ConversationId, id: &MessageId, path: Path) -> String {
        format!("{}{}", Self::incoming_prefix(conversation, id), path.as_str())
    }

    /// The direct chat.
    pub fn chat(&self) -> &Chat {
        &self.chat
    }

    /// This phone's current epoch.
    pub fn epoch(&self) -> u64 {
        self.state.epoch
    }

    /// The peer's latest epoch this phone knows.
    pub fn peer_epoch(&self) -> Option<u64> {
        self.state.peer_epoch
    }

    /// Whether sending waits for the user to confirm the peer's new identity.
    pub fn is_held(&self) -> bool {
        self.state.hold
    }

    /// The path of the open channel, if any.
    pub fn channel(&self) -> Option<Path> {
        self.channel.map(|c| c.path)
    }

    /// What may go through the server ([`Delivery::set_server_use`]).
    pub fn server_use(&self) -> ServerUse {
        self.server
    }

    /// The peer's current device ([`Delivery::set_peer_device`]).
    pub fn peer_device(&self) -> Option<&DeviceId> {
        self.state.peer_device.as_ref()
    }

    /// The message that the server is to take now and has not taken yet; the
    /// others wait for it.
    pub fn posting(&self) -> Option<Post> {
        self.state.outgoing.iter().find_map(|message| match message.slot {
            Slot::Posting(attempt) => Some(Post {
                id: message.id.clone(),
                exception: message.is_exception(),
                attempt,
                content: room_content(message),
            }),
            _ => None,
        })
    }

    /// The receipt that has to go through the server, as the content of
    /// `org.usir.dm.ack`; `None` when none is due or another path has it.
    pub fn owed_receipt(&self) -> Option<Value> {
        let least = if self.state.server_brought {
            ServerUse::Receipts
        } else {
            ServerUse::Everything
        };
        let through_server = self.server >= least && self.channel.is_none() && !self.state.hold;
        if self.state.owes_receipt && through_server {
            self.receipt()
        } else {
            None
        }
    }

    /// The receipt for what this phone received up to now; `None` before the
    /// first message of the peer.
    fn receipt(&self) -> Option<Value> {
        let ack = self.state.received.to_ack(self.state.peer_epoch?);
        Some(ack_content(&self.chat.room_id, &ack))
    }

    /// Whether a message waits for a path: none was open, or the server
    /// dropped it before the peer got it. One that the server is about to
    /// take does not count.
    pub fn has_waiting(&self) -> bool {
        self.state.outgoing.iter().any(|message| is_waiting(message.slot))
    }

    /// Whether a message waits that only the peer can help on: the server
    /// may not have it, or dropped it.
    pub fn waits_for_peer(&self) -> bool {
        self.state.outgoing.iter().any(|message| match message.slot {
            Slot::NotReceived => true,
            Slot::Pending => !self.server.takes(message.is_exception()),
            Slot::Posting(_) | Slot::OnChannel(_) | Slot::OnServer => false,
        })
    }

    /// When [`Delivery::check_retention`] next finds something.
    pub fn next_expiry(&self) -> Option<Timestamp> {
        let on_server = self.state.outgoing.iter().filter(|m| m.slot == Slot::OnServer);
        let kept = self.config.server_retention + Duration::from_millis(1);
        on_server
            .filter_map(|m| m.posted)
            .min()
            .map(|posted| posted.saturating_add(kept))
    }

    /// The messages of this phone that the peer has not confirmed, oldest
    /// first.
    pub fn unconfirmed(&self) -> impl Iterator<Item = Unconfirmed> {
        self.state.outgoing.iter().map(|message| Unconfirmed {
            id: message.id.clone(),
            status: status_of(message),
            exception: message.exception,
        })
    }

    /// What this phone sent and received, for `Hello` and `Summary` frames.
    pub fn summary(&self) -> Summary {
        Summary {
            epoch: self.state.epoch,
            sent_max_seq: self.state.next_seq - 1,
            received: self.state.peer_epoch.map(|epoch| self.state.received.to_ack(epoch)),
        }
    }

    /// Sends a message: `content` is a Matrix message content (`msgtype` one
    /// of C4 and a `body`) of at most [`MAX_CONTENT_LEN`]. It goes out on the
    /// open channel, otherwise through the server if allowed, otherwise it
    /// waits. Fails with `USIR_CLIENT_INVALID_INPUT` for other content.
    pub fn send(
        &mut self,
        content: Map<String, Value>,
        reply_to: Option<MessageId>,
        now: Timestamp,
        rng: &dyn Rng,
    ) -> Result<(MessageId, Step)> {
        check_content(&content)?;
        check_reply_to(reply_to.as_ref())?;
        if serde_json::to_vec(&content).map_or(usize::MAX, |json| json.len()) > MAX_CONTENT_LEN {
            return Err(UsirError::invalid_input("the message is too long"));
        }
        let clock = millis(now).max(self.state.clock + 1);
        let id = MessageId::generate(timestamp(clock), rng);
        let message = Outgoing {
            id: id.clone(),
            clock,
            content,
            reply_to,
            epoch: self.state.epoch,
            seq: self.state.next_seq,
            slot: Slot::Pending,
            paths: BTreeSet::new(),
            posted: None,
            exception: None,
        };
        self.state.clock = clock;
        self.state.next_seq += 1;
        let mut step = Step::default();
        step.mutations.push(Mutation::InsertMessage(MessageRecord {
            conversation: self.chat.conversation.clone(),
            id: id.clone(),
            sender: self.chat.me.clone(),
            timestamp: timestamp(clock),
            event_id: None,
            content: room_content(&message),
        }));
        self.touched.insert(id.clone());
        self.state.outgoing.push(message);
        self.flush(&mut step, false);
        self.finish(&mut step);
        Ok((id, step))
    }

    /// A channel to the peer is up, `path` direct or relayed: send the
    /// summary, then what waits, including what the server dropped. Until the
    /// user confirms the peer's new identity a channel does not count: set
    /// one up after that.
    pub fn channel_opened(&mut self, path: Path) -> Step {
        debug_assert_ne!(path, Path::Server, "channels are direct or relayed");
        if self.state.hold {
            return Step::default();
        }
        // A channel replaces the one before it.
        self.drop_channel();
        self.state.channels += 1;
        self.channel = Some(Channel {
            id: self.state.channels,
            path,
            peer_summary: false,
        });
        let mut step = Step::default();
        step.actions.push(Action::Hello(self.summary()));
        self.flush(&mut step, true);
        self.finish(&mut step);
        step
    }

    /// The channel closed: what was on it and not confirmed goes on the next
    /// path.
    pub fn channel_closed(&mut self) -> Step {
        if self.channel.is_none() {
            return Step::default();
        }
        self.drop_channel();
        let mut step = Step::default();
        self.flush(&mut step, false);
        self.finish(&mut step);
        step
    }

    /// Forgets the open channel: what was on it waits again.
    fn drop_channel(&mut self) {
        let Some(channel) = self.channel.take() else {
            return;
        };
        for message in &mut self.state.outgoing {
            if message.slot == Slot::OnChannel(channel.id) {
                message.slot = Slot::Pending;
                self.touched.insert(message.id.clone());
            }
        }
    }

    /// What may go through the server now, by both sides' transport settings.
    /// What waited for it goes. A post that is under way when it no longer
    /// may ends as it does; report one that has not begun as failed.
    pub fn set_server_use(&mut self, server: ServerUse) -> Step {
        self.server = server;
        let mut step = Step::default();
        if self.state.owes_receipt {
            self.push_ack(&mut step);
        }
        self.flush(&mut step, false);
        self.finish(&mut step);
        step
    }

    /// Whether the user lets this one message go through the server although
    /// this side keeps its messages off it. Does nothing for one that the
    /// peer has confirmed. For a post that is under way when the user says no,
    /// see [`Delivery::set_server_use`].
    pub fn set_exception(&mut self, id: &MessageId, exception: bool) -> Step {
        let mut step = Step::default();
        if let Some(message) = self.state.outgoing.iter_mut().find(|m| m.id == *id) {
            message.exception = Some(exception);
            self.flush(&mut step, false);
            self.finish(&mut step);
        }
        step
    }

    /// Sends what waits on the best path there is. Call it after a failed
    /// post, with a back-off.
    pub fn retry(&mut self) -> Step {
        let mut step = Step::default();
        self.flush(&mut step, false);
        self.finish(&mut step);
        step
    }

    /// The peer is online, from its answer to a watch (`org.usir.p2p.online`)
    /// or other signs: what the server dropped goes again.
    pub fn peer_online(&mut self) -> Step {
        let mut step = Step::default();
        self.flush(&mut step, true);
        self.finish(&mut step);
        step
    }

    /// The post `attempt` of `id` completed; the next one follows. If the
    /// peer's summary already came on the open channel, it did not have this
    /// copy: the message goes on the channel too, as for the messages on the
    /// server when the summary came ([`Delivery::on_summary`]).
    pub fn server_sent(&mut self, id: &MessageId, attempt: u64, now: Timestamp) -> Step {
        let mut step = Step::default();
        if let Some(message) = self.state.outgoing.iter_mut().find(|m| m.id == *id)
            && message.slot == Slot::Posting(attempt)
        {
            let resend = self.channel.is_some_and(|channel| channel.peer_summary);
            message.slot = if resend { Slot::Pending } else { Slot::OnServer };
            message.posted = Some(now);
            self.touched.insert(message.id.clone());
            self.flush(&mut step, false);
        }
        self.finish(&mut step);
        step
    }

    /// The receipt `content` went to the server. What came in since still
    /// needs one.
    pub fn receipt_sent(&mut self, content: &Value) -> Step {
        if self.receipt().as_ref() == Some(content) {
            self.state.owes_receipt = false;
            self.state.server_brought = false;
        }
        let mut step = Step::default();
        self.finish(&mut step);
        step
    }

    /// The post `attempt` of `id` failed: the message waits for the next
    /// path, or goes on the channel if one is open. See [`Delivery::retry`].
    pub fn server_send_failed(&mut self, id: &MessageId, attempt: u64) -> Step {
        let mut step = Step::default();
        if let Some(message) = self.state.outgoing.iter_mut().find(|m| m.id == *id)
            && message.slot == Slot::Posting(attempt)
        {
            message.slot = Slot::Pending;
            self.touched.insert(message.id.clone());
            if self.channel.is_some() {
                self.flush(&mut step, false);
            }
        }
        self.finish(&mut step);
        step
    }

    /// Marks the messages the server dropped after its retention period as
    /// not received by the peer; they are sent again once the peer shows up.
    pub fn check_retention(&mut self, now: Timestamp) -> Step {
        let mut step = Step::default();
        let retention = self.config.server_retention;
        for message in &mut self.state.outgoing {
            if message.slot == Slot::OnServer
                && message
                    .posted
                    .is_some_and(|posted| posted.saturating_add(retention) < now)
            {
                message.slot = Slot::NotReceived;
                self.touched.insert(message.id.clone());
            }
        }
        self.finish(&mut step);
        step
    }

    /// The peer's summary, from its `Hello` or a `Summary` frame on the open
    /// channel.
    pub fn on_summary(&mut self, summary: &Summary, now: Timestamp) -> Step {
        let mut step = Step::default();
        if let Some(channel) = &mut self.channel {
            channel.peer_summary = true;
        }
        if summary.epoch <= MAX_JSON_INT && self.state.peer_epoch.is_none_or(|known| summary.epoch > known) {
            self.state.peer_epoch = Some(summary.epoch);
            self.state.received = SeqSet::default();
        }
        let epoch = self.state.epoch;
        let forgot = self.state.peer_acked > 0
            && summary.received.as_ref().is_none_or(|received| {
                received.epoch < epoch || (received.epoch == epoch && received.acked_seq < self.state.peer_acked)
            });
        if forgot {
            // The peer lost what it had confirmed, for example by restoring
            // an older backup: start over in a new epoch, so that its
            // receipts and this phone's numbers agree again.
            self.start_epoch(now, 0);
        } else {
            if let Some(received) = &summary.received {
                self.apply_ack(received, now, &mut step);
            }
            // The peer is here and has not got what is on the server: the
            // copy may be lost (a crash after the sync, a copy it cannot
            // decrypt). Send it on the channel too; the peer keeps it once.
            for message in &mut self.state.outgoing {
                if message.slot == Slot::OnServer {
                    message.slot = Slot::Pending;
                    self.touched.insert(message.id.clone());
                }
            }
        }
        self.flush(&mut step, true);
        self.finish(&mut step);
        step
    }

    /// A message of the peer arrived on `path`. The archive keeps it once,
    /// whatever the path; every copy from the peer's current device is
    /// confirmed. A copy from a device the peer has left is only kept: its
    /// numbers belong to that device.
    pub fn on_msg(&mut self, msg: IncomingMsg, path: Path, now: Timestamp) -> Step {
        let mut step = Step::default();
        let lead = u64::try_from(self.config.max_clock_lead.as_millis()).unwrap_or(u64::MAX);
        let ahead = msg.clock > millis(now).saturating_add(lead);
        if !ahead {
            self.state.clock = self.state.clock.max(msg.clock);
        }
        let current = match (&msg.device, &self.state.peer_device) {
            (Some(device), Some(peer_device)) => device == peer_device,
            _ => true,
        };
        match self.state.peer_epoch {
            _ if !current => {}
            // A copy from before the peer's current epoch: it comes again
            // in the current one.
            Some(known) if msg.epoch < known => {}
            Some(known) if msg.epoch == known => {
                self.state.received.insert(msg.seq);
            }
            _ => {
                self.state.peer_epoch = Some(msg.epoch);
                self.state.received = SeqSet::default();
                self.state.received.insert(msg.seq);
            }
        }
        let position = if ahead { millis(now) } else { msg.clock };
        let mut content = msg.content;
        content.insert(
            DM_KEY.to_owned(),
            dm_fields(&msg.id, msg.epoch, msg.seq, msg.clock, msg.reply_to.as_ref()),
        );
        step.mutations.push(Mutation::InsertMessage(MessageRecord {
            conversation: self.chat.conversation.clone(),
            id: msg.id.clone(),
            sender: self.chat.peer.clone(),
            timestamp: timestamp(position),
            event_id: msg.event_id,
            content: Value::Object(content),
        }));
        step.mutations.push(Mutation::SetRecord {
            module: RECORD_MODULE.to_owned(),
            key: Self::incoming_key(&self.chat.conversation, &msg.id, path),
            value: Some(Vec::new()),
        });
        if current {
            self.state.server_brought |= path == Path::Server;
            self.push_ack(&mut step);
            // Anything through the server shows that the peer is online.
            self.flush(&mut step, path == Path::Server);
        }
        self.finish(&mut step);
        step
    }

    /// A receipt of the peer arrived on `path`.
    pub fn on_ack(&mut self, ack: &Ack, path: Path, now: Timestamp) -> Step {
        let mut step = Step::default();
        self.apply_ack(ack, now, &mut step);
        if ack.epoch == self.state.epoch && ack_is_valid(ack) {
            // A copy on the server that the peer still lacks while it
            // confirms later ones, a while after the post, did not make it.
            let resend_after = self.config.resend_after;
            for message in &mut self.state.outgoing {
                if message.slot == Slot::OnServer
                    && message.seq < ack.max_seq
                    && message
                        .posted
                        .is_some_and(|posted| posted.saturating_add(resend_after) <= now)
                {
                    message.slot = Slot::Pending;
                    self.touched.insert(message.id.clone());
                }
            }
        }
        self.flush(&mut step, path == Path::Server);
        self.finish(&mut step);
        step
    }

    /// The peer's current device. When it changes, a new epoch starts and the
    /// messages the peer never confirmed go again, to the new device; the
    /// open channel, to the old device, counts as closed. Call it on every
    /// start and whenever the peer's device list changes.
    pub fn set_peer_device(&mut self, device: DeviceId, now: Timestamp) -> Step {
        let mut step = Step::default();
        match &self.state.peer_device {
            Some(known) if *known == device => return step,
            Some(_) => {
                self.state.peer_device = Some(device);
                self.drop_channel();
                // The new device numbers its messages afresh.
                self.state.peer_epoch = None;
                self.state.received = SeqSet::default();
                self.start_epoch(now, 0);
                self.flush(&mut step, false);
            }
            None => self.state.peer_device = Some(device),
        }
        self.finish(&mut step);
        step
    }

    /// The peer's identity changed: nothing is sent, not even receipts,
    /// until the user confirms it with [`Delivery::peer_identity_confirmed`].
    /// The open channel, to a device of the old identity, counts as closed.
    pub fn peer_identity_changed(&mut self) -> Step {
        self.drop_channel();
        self.state.hold = true;
        let mut step = Step::default();
        self.finish(&mut step);
        step
    }

    /// The user confirmed the peer's new identity: a new epoch, and sending
    /// goes on. What the server dropped waits for the peer to show up.
    pub fn peer_identity_confirmed(&mut self, now: Timestamp) -> Step {
        let mut step = Step::default();
        if self.state.hold {
            self.state.hold = false;
            self.start_epoch(now, 0);
            self.flush(&mut step, false);
            self.push_ack(&mut step);
        }
        self.finish(&mut step);
        step
    }

    /// Starts an epoch larger than every earlier one and than `at_least`,
    /// and numbers the unconfirmed messages again in it.
    fn start_epoch(&mut self, now: Timestamp, at_least: u64) {
        let epoch = (self.state.epoch + 1).max(millis(now)).max(at_least).min(MAX_JSON_INT);
        self.state.epoch = epoch;
        self.state.peer_acked = 0;
        let mut seq = 0;
        for message in &mut self.state.outgoing {
            seq += 1;
            message.epoch = epoch;
            message.seq = seq;
            if message.slot != Slot::NotReceived {
                message.slot = Slot::Pending;
            }
            self.touched.insert(message.id.clone());
        }
        self.state.next_seq = seq + 1;
    }

    fn apply_ack(&mut self, ack: &Ack, now: Timestamp, step: &mut Step) {
        if !ack_is_valid(ack) || ack.epoch < self.state.epoch {
            return;
        }
        if ack.epoch > self.state.epoch || ack.max_seq >= self.state.next_seq {
            // The peer received what this phone does not remember sending:
            // this phone lost its state. Start above anything it used.
            self.start_epoch(now, ack.epoch.saturating_add(1));
            return;
        }
        self.state.peer_acked = self.state.peer_acked.max(ack.acked_seq);
        let mut delivered = Vec::new();
        self.state.outgoing.retain(|message| {
            let covered = ack_covers(ack, message.seq);
            if covered {
                delivered.push((message.id.clone(), message.paths.clone()));
            }
            !covered
        });
        for (id, paths) in delivered {
            self.touched.remove(&id);
            step.mutations.push(status_record(
                &self.chat.conversation,
                &id,
                &OutgoingStatus {
                    state: OutgoingState::Delivered,
                    paths,
                },
            ));
        }
    }

    /// Sends what waits on the best path there is. With `resume`, also what
    /// the server dropped: the peer is online.
    fn flush(&mut self, step: &mut Step, resume: bool) {
        if self.state.hold {
            return;
        }
        let (channel, server) = (self.channel, self.server);
        let may_go = |message: &&mut Outgoing| channel.is_some() || server.takes(message.is_exception());
        if resume {
            for message in self.state.outgoing.iter_mut().filter(may_go) {
                if message.slot == Slot::NotReceived {
                    message.slot = Slot::Pending;
                    self.touched.insert(message.id.clone());
                }
            }
        }
        let posting = self.posting().is_some();
        let waiting = self.state.outgoing.iter_mut().filter(|m| m.slot == Slot::Pending);
        let mut waiting = waiting.filter(may_go);
        if let Some(channel) = channel {
            for message in waiting {
                message.slot = Slot::OnChannel(channel.id);
                message.paths.insert(channel.path);
                self.touched.insert(message.id.clone());
                step.actions.push(Action::Frame(Body::Msg(msg_frame(message))));
            }
        } else if !posting && let Some(message) = waiting.next() {
            self.state.posts += 1;
            message.slot = Slot::Posting(self.state.posts);
            message.paths.insert(Path::Server);
            self.touched.insert(message.id.clone());
            step.actions.extend(self.posting().map(Action::Post));
        }
    }

    /// Confirms what this phone received of the peer's current epoch, now or
    /// once there is a path.
    fn push_ack(&mut self, step: &mut Step) {
        let Some(epoch) = self.state.peer_epoch else {
            return;
        };
        let on_channel = self.channel.is_some();
        self.state.owes_receipt = !on_channel;
        self.state.server_brought &= !on_channel;
        if on_channel {
            let ack = self.state.received.to_ack(epoch);
            step.actions.push(Action::Frame(Body::Ack(ack)));
        }
        step.actions.extend(self.owed_receipt().map(Action::SendAck));
    }

    /// Every step ends by rewriting the status records it changed and saving
    /// the state.
    fn finish(&mut self, step: &mut Step) {
        debug_assert!(
            self.state.outgoing.iter().all(|m| m.epoch == self.state.epoch),
            "every unconfirmed message is numbered in the current epoch"
        );
        for id in std::mem::take(&mut self.touched) {
            if let Some(message) = self.state.outgoing.iter().find(|m| m.id == id) {
                step.mutations
                    .push(status_record(&self.chat.conversation, &id, &status_of(message)));
            }
        }
        step.mutations.push(Mutation::SetRecord {
            module: RECORD_MODULE.to_owned(),
            key: Self::record_key(&self.chat.conversation),
            value: Some(serde_json::to_vec(&self.state).expect("the state serializes")),
        });
    }
}

fn millis(now: Timestamp) -> u64 {
    u64::try_from(now.as_millis()).unwrap_or(0)
}

fn timestamp(millis: u64) -> Timestamp {
    Timestamp::from_millis(i64::try_from(millis).unwrap_or(i64::MAX))
}

fn is_waiting(slot: Slot) -> bool {
    matches!(slot, Slot::Pending | Slot::NotReceived)
}

fn status_of(message: &Outgoing) -> OutgoingStatus {
    let state = match message.slot {
        Slot::Pending | Slot::Posting(_) => OutgoingState::Pending,
        Slot::OnChannel(_) | Slot::OnServer => OutgoingState::Sent,
        Slot::NotReceived => OutgoingState::NotReceived,
    };
    OutgoingStatus {
        state,
        paths: message.paths.clone(),
    }
}

fn status_record(conversation: &ConversationId, id: &MessageId, status: &OutgoingStatus) -> Mutation {
    Mutation::SetRecord {
        module: RECORD_MODULE.to_owned(),
        key: Delivery::outgoing_key(conversation, id),
        value: Some(serde_json::to_vec(status).expect("the status serializes")),
    }
}

#[cfg(test)]
mod tests;
