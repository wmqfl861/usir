// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of the user among those that the server shows.
//!
//! One that this phone has sent is in the archive before the server says where
//! it is among the others. When its event comes, it goes there; until then it
//! stays after everything that comes ([`Work::tail`]). Without that the user
//! would have it twice, once as sent and once as come.

use std::time::Duration;

use usir_types::archive::{Marks, MessageRecord, Window};
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::{MessageId, Result, Timestamp};

use super::stamp::{NUMBER, digest, is_proven, said, stamp};
use super::work::{Work, is_message};
use super::{messages, places};

/// How many messages are read at a time to find those on their way.
const AT_ONCE: usize = 50;

/// How far ahead of the server's clock that of the phone can be, when nothing
/// but its text tells of which message an event is.
const CLOCKS_DIFFER: Duration = Duration::from_secs(5 * 60);

impl Work<'_> {
    /// What the archive has of each of `events`, at the place where that is.
    /// For the event of an own message that has not got its place yet there is
    /// nothing; [`Self::take_in`] puts it there.
    pub(super) async fn look_up(&mut self, events: &[&RoomEvent]) -> Result<Vec<Option<MessageRecord>>> {
        let mut found = Vec::with_capacity(events.len());
        for event in events {
            let known = match is_message(event) {
                true => self.inner.archive.message_of_event(&self.id, &event.event_id).await?,
                false => self.line_of(event).await?,
            };
            // What an old backup says of it gives way to the message itself.
            let is_unplaced = |message: &MessageRecord| message.marks().unplaced && is_proven(message);
            if known.as_ref().is_some_and(is_unplaced)
                && let Some(message) = known
            {
                self.echoes.insert(event.event_id.clone(), message);
                found.push(None);
            } else {
                found.push(known);
            }
        }
        // Those that the server names go first, and what is left may be found
        // by what it says.
        for by_id in [true, false] {
            for (event, known) in events.iter().zip(&found) {
                if known.is_none()
                    && !self.echoes.contains_key(&event.event_id)
                    && let Some(message) = self.sent_as(event, by_id).await?
                {
                    self.echoes.insert(event.event_id.clone(), message);
                }
            }
        }
        Ok(found)
    }

    /// The own message on its way that is `event` now: the one that the server
    /// names, or else one that says the same and may be there.
    pub(super) async fn sent_as(&self, event: &RoomEvent, by_id: bool) -> Result<Option<MessageRecord>> {
        if event.sender != self.inner.me || !is_message(event) || event.sent_as.is_some() != by_id {
            return Ok(None);
        }
        let is_numbered = event.content.get(NUMBER).is_some();
        let now = self.inner.clock.now();
        for out in &self.outs {
            let may_be_it = match &event.sent_as {
                Some(id) => *id == out.message,
                None => out.tried.is_some_and(|tried| {
                    // The server still names what this device has sent.
                    let is_unnamed = !out.is_same_for(&self.inner.device, now);
                    is_numbered || is_unnamed && tried <= event.origin_server_ts.saturating_add(CLOCKS_DIFFER)
                }),
            };
            if !may_be_it || self.echoes.values().any(|message| message.id == out.message) {
                continue;
            }
            let message = self.inner.archive.message(&self.id, &out.message).await?;
            let says_the_same = |message: &MessageRecord| match &out.taken_back {
                // Nobody but the server says here which one it is to delete.
                Some(says) => *says == digest(&event.content),
                None => by_id || said(message) == event.content,
            };
            if let Some(message) = message.filter(says_the_same) {
                return Ok(Some(message));
            }
        }
        Ok(None)
    }

    /// The own `message` is `event`, which is at `place`.
    pub(super) fn put_at(&mut self, mut message: MessageRecord, event: &RoomEvent, place: Timestamp) -> Result<()> {
        let sent_at = event.origin_server_ts;
        let out = self.outs.iter().find(|out| out.message == message.id);
        let is_taken_back = out.is_some_and(|out| out.taken_back.is_some());
        // Then this says what the archive does not know any more.
        let says = match is_taken_back {
            true => &event.content,
            false => &message.content,
        };
        let by_its_key = match &event.encryption {
            EventEncryption::Decrypted { room_key, .. } => stamp(room_key, says),
            _ => None,
        };
        let marks = Marks {
            sent_at: (sent_at != place).then_some(sent_at),
            stamp: by_its_key.or(message.marks().stamp),
            ..Marks::default()
        };
        message.timestamp = place;
        message.event_id = Some(event.event_id.clone());
        let marked = message.set_marks(&marks);
        debug_assert!(marked, "what has a msgtype is an object");
        self.outs.retain(|out| out.message != message.id);
        self.was_active_at(sent_at);
        self.replace(message.clone());
        match is_taken_back {
            true => self.want_back(&message, Some(&event.content), None),
            false => Ok(()),
        }
    }

    /// The last message that stays in front of what comes now, and the own
    /// ones after it that go along behind that, the oldest first.
    pub(super) async fn tail(&self) -> Result<(Option<MessageRecord>, Vec<MessageRecord>)> {
        let mut tail = Vec::new();
        let mut window = Window::Latest { limit: 1 };
        loop {
            let page = messages(&*self.inner.archive, &self.id, window).await?;
            let Some(first) = page.first() else {
                tail.reverse();
                return Ok((None, tail));
            };
            window = Window::Before {
                anchor: first.id.clone(),
                limit: AT_ONCE,
            };
            for message in page.into_iter().rev() {
                if self.echoes.values().any(|echo| echo.id == message.id) {
                    continue;
                }
                if !self.goes_along(&message) {
                    tail.reverse();
                    return Ok((Some(message), tail));
                }
                tail.push(message);
            }
        }
    }

    /// Whether `message` goes behind what comes now: one that is to go does,
    /// and one that went only just now.
    fn goes_along(&self, message: &MessageRecord) -> bool {
        let is_to_go = |id: &MessageId| self.outs.iter().any(|out| out.message == *id && out.waits());
        let went_just_now = || {
            let (queue, now) = (&self.inner.queue, self.inner.clock.now());
            message.marks().unplaced && queue.is_behind(self.room, &message.id, now)
        };
        is_to_go(&message.id) || went_just_now()
    }

    /// Moves `tail` behind `last`.
    pub(super) fn put_behind(&mut self, last: Timestamp, tail: Vec<MessageRecord>) {
        let places = tail.iter().map(|message| message.timestamp.as_millis());
        let places = places::after(Some(last.as_millis()), places, i64::MAX);
        for (mut message, place) in tail.into_iter().zip(places) {
            let place = Timestamp::from_millis(place);
            if place == message.timestamp {
                continue;
            }
            let marked = message.set_marks(&Marks {
                sent_at: Some(message.sent_at()),
                ..message.marks()
            });
            debug_assert!(marked, "what has a msgtype is an object");
            message.timestamp = place;
            self.replace(message);
        }
    }

    /// Whether the user has written `message`. Gaps and lines between the
    /// messages are of nobody.
    pub(super) fn is_own(&self, message: &MessageRecord) -> bool {
        message.sender == self.inner.me && !message.is_note() && message.marks().gap.is_none()
    }

    /// The user has seen `message` and everything before it.
    pub(super) async fn has_seen(&mut self, message: MessageRecord) -> Result<()> {
        // Where the phone itself has put a message, others can still come
        // before it.
        let is_unplaced = |message: &MessageRecord| {
            let has_place = message.event_id.is_some() && !message.marks().unplaced;
            self.is_own(message) && !has_place
        };
        let mut page = vec![message];
        loop {
            if let Some(seen) = page.iter().rfind(|message| !is_unplaced(message)) {
                return self.read_up_to(seen.timestamp).await;
            }
            let Some(first) = page.first() else {
                return Ok(());
            };
            let window = Window::Before {
                anchor: first.id.clone(),
                limit: AT_ONCE,
            };
            page = messages(&*self.inner.archive, &self.id, window).await?;
        }
    }
}
