// SPDX-License-Identifier: AGPL-3.0-only

//! What is missing of a channel, asked of the server from the latest on back:
//! as far as the server keeps it and it is for this account, and no further.

use std::time::Duration;

use usir_community::events::ChannelKind;
use usir_types::archive::{MessageRecord, Window};
use usir_types::matrix::{GapPage, RoomEvent, TimelineGap, codes};
use usir_types::{ConversationId, ErrorKind, EventId, MessageId, Result, RoomId, Timestamp, UsirError};

use super::arrivals::{begins_with_nothing, just_before};
use super::stamp::is_proven;
use super::work::{Entry, Next, Work, is_creation, is_join_of, is_message, says_encrypted, turns_encryption_on};
use super::{Channel, Inner, Start, messages};

/// How many events the first request asks for. Each further one asks for twice
/// as many, up to [`LARGEST_PAGE`]: where thousands of members have come one
/// after the other, there is nothing to see for long.
const FIRST_PAGE: usize = 100;
const LARGEST_PAGE: usize = 1000;

/// How many requests are made until there is something to see.
const PAGES: usize = 10;

/// How many are made to get to a certain message.
const PAGES_TO_FETCH: usize = 50;

/// How many events have to be older than the server keeps them, for the older
/// ones not to be asked for. Any server can say any time, so one is not
/// enough.
const OLD_ENOUGH: usize = 3;

/// How far behind the time of a message its gap can be.
const NEAR: usize = 100;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// What came of one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Page {
    /// Nothing is missing there any more, or somebody else is at it.
    Done,
    /// There is something new to see. A page that is not full may have been
    /// the last.
    News { is_full: bool },
    /// There is nothing to see among what came.
    Unseen,
    /// Nothing came at all.
    Empty,
}

/// How many events the requests ask for, one after the other.
pub(super) fn page_sizes() -> impl Iterator<Item = usize> {
    std::iter::successors(Some(FIRST_PAGE), |size| Some((size * 2).min(LARGEST_PAGE)))
}

impl Inner {
    /// Asks for the latest of what is missing at `gap`, until there is
    /// something to see. When that may have been all, asks once more: servers
    /// say so only when nothing comes.
    pub(super) async fn fill(&self, room: &RoomId, gap: &MessageId) -> Result<()> {
        let mut is_empty = true;
        for size in page_sizes().take(PAGES) {
            match self.fill_page(room, gap, size).await? {
                Page::Done | Page::News { is_full: true } => return Ok(()),
                Page::News { is_full: false } => {
                    self.fill_page(room, gap, FIRST_PAGE).await?;
                    return Ok(());
                }
                Page::Unseen => is_empty = false,
                Page::Empty => {}
            }
        }
        if is_empty {
            // It says that there is more, and never shows any.
            self.give_up(room, gap).await?;
        }
        Ok(())
    }

    /// Makes one request for what is missing at `gap`.
    pub(super) async fn fill_page(&self, room: &RoomId, gap: &MessageId, size: usize) -> Result<Page> {
        let id = ConversationId::of_channel(room);
        let Some((_, missing)) = self.gap(&id, gap).await? else {
            return Ok(Page::Done);
        };
        let channel = self.channel(room).await?.ok_or_else(not_there)?;
        let kept_from = self.kept_from(room, &channel).await;
        let behind = Window::After {
            anchor: gap.clone(),
            limit: OLD_ENOUGH,
        };
        let behind = messages(&*self.archive, &id, behind).await?;
        // One that the server does not have yet stays behind everything, for
        // however long.
        let behind = behind.iter().filter(|message| message.event_id.is_some());
        if is_too_old(behind.map(MessageRecord::sent_at), kept_from) {
            self.give_up(room, gap).await?;
            return Ok(Page::Done);
        }
        let page = match self.matrix.fill_gap(room, &missing, size).await {
            Err(e) if e.code == codes::GAP_REFUSED && self.is_first(&id, gap).await? => {
                self.give_up(room, gap).await?;
                return Ok(Page::Done);
            }
            page => page?,
        };

        let _writing = self.writing.lock().await;
        let Some((record, _)) = self.gap(&id, gap).await?.filter(|(_, now)| *now == missing) else {
            return Ok(Page::Done);
        };
        let mut work = Work::on(self, room, Some(channel)).await?;
        let came = work.fill(&record, page, size, kept_from).await?;
        work.finish().await?;
        Ok(came)
    }

