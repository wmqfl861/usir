// SPDX-License-Identifier: AGPL-3.0-only

//! Test control: the servers of a room that cannot reach each other for a
//! while ([`FakeMatrix::cut_off`]), and one that has the messages only from
//! some place on ([`FakeMatrix::forget_messages`]).
//!
//! All accounts are on this one server. What differs is which events of a
//! room's timeline each of them gets, and when. While two sides are cut off,
//! what an account writes comes only to those on its side. Afterwards the
//! latest of it comes to the others by itself, with a sync, although it is
//! older than much of what they have. Their server lacks what is before that
//! until somebody asks for it: it belongs to the gap of that sync, as on a
//! U社 server (`usir_synapse/common/missed_messages.py`), in the order of the
//! room.
//!
//! Only messages and what deletes them are held back. State events, room keys
//! and all that is not of a room's timeline come to everybody at once, and what
//! was deleted is so for everybody. Whoever asks for what is missing gets it,
//! also while the servers cannot reach each other once more.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;
use usir_types::matrix::{RoomEvent, SyncItem, TimelineGap};
use usir_types::{Result, RoomId, UserId};

use super::{FakeMatrix, FakeMatrixClient, Gap, Room};

/// How many messages a server gets from the others for one page at most. The
/// page ends before the next one that it lacks.
const AT_ONCE: usize = 100;

/// What the two sides of a room wrote while they were cut off.
#[derive(Default)]
pub(super) struct Cuts {
    /// The accounts on one side, for as long as it lasts.
    side: Option<BTreeSet<UserId>>,
    /// What had to come to the other side, by the position of the event.
    late: BTreeMap<usize, Late>,
}

/// An event that did not come to everybody at once.
struct Late {
    /// The accounts on one side, and whether it is from there.
    side: BTreeSet<UserId>,
    is_from_there: bool,
    how: How,
}

/// How an event gets to the server on the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// Not yet.
    CutOff,
    /// As soon as somebody asks for it.
    Missing,
    /// It is there.
    Came,
}

/// Where a sync gives nothing from before some place of a room's timeline,
/// since its server lacks something there.
#[derive(Default)]
pub(super) struct Hole {
    /// How many of the events that have come are before it.
    pub(super) at: usize,
    /// The positions of what it lacks.
    pub(super) lacks: Vec<usize>,
}

impl Hole {
    /// Stands for it in the inbox of a device.
    fn item(room: &RoomId, lacks: &[usize]) -> SyncItem {
        SyncItem::Gap {
            room_id: room.clone(),
            gap: TimelineGap::new(json!(lacks).to_string()),
        }
    }

    /// Notes that there is one after `at` events, which `gap` stands for.
    pub(super) fn add(&mut self, at: usize, gap: &TimelineGap) {
        self.at = at;
        let lacks = serde_json::from_str::<Vec<usize>>(gap.as_str());
        self.lacks.extend(lacks.expect("it was written here"));
    }
}

impl Cuts {
    /// How the event at `position` gets to `user`; `None` when it came at
    /// once.
    fn how(&self, user: &UserId, position: usize) -> Option<How> {
        let late = self.late.get(&position)?;
        (late.side.contains(user) != late.is_from_there).then_some(late.how)
    }

    /// Whether the event at `position` did not come to `user` at once.
    pub(super) fn is_late(&self, user: &UserId, position: usize) -> bool {
        self.how(user, position).is_some()
    }

    /// Where before `end` the events are that did not come to `user` at once.
    pub(super) fn late_before(&self, user: &UserId, end: usize) -> Vec<usize> {
        let late = self.late.range(..end).map(|(position, _)| *position);
        late.filter(|position| self.is_late(user, *position)).collect()
    }

    /// Whether the server of `user` has the event at `position`.
    pub(super) fn has(&self, user: &UserId, position: usize) -> bool {
        self.how(user, position).is_none_or(|how| how == How::Came)
    }

    /// The server of `user` has got the event at `position`.
    fn come(&mut self, user: &UserId, position: usize) {
        let is_late = self.is_late(user, position);
        if let Some(late) = self.late.get_mut(&position).filter(|_| is_late) {
            late.how = How::Came;
        }
    }

