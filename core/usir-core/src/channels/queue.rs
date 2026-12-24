// SPDX-License-Identifier: AGPL-3.0-only

//! Which own messages the server has not confirmed, in which order they go,
//! and how far each one is.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{OnceCell, watch};
use usir_types::archive::Mutation;
use usir_types::matrix::codes;
use usir_types::{Archive, ConversationId, DeviceId, ErrorKind, MessageId, Result, RoomId, Timestamp, UsirError};

use super::kept::{read_all, write};
use super::{Outgoing, OutgoingState};

/// How long after a message went first it can go again under its ID. The
/// server forgets that after a day, and its clock need not go like that of the
/// phone.
const SAME_FOR: Duration = Duration::from_secs(23 * 60 * 60);

/// How many times a message goes that is refused for something of which nobody
/// knows whether it passes.
const TRIES: u32 = 5;

/// How old the answer to a sync can be when it is taken in. What the server
/// got since then is not in it.
const A_SYNC: Duration = Duration::from_secs(60);

/// How many messages of a channel are remembered that went just now.
const REMEMBERED: usize = 64;

/// An own message that the server has not confirmed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Out {
    pub(super) room: RoomId,
    pub(super) message: MessageId,
    /// The device whose ID it is. For another one of this account, also on
    /// the same phone, the server does not know it.
    pub(super) device: DeviceId,
    /// Since when the server may have it. `None` as long as it certainly does
    /// not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) tried: Option<Timestamp>,
    /// Why it did not go. It does not before the user wants it to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) failed: Option<UsirError>,
}

impl Out {
    pub(super) const ALL: &str = "out/";

    fn key(&self) -> String {
        format!("{}{}/{}", Self::ALL, self.room, self.message)
    }

    pub(super) fn write(&self) -> Result<Mutation> {
        write(self.key(), Some(self))
    }

    pub(super) fn remove(&self) -> Result<Mutation> {
        write(self.key(), None::<&Self>)
    }

    /// Whether it goes by itself.
    pub(super) fn waits(&self) -> bool {
        self.failed.is_none()
    }

    /// Whether the server, if it has the message, takes it for the same one
    /// when `device` sends it again at `now`.
    pub(super) fn is_same_for(&self, device: &DeviceId, now: Timestamp) -> bool {
        let is_known = |tried| self.device == *device && now.saturating_duration_since(tried) < SAME_FOR;
        self.tried.is_none_or(is_known)
    }
}

/// Those of all channels: a copy of what the archive has, and what only this
/// process knows of them.
#[derive(Default)]
pub(super) struct Queue {
    rows: watch::Sender<Rows>,
    is_read: OnceCell<()>,
}

/// By the room of the channel.
pub(super) type Rows = HashMap<RoomId, Row>;

/// Those of one channel.
#[derive(Default)]
pub(super) struct Row {
    /// In the order in which they go.
    outs: Vec<Out>,
    /// The first one could not go the last time.
    waits: bool,
    /// How many times in a row it was refused for something of which nobody
    /// knows whether it passes, and how many times it had no rule for its key.
    refusals: u32,
    without_rule: u32,
    /// The last ones that are not among them any more. Whoever has read a
    /// message from the archive before that may still ask how far it is.
    done: VecDeque<MessageId>,
    /// The last ones that went out for the first time, and when, since
    /// something was missing in the channel.
    went: VecDeque<(MessageId, Timestamp)>,
}

impl Row {
    /// Whether there is one that goes by itself.
    pub(super) fn has_waiting(&self) -> bool {
        self.outs.iter().any(Out::waits)
    }

    /// How far all of them are, for an account that is `suspended` or not.
    pub(super) fn all(&self, suspended: bool) -> Vec<Outgoing> {
        let outgoing = |out: &Out| Outgoing {
            id: out.message.clone(),
            state: self.state_of(out, suspended),
        };
        self.outs.iter().map(outgoing).collect()
    }

    fn state_of(&self, out: &Out, suspended: bool) -> OutgoingState {
        match &out.failed {
            Some(error) => OutgoingState::Failed(error.clone()),
            None if suspended => OutgoingState::Failed(UsirError::suspended()),
            None if self.waits => OutgoingState::Waiting,
            None => OutgoingState::Sending,
        }
    }
}

impl Queue {
    /// Reads what the archive has, once.
    pub(super) async fn read(&self, archive: &dyn Archive) -> Result<()> {
        let reads = || async {
            let mut found = Vec::new();
            for out in read_all::<Out>(archive, Out::ALL).await? {
                let id = ConversationId::of_channel(&out.room);
                if let Some(message) = archive.message(&id, &out.message).await? {
                    found.push((message.timestamp, out));
                }
            }
            // They go in the order in which they are there.
            found.sort_by_key(|(place, _)| *place);
            self.rows.send_modify(|rows| {
                for (_, out) in found {
                    rows.entry(out.room.clone()).or_default().outs.push(out);
                }
            });
            Ok(())
        };
        self.is_read.get_or_try_init(reads).await.map(|_| ())
    }

    /// Those in `room`, as the archive has them.
    pub(super) async fn of(&self, archive: &dyn Archive, room: &RoomId) -> Result<Vec<Out>> {
        self.read(archive).await?;
        let rows = self.rows.borrow();
        Ok(rows.get(room).map(|row| row.outs.clone()).unwrap_or_default())
    }

    /// All of them, now and whenever something about them changes.
    pub(super) fn rows(&self) -> watch::Receiver<Rows> {
        self.rows.subscribe()
    }

