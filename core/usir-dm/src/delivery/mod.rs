// SPDX-License-Identifier: AGPL-3.0-only

//! The delivery protocol of direct chats (C5): one message ID on the three
//! paths, sequence numbers per epoch, a hybrid logical clock for the order,
//! receipts, resending what the peer never confirmed, and taking messages
//! back.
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
//! - A channel can be dead long before anybody notices. When the peer confirms
//!   nothing on it for a while ([`Delivery::channel_silent`]), what is on it
//!   and what follows goes through the server as well, as far as that may have
//!   it, until the next receipt on the channel. Files do not go there for
//!   that, so that a message with some goes only if they are there already.
//! - The server gets one message at a time, and the next one once it took
//!   this one: the room has them in their order, and those that still wait
//!   can go on a channel that opens, unseen by the server.
//! - A message has its number in the epoch from the moment that a path gets
//!   it. One that only waited on this phone up to now can go away without a
//!   trace: a number that never left goes to the next message.
//! - The user takes any other message back with a recall. It has a number of
//!   its own, and is confirmed, sent again and numbered anew like a message:
//!   on the channel, otherwise as an encrypted to-device message, which has
//!   no content, so that the transport settings do not keep it. The copies
//!   on the server are deleted besides ([`Delivery::owed_redaction`]), but
//!   the peer goes by the recall alone: a server could make up a deletion.
//! - The files of a message go beside it over a channel, when the peer asks
//!   for them. A channel takes a message with files once both sides said how
//!   large those may be ([`Delivery::set_file_limit`]). The peer has the
//!   message at once and shows it, but confirms it only when it has the files
//!   too, or does without them ([`Delivery::on_files`]). So the message goes
//!   again on the next channel when this one breaks, and the peer goes on with
//!   the files from where they were.
//! - The server gets the files first ([`Delivery::to_upload`]), and then the
//!   message, which says where they are ([`Delivery::uploaded`]). The messages
//!   behind it do not wait for that. The peer confirms it at once: it gets the
//!   files from there when it wants them. The files go with that copy, and the
//!   next one needs them there once more. So while there is one that can still
//!   come across, the message does not go to the server again when a channel
//!   breaks.
//! - Receipts go back on the channel when it is open, otherwise as an
//!   encrypted to-device message once the server may be used, otherwise with
//!   the summary of the next channel. What came through the server gets its
//!   receipt there even when a side keeps its messages off it: without one
//!   the sender would take the message for one that the server dropped. It
//!   gets it there beside an open channel too, which the sender may not see,
//!   or not trust, any more.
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
//!   epoch above. What the peer never confirmed gets new sequence numbers in
//!   the new epoch and is sent once more, with the same IDs and clocks.
//! - What the two wrote before the chat came to this phone is in the archive,
//!   marked, as far as the server still has it and it opens. It counts for
//!   nothing in the protocol: no receipt names it, and nothing of it is sent
//!   ([`Delivery::on_past`]).

mod backup;
mod outgoing;
mod past;
mod seqs;
mod timeline;
mod wire;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use usir_types::archive::{MessageRecord, Mutation, RecalledBy};
use usir_types::{
    ConversationId, DeviceId, EventId, MessageId, Moment, Result, Rng, RoomId, Timestamp, UserId, UsirError,
};

pub(crate) use backup::{Found, Saved};
pub use seqs::{MAX_GAPS, SeqSet, ack_covers, ack_is_valid};
pub(crate) use wire::is_uuid_v7;
pub use wire::{IncomingMsg, IncomingRecall, ack_content, ack_from_content, is_copy};

use crate::events::Note;
use crate::frame::{Ack, Body, Summary};
use outgoing::{Message, Numbers, Outgoing, Slot, What, largest_file, note_copy};
use timeline::Ends;
use wire::{MAX_JSON_INT, Numbered, check_content, check_reply_to, dm_fields, split_fields, with_fields};

/// The module name of the archive records of direct chats.
pub const RECORD_MODULE: &str = "dm";

/// How the keys of [`Delivery::record_key`] begin.
pub(crate) const DELIVERY_PREFIX: &str = "delivery/";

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
    /// message is ordered by when it came instead: 5 minutes.
    pub max_clock_lead: Duration,
    /// How far ahead of the server's the clock of this phone may be before
    /// messages bear the time of the server instead: 1 minute. The clocks of
    /// two phones that keep to it do not differ by [`Self::max_clock_lead`].
    pub max_own_lead: Duration,
    /// How long the server keeps a message the peer has not fetched, by its
    /// own clock, from `server_info` (`retention.dm_days`): 3 days.
    pub server_retention: Duration,
    /// How long after its post a message on the server may be missing from
    /// a receipt that confirms later ones before it is sent again: 1 minute.
    pub resend_after: Duration,
}

impl Default for DeliveryConfig {
    fn default() -> Self {
        Self {
            max_clock_lead: Duration::from_secs(5 * 60),
            max_own_lead: Duration::from_secs(60),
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
    /// That the user took a message back: a message without content for the
    /// peer's phone, which the user asks for whatever stands between the two.
    Recalls,
    /// That, and the receipt for what came through it. The peer keeps its
    /// messages off the server, and this side cannot make an exception from
    /// that.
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

    /// The path with this name.
    pub fn named(name: &str) -> Option<Self> {
        let paths = [Self::Direct, Self::Relayed, Self::Server];
        paths.into_iter().find(|path| path.as_str() == name)
    }
}

/// What became of one of this phone's messages, for the delivery marker:
/// the archive record [`Delivery::outgoing_key`], as JSON. For one that the
/// user took back it stays as it was then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutgoingStatus {
    /// Where it is.
    pub state: OutgoingState,
    /// Every path it may have taken, in order of exposure: the marker shows
    /// the last one. The server counts from the moment that a post begins,
    /// unless it failed before anything left this phone.
    pub paths: BTreeSet<Path>,
    /// The latest copies of it on the server that this phone knows of, to
    /// delete them if the user takes the message back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<EventId>,
}

/// Where one of this phone's messages is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutgoingState {
    /// Waiting for a path: no channel, and the server may not be used or has
    /// not taken it yet.
    Pending,
    /// It came with a backup file and waits for the user, who says whether it
    /// goes ([`Delivery::let_go`]).
    FromBackup,
    /// On the open channel, and the peer does not have all of its files yet.
    Transferring,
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
    /// How large its largest file is, in bytes, if it has any.
    pub largest_file: Option<u64>,
    /// It has files, and the server needs them before the message can go
    /// there ([`Delivery::to_upload`]).
    pub needs_upload: bool,
}

/// A message on its way to the server.
#[derive(Clone, Debug, PartialEq)]
pub struct Post {
    /// The message.
    pub id: MessageId,
    /// Names this post in the reports.
    pub attempt: u64,
    /// The decrypted content of the room event `org.usir.dm.msg`.
    pub content: Value,
}

/// A recall on its way to the peer's phone through the server.
#[derive(Clone, Debug, PartialEq)]
pub struct RecallPost {
    /// Names this one in the reports; no post has the same.
    pub attempt: u64,
    /// The decrypted content of the to-device message `org.usir.dm.recall`.
    pub content: Value,
}

/// What a chat that ends on this phone still owes the others for the messages
/// that the user took back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unfinished {
    /// What the peer's phone still has to hear: the contents of to-device
    /// messages `org.usir.dm.recall`.
    pub recalls: Vec<Value>,
    /// The copies on the server that are still to be deleted.
    pub redactions: Vec<EventId>,
}

