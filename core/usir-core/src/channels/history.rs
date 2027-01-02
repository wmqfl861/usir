// SPDX-License-Identifier: AGPL-3.0-only

//! What is missing of a channel, asked of the server from the latest on back:
//! as far as the server keeps it and it is for this account, and no further.

use std::time::Duration;

use usir_community::events::ChannelKind;
use usir_types::archive::{MessageRecord, Window};
use usir_types::matrix::{RoomEvent, TimelineGap, codes};
use usir_types::{ConversationId, ErrorKind, EventId, MessageId, Result, RoomId, Timestamp, UsirError};

use super::arrivals::{begins_with_nothing, just_before};
use super::stamp::{is_placed, is_proven};
use super::work::{Entry, Where, Work, is_creation, is_join_of, is_message, says_encrypted, turns_encryption_on};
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
        let asking = self.asking(room);
        let _asking = asking.lock().await;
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

        let writing = self.writing.lock().await;
        let Some((record, _)) = self.gap(&id, gap).await?.filter(|(_, now)| *now == missing) else {
            return Ok(Page::Done);
        };
        let part = Part {
            events: &page.events,
            deleted: &page.deleted,
            left: page.left.clone(),
            is_full: page.events.len() >= size,
            is_everything: self.matrix.goes_to_the_beginning(&missing),
        };
        let mut work = Work::on(self, room, Some(channel.clone())).await?;
        let (came, mut rest) = work.fill(&record, &part, kept_from).await?;
        work.finish().await?;
        while let Some(Rest { gap, count }) = rest {
            let part = Part {
                events: &page.events[..count],
                left: page.left.as_ref().and_then(|_| gap.marks().gap),
                ..part
            };
            let mut work = Work::on(self, room, Some(channel.clone())).await?;
            (_, rest) = work.fill(&gap, &part, kept_from).await?;
            work.finish().await?;
        }
        drop(writing);
        if page.events.iter().any(|event| is_join_of(event, &self.me)) {
            self.open_all(room).await?;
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

/// What there is in the archive ahead of what it has in common with a page.
enum Ahead {
    /// Something is missing there.
    Gap(MessageRecord),
    /// A message that the server has or had before the page.
    Message,
    /// Nothing that is from the server.
    Nothing,
}

/// What a page brings of what is missing at a gap.
struct Part<'a> {
    /// The oldest first.
    events: &'a [RoomEvent],
    /// Those that were among them and are deleted by now.
    deleted: &'a [EventId],
    /// What is still missing before them.
    left: Option<TimelineGap>,
    /// There are as many events as were asked for.
    is_full: bool,
    /// The page has everything that the room has there, and not only what
    /// reached the server between two syncs.
    is_everything: bool,
}

/// The oldest events of a page that goes back further than another gap. After a
/// new login the server does not know what this phone has.
struct Rest {
    /// The other gap, in which something of them may be missing.
    gap: MessageRecord,
    count: usize,
}

