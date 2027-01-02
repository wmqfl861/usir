// SPDX-License-Identifier: AGPL-3.0-only

//! Which own messages the server has not confirmed, in which order they go,
//! how far each one is, and its files; and which messages were taken back
//! without everybody knowing yet.

use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::sync::{OnceCell, watch};
use usir_media::content::role_of;
use usir_types::archive::codes::STORAGE_FULL;
use usir_types::archive::{FileRole, MessageRecord};
use usir_types::matrix::codes;
use usir_types::{
    Archive, ConversationId, DeviceId, ErrorKind, EventId, MessageId, Result, RoomId, Timestamp, UserId, UsirError,
};

use super::kept::{ToDo, read_all};
use super::{Outgoing, OutgoingState};

/// How long after a message went first it can go again under its ID. The
/// server forgets that after a day, and its clock need not go like that of the
/// phone.
const SAME_FOR: Duration = Duration::from_secs(23 * 60 * 60);

/// How many times something goes that is refused for a reason of which nobody
/// knows whether it passes.
const TRIES: u32 = 5;

/// How many times in a row the files of a message have to fail before those of
/// later ones go first.
const PATIENCE: u32 = 3;

/// How old the answer to a sync can be when it is taken in. What the server
/// got since then is not in it.
const A_SYNC: Duration = Duration::from_secs(60);

/// How many messages of a channel are remembered that went just now.
const REMEMBERED: usize = 64;

/// How many events [`Out::deleted`] has at most, so that no server fills the
/// archive with them.
const MOST_DELETED: usize = 100;

/// What the server said of an event that this phone does not know.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Deletion {
    pub(super) event: EventId,
    /// Who has deleted it.
    pub(super) by: UserId,
    /// Where the channel was by then.
    pub(super) place: Timestamp,
}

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
    /// What its file is to it, as its content says; `None` for one without.
    #[serde(skip)]
    pub(super) file: Option<FileRole>,
    /// The [`digest`](super::stamp::digest) of what it said, if the user has
    /// taken it back while the server may have it. Then what is still to come
    /// out is whether it does, and as which event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) taken_back: Option<String>,
    /// What was deleted since the server may have the message, and was not
    /// known to this phone. The message can be one of these, and then its own
    /// event never comes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) deleted: Vec<Deletion>,
}

impl ToDo for Out {
    const ALL: &'static str = "out/";

    fn of(&self) -> (&RoomId, &MessageId) {
        (&self.room, &self.message)
    }
}

impl Out {
    /// Whether it goes by itself.
    pub(super) fn waits(&self) -> bool {
        self.failed.is_none()
    }

    /// Whether its files have to be on the server before it goes. One that the
    /// server may have says already where they are, and cannot say anything
    /// else any more.
    fn needs_files(&self) -> bool {
        self.waits() && self.file.is_some() && self.tried.is_none()
    }

    /// Notes `new`, if the message can be what was deleted.
    pub(super) fn note_deletion(&mut self, new: &Deletion) {
        let is_same = |known: &Deletion| (&known.event, &known.by) == (&new.event, &new.by);
        if self.tried.is_none() || self.deleted.iter().any(is_same) {
            return;
        }
        if self.deleted.len() >= MOST_DELETED {
            self.deleted.remove(0);
        }
        self.deleted.push(new.clone());
    }

    /// The deletions of the message, when that is `event`.
    pub(super) fn into_deletions_of(self, event: &EventId) -> Vec<Deletion> {
        let all = self.deleted.into_iter();
        all.filter(|deletion| deletion.event == *event).collect()
    }

    /// Whether the server, if it has the message, takes it for the same one
    /// when `device` sends it again at `now`.
    pub(super) fn is_same_for(&self, device: &DeviceId, now: Timestamp) -> bool {
        let is_known = |tried| self.device == *device && now.saturating_duration_since(tried) < SAME_FOR;
        self.tried.is_none_or(is_known)
    }
}