    /// How far the own `message` in `room` is, of which the archive has no
    /// event, for an account that is `suspended` or not; `None` when it went
    /// just now.
    pub(super) fn state_of(&self, room: &RoomId, message: &MessageId, suspended: bool) -> Option<OutgoingState> {
        if !self.is_read.initialized() {
            return Some(OutgoingState::Waiting);
        }
        let rows = self.rows.borrow();
        let Some(row) = rows.get(room) else {
            return Some(OutgoingState::FromBackup);
        };
        match row.outs.iter().find(|out| out.message == *message) {
            Some(out) => Some(row.state_of(out, suspended)),
            None if row.done.contains(message) => None,
            None => Some(OutgoingState::FromBackup),
        }
    }

    /// Those in `room` are `outs` from now on.
    pub(super) fn put(&self, room: &RoomId, outs: Vec<Out>) {
        self.change(room, |row| {
            let before = std::mem::replace(&mut row.outs, outs);
            let is_there = |out: &Out| row.outs.iter().any(|now| now.message == out.message);
            for gone in before.into_iter().filter(|out| !is_there(out)) {
                remember(&mut row.done, gone.message);
            }
        });
    }

    /// The archive has nothing of `room` any more. An attempt that is under
    /// way does not bring it back.
    pub(super) fn forget(&self, room: &RoomId) {
        self.rows.send_if_modified(|rows| rows.remove(room).is_some());
    }

    /// The first one in `room` waits for something.
    pub(super) fn is_held_up(&self, room: &RoomId) {
        self.change(room, |row| row.waits = true);
    }

    /// An attempt with the first one in `room` has ended with `error`. Whether
    /// that was the last one.
    pub(super) fn has_failed(&self, room: &RoomId, error: &UsirError) -> bool {
        let (outlook, mut is_over) = (Outlook::of(error), false);
        self.change(room, |row| {
            row.refusals += u32::from(outlook == Outlook::Unsure);
            is_over = outlook == Outlook::Never || row.refusals >= TRIES;
            row.without_rule = match error.code == codes::KEY_RULE_MISSING {
                true => row.without_rule + 1,
                false => 0,
            };
            // After the start of the app the rule comes in a moment.
            row.waits |= !is_over && (row.without_rule == 0 || row.without_rule > 2);
        });
        is_over
    }

    /// The first one in `room` is out of the way of the others.
    pub(super) fn goes_on(&self, room: &RoomId) {
        self.change(room, |row| {
            (row.waits, row.refusals, row.without_rule) = (false, 0, 0);
        });
    }

    fn change(&self, room: &RoomId, change: impl FnOnce(&mut Row)) {
        self.rows
            .send_modify(|rows| change(rows.entry(room.clone()).or_default()));
    }

    /// `message` goes out in `room` for the first time.
    pub(super) fn goes_out(&self, room: &RoomId, message: &MessageId, now: Timestamp) {
        self.note(room, |row| remember(&mut row.went, (message.clone(), now)));
    }

    /// Something is missing in `room` now, which may be any own message from
    /// before.
    pub(super) fn has_gap(&self, room: &RoomId) {
        self.note(room, |row| row.went.clear());
    }

    /// Whether an own message that the server has, and whose event has not
    /// come yet, is behind what comes now. One that went earlier may never
    /// come, because it is among what is missing or because somebody has
    /// deleted it.
    pub(super) fn is_behind(&self, room: &RoomId, message: &MessageId, now: Timestamp) -> bool {
        let rows = self.rows.borrow();
        let mut went = rows.get(room).into_iter().flat_map(|row| &row.went);
        let went = went.find(|(id, _)| id == message);
        went.is_some_and(|(_, at)| now.saturating_duration_since(*at) < A_SYNC)
    }

    /// Changes something that nobody waits to hear of.
    fn note(&self, room: &RoomId, change: impl FnOnce(&mut Row)) {
        self.rows.send_if_modified(|rows| {
            change(rows.entry(room.clone()).or_default());
            false
        });
    }
}

fn remember<T>(last: &mut VecDeque<T>, one: T) {
    last.push_back(one);
    last.drain(..last.len().saturating_sub(REMEMBERED));
}

/// What a failed attempt says about the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outlook {
    /// It goes sooner or later.
    Later,
    /// The server does not take it.
    Never,
    /// Nobody knows.
    Unsure,
}

impl Outlook {
    pub(super) fn of(error: &UsirError) -> Self {
        match error.kind {
            // Until the operator lifts that.
            _ if error.is_suspended() => Self::Later,
            ErrorKind::Forbidden | ErrorKind::NotFound | ErrorKind::InvalidInput => Self::Never,
            _ if error.code == codes::OUTSIDE_COMMUNITY => Self::Never,
            // The login is over, and the next one goes on with it.
            ErrorKind::Unauthorized => Self::Later,
            _ if error.is_retryable() || error.code == codes::KEY_RULE_MISSING => Self::Later,
            _ => Self::Unsure,
        }
    }
}

/// Whether the server certainly does not have a message because of an attempt
/// that ended with `error`: the phone did not send it, or the server did not
/// take it.
pub(super) fn did_not_arrive(error: &UsirError) -> bool {
    let not_sent = [
        codes::NOT_SENT,
        codes::KEY_RULE_MISSING,
        codes::KEY_ROTATION_UNDER_WAY,
        codes::OUTSIDE_COMMUNITY,
        codes::ROOM_NOT_ENCRYPTED,
    ];
    let refused = [
        ErrorKind::Forbidden,
        ErrorKind::NotFound,
        ErrorKind::InvalidInput,
        ErrorKind::RateLimited,
        ErrorKind::Unauthorized,
    ];
    not_sent.contains(&error.code.as_str()) || refused.contains(&error.kind)
}
