// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of the channels: what the syncs bring of them goes into the
//! archive, and what is missing there comes from the server when somebody
//! wants to see it. Whoever shows a channel reads the archive, and only this
//! module writes the messages of channels there
//! (`docs/adr/0033-messages-of-channels.md`).
//!
//! A channel shows its messages in the order in which the account's own
//! server has them. The archive orders messages by time, so each one gets a
//! time as its place that keeps this order (`places.rs`), and when it was
//! sent is a mark ([`MessageRecord::sent_at`]).
//!
//! Where messages are missing there is a gap, which is a message of its own
//! ([`Marks::gap`]). It keeps its ID while it gets smaller, and goes away
//! when nothing is missing any more. One before all messages stands for
//! everything that is older ([`start`]).
//!
//! [`Marks::gap`]: usir_types::archive::Marks::gap

use futures::stream::{self, BoxStream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use usir_community::view::SinceJoinedReason;
use usir_types::archive::MessageRecord;
use usir_types::{Archive, ConversationId, EventId, MessageId, Result, RoomId, UserId, UsirError};

/// The messages of the channels that the account is in. A clone is the same.
#[derive(Clone)]
pub struct Channels {}

/// Why there is nothing in the archive before the first message of a channel,
/// and nothing to fetch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// The channel begins there.
    Beginning,
    /// The server does not have it any more: messages are deleted after some
    /// time.
    Deleted,
    /// The account came into the channel there, and what is older is not for
    /// it.
    Joined(SinceJoinedReason),
}

/// How far an own message is that the server has not confirmed yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Outgoing {
    /// The message.
    pub id: MessageId,
    /// Where it is.
    pub state: OutgoingState,
}

/// See [`Outgoing`].
#[derive(Clone, Debug, PartialEq)]
pub enum OutgoingState {
    /// On its way to the server.
    Sending,
    /// It goes by itself once the server can be reached.
    Waiting,
    /// It did not go, and does not before [`Channels::send_again`].
    Failed(UsirError),
}

impl Channels {
    /// Asks the server for what comes before the first message of a channel.
    /// Afterwards the archive has some of it, or [`start`] says why there is
    /// none; when neither is so, there was nothing to show among what came,
    /// and the next call goes on from there.
    ///
    /// Fails when the server cannot be reached, and with `Forbidden` or
    /// `NotFound` when the account is not in the channel any more.
    pub async fn fetch_older(&self, room: &RoomId) -> Result<()> {
        let _ = room;
        Err(UsirError::unsupported("fetch_older"))
    }

    /// Asks the server for the latest of what is missing at `gap`, up to 100
    /// messages. Afterwards they are in the archive, right after the gap,
    /// which is not there any more when that was all.
    ///
    /// Does nothing for a gap that is not there. Fails as
    /// [`Self::fetch_older`] does, and with
    /// [`GAP_REFUSED`](usir_types::matrix::codes::GAP_REFUSED) when the server
    /// does not have it any more; then it stays.
    pub async fn fill_gap(&self, room: &RoomId, gap: &MessageId) -> Result<()> {
        let _ = (room, gap);
        Err(UsirError::unsupported("fill_gap"))
    }

    /// The message that is `event`, for whoever goes there: when the archive
    /// does not have it, asks the server for everything from there on up to
    /// what the archive has next. `None` when the server does not have it, or
    /// does not show it to this account.
    pub async fn fetch(&self, room: &RoomId, event: &EventId) -> Result<Option<MessageRecord>> {
        let _ = (room, event);
        Err(UsirError::unsupported("fetch"))
    }

    /// The message that is `event`, for whoever only quotes it: from the
    /// archive, or else from the server, and then it does not go into the
    /// archive. `None` as for [`Self::fetch`].
    pub async fn message(&self, room: &RoomId, event: &EventId) -> Result<Option<MessageRecord>> {
        let _ = (room, event);
        Err(UsirError::unsupported("message"))
    }

    /// The user has seen `message` and everything before it. The unread count
    /// in the archive has only those after it from now on
    /// ([`counts_as_unread`]). Does nothing when they have seen it before.
    ///
    /// Fails with `NotFound` when the archive does not have the message.
    pub async fn mark_read(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let _ = (room, message);
        Err(UsirError::unsupported("mark_read"))
    }

    /// Sends a message with `content` as an `m.room.message` has it, with all
    /// fields but those that this module adds. It is in the archive when this
    /// returns, and goes out by itself, now or later, also after a restart of
    /// the app. Its ID stays; the archive has the event with it once the
    /// server has confirmed the message.
    pub async fn send(&self, room: &RoomId, content: Value) -> Result<MessageId> {
        let _ = (room, content);
        Err(UsirError::unsupported("send"))
    }

    /// Sends an own message again that did not go. Does nothing for one that
    /// went.
    pub async fn send_again(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let _ = (room, message);
        Err(UsirError::unsupported("send_again"))
    }

    /// Takes an own message back: at once on this phone, and on the others
    /// and the servers as soon as they can be reached. One that never went
    /// out goes away.
    pub async fn recall(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let _ = (room, message);
        Err(UsirError::unsupported("recall"))
    }

    /// Deletes a message of another member for everyone, as the owner or an
    /// admin. Waits for the server.
    pub async fn delete(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let _ = (room, message);
        Err(UsirError::unsupported("delete"))
    }

    /// How far the own messages of a channel are that the server has not
    /// confirmed: all of them first, and again whenever that changes. One that
    /// is not among them is sent.
    pub fn outgoing(&self, room: &RoomId) -> BoxStream<'static, Vec<Outgoing>> {
        let _ = room;
        stream::pending().boxed()
    }
}

/// Why there is nothing before the first message that `archive` has of the
/// channel `room`; `None` while the server may have more
/// ([`Channels::fetch_older`]).
pub async fn start(archive: &dyn Archive, room: &RoomId) -> Result<Option<Start>> {
    let _ = (archive, ConversationId::of_channel(room));
    Err(UsirError::unsupported("start"))
}

/// Whether the unread count of a channel has `message` for the account `me`,
/// as long as the user has not seen it: every one of somebody else that was
/// not taken back, also when this phone cannot read it. Lines between the
/// messages and gaps do not count.
pub fn counts_as_unread(message: &MessageRecord, me: &UserId) -> bool {
    let is_line = message.is_note() || message.marks().gap.is_some();
    message.sender != *me && !is_line && message.recalled_by().is_none()
}