/// A message that the user has taken back, or deleted as the owner or an
/// admin, before the server has deleted it and the others know. It is in
/// backup files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Back {
    pub(super) room: RoomId,
    pub(super) message: MessageId,
    /// As which event the server has it.
    pub(super) event: EventId,
    /// The [`digest`](super::stamp::digest) of what it said, as long as only
    /// the server says that the event is this message. Another one of the
    /// user is not to go for it, and it can also be what went out in its place
    /// ([`Out::taken_back`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) says: Option<String>,
    /// Which message of its sender's phone it is, if this phone knows that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) stamp: Option<String>,
    /// Who wrote it, if that was somebody else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) sender: Option<UserId>,
    /// The server does not have it any more. The phones of the others are
    /// still to hear of that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) is_deleted: bool,
    /// Why the server did not delete it. The message stands again then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) failed: Option<UsirError>,
}

impl ToDo for Back {
    const ALL: &'static str = "back/";

    fn of(&self) -> (&RoomId, &MessageId) {
        (&self.room, &self.message)
    }
}

impl Back {
    /// Whether something is to be done now for an account that is `suspended`
    /// or not. One that is can still delete its messages, and say nothing.
    pub(super) fn waits(&self, suspended: bool) -> bool {
        self.failed.is_none() && !(self.is_deleted && suspended)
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
    /// How the last attempts went to send the first one that could go.
    tries: Tries,
    /// Which one that was at the last of them.
    tried: Option<MessageId>,
    /// How far the files are of those that have some.
    uploads: HashMap<MessageId, Upload>,
    /// Those that were taken back, in no order.
    backs: Vec<Back>,
    /// How many times something has changed that can allow the user more in the
    /// channel, since this process knows it.
    allowances: u64,
    /// The messages of which the user may not tell the others that they were
    /// taken back, each with [`Self::allowances`] from before the server said
    /// so. That is not in the archive: after the start of the app it is tried
    /// once more.
    untold: HashMap<MessageId, u64>,
    /// The last ones that are not among them any more. Whoever has read a
    /// message from the archive before that may still ask how far it is.
    done: VecDeque<MessageId>,
    /// The last ones that went out for the first time, and when, since
    /// something was missing in the channel.
    went: VecDeque<(MessageId, Timestamp)>,
}

/// How far the files of a message are.
#[derive(Default)]
struct Upload {
    /// The server has them.
    is_done: bool,
    /// How the last attempts went to take them there.
    tries: Tries,
}

/// How several attempts in a row have failed.
#[derive(Default)]
pub(super) struct Tries {
    /// How many there were, but for the first ones without a rule for the keys
    /// of the channel: after the start of the app that comes in a moment.
    failures: u32,
    without_rule: u32,
    /// How many times it was for something of which nobody knows whether it
    /// passes.
    refusals: u32,
    /// What the last one failed with, if that was a phone without space.
    full: Option<UsirError>,
}

impl Tries {
    /// One more has ended with `error`. Whether that was the last one.
    pub(super) fn have_failed(&mut self, error: &UsirError) -> bool {
        let outlook = Outlook::of(error);
        self.refusals += u32::from(outlook == Outlook::Unsure);
        self.full = (error.code == STORAGE_FULL).then(|| error.clone());
        self.without_rule = match error.code == codes::KEY_RULE_MISSING {
            true => self.without_rule + 1,
            false => 0,
        };
        let is_over = outlook == Outlook::Never || self.refusals >= TRIES;
        self.failures += u32::from(!is_over && (self.without_rule == 0 || self.without_rule > 2));
        is_over
    }

    /// Whether whoever waits for that is to know.
    fn have_no_luck(&self) -> bool {
        self.failures > 0
    }
}

impl Row {
    /// Whether there is one that can go now.
    pub(super) fn has_waiting(&self) -> bool {
        self.next().is_some()
    }

    /// The first one that can go now.
    fn next(&self) -> Option<&Out> {
        let mut all = self.outs.iter().enumerate();
        let next = all.find(|(at, out)| out.waits() && !self.waits_for_files(out, &self.outs[..*at]));
        next.map(|(_, out)| out)
    }

