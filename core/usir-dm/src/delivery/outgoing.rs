// SPDX-License-Identifier: AGPL-3.0-only

//! What this phone has for the peer until the peer confirms it: its messages,
//! and that the user took one back. Both have their numbers from one count.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use usir_types::content::files_of;
use usir_types::{EventId, MessageId, Timestamp};

use super::{Channel, OutgoingState, OutgoingStatus, Path, ServerUse};

/// How many copies of one message on the server this phone remembers. There
/// is another one when the peer did not fetch the last one for days or has
/// another phone, so the server has dropped the oldest long since.
const COPIES_KEPT: usize = 16;

/// A message, or the recall of one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Outgoing {
    /// The message that this is, or that the user took back.
    pub id: MessageId,
    /// The clock of that message.
    pub clock: u64,
    /// The number in the current epoch, once a path got it in that epoch.
    pub seq: Option<u64>,
    pub slot: Slot,
    /// When the server took the last copy with the number above, by its
    /// clock, as long as that may still come across.
    pub posted: Option<Timestamp>,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum What {
    Message(Message),
    Recall {
        /// The number of the message in the current epoch, if it has one.
        /// The peer counts it as received: the message may never arrive.
        message_seq: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Message {
    pub content: Map<String, Value>,
    pub reply_to: Option<MessageId>,
    /// [`super::Unconfirmed::exception`].
    pub exception: Option<bool>,
    /// [`OutgoingStatus::paths`], without a post that is under way.
    pub paths: BTreeSet<Path>,
    /// [`OutgoingStatus::events`].
    pub events: Vec<EventId>,
    /// Another phone of this account had it before this one, and may have
    /// sent it since.
    pub had_elsewhere: bool,
    /// [`super::Unconfirmed::largest_file`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub largest_file: Option<u64>,
    /// The server has its files for the next post, and `content` says where.
    #[serde(default)]
    pub is_uploaded: bool,
    /// Its files take long on the channel that it went on: it goes to the
    /// server as well.
    #[serde(skip)]
    pub is_beside: bool,
}

/// Where a message or a recall is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Slot {
    /// It waits for a path.
    Pending,
    /// The caller gives it to the server as `attempt`. While a try is under
    /// way, it has `begun`, and nobody knows whether the server has it.
    Posting {
        attempt: u64,
        begun: bool,
    },
    /// Sent on this channel.
    OnChannel(u64),
    OnServer,
    /// The server dropped it before the peer got it.
    NotReceived,
    /// It came with a backup file, and the user has not said whether it goes.
    /// Only for a message.
    FromBackup,
}

impl Outgoing {
    pub fn message(&self) -> Option<&Message> {
        match &self.what {
            What::Message(message) => Some(message),
            What::Recall { .. } => None,
        }
    }

    pub fn message_mut(&mut self) -> Option<&mut Message> {
        match &mut self.what {
            What::Message(message) => Some(message),
            What::Recall { .. } => None,
        }
    }

    /// Whether it waits for a path. One that the server is to take does not,
    /// and neither does one that waits for the user.
    pub fn is_waiting(&self) -> bool {
        matches!(self.slot, Slot::Pending | Slot::NotReceived)
    }

    /// Whether it is on a way, on which it has a number.
    pub fn is_on_a_way(&self) -> bool {
        matches!(self.slot, Slot::Posting { .. } | Slot::OnChannel(_) | Slot::OnServer)
    }

    /// Whether the server may take it, once it has its files.
    pub fn is_for(&self, server: ServerUse) -> bool {
        match &self.what {
            What::Message(message) => server.takes(message.exception == Some(true)),
            What::Recall { .. } => server >= ServerUse::Recalls,
        }
    }

    /// Whether the server has the files that it goes there with, if any.
    pub fn is_ready(&self) -> bool {
        !self.has_files() || self.message().is_some_and(|message| message.is_uploaded)
    }

    /// Whether it goes to the server beside the channel that it went on.
    pub fn is_beside(&self) -> bool {
        self.message().is_some_and(|message| message.is_beside)
    }

    /// Whether the server is to have it as soon as it can: no channel has it,
    /// or that is not enough.
    pub fn is_for_post(&self) -> bool {
        match self.slot {
            Slot::Pending => true,
            Slot::OnChannel(_) => self.is_beside(),
            _ => false,
        }
    }

    /// Whether it is a message with files.
    pub fn has_files(&self) -> bool {
        self.largest_file().is_some()
    }

    fn largest_file(&self) -> Option<u64> {
        self.message()?.largest_file
    }

    /// Whether `channel` takes it, with its files.
    pub fn goes_on(&self, channel: &Channel) -> bool {
        self.largest_file()
            .is_none_or(|size| channel.file_limit.is_some_and(|limit| size <= limit))
    }

    /// Whether `channel` takes it as far as this phone knows by now.
    pub fn may_go_on(&self, channel: &Channel) -> bool {
        channel.file_limit.is_none() || self.goes_on(channel)
    }

    /// Whether it is the recall of a message, and neither the server nor a
    /// channel has it.
    pub fn is_untold(&self) -> bool {
        self.message().is_none() && matches!(self.slot, Slot::Pending | Slot::Posting { .. })
    }

    fn is_under_way(&self) -> bool {
        matches!(self.slot, Slot::Posting { begun: true, .. })
    }

    /// Whether the message may be anywhere but on this phone.
    pub fn may_have_left(&self) -> bool {
        let left = |message: &Message| message.had_elsewhere || !message.paths.is_empty();
        self.is_under_way() || self.message().is_none_or(left)
    }

    /// Gives up the way that it is on: it waits for a path again. Nobody will
    /// say what became of a post that is under way. Another copy on the server
    /// costs nothing, but for one with files: the copy that is there does.
    pub fn wait_again(&mut self) {
        let under_way = self.is_under_way();
        if let Some(message) = self.message_mut() {
            message.paths.extend(under_way.then_some(Path::Server));
            message.is_beside = false;
        }
        self.slot = if self.has_files() && self.posted.is_some() {
            Slot::OnServer
        } else {
            Slot::Pending
        };
    }

    /// The same, and it has no number in the epoch that begins.
    pub fn number_anew(&mut self) {
        self.seq = None;
        self.posted = None;
        if let What::Recall { message_seq } = &mut self.what {
            *message_seq = None;
        }
        // What the server dropped waits until the peer shows up, and what came
        // with a backup until the user says so. A recall went to one phone
        // alone, and the peer may have another one now.
        let stays = matches!(self.slot, Slot::NotReceived | Slot::FromBackup);
        if !stays || self.message().is_none() {
            self.wait_again();
        }
    }

    /// What became of the message; `None` for a recall.
    pub fn status(&self) -> Option<OutgoingStatus> {
        let message = self.message()?;
        let mut paths = message.paths.clone();
        paths.extend(self.is_under_way().then_some(Path::Server));
        Some(OutgoingStatus {
            state: match self.slot {
                Slot::Posting { .. } if message.is_beside => OutgoingState::Transferring,
                Slot::Pending | Slot::Posting { .. } => OutgoingState::Pending,
                Slot::OnChannel(_) if self.has_files() && self.posted.is_none() => OutgoingState::Transferring,
                Slot::OnChannel(_) | Slot::OnServer => OutgoingState::Sent,
                Slot::NotReceived => OutgoingState::NotReceived,
                Slot::FromBackup => OutgoingState::FromBackup,
            },
            paths,
            events: message.events.clone(),
        })
    }

    /// Makes this the recall of the message, and returns what became of the
    /// message up to now; `None` when it is one already.
    pub fn take_back(&mut self) -> Option<OutgoingStatus> {
        let status = self.status()?;
        self.what = What::Recall {
            message_seq: self.seq.take(),
        };
        self.slot = Slot::Pending;
        self.posted = None;
        Some(status)
    }
}

/// How large the largest file of a message with this content is, if it has
/// any.
pub(super) fn largest_file(content: &Value) -> Option<u64> {
    files_of(content).iter().map(|file| file.size).max()
}

/// Notes that the server has the copy `event` of a message. `false` when that
/// is known.
pub(super) fn note_copy(paths: &mut BTreeSet<Path>, events: &mut Vec<EventId>, event: &EventId) -> bool {
    if events.contains(event) {
        return false;
    }
    paths.insert(Path::Server);
    events.push(event.clone());
    if events.len() > COPIES_KEPT {
        events.remove(0);
    }
    true
}

/// The numbers of one epoch, from 1 upward.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Numbers {
    next: u64,
    /// Those below `next` that nothing has: what had them never left this
    /// phone. Without them the peer would wait for a message forever.
    free: BTreeSet<u64>,
}