/// What a [`Step`] asks the caller to do, after committing its mutations.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Send this frame on the open channel.
    Frame(Body),
    /// Send `Hello` on the new channel with this summary, filling in the
    /// session, the transport settings and the relay limit.
    Hello(Summary),
    /// Post this message to the direct-chat room: report first that it
    /// begins ([`Delivery::post_begins`]), then the outcome with
    /// [`Delivery::server_sent`] or [`Delivery::post_failed`]. There is one
    /// at a time, which [`Delivery::posting`] gives as well.
    Post(Post),
    /// Send this recall to the peer's device: the same, but it ends with
    /// [`Delivery::recall_sent`], and [`Delivery::recalling`] gives it as
    /// well.
    SendRecall(RecallPost),
    /// Send this receipt to the peer's device as the encrypted to-device
    /// message `org.usir.dm.ack`, then report it with
    /// [`Delivery::receipt_sent`]. Until then [`Delivery::owed_receipt`]
    /// gives it as well.
    SendAck(Value),
    /// The peer has everything of this message that has files. Nothing here
    /// has to keep them for it any more.
    FilesArrived(MessageId),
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

impl DeliveryConfig {
    /// The time that a message written `now` bears: the one of the phone,
    /// unless that is ahead of the server's.
    ///
    /// When it is too early, the message still comes behind all that its
    /// phone knows of. When it is too late, though, the answers come before
    /// the message, and so does whatever the peer writes until that time.
    pub fn time(&self, now: Moment) -> Timestamp {
        let is_ahead = |server: &Timestamp| now.phone > server.saturating_add(self.max_own_lead);
        now.server.filter(is_ahead).unwrap_or(now.phone)
    }
}

/// The persisted state of one direct chat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct State {
    /// The device that wrote this state; another one loading it means a
    /// restore.
    device: DeviceId,
    /// This phone's current epoch and the sequence numbers in it.
    epoch: u64,
    numbers: Numbers,
    /// The hybrid logical clock: the last clock sent or merged.
    clock: u64,
    /// The earliest place in the timeline that a message can have: right
    /// behind the note that started the chat.
    #[serde(default)]
    earliest: u64,
    /// The lines before and behind the messages.
    #[serde(default)]
    ends: Ends,
    /// Sending stopped until the user confirms the peer's new identity.
    hold: bool,
    /// The highest cumulative receipt of the peer for the current epoch.
    peer_acked: u64,
    /// The peer's device, and its latest epoch with what this phone
    /// received of it.
    peer_device: Option<DeviceId>,
    peer_epoch: Option<u64>,
    received: SeqSet,
    /// The messages of that epoch that are here but for their files, and
    /// their numbers, which are not in `received` yet.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    coming: BTreeMap<MessageId, u64>,
    /// The peer does not have the receipt for all of that yet.
    #[serde(default)]
    owes_receipt: bool,
    /// Some of what it is for came through the server.
    #[serde(default)]
    server_brought: bool,
    /// The messages and recalls of this phone that the peer has not
    /// confirmed, in the order that they go.
    outgoing: Vec<Outgoing>,
    /// The copies on the server of messages that the user took back.
    redactions: Vec<EventId>,
    /// Counters that name channels and posts; kept across restarts, so that
    /// nothing from an earlier run is taken for the current channel or post.
    channels: u64,
    posts: u64,
    /// A backup that was written at this clock added something, and nobody has
    /// compared that with the messages in the archive yet
    /// ([`Delivery::compare`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from_backup: Option<u64>,
}

impl State {
    /// Nothing sent or received yet.
    fn new(device: DeviceId, epoch: u64) -> Self {
        Self {
            device,
            epoch,
            numbers: Numbers::default(),
            clock: 0,
            earliest: 0,
            ends: Ends::default(),
            hold: false,
            peer_acked: 0,
            peer_device: None,
            peer_epoch: None,
            received: SeqSet::default(),
            coming: BTreeMap::new(),
            owes_receipt: false,
            server_brought: false,
            outgoing: Vec::new(),
            redactions: Vec::new(),
            channels: 0,
            posts: 0,
            from_backup: None,
        }
    }
}