    /// Whether `out` waits for files, which are its own or those of one of the
    /// messages `before` it. Pictures go in the order in which the user has
    /// chosen them, and voice messages in that in which they were spoken, as
    /// long as those before them get anywhere.
    fn waits_for_files(&self, out: &Out, before: &[Out]) -> bool {
        let is_shown = matches!(out.file, Some(FileRole::Picture | FileRole::Voice));
        let holds_up = |other: &Out| {
            let gets_on = self
                .upload_of(other)
                .is_none_or(|upload| upload.tries.failures < PATIENCE);
            is_shown && other.file == out.file && self.is_to_upload(other) && gets_on
        };
        out.needs_files() && (self.is_to_upload(out) || before.iter().any(holds_up))
    }

    fn upload_of(&self, out: &Out) -> Option<&Upload> {
        self.uploads.get(&out.message)
    }

    /// Whether its files are to go to the server.
    fn is_to_upload(&self, out: &Out) -> bool {
        out.needs_files() && !self.upload_of(out).is_some_and(|upload| upload.is_done)
    }

    /// The messages whose files are to go to the server.
    pub(super) fn to_upload(&self) -> impl Iterator<Item = &MessageId> {
        let to_upload = self.outs.iter().filter(|out| self.is_to_upload(out));
        to_upload.map(|out| &out.message)
    }

    /// What is to be taken back next, for an account that is `suspended` or
    /// not. That everybody hears of one can wait until no server has any, and
    /// until the user may say it.
    pub(super) fn next_back(&self, suspended: bool) -> Option<&Back> {
        let is_untold = |back: &Back| self.untold.get(&back.message) == Some(&self.allowances);
        let waiting = self.backs.iter().filter(|back| back.waits(suspended));
        waiting
            .filter(|back| !(back.is_deleted && is_untold(back)))
            .min_by_key(|back| back.is_deleted)
    }

    /// How far all of them are, for an account that is `suspended` or not.
    pub(super) fn all(&self, suspended: bool) -> Vec<Outgoing> {
        let states = self
            .outs
            .iter()
            .map(|out| (&out.message, self.state_of(out, suspended)));
        let of_backs = self.backs.iter().map(|back| (&back.message, not_recalled(back)));
        let outgoing = |(id, state): (&MessageId, Option<OutgoingState>)| {
            let id = id.clone();
            state.map(|state| Outgoing { id, state })
        };
        states.chain(of_backs).filter_map(outgoing).collect()
    }

    /// `None` when the user has taken it back.
    fn state_of(&self, out: &Out, suspended: bool) -> Option<OutgoingState> {
        let state = match &out.failed {
            Some(error) => OutgoingState::Failed(error.clone()),
            None if suspended => OutgoingState::Failed(UsirError::suspended()),
            None => match self.tries_of(out) {
                // It goes by itself once there is space.
                Some(Tries { full: Some(error), .. }) => OutgoingState::Failed(error.clone()),
                Some(tries) if tries.have_no_luck() => OutgoingState::Waiting,
                _ => OutgoingState::Sending,
            },
        };
        out.taken_back.is_none().then_some(state)
    }

    /// How the last attempts went with its files or, when these are there,
    /// with the first message that can go.
    fn tries_of(&self, out: &Out) -> Option<&Tries> {
        match self.is_to_upload(out) {
            true => self.upload_of(out).map(|upload| &upload.tries),
            false => Some(&self.tries),
        }
    }
}

/// `None` as long as the server may still delete it.
fn not_recalled(back: &Back) -> Option<OutgoingState> {
    back.failed.clone().map(OutgoingState::NotRecalled)
}

impl Queue {
    /// Reads what the archive has, once.
    pub(super) async fn read(&self, archive: &dyn Archive) -> Result<()> {
        let reads = || async {
            let mut found = Vec::new();
            for mut out in read_all::<Out>(archive, Out::ALL).await? {
                let id = ConversationId::of_channel(&out.room);
                if let Some(message) = archive.message(&id, &out.message).await? {
                    out.file = role_of(&message.content);
                    found.push((message.timestamp, out));
                }
            }
            // They go in the order in which they are there.
            found.sort_by_key(|(place, _)| *place);
            let backs = read_all::<Back>(archive, Back::ALL).await?;
            self.rows.send_modify(|rows| {
                for (_, out) in found {
                    rows.entry(out.room.clone()).or_default().outs.push(out);
                }
                for back in backs {
                    rows.entry(back.room.clone()).or_default().backs.push(back);
                }
            });
            Ok(())
        };
        self.is_read.get_or_try_init(reads).await.map(|_| ())
    }