impl Work<'_> {
    /// The next gap ahead of `gap`, or else what is ahead of the message at
    /// `oldest`.
    async fn ahead_of_page(&self, gap: &MessageId, oldest: Timestamp) -> Result<Ahead> {
        let mut anchor = gap.clone();
        loop {
            let window = Window::Before { anchor, limit: AT_ONCE };
            let page = messages(&*self.inner.archive, &self.id, window).await?;
            for message in page.iter().rev() {
                if message.marks().gap.is_some() {
                    return Ok(Ahead::Gap(message.clone()));
                }
                if message.timestamp < oldest && is_placed(message) {
                    return Ok(Ahead::Message);
                }
            }
            let Some(first) = page.first() else {
                return Ok(Ahead::Nothing);
            };
            anchor = first.id.clone();
        }
    }

    /// Takes in `part`, the latest of what is missing at `gap`.
    async fn fill(
        &mut self,
        gap: &MessageRecord,
        part: &Part<'_>,
        kept_from: Option<Timestamp>,
    ) -> Result<(Page, Option<Rest>)> {
        let mut events: Vec<&RoomEvent> = part.events.iter().collect();
        let (mut left, mut start) = (part.left.clone(), None);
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
        // well, but for those that came late to the server. What is before
        // another gap is for that one.
        //
        // Nothing of that follows from what reached the server between two
        // syncs. The archive has some of it when a page was quicker, or when a
        // sync comes again that has more by now. The others go where the server
        // has them, right before these, and what is left goes there as well.
        let (mut here, mut rest, mut is_elsewhere) = (Vec::new(), None, false);
        let known = self.look_up(&events).await?;
        let is_ahead = |message: &MessageRecord| message.timestamp < gap.timestamp;
        let has = |known: &Option<MessageRecord>| {
            let ahead = known.as_ref().filter(|m| is_ahead(m) && is_proven(m));
            ahead.map(|message| message.timestamp)
        };
        let mut places: Vec<Option<Timestamp>> = known.iter().map(has).collect();
        // One that came late itself stands behind some that the server has
        // after it.
        let mut next_place = None;
        for place in places.iter_mut().rev() {
            *place = place.filter(|place| next_place.is_none_or(|next| *place <= next));
            next_place = place.or(next_place);
        }
        let mut news: Vec<(&RoomEvent, Option<MessageRecord>)> = events.into_iter().zip(known).collect();
        let last = places.iter().rposition(Option::is_some);
        if !part.is_everything {
            is_elsewhere = last.is_some();
        } else if let Some((last, mut oldest)) = last.zip(next_place) {
            for event in part.deleted {
                let message = self.inner.archive.message_of_event(&self.id, event).await?;
                oldest = has(&message.filter(is_placed)).map_or(oldest, |place| place.min(oldest));
            }
            // Those up to `first` are not for this gap, and those up to `older`
            // go where they have been all the time.
            let (mut first, mut older) = (0, 0);
            match self.ahead_of_page(&gap.id, oldest).await? {
                Ahead::Gap(gap) => {
                    let is_behind = |place: &Option<Timestamp>| *place >= Some(gap.timestamp);
                    first = places.iter().position(is_behind).unwrap_or(last + 1);
                    let count = part.events.len() - news.len() + first;
                    rest = (count > 0).then_some(Rest { gap, count });
                }
                _ if matches!(self.about.start, Some(Start::Joined(_))) => {
                    let joined = news.iter().rposition(|(event, _)| is_join_of(event, &self.inner.me));
                    first = joined.unwrap_or_default();
                }
                Ahead::Nothing if self.about.start != Some(Start::Beginning) => {
                    // The archive ends where the server did not say more.
                    older = places.iter().position(Option::is_some).unwrap_or_default();
                }
                Ahead::Message | Ahead::Nothing => {}
            }
            let (mut late, up_to_last) = (Vec::new(), news.drain(..=last).enumerate().skip(first));
            for (at, (event, known)) in up_to_last {
                // An own one that has no place yet goes among those that have.
                match at < older || known.is_some() || self.echoes.contains_key(&event.event_id) {
                    true => here.push((event, known)),
                    false => late.push((event, known)),
                }
            }
            news.splice(..0, late);
            // What reached the server between two syncs can have its place
            // further back.
            left = left.filter(|gap| !self.inner.matrix.goes_to_the_beginning(gap));
        }
        let entries: Vec<_> = here.iter().map(entry).collect();
        let places_here = self.lay_out(&entries, Where::Last(None)).await?;

        // What is still missing stays ahead of them.
        let mut entries = Vec::with_capacity(news.len() + 1);
        if let Some((first, _)) = news.first().filter(|_| left.is_some()) {
            entries.push(Entry {
                time: just_before(first.origin_server_ts),
                known: None,
                is_gap: true,
            });
        }
        // One that is behind the gap already, because it came late, can be
        // among them, with others after it. They stay together, before it.
        entries.extend(news.iter().map(|new| {
            let entry = entry(new);
            let known = entry.known.filter(|message| is_ahead(message));
            Entry { known, ..entry }
        }));
        let places = self.lay_out(&entries, Where::Before(next, &gap.id)).await?;
        let of_events = &places[entries.len() - news.len()..];
        match &left {
            Some(left) => self.put_gap(gap.id.clone(), left, places.first().copied().unwrap_or(gap.timestamp)),
            None => self.delete(&gap.id),
        }
        let begins = here.iter().chain(&news).any(|(event, _)| is_creation(event));
        let (events, known): (Vec<_>, Vec<_>) = news.into_iter().unzip();
        if left.is_none() && (ahead.is_none() || begins) {
            // Without any reason it ends where this phone had been before.
            let reached = if begins { Some(Start::Beginning) } else { start };
            self.about.start = reached.or(self.about.start).or(Some(Start::Deleted));
        }

        // Before one that turned it on, messages were not encrypted.
        let from = match events.iter().position(|event| turns_encryption_on(event)) {
            Some(at) => Some(of_events[at]),
            None => places.first().copied().filter(|_| is_encrypted && !is_elsewhere),
        };
        if let Some(from) = from {
            self.is_encrypted_from(from);
        }
        self.look_around().await?;
        let (events_here, known_here): (Vec<_>, Vec<_>) = here.into_iter().unzip();
        let all = events_here.iter().zip(&places_here).chain(events.iter().zip(of_events));
        let joined = all.filter(|(event, _)| is_join_of(event, &self.inner.me));
        if let Some(place) = joined.map(|(_, place)| *place).max() {
            self.came_at(place).await?;
        }
        self.take_in(&events_here, known_here, &places_here).await?;
        let has_news = self.take_in(&events, known, of_events).await?;
        let came = match (left, has_news) {
            (None, _) => Page::Done,
            (Some(_), true) => Page::News { is_full: part.is_full },
            (Some(_), false) if part.events.is_empty() => Page::Empty,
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