impl Default for Numbers {
    fn default() -> Self {
        Self {
            next: 1,
            free: BTreeSet::new(),
        }
    }
}

impl Numbers {
    /// The lowest number that nothing has.
    pub fn take(&mut self) -> u64 {
        self.free.pop_first().unwrap_or_else(|| {
            self.next += 1;
            self.last()
        })
    }

    /// What had the number `seq` never left this phone.
    pub fn give_back(&mut self, seq: u64) {
        self.free.insert(seq);
        while self.free.remove(&self.last()) {
            self.next -= 1;
        }
    }

    /// The highest number that something has or had; 0 when nothing did.
    pub fn last(&self) -> u64 {
        self.next - 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_comes_back_goes_to_the_next() {
        let mut numbers = Numbers::default();
        assert_eq!(numbers.last(), 0);
        let taken: Vec<u64> = (0..5).map(|_| numbers.take()).collect();
        assert_eq!(taken, [1, 2, 3, 4, 5]);
        numbers.give_back(4);
        numbers.give_back(2);
        assert_eq!(numbers.last(), 5);
        assert_eq!([numbers.take(), numbers.take(), numbers.take()], [2, 4, 6]);
        // The highest ones are as if they had never been taken.
        numbers.give_back(5);
        assert_eq!(numbers.last(), 6);
        numbers.give_back(6);
        assert_eq!(numbers.last(), 4);
        assert_eq!(numbers.take(), 5);
        for seq in 1..=5 {
            numbers.give_back(seq);
        }
        assert_eq!(numbers, Numbers::default());
    }

    #[test]
    fn the_oldest_copies_are_forgotten() {
        let copy = |n: usize| EventId::new(format!("${n}"));
        let (mut paths, mut events) = (BTreeSet::from([Path::Direct]), Vec::new());
        for n in 0..=COPIES_KEPT {
            assert!(note_copy(&mut paths, &mut events, &copy(n)));
            assert!(!note_copy(&mut paths, &mut events, &copy(n)));
        }
        assert_eq!(events, (1..=COPIES_KEPT).map(copy).collect::<Vec<_>>());
        assert_eq!(paths, BTreeSet::from([Path::Direct, Path::Server]));
    }
}