    /// Those in `room`, as the archive has them.
    pub(super) async fn of(&self, archive: &dyn Archive, room: &RoomId) -> Result<(Vec<Out>, Vec<Back>)> {
        self.read(archive).await?;
        let rows = self.rows.borrow();
        let those = rows.get(room).map(|row| (row.outs.clone(), row.backs.clone()));
        Ok(those.unwrap_or_default())
    }

    /// The first one in `room` that can go now.
    pub(super) fn next(&self, room: &RoomId) -> Option<MessageId> {
        let rows = self.rows.borrow();
        rows.get(room)?.next().map(|out| out.message.clone())
    }

    /// All of them, now and whenever something about them changes.
    pub(super) fn rows(&self) -> watch::Receiver<Rows> {
        self.rows.subscribe()
    }

    /// How far the own `message` in `room` is, for an account that is
    /// `suspended` or not; `None` when that is all there is to say of it: the
    /// server has it, or the user has taken it back.
    pub(super) fn state_of(&self, room: &RoomId, message: &MessageRecord, suspended: bool) -> Option<OutgoingState> {
        if message.recalled_by().is_some() {
            return None;
        }
        let rows = self.rows.borrow();
        let row = rows.get(room);
        if message.event_id.is_some() {
            return not_recalled(row?.backs.iter().find(|back| back.message == message.id)?);
        }
        if !self.is_read.initialized() {
            return Some(OutgoingState::Waiting);
        }
        let Some(row) = row else {
            return Some(OutgoingState::FromBackup);
        };
        match row.outs.iter().find(|out| out.message == message.id) {
            Some(out) => row.state_of(out, suspended),
            None if row.done.contains(&message.id) => None,
            None => Some(OutgoingState::FromBackup),
        }
    }

    /// See [`Row::next_back`]. With it is what [`Self::stays_untold`] asks for.
    pub(super) fn next_back(&self, room: &RoomId, suspended: bool) -> Option<(Back, u64)> {
        let rows = self.rows.borrow();
        let row = rows.get(room)?;
        row.next_back(suspended).map(|back| (back.clone(), row.allowances))
    }

    /// The server does not let the user tell the others in `room` that
    /// `message` was taken back. `allowances` are from before the phone asked
    /// for that: when something has changed since, it asks again at once.
    pub(super) fn stays_untold(&self, room: &RoomId, message: &MessageId, allowances: u64) {
        self.note(room, |row| {
            row.untold.insert(message.clone(), allowances);
        });
    }

    /// Something has changed that can allow the user more in `room`.
    pub(super) fn may_allow_more(&self, room: &RoomId) {
        self.rows.send_if_modified(|rows| {
            let Some(row) = rows.get_mut(room) else {
                return false;
            };
            row.allowances += 1;
            !row.untold.is_empty()
        });
    }

    /// Those in `room` are `outs` and `backs` from now on.
    pub(super) fn put(&self, room: &RoomId, outs: Vec<Out>, backs: Vec<Back>) {
        self.change(room, |row| {
            row.backs = backs;
            let before = std::mem::replace(&mut row.outs, outs);
            let is_there = |out: &Out| row.outs.iter().any(|now| now.message == out.message);
            for gone in before.into_iter().filter(|out| !is_there(out)) {
                remember(&mut row.done, gone.message);
            }
            // One that is sent again begins anew.
            let still_goes = |id: &MessageId| row.outs.iter().any(|out| out.message == *id && out.waits());
            row.uploads.retain(|id, _| still_goes(id));
            row.untold
                .retain(|id, _| row.backs.iter().any(|back| back.message == *id));
        });
    }

    /// The archive has nothing of `room` any more. An attempt that is under
    /// way does not bring it back.
    pub(super) fn forget(&self, room: &RoomId) {
        self.rows.send_if_modified(|rows| rows.remove(room).is_some());
    }