    /// `sender` has written what is at `position`.
    pub(super) fn note(&mut self, sender: &UserId, position: usize) {
        if let Some(side) = &self.side {
            let late = Late {
                side: side.clone(),
                is_from_there: side.contains(sender),
                how: How::CutOff,
            };
            self.late.insert(position, late);
        }
    }

    /// The two sides reach each other again, and the `latest` that each has
    /// written come to the other. Says where all is that they have written.
    fn end(&mut self, latest: usize) -> Vec<usize> {
        self.side = None;
        let mut written = Vec::new();
        for is_from_there in [true, false] {
            let waiting = self.late.iter_mut().rev();
            let waiting = waiting.filter(|(_, late)| late.how == How::CutOff && late.is_from_there == is_from_there);
            for (n, (position, late)) in waiting.enumerate() {
                late.how = if n < latest { How::Came } else { How::Missing };
                written.push(*position);
            }
        }
        written.sort_unstable();
        written
    }
}

impl Room {
    /// The latest events of `gap`, `limit` at most: their positions, the
    /// oldest first. What the server of `user` lacks of them it gets now.
    pub(super) fn latest_of(&mut self, gap: &Gap, user: &UserId, limit: usize) -> Vec<usize> {
        // Back to the beginning there is all that the server can get.
        let is_all = gap.first == 0;
        let at_once = (gap.first..gap.end).filter(|position| is_all || !self.cuts.is_late(user, *position));
        let missing: BTreeSet<usize> = at_once.chain(gap.late.iter().copied()).collect();
        let mut page = Vec::new();
        let mut lacks = 0;
        for position in missing.into_iter().rev() {
            let how = self.cuts.how(user, position);
            if how == Some(How::CutOff) {
                continue;
            }
            lacks += usize::from(how == Some(How::Missing));
            if page.len() == limit || lacks > AT_ONCE {
                break;
            }
            page.push(position);
        }
        page.reverse();
        for position in &page {
            self.cuts.come(user, *position);
        }
        if let (Some(first), Some(from)) = (page.first(), self.known_from.get_mut(user)) {
            *from = *first.min(from);
        }
        page
    }
}

impl FakeMatrix {
    /// Test control: the servers of the accounts in `side` and of all others in
    /// `room` cannot reach each other from now on.
    pub fn cut_off(&self, room: &RoomId, side: &[&UserId]) -> Result<()> {
        let mut server = self.lock();
        let side = side.iter().map(|user| (*user).clone()).collect();
        server.room_mut(room)?.cuts.side = Some(side);
        Ok(())
    }

    /// Test control: all that is in `room` and not deleted, as the device of
    /// `reader` gets it once its server has it, the oldest first. To look at it
    /// here does not bring anything to a server.
    pub fn everything_in(&self, room: &RoomId, reader: &FakeMatrixClient) -> Result<Vec<RoomEvent>> {
        let server = self.lock();
        let device = reader.me(&server)?;
        let there = server.room(room)?;
        let positions = (0..there.timeline.len()).filter(|position| !there.is_deleted(*position));
        Ok(positions
            .map(|position| there.event_for(room, position, &device))
            .collect())
    }

    /// Test control: the servers in `room` reach each other again. The `latest`
    /// messages that each side has written meanwhile, one at least, come to the
    /// other by themselves, the others when somebody asks for what is missing.
    pub fn reconnect(&self, room: &RoomId, latest: usize) -> Result<()> {
        let mut server = self.lock();
        let written = server.room_mut(room)?.cuts.end(latest.max(1));
        for device in server.devices_in(room)? {
            let (there, user) = (server.room(room)?, &device.0);
            let is = |how: How| {
                let written = written.iter().copied();
                written.filter(move |position| there.cuts.how(user, *position) == Some(how))
            };
            let lacks: Vec<usize> = is(How::Missing).collect();
            let hole = (!lacks.is_empty()).then(|| Hole::item(room, &lacks));
            let came = is(How::Came).map(|position| SyncItem::Timeline(there.event_for(room, position, &device)));
            let items: Vec<SyncItem> = hole.into_iter().chain(came).collect();
            for item in items {
                server.push(&device.0, &device.1, item);
            }
        }
        Ok(())
    }
}
