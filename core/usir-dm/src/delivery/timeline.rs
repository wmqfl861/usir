// SPDX-License-Identifier: AGPL-3.0-only

//! The lines between the messages of a direct chat that say what happened in
//! it ([`TimelineNote`]).
//!
//! The clocks of two phones and of their servers never agree, and a message
//! has the time of the phone that wrote it. A line that says how the chat
//! started or that it is over takes no notice of that: it moves out of the way
//! of a message that would come on the wrong side of it. The messages stay
//! where their clocks put them.

use serde::{Deserialize, Serialize};
use usir_types::archive::{MessageRecord, Mutation, TimelineNote};
use usir_types::{MessageId, Moment, Timestamp, UserId};

use super::{Delivery, Step, millis, timestamp};

/// The IDs of the lines. They sort behind the UUIDs of the messages, so a
/// line comes after a message of the same time.
const STARTED: &str = "started";
const OVER: &str = "over";
const CONFIRMED: &str = "new-identity";

/// The lines that stand at the two ends of the messages.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Ends {
    /// Says that the chat has started: behind the note of the request and
    /// before every other message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    started: Option<Line>,
    /// Says that the chat is over: behind every message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    over: Option<Line>,
    /// One of them is not where the archive has it.
    #[serde(skip)]
    has_moved: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Line {
    note: TimelineNote,
    /// The account that did it.
    by: UserId,
    at: u64,
}

impl Ends {
    /// Takes in those of a backup that this phone does not have, as the
    /// archive does.
    pub(super) fn take_in(&mut self, theirs: Self) {
        self.started = self.started.take().or(theirs.started);
        self.over = self.over.take().or(theirs.over);
    }

    /// Makes room for a message at `place`.
    pub(super) fn make_room(&mut self, place: u64) {
        if let Some(started) = self.started.as_mut().filter(|line| line.at >= place) {
            started.at = place.saturating_sub(1);
            self.has_moved = true;
        }
        if let Some(over) = self.over.as_mut().filter(|line| line.at < place) {
            over.at = place;
            self.has_moved = true;
        }
    }
}

impl Delivery {
    /// The ID of the line that says that a chat has started.
    pub fn started_id() -> MessageId {
        MessageId::new(STARTED)
    }

    /// The request was accepted `at` that time, as far as this phone knows, by
    /// the account `by`. When the chat was over, it goes on.
    pub fn note_started(&mut self, by: &UserId, at: Timestamp) -> Step {
        let mut step = Step::default();
        self.go_on(&mut step);
        if self.state.ends.started.is_none() {
            let at = millis(at).max(self.state.earliest);
            self.state.clock = self.state.clock.max(at);
            self.state.ends.started = Some(Line {
                note: TimelineNote::ChatStarted,
                by: by.clone(),
                at,
            });
            self.state.ends.has_moved = true;
        }
        self.finish(&mut step);
        step
    }

    /// The chat is over since `at`, as far as this phone knows: `note` says
    /// how it came to that, and `by` is the account that did it.
    pub fn note_over(&mut self, note: TimelineNote, by: &UserId, at: Timestamp) -> Step {
        let mut step = Step::default();
        self.state.ends.over = Some(Line {
            note,
            by: by.clone(),
            at: millis(at).max(self.state.clock + 1),
        });
        self.state.ends.has_moved = true;
        self.finish(&mut step);
        step
    }

    /// Has the lines that came with a backup fit what this phone has of the
    /// chat. `places` are those of the first and of the last message; the note
    /// of the request is none of them. The chat `is_over`, or goes on.
    pub fn fit_lines(&mut self, places: &[Timestamp], is_over: bool) -> Step {
        let mut step = Step::default();
        if !is_over {
            self.go_on(&mut step);
        }
        for place in places {
            self.state.ends.make_room(millis(*place));
        }
        self.finish(&mut step);
        step
    }

    /// The chat is not over, whatever was said before.
    fn go_on(&mut self, step: &mut Step) {
        if self.state.ends.over.take().is_some() {
            step.mutations.push(Mutation::DeleteMessage {
                conversation: self.chat.conversation.clone(),
                id: MessageId::new(OVER),
            });
        }
    }

    /// The user confirmed a new identity of the peer: what this phone sends
    /// from now on goes to that one.
    pub fn note_confirmed(&mut self, now: impl Into<Moment>) -> Step {
        let mut step = Step::default();
        let at = self.tick(now.into());
        let id = MessageId::new(format!("{CONFIRMED}-{at}"));
        step.mutations
            .push(self.line(id, &self.chat.me, at, TimelineNote::PeerConfirmed));
        self.finish(&mut step);
        step
    }

    /// Writes the lines at the ends that are not where the archive has them.
    pub(super) fn write_ends(&mut self, step: &mut Step) {
        if !std::mem::take(&mut self.state.ends.has_moved) {
            return;
        }
        let Ends { started, over, .. } = &self.state.ends;
        for (id, line) in [(STARTED, started), (OVER, over)] {
            if let Some(Line { note, by, at }) = line {
                step.mutations
                    .push(self.line(MessageId::new(id), by, *at, note.clone()));
            }
        }
    }

    fn line(&self, id: MessageId, by: &UserId, at: u64, note: TimelineNote) -> Mutation {
        let conversation = self.chat.conversation.clone();
        Mutation::PutMessage(MessageRecord::of_note(
            conversation,
            id,
            by.clone(),
            timestamp(at),
            note,
        ))
    }
}