    /// The first one in `room` waits for something.
    pub(super) fn is_held_up(&self, room: &RoomId) {
        self.change(room, |row| row.tries.failures += 1);
    }

    /// An attempt with `message`, the first one in `room` that could go, has
    /// ended with `error`. Whether that was the last one.
    pub(super) fn has_failed(&self, room: &RoomId, message: &MessageId, error: &UsirError) -> bool {
        let mut is_over = false;
        self.change(room, |row| {
            // One that waited for its files can have come before the one that
            // was tried last, and has nothing to do with how that was refused.
            if row.tried.as_ref() != Some(message) {
                row.tried = Some(message.clone());
                row.tries.refusals = 0;
            }
            is_over = row.tries.have_failed(error);
        });
        is_over
    }

    /// The first one in `room` is out of the way of the others.
    pub(super) fn goes_on(&self, room: &RoomId) {
        self.change(room, |row| row.tries = Tries::default());
    }

    /// Whether the files of `message` in `room` are to go to the server.
    pub(super) fn is_to_upload(&self, room: &RoomId, message: &MessageId) -> bool {
        let rows = self.rows.borrow();
        rows.get(room)
            .is_some_and(|row| row.to_upload().any(|id| id == message))
    }

    /// The server has the files of `message`, which can go to `room` with
    /// that.
    pub(super) fn has_files(&self, room: &RoomId, message: &MessageId) {
        self.change_upload(room, message, |upload| upload.is_done = true);
    }

    /// An attempt to have the files of `message` on the server has ended with
    /// `error`, or what it has of them is of no use any more. Whether that was
    /// the last one.
    pub(super) fn is_without_files(&self, room: &RoomId, message: &MessageId, error: &UsirError) -> bool {
        let mut is_over = false;
        self.change_upload(room, message, |upload| {
            upload.is_done = false;
            is_over = upload.tries.have_failed(error);
        });
        is_over
    }

    fn change_upload(&self, room: &RoomId, message: &MessageId, change: impl FnOnce(&mut Upload)) {
        self.change(room, |row| {
            // It can have been taken back.
            if row.outs.iter().any(|out| out.message == *message && out.waits()) {
                change(row.uploads.entry(message.clone()).or_default());
            }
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

    /// The event of `message` in `room` does not come any more, and so it does
    /// not go behind what comes now.
    pub(super) fn stays(&self, room: &RoomId, message: &MessageId) {
        self.note(room, |row| row.went.retain(|(went, _)| went != message));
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
            // Until the user has made space on the phone. What the others
            // write waits for that as well.
            _ if error.code == STORAGE_FULL => Self::Later,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// However many there are, the archive keeps only the latest.
    #[test]
    fn a_message_on_its_way_keeps_some_deletions() {
        let mut out = Out {
            room: RoomId::new("!general:hs1.usir.test"),
            message: MessageId::new("mine"),
            device: DeviceId::new("PHONE"),
            tried: None,
            failed: None,
            file: None,
            taken_back: None,
            deleted: Vec::new(),
        };
        let deletion = |n: usize, by: &str| Deletion {
            event: EventId::new(format!("$event-{n}")),
            by: UserId::new(format!("@{by}:hs1.usir.test")),
            place: Timestamp::from_millis(10),
        };
        out.note_deletion(&deletion(0, "carol"));
        assert_eq!(out.deleted, [], "the server does not have it yet");

        out.tried = Some(Timestamp::from_millis(1));
        for n in 0..=MOST_DELETED {
            out.note_deletion(&deletion(n, "carol"));
            // A sync can come again.
            out.note_deletion(&Deletion {
                place: Timestamp::from_millis(11),
                ..deletion(n, "carol")
            });
        }
        assert_eq!(out.deleted.len(), MOST_DELETED);
        let last = MOST_DELETED;
        out.note_deletion(&deletion(last, "dave"));
        let of = |n: usize| out.clone().into_deletions_of(&deletion(n, "").event);
        assert_eq!(of(1), []);
        assert_eq!(of(2), [deletion(2, "carol")]);
        assert_eq!(of(last), [deletion(last, "carol"), deletion(last, "dave")]);
    }
}