/// The open channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Channel {
    id: u64,
    path: Path,
    /// The peer's summary arrived on it: a post that lands on the server
    /// after that is not in the summary.
    peer_summary: bool,
    /// How large the files of a message on it may be; `None` before this
    /// phone knows.
    file_limit: Option<u64>,
    /// The peer has confirmed nothing on it for a while.
    is_silent: bool,
    /// Something of the peer came through the server since it opened, and the
    /// peer may not have the receipt there.
    is_bypassed: bool,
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
        let state = State::new(chat.device.clone(), millis(now));
        Self::with_state(chat, config, state)
    }

    /// The state saved in the archive record [`Delivery::record_key`], after
    /// a restart or a restore. No channel is open; what was on a channel or
    /// being posted waits again. State written by another device was
    /// restored: a new epoch starts. Commit the step before sending anything.
    pub fn load(chat: Chat, config: DeliveryConfig, record: &[u8], now: Timestamp) -> Result<(Self, Step)> {
        let mut state: State = serde_json::from_slice(record)
            .map_err(|err| UsirError::internal(format!("direct-chat delivery state does not parse: {err}")))?;
        let restored = state.device != chat.device;
        let mut touched = BTreeSet::new();
        for entry in &mut state.outgoing {
            if matches!(entry.slot, Slot::Posting { .. } | Slot::OnChannel(_)) {
                entry.wait_again();
                touched.insert(entry.id.clone());
            }
            if let Some(message) = entry.message_mut() {
                message.had_elsewhere |= restored;
            }
        }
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
        format!("{DELIVERY_PREFIX}{conversation}")
    }

    /// The chat whose state is under `key`, when that is a
    /// [`Self::record_key`].
    pub(crate) fn chat_of(key: &str) -> Option<ConversationId> {
        key.strip_prefix(DELIVERY_PREFIX).map(ConversationId::new)
    }

    /// The prefix of the records [`Delivery::outgoing_key`] of a chat.
    pub fn outgoing_prefix(conversation: &ConversationId) -> String {
        format!("out/{conversation}/")
    }

    /// The key of the record with the [`OutgoingStatus`] of one of this
    /// phone's messages.
    pub fn outgoing_key(conversation: &ConversationId, id: &MessageId) -> String {
        format!("{}{id}", Self::outgoing_prefix(conversation))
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

    /// The message that the record `key` is about, when it is one of
    /// [`Self::outgoing_key`] or [`Self::incoming_key`].
    pub fn message_of(key: &str) -> Option<(ConversationId, MessageId)> {
        let message = match key.strip_prefix("in/") {
            Some(incoming) => incoming.rsplit_once('/')?.0,
            None => key.strip_prefix("out/")?,
        };
        let (conversation, id) = message.rsplit_once('/')?;
        Some((ConversationId::new(conversation), MessageId::new(id)))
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

    /// How large files the open channel takes ([`Delivery::set_file_limit`]).
    pub fn file_limit(&self) -> Option<u64> {
        self.channel?.file_limit
    }

    /// The messages of the peer that are here but for their files.
    pub fn coming(&self) -> impl Iterator<Item = &MessageId> {
        self.state.coming.keys()
    }

    /// What may go through the server ([`Delivery::set_server_use`]).
    pub fn server_use(&self) -> ServerUse {
        self.server
    }

    /// The peer's current device ([`Delivery::set_peer_device`]).
    pub fn peer_device(&self) -> Option<&DeviceId> {
        self.state.peer_device.as_ref()
    }

    /// The first place that a message can have, right behind the note of the
    /// request.
    pub(crate) fn earliest(&self) -> Timestamp {
        timestamp(self.state.earliest)
    }

    /// The message that the server is to take now and has not taken yet; the
    /// others wait for it.
    pub fn posting(&self) -> Option<Post> {
        self.posts().find_map(|action| match action {
            Action::Post(post) => Some(post),
            _ => None,
        })
    }

    /// The same for the recalls, which do not wait for the messages.
    pub fn recalling(&self) -> Option<RecallPost> {
        self.posts().find_map(|action| match action {
            Action::SendRecall(post) => Some(post),
            _ => None,
        })
    }

    fn posts(&self) -> impl Iterator<Item = Action> {
        let entries = self.state.outgoing.iter();
        entries
            .filter(|entry| attempt_of(entry).is_some())
            .filter_map(|entry| self.action(entry))
    }

    /// What takes `entry` where it is on its way to; `None` when it is not.
    fn action(&self, entry: &Outgoing) -> Option<Action> {
        let numbered = Numbered {
            id: &entry.id,
            epoch: self.state.epoch,
            seq: entry.seq?,
            clock: entry.clock,
        };
        Some(match (&entry.what, attempt_of(entry)) {
            (What::Message(message), Some(attempt)) => Action::Post(Post {
                id: entry.id.clone(),
                attempt,
                content: numbered.room_content(message),
            }),
            (What::Message(message), None) => Action::Frame(Body::Msg(numbered.msg_frame(message))),
            (What::Recall { message_seq }, Some(attempt)) => Action::SendRecall(RecallPost {
                attempt,
                content: numbered.recall_content(&self.chat.room_id, *message_seq),
            }),
            (What::Recall { message_seq }, None) => Action::Frame(Body::Recall(numbered.recall_frame(*message_seq))),
        })
    }

    /// The messages whose files the server is to have next, when it may be
    /// used for as much as `server`: none that a channel takes, or may take,
    /// unless it goes there beside that ([`Delivery::go_beside`]). Report each
    /// with [`Delivery::uploaded`].
    pub fn to_upload(&self, server: ServerUse) -> impl Iterator<Item = &MessageId> {
        let channel = self.channel;
        let may_go_on = move |entry: &Outgoing| {
            let is_enough = |channel: Channel| entry.may_go_on(&channel) && !entry.is_beside();
            channel.is_some_and(is_enough)
        };
        let begin = self.without_upload(server).filter(move |entry| !may_go_on(entry));
        begin.map(|entry| &entry.id)
    }

    /// Whether this is a message with files that the peer has not confirmed.
    pub fn has_files(&self, id: &MessageId) -> bool {
        let mut entries = self.state.outgoing.iter();
        entries.any(|entry| entry.id == *id && entry.has_files())
    }

    /// Whether the files of a message, which are on their way to the server
    /// since [`Delivery::to_upload`], still have to go there. They go on for
    /// as long as nobody knows whether the channel takes them.
    pub fn is_to_upload(&self, id: &MessageId, server: ServerUse) -> bool {
        self.without_upload(server).any(|entry| entry.id == *id)
    }

    /// The messages that are to go to the server, and that it can only have
    /// after their files.
    fn without_upload(&self, server: ServerUse) -> impl Iterator<Item = &Outgoing> {
        let hold = self.state.hold;
        let waits = move |entry: &&Outgoing| entry.is_for_post() && entry.is_for(server) && !entry.is_ready() && !hold;
        self.state.outgoing.iter().filter(waits)
    }

    /// The files of a message take long on the open channel. Until `beside` is
    /// false again, or the channel closes, the server gets them too, if it may
    /// have them, and then the message: the peer has the files from there when
    /// that is quicker. Once they are there the message follows in any case.
    /// Does nothing for a message that is not on the channel alone.
    pub fn go_beside(&mut self, id: &MessageId, beside: bool) -> Step {
        let mut step = Step::default();
        let is_alone = |entry: &Outgoing| matches!(entry.slot, Slot::OnChannel(_)) && entry.posted.is_none();
        let mut entries = self.state.outgoing.iter_mut();
        let entry = entries.find(|entry| entry.id == *id && entry.has_files() && is_alone(entry));
        if let Some(message) = entry.and_then(Outgoing::message_mut) {
            message.is_beside = beside || message.is_beside && message.is_uploaded;
            self.flush(&mut step, false);
            self.finish(&mut step);
        }
        step
    }

    /// The server is no help with what the open channel takes: no more of it
    /// goes there beside that ([`Delivery::go_beside`]).
    pub fn stay_on_channel(&mut self) -> Step {
        let mut step = Step::default();
        for message in self.state.outgoing.iter_mut().filter_map(Outgoing::message_mut) {
            message.is_beside &= message.is_uploaded;
        }
        self.flush(&mut step, false);
        self.finish(&mut step);
        step
    }

    /// The server has the files of a message for its next copy there, and
    /// deletes them if that takes too long ([`Delivery::not_uploaded`]).
    /// `content` is that of the message in the archive, with where they are.
    /// The archive itself gets it with [`Delivery::post_begins`]: from then on
    /// somebody may see them.
    pub fn uploaded(&mut self, id: &MessageId, content: &Value) -> Step {
        let mut step = Step::default();
        let mut entries = self.state.outgoing.iter_mut();
        let entry = entries.find(|entry| entry.id == *id);
        if let Some(message) = entry.and_then(Outgoing::message_mut)
            && let Some((_, _, said)) = split_fields(content)
        {
            (message.content, message.is_uploaded) = (said, true);
            self.flush(&mut step, false);
            self.finish(&mut step);
        }
        step
    }

    /// The server does not have the files of a message any more that has not
    /// gone there since [`Delivery::uploaded`]: they have to go there again.
    pub fn not_uploaded(&mut self, id: &MessageId) -> Step {
        let mut step = Step::default();
        let mut entries = self.state.outgoing.iter_mut();
        if let Some(message) = entries.find(|e| e.id == *id).and_then(Outgoing::message_mut) {
            message.is_uploaded = false;
            self.flush(&mut step, false);
            self.finish(&mut step);
        }
        step
    }

    /// Whether the post `attempt`, of a message or a recall, is under way:
    /// since [`Delivery::post_begins`] and until its report.
    pub fn has_begun(&self, attempt: u64) -> bool {
        let slot = Slot::Posting { attempt, begun: true };
        self.state.outgoing.iter().any(|entry| entry.slot == slot)
    }

    /// A copy on the server that is to be deleted, of a message that the user
    /// took back. Report that it is gone with [`Delivery::redacted`]; the
    /// next one follows.
    pub fn owed_redaction(&self) -> Option<&EventId> {
        self.state.redactions.first()
    }

    /// Whether a recall waits to go to the peer's phone.
    pub fn owes_recall(&self) -> bool {
        self.state.outgoing.iter().any(Outgoing::is_untold)
    }

    /// The recalls that wait do not go any more before the peer shows up, as
    /// if the server had dropped them: it has no phone that takes one, and
    /// this phone is not to try again and again.
    pub fn give_up_recalls(&mut self) -> Step {
        for entry in self.state.outgoing.iter_mut().filter(|entry| entry.is_untold()) {
            entry.slot = Slot::NotReceived;
        }
        let mut step = Step::default();
        self.finish(&mut step);
        step
    }

    /// Those go now after all.
    pub fn take_up_recalls(&mut self) -> Step {
        let given_up = |entry: &&mut Outgoing| entry.message().is_none() && entry.slot == Slot::NotReceived;
        for entry in self.state.outgoing.iter_mut().filter(given_up) {
            entry.slot = Slot::Pending;
        }
        let mut step = Step::default();
        self.flush(&mut step, false);
        self.finish(&mut step);
        step
    }

    /// The chat ends on this phone, and its channel with it: nobody will say
    /// whether a recall that went over that arrived.
    pub fn end(mut self) -> Unfinished {
        self.drop_channel();
        let mut recalls = Vec::new();
        for entry in self.state.outgoing.iter().filter(|entry| entry.is_untold()) {
            let numbered = Numbered {
                id: &entry.id,
                epoch: self.state.epoch,
                seq: entry.seq.unwrap_or_else(|| self.state.numbers.take()),
                clock: entry.clock,
            };
            if let What::Recall { message_seq } = entry.what {
                recalls.push(numbered.recall_content(&self.chat.room_id, message_seq));
            }
        }
        Unfinished {
            recalls,
            redactions: self.state.redactions,
        }
    }

    /// The receipt that has to go through the server, as the content of
    /// `org.usir.dm.ack`; `None` when none is due or another path has it.
    pub fn owed_receipt(&self) -> Option<Value> {
        let least = if self.state.server_brought {
            ServerUse::Receipts
        } else {
            ServerUse::Everything
        };
        let no_channel_does = self.channel.is_none_or(|channel| channel.is_bypassed);
        let through_server = self.server >= least && no_channel_does && !self.state.hold;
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
        self.messages().any(|(entry, _)| entry.is_waiting())
    }

    /// Whether a message waits that only the peer can help on: the server
    /// may not have it, or dropped it. With a channel the peer is there.
    pub fn waits_for_peer(&self) -> bool {
        let waits = |entry: &Outgoing| match entry.slot {
            Slot::NotReceived => true,
            Slot::Pending => !entry.is_for(self.server),
            Slot::Posting { .. } | Slot::OnChannel(_) | Slot::OnServer | Slot::FromBackup => false,
        };
        self.channel.is_none() && self.messages().any(|(entry, _)| waits(entry))
    }

    /// When [`Delivery::check_retention`] next finds something, by the clock
    /// of the server.
    pub fn next_expiry(&self) -> Option<Timestamp> {
        let on_server = self.state.outgoing.iter().filter(|e| e.slot == Slot::OnServer);
        let kept = self.config.server_retention + Duration::from_millis(1);
        on_server
            .filter_map(|entry| entry.posted)
            .min()
            .map(|posted| posted.saturating_add(kept))
    }

    /// The messages of this phone that the peer has not confirmed, oldest
    /// first.
    pub fn unconfirmed(&self) -> impl Iterator<Item = Unconfirmed> {
        self.messages().filter_map(|(entry, message)| {
            Some(Unconfirmed {
                id: entry.id.clone(),
                status: entry.status()?,
                exception: message.exception,
                largest_file: message.largest_file,
                needs_upload: !entry.is_ready(),
            })
        })
    }

    fn messages(&self) -> impl Iterator<Item = (&Outgoing, &Message)> {
        let entries = self.state.outgoing.iter();
        entries.filter_map(|entry| Some((entry, entry.message()?)))
    }

    /// The messages that the user took back without the peer having confirmed
    /// that yet.
    pub fn unconfirmed_recalls(&self) -> impl Iterator<Item = &MessageId> {
        let recalls = self.state.outgoing.iter().filter(|entry| entry.message().is_none());
        recalls.map(|entry| &entry.id)
    }

    /// What this phone sent and received, for `Hello` and `Summary` frames.
    pub fn summary(&self) -> Summary {
        Summary {
            epoch: self.state.epoch,
            sent_max_seq: self.state.numbers.last(),
            received: self.state.peer_epoch.map(|epoch| self.state.received.to_ack(epoch)),
        }
    }

    /// The note of the request that started the chat is its first message, on
    /// both phones with the same ID and clock. `own` when this account sent
    /// the request. The peer has it, as the chat started, so nothing goes
    /// out. `at` is when this phone sent or got the request.
    pub fn begin(&mut self, note: &Note, own: bool, at: Timestamp) -> Step {
        let mut step = Step::default();
        let clock = millis(note.clock);
        let mut content = Map::new();
        content.insert("msgtype".to_owned(), "m.text".into());
        content.insert("body".to_owned(), note.text.clone().into());
        let place = self.place(clock, at.into());
        self.state.earliest = millis(place) + 1;
        let sender = if own { &self.chat.me } else { &self.chat.peer };
        let message = MessageRecord {
            conversation: self.chat.conversation.clone(),
            id: note.id.clone(),
            sender: sender.clone(),
            timestamp: place,
            event_id: None,
            content: with_fields(content, dm_fields(&note.id, clock, None)),
        };
        step.mutations.push(Mutation::InsertMessage(message));
        step.mutations.push(if own {
            let status = OutgoingStatus {
                state: OutgoingState::Delivered,
                paths: BTreeSet::from([Path::Server]),
                events: Vec::new(),
            };
            self.set_status(&note.id, Some(&status))
        } else {
            self.came_on(&note.id, Path::Server)
        });
        self.finish(&mut step);
        step
    }

    /// Sends a message: `content` is a Matrix message content (`msgtype` one
    /// of C4 and a `body`) of at most [`MAX_CONTENT_LEN`]. It goes out on the
    /// open channel, otherwise through the server if allowed, otherwise it
    /// waits. Fails with `USIR_CLIENT_INVALID_INPUT` for other content.
    pub fn send(
        &mut self,
        content: Map<String, Value>,
        reply_to: Option<MessageId>,
        now: impl Into<Moment>,
        rng: &dyn Rng,
    ) -> Result<(MessageId, Step)> {
        check_content(&content)?;
        check_reply_to(reply_to.as_ref())?;
        if serde_json::to_vec(&content).map_or(usize::MAX, |json| json.len()) > MAX_CONTENT_LEN {
            return Err(UsirError::invalid_input("the message is too long"));
        }
        let clock = self.tick(now.into());
        let id = MessageId::generate(timestamp(clock), rng);
        let mut step = Step::default();
        let record = MessageRecord {
            conversation: self.chat.conversation.clone(),
            id: id.clone(),
            sender: self.chat.me.clone(),
            timestamp: timestamp(clock),
            event_id: None,
            content: with_fields(content.clone(), dm_fields(&id, clock, reply_to.as_ref())),
        };
        let largest_file = largest_file(&record.content);
        step.mutations.push(Mutation::InsertMessage(record));
        self.touched.insert(id.clone());
        self.state.outgoing.push(Outgoing {
            id: id.clone(),
            clock,
            seq: None,
            slot: Slot::Pending,
            posted: None,
            what: What::Message(Message {
                content,
                reply_to,
                exception: None,
                paths: BTreeSet::new(),
                events: Vec::new(),
                had_elsewhere: false,
                largest_file,
                is_uploaded: false,
                is_beside: false,
            }),
        });
        self.flush(&mut step, false);
        self.finish(&mut step);
        Ok((id, step))
    }

    /// The user takes back a message of this phone. `record` is what the
    /// archive has of it, and `status` its record [`Delivery::outgoing_key`].
    ///
    /// One that never left this phone goes away without a trace. Of any other
    /// the archive keeps only that it was taken back; the peer gets the
    /// recall, and the copies on the server are to be deleted. Does nothing
    /// for one that was taken back before, and for one of the peer.
    pub fn recall(&mut self, record: &MessageRecord, status: Option<OutgoingStatus>) -> Step {
        let mut step = Step::default();
        if record.sender != self.chat.me || record.recalled_by().is_some() {
            return step;
        }
        let place = self.state.outgoing.iter().position(|entry| entry.id == record.id);
        if let Some(place) = place.filter(|place| !self.state.outgoing[*place].may_have_left()) {
            let Outgoing { id, seq, .. } = self.state.outgoing.remove(place);
            if let Some(seq) = seq {
                self.state.numbers.give_back(seq);
            }
            let conversation = self.chat.conversation.clone();
            step.mutations.push(self.set_status(&id, None));
            step.mutations.push(Mutation::DeleteMessage { conversation, id });
        } else {
            let status = match place {
                Some(place) => self.state.outgoing[place].take_back().or(status),
                None => {
                    self.state.outgoing.push(Outgoing {
                        id: record.id.clone(),
                        clock: millis(record.timestamp),
                        seq: None,
                        slot: Slot::Pending,
                        posted: None,
                        what: What::Recall { message_seq: None },
                    });
                    status
                }
            };
            let mut recalled = record.clone();
            recalled.recall(RecalledBy::Sender);
            step.mutations.push(Mutation::PutMessage(recalled));
            self.note_taken_back(&record.id, status, &mut step);
        }
        self.flush(&mut step, false);
        self.finish(&mut step);
        step
    }

    /// The user took the message `id` back, of which `status` was the record:
    /// its copies on the server are to be deleted.
    fn note_taken_back(&mut self, id: &MessageId, status: Option<OutgoingStatus>, step: &mut Step) {
        if let Some(mut status) = status {
            self.state.redactions.append(&mut status.events);
            step.mutations.push(self.set_status(id, Some(&status)));
        }
    }

    /// The server has the copy `event` of a message of this phone: a post
    /// went through that [`Delivery::posting`] does not give any more, or a
    /// sync brought the copy. This phone may not have heard of it before,
    /// because an answer got lost. `record` and `status` are the same as for
    /// [`Delivery::recall`].
    pub fn on_copy(&mut self, record: &MessageRecord, status: Option<OutgoingStatus>, event: &EventId) -> Step {
        let mut step = Step::default();
        let mut entries = self.state.outgoing.iter_mut();
        let entry = entries.find(|entry| entry.id == record.id);
        if record.recalled_by().is_some() {
            if self.state.redactions.contains(event) {
                return step;
            }
            self.state.redactions.push(event.clone());
        } else if let Some(entry) = entry.filter(|entry| entry.message().is_some()) {
            let noted = |message: &mut Message| note_copy(&mut message.paths, &mut message.events, event);
            if !entry.message_mut().is_some_and(noted) && entry.slot != Slot::FromBackup {
                return step;
            }
            self.touched.insert(record.id.clone());
            // The peer gets it anyway.
            self.let_out(&record.id, &mut step);
        } else if let Some(mut status) = status {
            if note_copy(&mut status.paths, &mut status.events, event) {
                step.mutations.push(self.set_status(&record.id, Some(&status)));
            }
            return step;
        }
        self.finish(&mut step);
        step
    }

    /// A sync brought a message of this account, which the server has since
    /// `at`. When it is what this phone posts now, or did without hearing
    /// what became of that, this is the answer: the message does not go there
    /// again, and its files go with this copy. Any other copy is one for
    /// [`Delivery::on_copy`].
    pub fn on_own_msg(&mut self, msg: &IncomingMsg, at: Timestamp) -> Step {
        let mut step = Step::default();
        let is_current = msg.epoch == self.state.epoch;
        let mut entries = self.state.outgoing.iter_mut();
        let entry = entries.find(|entry| is_current && entry.id == msg.id && entry.seq == Some(msg.seq));
        let (Some(entry), Some(event)) = (entry, &msg.event_id) else {
            return step;
        };
        let mut message = entry.message_mut();
        // The server has let go of the files of one that says something else.
        let Some(message) = message.as_mut().filter(|message| message.content == msg.content) else {
            return step;
        };
        if !note_copy(&mut message.paths, &mut message.events, event) {
            return step;
        }
        (message.is_uploaded, message.is_beside) = (false, false);
        self.touched.insert(msg.id.clone());
        match entry.slot {
            Slot::Pending | Slot::Posting { .. } => self.has_taken(&msg.id, at, &mut step),
            Slot::OnChannel(_) => entry.posted = Some(at),
            Slot::OnServer | Slot::NotReceived | Slot::FromBackup => {}
        }
        self.finish(&mut step);
        step
    }

    /// The copy `event` is not on the server any more.
    pub fn redacted(&mut self, event: &EventId) -> Step {
        let mut step = Step::default();
        self.state.redactions.retain(|owed| owed != event);
        self.finish(&mut step);
        step
    }

    /// A channel to the peer is up, `path` direct or relayed: send the
    /// summary, then what waits, including what the server dropped, but for
    /// the messages with files ([`Delivery::set_file_limit`]). Until the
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
            file_limit: None,
            is_silent: false,
            is_bypassed: false,
        });
        let mut step = Step::default();
        step.actions.push(Action::Hello(self.summary()));
        self.flush(&mut step, true);
        self.finish(&mut step);
        step
    }

    /// The open channel takes messages whose files have at most `limit` bytes
    /// each. Until this phone knows that, messages with files wait, and
    /// larger ones wait for another channel. Does nothing without a channel.
    pub fn set_file_limit(&mut self, limit: u64) -> Step {
        let mut step = Step::default();
        if let Some(channel) = &mut self.channel {
            channel.file_limit = Some(limit);
            self.bring_along();
            self.flush(&mut step, true);
            self.finish(&mut step);
        }
        step
    }

    /// Whether something on the open channel waits for the receipt of the peer
    /// that the server could have as well. Report it with
    /// [`Delivery::channel_silent`] when that takes too long.
    pub fn awaits_receipt(&self) -> bool {
        let trusted = self.channel.is_some_and(|channel| !channel.is_silent);
        let waits = |entry: &Outgoing| {
            matches!(entry.slot, Slot::OnChannel(_)) && !entry.has_files() && entry.is_for(self.server)
        };
        trusted && self.state.outgoing.iter().any(waits)
    }

    /// The peer has confirmed nothing on the open channel for a while. Until it
    /// does, nobody knows whether anything gets through there, so that what the
    /// server may have goes both ways, and has its files there if it has any.
    pub fn channel_silent(&mut self) -> Step {
        let mut step = Step::default();
        if let Some(channel) = &mut self.channel {
            channel.is_silent = true;
            self.flush(&mut step, false);
            self.finish(&mut step);
        }
        step
    }

    /// The peer confirmed something on the open channel.
    fn hears_on_channel(&mut self) {
        if let Some(channel) = &mut self.channel {
            channel.is_silent = false;
        }
    }

    /// The channel closed: what was on it and not confirmed goes on the next
    /// path, but for the messages with files that the server has all the same.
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
        for entry in &mut self.state.outgoing {
            if entry.slot == Slot::OnChannel(channel.id) {
                entry.wait_again();
                self.touched.insert(entry.id.clone());
            } else if entry.is_beside() {
                entry
                    .message_mut()
                    .into_iter()
                    .for_each(|message| message.is_beside = false);
                self.touched.insert(entry.id.clone());
            }
        }
    }

    /// What may go through the server now, by both sides' transport settings.
    /// What waited for it goes. A post that is under way when it no longer
    /// may ends as it does; one that has not begun does not begin.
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
    /// peer has confirmed or the user took back. For a post that is under way
    /// when the user says no, see [`Delivery::set_server_use`].
    pub fn set_exception(&mut self, id: &MessageId, exception: bool) -> Step {
        let mut step = Step::default();
        let mut entries = self.state.outgoing.iter_mut();
        if let Some(message) = entries.find(|e| e.id == *id).and_then(Outgoing::message_mut) {
            message.exception = Some(exception);
            self.flush(&mut step, false);
            self.finish(&mut step);
        }
        step
    }

    /// The user wants the message `id` to go, which came with a backup file.
    /// Does nothing for any other.
    pub fn let_go(&mut self, id: &MessageId) -> Step {
        let mut step = Step::default();
        self.let_out(id, &mut step);
        self.finish(&mut step);
        step
    }

    fn let_out(&mut self, id: &MessageId, step: &mut Step) {
        let from_backup = |entry: &&mut Outgoing| entry.id == *id && entry.slot == Slot::FromBackup;
        if let Some(entry) = self.state.outgoing.iter_mut().find(from_backup) {
            entry.slot = Slot::Pending;
            self.touched.insert(id.clone());
            self.flush(step, false);
        }
    }

    /// Sends what waits on the best path there is.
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

    /// The peer's phone told its settings, which shows that it is online. It
    /// does so when its user stops blocking this account, and when it is new
    /// to the chat, and it took no notice of what came through the server
    /// until then. The messages it finds in the room, but the recalls that it
    /// has not confirmed go again, also when the server took one just now and
    /// its answer is still to come.
    pub fn peer_told_settings(&mut self) -> Step {
        let is_out = |slot| matches!(slot, Slot::OnServer | Slot::Posting { begun: true, .. });
        let unanswered = |entry: &&mut Outgoing| entry.message().is_none() && is_out(entry.slot);
        for entry in self.state.outgoing.iter_mut().filter(unanswered) {
            entry.slot = Slot::NotReceived;
        }
        self.peer_online()
    }

    /// The post `attempt`, of a message or a recall, begins now: from now on
    /// the server may have it, whatever this phone hears. Commit the step
    /// before anything leaves the phone.
    pub fn post_begins(&mut self, attempt: u64) -> Step {
        self.set_begun(attempt, true)
    }

    /// The post `attempt` failed. It can begin again, unless the message goes
    /// on a channel first. `reached` says that the server may have it all the
    /// same: when the answer got lost, or when anybody could have written it.
    pub fn post_failed(&mut self, attempt: u64, reached: bool) -> Step {
        let message = self.posted_as(attempt).and_then(Outgoing::message_mut);
        if let Some(message) = message.filter(|_| reached) {
            message.paths.insert(Path::Server);
        }
        self.set_begun(attempt, false)
    }

    fn set_begun(&mut self, attempt: u64, begun: bool) -> Step {
        let mut step = Step::default();
        if let Some(entry) = self.posted_as(attempt) {
            entry.slot = Slot::Posting { attempt, begun };
            let id = entry.id.clone();
            self.touched.insert(id);
            self.flush(&mut step, false);
            self.finish(&mut step);
        }
        step
    }

    /// What the caller posts as `attempt`.
    fn posted_as(&mut self, attempt: u64) -> Option<&mut Outgoing> {
        let mut entries = self.state.outgoing.iter_mut();
        entries.find(|entry| attempt_of(entry) == Some(attempt))
    }

    /// The post `attempt` of a message went through, as the room event
    /// `event`, when it was `now` on the server; the next one follows. If the
    /// peer's summary already came on the open channel, it did not have this
    /// copy: the message goes on the channel too, as for the messages on the
    /// server when the summary came ([`Delivery::on_summary`]).
    pub fn server_sent(&mut self, attempt: u64, event: &EventId, now: Timestamp) -> Step {
        if let Some(message) = self.posted_as(attempt).and_then(Outgoing::message_mut) {
            note_copy(&mut message.paths, &mut message.events, event);
        }
        self.has_answered(attempt, now)
    }

    /// The same for a recall: the server has it for the peer's phone.
    pub fn recall_sent(&mut self, attempt: u64, now: Timestamp) -> Step {
        self.has_answered(attempt, now)
    }

    fn has_answered(&mut self, attempt: u64, now: Timestamp) -> Step {
        let mut step = Step::default();
        if let Some(id) = self.posted_as(attempt).map(|entry| entry.id.clone()) {
            self.has_taken(&id, now, &mut step);
            self.finish(&mut step);
        }
        step
    }

    /// The server has the message `id`, or its recall, since `at`.
    fn has_taken(&mut self, id: &MessageId, at: Timestamp, step: &mut Step) {
        if let Some(entry) = self.state.outgoing.iter_mut().find(|entry| entry.id == *id) {
            (entry.slot, entry.posted) = (Slot::OnServer, Some(at));
            if let Some(message) = entry.message_mut() {
                // Its files go with that copy.
                (message.is_uploaded, message.is_beside) = (false, false);
            }
            self.touched.insert(id.clone());
            self.bring_along();
            self.flush(step, false);
        }
    }

    /// The peer is here, and its summary did not have what is on the server:
    /// the copy may be lost (a crash after the sync, a copy that it cannot
    /// decrypt), or was not there yet. It goes on the channel too, if that
    /// takes it; the peer keeps it once. What went both ways because the
    /// channel is silent is there already.
    fn bring_along(&mut self) {
        let Some(channel) = self
            .channel
            .filter(|channel| channel.peer_summary && !channel.is_silent)
        else {
            return;
        };
        for entry in &mut self.state.outgoing {
            if entry.slot == Slot::OnServer && entry.goes_on(&channel) {
                entry.slot = Slot::Pending;
                self.touched.insert(entry.id.clone());
            }
        }
    }

    /// The receipt `content` went to the server. What came in since still
    /// needs one.
    pub fn receipt_sent(&mut self, content: &Value) -> Step {
        if self.receipt().as_ref() == Some(content) {
            self.state.owes_receipt = false;
            self.state.server_brought = false;
            self.channel.iter_mut().for_each(|channel| channel.is_bypassed = false);
        }
        let mut step = Step::default();
        self.finish(&mut step);
        step
    }

    /// Marks the messages the server dropped after its retention period as
    /// not received by the peer; they are sent again once the peer shows up.
    /// The same goes for recalls, although the server keeps those longer. It
    /// is `now` on the server.
    pub fn check_retention(&mut self, now: Timestamp) -> Step {
        let mut step = Step::default();
        let retention = self.config.server_retention;
        for entry in &mut self.state.outgoing {
            let dropped = |posted: &mut Timestamp| posted.saturating_add(retention) < now;
            if entry.posted.take_if(dropped).is_some() && entry.slot == Slot::OnServer {
                entry.slot = Slot::NotReceived;
                self.touched.insert(entry.id.clone());
            }
        }
        self.finish(&mut step);
        step
    }

    /// The peer's summary, from its `Hello` or a `Summary` frame on the open
    /// channel.
    pub fn on_summary(&mut self, summary: &Summary, now: Timestamp) -> Step {
        let mut step = Step::default();
        self.hears_on_channel();
        if let Some(channel) = &mut self.channel {
            channel.peer_summary = true;
        }
        if summary.epoch <= MAX_JSON_INT && self.state.peer_epoch.is_none_or(|known| summary.epoch > known) {
            self.count_anew(Some(summary.epoch));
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
            self.bring_along();
        }
        self.flush(&mut step, true);
        self.finish(&mut step);
        step
    }

    /// A message of the peer arrived on `path`. The archive keeps it once,
    /// whatever the path; every copy from the peer's current device is
    /// confirmed. A copy from a device the peer has left is only kept: its
    /// numbers belong to that device.
    pub fn on_msg(&mut self, msg: IncomingMsg, path: Path, now: impl Into<Moment>) -> Step {
        let mut step = Step::default();
        let (current, place) = self.count(msg.device.as_ref(), msg.epoch, [msg.seq], msg.clock, now.into());
        // It came before, without its files, maybe under another number.
        let has_arrived = self.has_arrived(&msg.id);
        self.take_in(msg, path, place, &mut step);
        if current || has_arrived {
            self.answer(path, &mut step);
        }
        self.finish(&mut step);
        step
    }

    /// The same for a message whose files are not here yet: nothing is
    /// confirmed until [`Delivery::on_files`], unless that was before.
    pub fn on_msg_without_files(&mut self, msg: IncomingMsg, path: Path, now: impl Into<Moment>) -> Step {
        let mut step = Step::default();
        let (current, place) = self.count(msg.device.as_ref(), msg.epoch, [], msg.clock, now.into());
        let (id, epoch, seq) = (msg.id.clone(), Some(msg.epoch), msg.seq);
        self.take_in(msg, path, place, &mut step);
        if current && self.state.peer_epoch == epoch {
            if self.state.received.contains(seq) {
                self.answer(path, &mut step);
            } else {
                self.state.coming.insert(id, seq);
            }
        }
        self.finish(&mut step);
        step
    }

    /// The files of a message are here, or this phone does without them. The
    /// message is confirmed, unless it was, or the peer has sent it only in
    /// an epoch that is over: then it comes again.
    pub fn on_files(&mut self, id: &MessageId) -> Step {
        let mut step = Step::default();
        if self.has_arrived(id) {
            self.push_ack(&mut step);
            self.finish(&mut step);
        }
        step
    }

    /// Counts a message that was here but for its files; `false` when it was
    /// not.
    fn has_arrived(&mut self, id: &MessageId) -> bool {
        let seq = self.state.coming.remove(id);
        seq.is_some_and(|seq| self.state.received.insert(seq))
    }

    /// Has the archive keep a message of the peer that came on `path`, at
    /// `place` in the timeline.
    fn take_in(&self, msg: IncomingMsg, path: Path, place: Timestamp, step: &mut Step) {
        let came_on = self.came_on(&msg.id, path);
        step.mutations.push(Mutation::InsertMessage(self.record_of(msg, place)));
        step.mutations.push(came_on);
    }

    /// The record of a message of the peer that came through the server or on
    /// a channel, without what only this phone may note about it.
    fn record_of(&self, msg: IncomingMsg, place: Timestamp) -> MessageRecord {
        let fields = dm_fields(&msg.id, msg.clock, msg.reply_to.as_ref());
        let mut message = MessageRecord {
            conversation: self.chat.conversation.clone(),
            id: msg.id,
            sender: self.chat.peer.clone(),
            timestamp: place,
            event_id: msg.event_id,
            content: with_fields(msg.content, fields),
        };
        message.remove_marks();
        message
    }

    /// The peer took a message back. `known` is what the archive has under
    /// its ID. From now on the archive has the recall in its place, or, when
    /// the message did not arrive, at its clock: a copy that comes later
    /// leaves no trace. Confirmed like a message. One that names a message of
    /// anybody but the peer changes nothing.
    pub fn on_recall(
        &mut self,
        recall: &IncomingRecall,
        path: Path,
        known: Option<&MessageRecord>,
        now: impl Into<Moment>,
    ) -> Step {
        let mut step = Step::default();
        if known.is_some_and(|message| message.sender != self.chat.peer) {
            return step;
        }
        let seqs = std::iter::once(recall.seq).chain(recall.message_seq);
        let (current, place) = self.count(Some(&recall.device), recall.epoch, seqs, recall.clock, now.into());
        // Its files are of no use to anybody any more.
        self.state.coming.remove(&recall.id);
        if known.is_none_or(|message| message.recalled_by().is_none()) {
            let mut message = known.cloned().unwrap_or_else(|| MessageRecord {
                conversation: self.chat.conversation.clone(),
                id: recall.id.clone(),
                sender: self.chat.peer.clone(),
                timestamp: place,
                event_id: None,
                content: Value::Null,
            });
            message.recall(RecalledBy::Sender);
            step.mutations.push(Mutation::PutMessage(message));
        }
        if current {
            self.answer(path, &mut step);
        }
        self.finish(&mut step);
        step
    }

    /// Counts what `device` of the peer numbered `seqs`, if it is the current
    /// one, and merges `clock`. Returns whether it is, and the place of
    /// `clock` in the timeline.
    fn count(
        &mut self,
        device: Option<&DeviceId>,
        epoch: u64,
        seqs: impl IntoIterator<Item = u64>,
        clock: u64,
        now: Moment,
    ) -> (bool, Timestamp) {
        let place = self.place(clock, now);
        let current = match (device, &self.state.peer_device) {
            (Some(device), Some(peer_device)) => device == peer_device,
            _ => true,
        };
        // A copy from before the peer's current epoch does not count: it
        // comes again in the current one.
        if current && self.state.peer_epoch.is_none_or(|known| epoch >= known) {
            if self.state.peer_epoch != Some(epoch) {
                self.count_anew(Some(epoch));
            }
            for seq in seqs {
                self.state.received.insert(seq);
            }
        }
        (current, place)
    }

    /// The peer numbers in `epoch` from now on; `None` when nobody knows yet
    /// in which one.
    fn count_anew(&mut self, epoch: Option<u64>) {
        self.state.peer_epoch = epoch;
        self.state.received = SeqSet::default();
        self.state.coming.clear();
    }

    /// Merges a clock that this phone hears at `now`, and gives its place in
    /// the timeline. One that is too far ahead counts as the time at which it
    /// is heard, behind everything before it. Nothing comes before the note
    /// that started the chat.
    fn place(&mut self, clock: u64, now: Moment) -> Timestamp {
        // The peer is not ahead when this phone is behind.
        let latest = now.server.map_or(now.phone, |server| server.max(now.phone));
        self.take_place(if self.is_ahead(clock, latest) {
            millis(self.config.time(now)).max(self.state.clock + 1)
        } else {
            clock
        })
    }

    /// Whether a clock is too far ahead of `time` to go by.
    fn is_ahead(&self, clock: u64, time: Timestamp) -> bool {
        let lead = u64::try_from(self.config.max_clock_lead.as_millis()).unwrap_or(u64::MAX);
        clock > millis(time).saturating_add(lead)
    }

    /// Makes room for a message at `place`, or at the first one that there
    /// is. What this phone sends comes behind it.
    fn take_place(&mut self, place: u64) -> Timestamp {
        let place = place.max(self.state.earliest);
        self.state.clock = self.state.clock.max(place);
        self.state.ends.make_room(place);
        timestamp(place)
    }

    /// The time of something that this side does `now`, behind everything
    /// that this phone knows of.
    fn tick(&mut self, now: Moment) -> u64 {
        self.state.clock = millis(self.config.time(now)).max(self.state.clock + 1);
        self.state.clock
    }

    /// Confirms what came on `path` from the peer's current device.
    fn answer(&mut self, path: Path, step: &mut Step) {
        if path == Path::Server {
            self.state.server_brought = true;
            self.channel.iter_mut().for_each(|channel| channel.is_bypassed = true);
        }
        self.push_ack(step);
        // Anything through the server shows that the peer is online.
        self.flush(step, path == Path::Server);
    }

    /// A receipt of the peer arrived on `path`, when it was `now` on the
    /// server.
    pub fn on_ack(&mut self, ack: &Ack, path: Path, now: Timestamp) -> Step {
        let mut step = Step::default();
        if path != Path::Server {
            self.hears_on_channel();
        }
        self.apply_ack(ack, now, &mut step);
        if ack.epoch == self.state.epoch && ack_is_valid(ack) {
            // A copy on the server that the peer still lacks while it
            // confirms later ones, a while after the post, did not make it.
            let resend_after = self.config.resend_after;
            for entry in &mut self.state.outgoing {
                let skipped = entry.seq.is_some_and(|seq| seq < ack.max_seq);
                let long_ago = |posted: &mut Timestamp| posted.saturating_add(resend_after) <= now;
                if entry.slot == Slot::OnServer && skipped && entry.posted.take_if(long_ago).is_some() {
                    entry.slot = Slot::Pending;
                    self.touched.insert(entry.id.clone());
                }
            }
        }
        self.flush(&mut step, path == Path::Server);
        self.finish(&mut step);
        step
    }

    /// Who the peer is, of a chat that had none until now: nobody has written
    /// anything in it but this account.
    pub fn set_peer(&mut self, peer: UserId) {
        self.chat.peer = peer;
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
                self.count_anew(None);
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
        self.flush(&mut step, false);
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

    /// Starts an epoch larger than every earlier one and than `at_least`:
    /// what the peer has not confirmed gets a new number in it.
    fn start_epoch(&mut self, now: Timestamp, at_least: u64) {
        let epoch = (self.state.epoch + 1).max(millis(now)).max(at_least).min(MAX_JSON_INT);
        self.state.epoch = epoch;
        self.state.numbers = Numbers::default();
        self.state.peer_acked = 0;
        for entry in &mut self.state.outgoing {
            entry.number_anew();
            self.touched.insert(entry.id.clone());
        }
    }

    fn apply_ack(&mut self, ack: &Ack, now: Timestamp, step: &mut Step) {
        if !ack_is_valid(ack) || ack.epoch < self.state.epoch {
            return;
        }
        if ack.epoch > self.state.epoch || ack.max_seq > self.state.numbers.last() {
            // The peer received what this phone does not remember sending:
            // this phone lost its state. Start above anything it used.
            self.start_epoch(now, ack.epoch.saturating_add(1));
            return;
        }
        self.state.peer_acked = self.state.peer_acked.max(ack.acked_seq);
        let covered = |entry: &mut Outgoing| entry.seq.is_some_and(|seq| ack_covers(ack, seq));
        let confirmed: Vec<Outgoing> = self.state.outgoing.extract_if(.., covered).collect();
        for entry in confirmed {
            self.touched.remove(&entry.id);
            if let Some(status) = entry.status() {
                let state = OutgoingState::Delivered;
                step.mutations
                    .push(self.set_status(&entry.id, Some(&OutgoingStatus { state, ..status })));
            }
            if entry.has_files() {
                step.actions.push(Action::FilesArrived(entry.id));
            }
        }
    }

    /// Sends what waits on the best path there is. With `resume`, also what
    /// the server dropped: the peer is online.
    fn flush(&mut self, step: &mut Step, resume: bool) {
        let (open, server, hold) = (self.channel, self.server, self.state.hold);
        let is_silent = open.is_some_and(|channel| channel.is_silent);
        // Not when the channel takes it, or may do so in a moment, unless
        // nobody knows whether that still gets it to the peer, or it takes
        // long.
        let may_post = |entry: &Outgoing| {
            let is_enough = !is_silent && !entry.is_beside();
            let may_go_on = is_enough && open.is_some_and(|channel| entry.may_go_on(&channel));
            entry.is_for(server) && entry.is_ready() && !may_go_on && !hold
        };
        for entry in &mut self.state.outgoing {
            // A post that is not under way does not begin when there is a
            // better way, or when this one is closed.
            let idle = matches!(entry.slot, Slot::Posting { begun: false, .. });
            if idle && !may_post(entry) {
                entry.slot = Slot::Pending;
                self.touched.insert(entry.id.clone());
            }
        }
        if hold {
            return;
        }
        // The server takes one of each at a time.
        let mut post_next = self.posting().is_none();
        let mut recall_next = self.recalling().is_none();
        for place in 0..self.state.outgoing.len() {
            let entry = &mut self.state.outgoing[place];
            let channel = open.filter(|channel| entry.goes_on(channel));
            if entry.slot == Slot::NotReceived && resume && (channel.is_some() || entry.is_for(server)) {
                entry.slot = Slot::Pending;
                self.touched.insert(entry.id.clone());
            }
            if let Some(Channel { id, path, .. }) = channel.filter(|_| entry.slot == Slot::Pending) {
                entry.message_mut().into_iter().for_each(|message| {
                    message.paths.insert(path);
                });
                self.hand_over(place, Slot::OnChannel(id), step);
            }
            let entry = &self.state.outgoing[place];
            let waits = entry.is_for_post() || (is_silent && matches!(entry.slot, Slot::OnChannel(_)));
            let next = match entry.what {
                What::Message(_) => &mut post_next,
                What::Recall { .. } => &mut recall_next,
            };
            if waits && may_post(entry) && std::mem::take(next) {
                self.state.posts += 1;
                let (attempt, begun) = (self.state.posts, false);
                self.hand_over(place, Slot::Posting { attempt, begun }, step);
            }
        }
    }

    /// Gives the message or the recall at `place` to the way that `slot` says.
    fn hand_over(&mut self, place: usize, slot: Slot, step: &mut Step) {
        let entry = &mut self.state.outgoing[place];
        entry.slot = slot;
        entry.seq.get_or_insert_with(|| self.state.numbers.take());
        self.touched.insert(entry.id.clone());
        step.actions.extend(self.action(&self.state.outgoing[place]));
    }

    /// Confirms what this phone received of the peer's current epoch, now or
    /// once there is a path. What came through the server beside the open
    /// channel is confirmed both ways: the peer may not see that channel any
    /// more, or not trust it.
    fn push_ack(&mut self, step: &mut Step) {
        let Some(epoch) = self.state.peer_epoch else {
            return;
        };
        let on_channel = self.channel.is_some();
        let does = self.channel.is_some_and(|channel| !channel.is_bypassed);
        self.state.owes_receipt = !does;
        self.state.server_brought &= !does;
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
            self.state.outgoing.iter().all(|e| !e.is_on_a_way() || e.seq.is_some()),
            "whatever a path got has a number"
        );
        for id in std::mem::take(&mut self.touched) {
            let entry = self.state.outgoing.iter().find(|entry| entry.id == id);
            if let Some(status) = entry.and_then(Outgoing::status) {
                step.mutations.push(self.set_status(&id, Some(&status)));
            }
        }
        self.write_ends(step);
        step.mutations.push(Mutation::SetRecord {
            module: RECORD_MODULE.to_owned(),
            key: Self::record_key(&self.chat.conversation),
            value: Some(serde_json::to_vec(&self.state).expect("the state serializes")),
        });
    }

    /// Writes the record [`Delivery::incoming_key`] of a message.
    fn came_on(&self, id: &MessageId, path: Path) -> Mutation {
        Mutation::SetRecord {
            module: RECORD_MODULE.to_owned(),
            key: Self::incoming_key(&self.chat.conversation, id, path),
            value: Some(Vec::new()),
        }
    }

    /// Writes the record [`Delivery::outgoing_key`] of a message, or removes
    /// it.
    fn set_status(&self, id: &MessageId, status: Option<&OutgoingStatus>) -> Mutation {
        Mutation::SetRecord {
            module: RECORD_MODULE.to_owned(),
            key: Self::outgoing_key(&self.chat.conversation, id),
            value: status.map(|status| serde_json::to_vec(status).expect("the status serializes")),
        }
    }
}

fn millis(now: Timestamp) -> u64 {
    u64::try_from(now.as_millis()).unwrap_or(0)
}

fn timestamp(millis: u64) -> Timestamp {
    Timestamp::from_millis(i64::try_from(millis).unwrap_or(i64::MAX))
}

/// The post that the caller has `entry` for.
fn attempt_of(entry: &Outgoing) -> Option<u64> {
    match entry.slot {
        Slot::Posting { attempt, .. } => Some(attempt),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