    /// The gap with this ID, and what is missing there.
    async fn gap(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<(MessageRecord, TimelineGap)>> {
        let record = self.archive.message(conversation, id).await?;
        Ok(record.and_then(|record| record.marks().gap.map(|gap| (record, gap))))
    }

    async fn is_first(&self, conversation: &ConversationId, message: &MessageId) -> Result<bool> {
        let before = Window::Before {
            anchor: message.clone(),
            limit: 1,
        };
        Ok(messages(&*self.archive, conversation, before).await?.is_empty())
    }

    /// The server does not have what is missing at `gap` any more.
    async fn give_up(&self, room: &RoomId, gap: &MessageId) -> Result<()> {
        let _writing = self.writing.lock().await;
        let id = ConversationId::of_channel(room);
        if self.gap(&id, gap).await?.is_none() {
            return Ok(());
        }
        let mut work = Work::on(self, room, None).await?;
        if work.ahead_of(gap).await?.is_none() {
            work.about.start = Some(Start::Deleted);
        }
        work.delete(gap);
        work.finish().await
    }

    /// Since when the server has the messages of a channel. `None` when it
    /// keeps them, or when this phone does not know.
    async fn kept_from(&self, room: &RoomId, channel: &Channel) -> Option<Timestamp> {
        if channel.kind != ChannelKind::Chat {
            return None;
        }
        let server = self.server.borrow().as_ref()?.retention;
        let state = self.matrix.state(room, "m.room.retention", "").await.ok()?;
        let stated = state.and_then(|state| state["max_lifetime"].as_u64());
        let stated = stated.map(|lifetime| lifetime / DAY.as_millis() as u64);
        // As the server reckons (`retention/policy.py`).
        let days = stated.filter(|days| *days > 0);
        let days = days.or(server.community_days_default.map(u64::from))?;
        let most = server.community_days_max.map_or(u64::MAX, u64::from);
        let days = u32::try_from(days.min(most).max(1)).unwrap_or(u32::MAX);
        Some(self.clock.now().saturating_sub(DAY * days))
    }

    /// See [`super::Channels::fetch`].
    pub(super) async fn fetch(&self, room: &RoomId, event: &EventId) -> Result<Option<MessageRecord>> {
        let id = ConversationId::of_channel(room);
        let here = self.archive.message_of_event(&id, event).await?;
        if here.is_some() {
            return Ok(here);
        }
        let Some(found) = self.event(room, event).await? else {
            return Ok(None);
        };
        let Some(gap) = self.gap_behind(&id, found.origin_server_ts).await? else {
            return Ok(None);
        };
        for size in page_sizes().take(PAGES_TO_FETCH) {
            let came = self.fill_page(room, &gap, size).await?;
            let here = self.archive.message_of_event(&id, event).await?;
            if here.is_some() || came == Page::Done && self.gap(&id, &gap).await?.is_none() {
                return Ok(here);
            }
        }
        Ok(None)
    }

    /// `event` of the server, if it is a message and this account gets it.
    pub(super) async fn event(&self, room: &RoomId, event: &EventId) -> Result<Option<RoomEvent>> {
        match self.matrix.event(room, event).await {
            Ok(event) => Ok(Some(event).filter(is_message)),
            Err(e) if e.kind == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The gap in which something from `time` is missing: the next one after
    /// that, or else the one before all messages.
    async fn gap_behind(&self, conversation: &ConversationId, time: Timestamp) -> Result<Option<MessageId>> {
        let windows = [(just_before(time), NEAR), (Timestamp::from_millis(i64::MIN), 1)];
        for (position, limit) in windows {
            let near = Window::Since { position, limit };
            let near = messages(&*self.archive, conversation, near).await?;
            let gap = near.into_iter().find(|message| message.marks().gap.is_some());
            if let Some(gap) = gap {
                return Ok(Some(gap.id));
            }
        }
        Ok(None)
    }
}

impl Work<'_> {
    /// Takes in what came of what is missing at `gap`, when `size` events were
    /// asked for.
    async fn fill(
        &mut self,
        gap: &MessageRecord,
        page: GapPage,
        size: usize,
        kept_from: Option<Timestamp>,
    ) -> Result<Page> {
        let GapPage { events, mut left } = page;
        let (is_empty, is_full) = (events.is_empty(), events.len() >= size);
        let mut events: Vec<&RoomEvent> = events.iter().collect();
        let mut start = None;
        let ahead = self.ahead_of(&gap.id).await?;
        let behind = self.behind(&gap.id).await?;
        let next = behind.map_or(gap.timestamp.saturating_add(Duration::from_millis(1)), |m| m.timestamp);
        let is_encrypted = self.is_encrypted_at(next) || events.iter().any(|event| says_encrypted(event));

        // What is older than the server keeps it is on its way out.
        if is_too_old(events.iter().map(|event| event.origin_server_ts), kept_from) {
            let is_kept = |event: &&RoomEvent| Some(event.origin_server_ts) >= kept_from;
            events.drain(..events.iter().position(is_kept).unwrap_or(events.len()));
            (left, start) = (None, Some(Start::Deleted));
        }

        // What was before the account came is not for it, unless it has the
        // keys.
        if let Some(at) = events.iter().rposition(|event| is_join_of(event, &self.inner.me))
            && !begins_with_nothing(&events[..at])
        {
            let turned_on = events.iter().position(|event| turns_encryption_on(event));
            let was_encrypted = turned_on.map_or(is_encrypted, |turned_on| turned_on < at);
            if let Some(reason) = self.without_history(events[at], was_encrypted).await? {
                events.drain(..at);
                (left, start) = (None, Some(Start::Joined(reason)));
            }
        }

        // From the first one on that the archive has before the gap, it has
        // the others as well. Those behind the gap come twice.
        let mut known = self.look_up(&events).await?;
        let is_ahead = |message: &MessageRecord| message.timestamp <= gap.timestamp;
        let has = |known: &Option<MessageRecord>| known.as_ref().is_some_and(|m| is_ahead(m) && is_proven(m));
        if let Some(at) = known.iter().rposition(has) {
            events.drain(..=at);
            known.drain(..=at);
            left = None;
        }
        let is_new: Vec<bool> = known.iter().map(|k| k.as_ref().is_none_or(is_ahead)).collect();
        let (mut news, mut seen) = (is_new.iter(), is_new.iter());
        events.retain(|_| news.next() == Some(&true));
        known.retain(|_| seen.next() == Some(&true));

        // What is still missing stays ahead of them.
        let first_time = events
            .first()
            .map_or(gap.timestamp, |event| just_before(event.origin_server_ts));
        let mut entries = Vec::with_capacity(events.len() + 1);
        if left.is_some() && !events.is_empty() {
            entries.push(Entry {
                time: first_time,
                known: None,
                is_gap: true,
            });
        }
        entries.extend(events.iter().zip(&known).map(|(event, known)| Entry {
            time: event.origin_server_ts,
            known: known.as_ref(),
            is_gap: false,
        }));
        let last = ahead.as_ref().map(|ahead| ahead.timestamp);
        let places = self.lay_out(&entries, last, Next::At(next)).await?;
        let of_events = &places[entries.len() - events.len()..];
        match &left {
            Some(left) => self.put_gap(gap.id.clone(), left, places.first().copied().unwrap_or(gap.timestamp)),
            None => self.delete(&gap.id),
        }
        let begins = events.iter().any(|event| is_creation(event));
        if left.is_none() && (ahead.is_none() || begins) {
            // Without any reason it ends where this phone had been before.
            let reached = if begins { Some(Start::Beginning) } else { start };
            self.about.start = reached.or(self.about.start).or(Some(Start::Deleted));
        }

        // Before one that turned it on, messages were not encrypted.
        let from = match events.iter().position(|event| turns_encryption_on(event)) {
            Some(at) => Some(of_events[at]),
            None => places.first().copied().filter(|_| is_encrypted),
        };
        if let Some(from) = from {
            self.is_encrypted_from(from);
        }
        self.look_around().await?;
        let has_news = self.take_in(&events, known, of_events).await?;
        Ok(match (left, has_news) {
            (None, _) => Page::Done,
            (Some(_), true) => Page::News { is_full },
            (Some(_), false) if is_empty => Page::Empty,
            (Some(_), false) => Page::Unseen,
        })
    }
}

/// Whether `times`, the oldest first, begin before `kept_from`.
fn is_too_old(times: impl Iterator<Item = Timestamp>, kept_from: Option<Timestamp>) -> bool {
    let Some(kept_from) = kept_from else {
        return false;
    };
    let mut times = times.take(OLD_ENOUGH).peekable();
    times.peek().is_some() && times.all(|time| time < kept_from)
}

pub(super) fn not_there() -> UsirError {
    UsirError::not_found("the account is not in this channel")
}
