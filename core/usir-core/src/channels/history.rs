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
use super::{Channel, Inner, Start, first_of, messages};

/// How many events the first request asks for. Each further one asks for twice
/// as many, up to [`LARGEST_PAGE`]: where thousands of members have come one
/// after the other, there is nothing to see for long.
const FIRST_PAGE: usize = 100;
const LARGEST_PAGE: usize = 1000;

/// How many requests are made until there is something to see.
const PAGES: usize = 10;

/// How many are made to get to a certain message, when the server has it.
const PAGES_TO_FETCH: usize = 50;

/// How many events have to be older than the server keeps them, for the older
/// ones not to be asked for. Any server can say any time, so one is not
/// enough.
const OLD_ENOUGH: usize = 3;

/// How many messages of the archive are read at a time to find the gaps among
/// them, and how often that is done in each direction.
const AT_ONCE: usize = 500;
const FAR: usize = 10;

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
        // Whoever has waited here for somebody else finds in the archive what
        // they were to ask for.
        let _asking = channel.asking.lock().await;
        if self.gap(&id, gap).await?.is_none_or(|(_, now)| now != missing) {
            return Ok(Page::Done);
        }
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
        let GapPage { events, left } = page;
        let mut work = Work::on(self, room, Some(channel.clone())).await?;
        let (came, mut rest) = work.fill(&record, &events, left.clone(), size, kept_from).await?;
        work.finish().await?;
        while let Some(Rest { gap, count }) = rest {
            let left = left.as_ref().and_then(|_| gap.marks().gap);
            let mut work = Work::on(self, room, Some(channel.clone())).await?;
            (_, rest) = work.fill(&gap, &events[..count], left, size, kept_from).await?;
            work.finish().await?;
        }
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
        let (time, mut pages) = match self.matrix.event(room, event).await {
            Ok(event) if is_message(&event) => (Some(event.origin_server_ts), PAGES_TO_FETCH),
            // Its server gets it only once somebody asks for what is missing.
            Err(e) if e.kind == ErrorKind::NotFound && e.code != codes::MESSAGE_DELETED => (None, PAGES),
            Err(e) if e.kind != ErrorKind::NotFound => return Err(e),
            _ => return Ok(None),
        };
        for gap in self.gaps_around(&id, time).await? {
            for size in page_sizes() {
                if pages == 0 {
                    return Ok(None);
                }
                pages -= 1;
                let came = match self.fill_page(room, &gap, size).await {
                    Err(e) if e.code == codes::GAP_REFUSED => break,
                    came => came?,
                };
                let here = self.archive.message_of_event(&id, event).await?;
                if here.is_some() {
                    return Ok(here);
                }
                if came == Page::Done && self.gap(&id, &gap).await?.is_none() {
                    break;
                }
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

    /// Where something from `time` may be missing, the likeliest first: at the
    /// next gap after that, since it stands behind what the server had at the
    /// time, or else at an earlier one, for clocks differ. Of what is from no
    /// known time, at the latest one. In the end there is the one before all
    /// messages, however far that is.
    async fn gaps_around(&self, conversation: &ConversationId, time: Option<Timestamp>) -> Result<Vec<MessageId>> {
        let mut found = Vec::new();
        let mut back = Window::Latest { limit: AT_ONCE };
        if let Some(time) = time {
            let mut window = Window::Since {
                position: just_before(time),
                limit: AT_ONCE,
            };
            for n in 0..FAR {
                let page = messages(&*self.archive, conversation, window).await?;
                let (Some(first), Some(last)) = (page.first(), page.last()) else {
                    break;
                };
                if n == 0 {
                    back = Window::Before {
                        anchor: first.id.clone(),
                        limit: AT_ONCE,
                    };
                }
                window = Window::After {
                    anchor: last.id.clone(),
                    limit: AT_ONCE,
                };
                found.extend(gaps_in(&page));
            }
        }
        for _ in 0..FAR {
            let page = messages(&*self.archive, conversation, back).await?;
            let Some(first) = page.first() else {
                break;
            };
            back = Window::Before {
                anchor: first.id.clone(),
                limit: AT_ONCE,
            };
            found.extend(gaps_in(&page).rev());
        }
        let first = first_of(&*self.archive, conversation).await?;
        let is_another = |first: &MessageRecord| first.marks().gap.is_some() && !found.contains(&first.id);
        found.extend(first.filter(is_another).map(|first| first.id));
        Ok(found)
    }
}

/// The gaps among `messages`.
fn gaps_in(messages: &[MessageRecord]) -> impl DoubleEndedIterator<Item = MessageId> {
    let gaps = messages.iter().filter(|message| message.marks().gap.is_some());
    gaps.map(|gap| gap.id.clone())
}

/// The oldest events of a page that goes back further than another gap. After a
/// new login the server does not know what this phone has.
struct Rest {
    /// The other gap, in which something of them may be missing.
    gap: MessageRecord,
    count: usize,
}

impl Work<'_> {
    /// The next gap ahead of this one, up to the one right ahead of the
    /// message at `oldest`.
    async fn gap_ahead(&self, gap: &MessageId, oldest: Timestamp) -> Result<Option<MessageRecord>> {
        let mut anchor = gap.clone();
        loop {
            let window = Window::Before { anchor, limit: AT_ONCE };
            let page = messages(&*self.inner.archive, &self.id, window).await?;
            for message in page.iter().rev() {
                if message.marks().gap.is_some() {
                    return Ok(Some(message.clone()));
                }
                if message.timestamp < oldest {
                    return Ok(None);
                }
            }
            let Some(first) = page.first() else {
                return Ok(None);
            };
            anchor = first.id.clone();
        }
    }

    /// Takes in `page`, the latest of what is missing at `gap`, when `size`
    /// events were asked for; `left` is still missing before them.
    async fn fill(
        &mut self,
        gap: &MessageRecord,
        page: &[RoomEvent],
        mut left: Option<TimelineGap>,
        size: usize,
        kept_from: Option<Timestamp>,
    ) -> Result<(Page, Option<Rest>)> {
        let (is_empty, is_full) = (page.is_empty(), page.len() >= size);
        let mut events: Vec<&RoomEvent> = page.iter().collect();
        let mut start = None;
        let ahead = self.ahead_of(&gap.id).await?;
        let behind = self.behind(&gap.id).await?;
        let next = behind.map_or(gap.timestamp.saturating_add(Duration::from_millis(1)), |m| m.timestamp);
        // The next one can be where that begins.
        let is_encrypted = self.is_encrypted_at(just_before(next)) || events.iter().any(|event| says_encrypted(event));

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

        // Where the archive has something before the gap, it has the others as
        // well, but for those that came late to the server: these are between
        // two that it has, without another gap there. What is before such a
        // gap is for that one. Those behind the gap come twice.
        let (mut here, mut rest) = (Vec::new(), None);
        let known = self.look_up(&events).await?;
        let is_ahead = |message: &MessageRecord| message.timestamp <= gap.timestamp;
        let has = |known: &Option<MessageRecord>| {
            let ahead = known.as_ref().filter(|m| is_ahead(m) && is_proven(m));
            ahead.map(|message| message.timestamp)
        };
        let places: Vec<Option<Timestamp>> = known.iter().map(has).collect();
        let mut news: Vec<(&RoomEvent, Option<MessageRecord>)> = events.into_iter().zip(known).collect();
        if let (Some(last), Some(oldest)) = (places.iter().rposition(Option::is_some), places.iter().flatten().min()) {
            let other = self.gap_ahead(&gap.id, *oldest).await?;
            let after = other.as_ref().map(|gap| gap.timestamp);
            let first = places.iter().position(|place| *place > after).unwrap_or(last + 1);
            let count = page.len() - news.len() + first;
            rest = other.filter(|_| count > 0).map(|gap| Rest { gap, count });
            // An own one that has no place yet goes among those that have.
            let has_place = |(event, known): &(&RoomEvent, Option<MessageRecord>)| {
                known.is_some() || self.echoes.contains_key(&event.event_id)
            };
            let late;
            (here, late) = news.drain(..=last).skip(first).partition(has_place);
            news.splice(..0, late);
            left = None;
        }
        for events in [&mut here, &mut news] {
            events.retain(|(_, known)| known.as_ref().is_none_or(is_ahead));
        }
        let entries: Vec<_> = here.iter().map(entry).collect();
        let places_here = self.lay_out(&entries, None, Next::Nothing).await?;

        // What is still missing stays ahead of them.
        let mut entries = Vec::with_capacity(news.len() + 1);
        if let Some((first, _)) = news.first().filter(|_| left.is_some()) {
            entries.push(Entry {
                time: just_before(first.origin_server_ts),
                known: None,
                is_gap: true,
            });
        }
        entries.extend(news.iter().map(entry));
        let last = ahead.as_ref().map(|ahead| ahead.timestamp);
        let places = self.lay_out(&entries, last, Next::At(next)).await?;
        let of_events = &places[entries.len() - news.len()..];
        match &left {
            Some(left) => self.put_gap(gap.id.clone(), left, places.first().copied().unwrap_or(gap.timestamp)),
            None => self.delete(&gap.id),
        }
        let (events, known): (Vec<_>, Vec<_>) = news.into_iter().unzip();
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
        let (events_here, known_here): (Vec<_>, Vec<_>) = here.into_iter().unzip();
        self.take_in(&events_here, known_here, &places_here).await?;
        let has_news = self.take_in(&events, known, of_events).await?;
        let came = match (left, has_news) {
            (None, _) => Page::Done,
            (Some(_), true) => Page::News { is_full },
            (Some(_), false) if is_empty => Page::Empty,
            (Some(_), false) => Page::Unseen,
        };
        Ok((came, rest))
    }
}

/// `event`, of which the archive has `known`, among others that get places.
fn entry<'a>((event, known): &'a (&RoomEvent, Option<MessageRecord>)) -> Entry<'a> {
    Entry {
        time: event.origin_server_ts,
        known: known.as_ref(),
        is_gap: false,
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
