// SPDX-License-Identifier: AGPL-3.0-only

//! What the syncs bring of a channel.

use std::collections::{HashMap, HashSet};

use usir_community::KeptCommunity;
use usir_types::archive::{MessageRecord, Mutation, Window};
use usir_types::matrix::{KeyRule, RoomEvent, SyncItem, TimelineGap};
use usir_types::{ConversationId, Result, RoomId, Timestamp, UserId};

use super::kept::{About, Here};
use super::stamp::{is_placed, is_proven};
use super::work::{
    Entry, Next, Work, deletes, is_creation, is_join_of, is_member_event, is_message, says_encrypted,
    turns_encryption_on,
};
use super::{Inner, Start, messages};

/// How many messages of the archive are read at a time to compare them with
/// what comes.
const AT_ONCE: usize = 50;

/// What a sync brings of one room.
pub(crate) struct News<'a> {
    room: &'a RoomId,
    stretches: Vec<Stretch<'a>>,
    /// The server has deleted the room.
    is_gone: bool,
}

/// Events that follow each other, with what is missing in front of them.
#[derive(Default)]
struct Stretch<'a> {
    gap: Option<&'a TimelineGap>,
    /// What has changed in the room without an event in the timeline.
    state: Vec<&'a RoomEvent>,
    timeline: Vec<&'a RoomEvent>,
}

impl<'a> News<'a> {
    /// Those of each room that `items` say something about, in order.
    pub(crate) fn of(items: &'a [SyncItem]) -> Vec<Self> {
        let (mut all, mut places) = (Vec::<Self>::new(), HashMap::new());
        for item in items {
            let room = match item {
                SyncItem::Gap { room_id, .. } | SyncItem::Gone { room_id } => room_id,
                SyncItem::State(event) | SyncItem::Timeline(event) => &event.room_id,
                _ => continue,
            };
            let at = *places.entry(room).or_insert_with(|| {
                all.push(Self {
                    room,
                    stretches: vec![Stretch::default()],
                    is_gone: false,
                });
                all.len() - 1
            });
            let news = &mut all[at];
            if let SyncItem::Gap { gap, .. } = item {
                news.stretches.push(Stretch {
                    gap: Some(gap),
                    ..Stretch::default()
                });
            }
            let Some(stretch) = news.stretches.last_mut() else {
                continue;
            };
            match item {
                SyncItem::State(event) => stretch.state.push(event),
                SyncItem::Timeline(event) => stretch.timeline.push(event),
                SyncItem::Gone { .. } => news.is_gone = true,
                _ => {}
            }
        }
        for news in &mut all {
            news.stretches.retain(|stretch| !stretch.is_empty());
        }
        all
    }

    /// Whether `me` is not in the room any more.
    fn is_over_for(&self, me: &UserId) -> bool {
        let mut events = self.stretches.iter().flat_map(|s| s.timeline.iter().chain(&s.state));
        let last = events.rfind(|event| is_member_event(event, me));
        let has_left = last.is_some_and(|event| event.content["membership"] != "join");
        self.is_gone || has_left
    }
}

impl Stretch<'_> {
    fn is_empty(&self) -> bool {
        self.gap.is_none() && self.state.is_empty() && self.timeline.is_empty()
    }
}

impl Inner {
    /// Takes in what a sync brings of a room, if that is a channel. `is_first`
    /// says that it is the first sync of this device.
    pub(super) async fn take(&self, news: &News<'_>, is_first: bool) -> Result<()> {
        let is_over = news.is_over_for(&self.me);
        if let Some(channel) = self.channel(news.room).await? {
            for stretch in &news.stretches {
                let _writing = self.writing.lock().await;
                if is_over && self.has_nothing_of(news.room, &channel.space).await? {
                    // It would come back only until `leave` deletes it.
                    break;
                }
                let mut work = Work::on(self, news.room, Some(channel.clone())).await?;
                work.arrive(stretch, is_first).await?;
                work.finish().await?;
            }
        }
        if is_over {
            self.leave(news.room).await?;
        }
        Ok(())
    }

    /// Whether the archive has neither the channel `room` nor its community,
    /// the one of `space`: the user has deleted both.
    async fn has_nothing_of(&self, room: &RoomId, space: &RoomId) -> Result<bool> {
        let conversation = self.archive.conversation(&ConversationId::of_channel(room)).await?;
        Ok(conversation.is_none() && !KeptCommunity::is_there(&*self.archive, space).await?)
    }

    /// The account is not in `room` any more. What it had of it stays, but
    /// nothing of that waits to be read. When the user has deleted the
    /// community meanwhile ([`Channels::forget`](super::Channels::forget)),
    /// nothing stays: this is the last that comes of the channel.
    async fn leave(&self, room: &RoomId) -> Result<()> {
        let _writing = self.writing.lock().await;
        let id = ConversationId::of_channel(room);
        let Some(conversation) = self.archive.conversation(&id).await? else {
            return Ok(());
        };
        let mut about = About::of(&conversation);
        if let Some(space) = &about.space
            && !KeptCommunity::is_there(&*self.archive, space).await?
        {
            self.archive.commit(self.without(room).await?).await?;
            self.queue.forget(room);
            return Ok(());
        }
        if self.archive.unread(&id).await? == 0 {
            return Ok(());
        }
        let last = messages(&*self.archive, &id, Window::Latest { limit: 1 }).await?;
        about.read = about.read.max(last.first().map(|message| message.timestamp));
        let changes = vec![
            Mutation::PutConversation(about.into_record(room, conversation.last_activity)?),
            Mutation::SetUnread {
                conversation: id,
                count: 0,
            },
        ];
        self.archive.commit(changes).await?;
        Ok(())
    }
}

impl Work<'_> {
    async fn arrive(&mut self, stretch: &Stretch<'_>, is_first: bool) -> Result<()> {
        let me = &self.inner.me;
        let mut seen = HashSet::new();
        let mut events = stretch.timeline.clone();
        events.retain(|event| seen.insert(&event.event_id));

        // Whether the messages are encrypted, by the time of each.
        let was_encrypted = self.is_always_encrypted() || self.about.encrypted_from.is_some();
        let turned_on = events.iter().position(|event| turns_encryption_on(event));
        let rule = self.inner.matrix.key_rule(self.room);
        let is_encrypted_by_now = was_encrypted
            || stretch.state.iter().chain(&events).any(|event| says_encrypted(event))
            || matches!(rule, Some(KeyRule::Community { .. }));
        let is_encrypted_at = |at: usize| match turned_on {
            Some(turned_on) => was_encrypted || turned_on < at,
            None => is_encrypted_by_now,
        };

        // What was before the account came is not for it, unless it has the
        // keys.
        let joined = events.iter().rposition(|event| is_join_of(event, me));
        let mut cut = None;
        if let Some(at) = joined
            && !begins_with_nothing(&events[..at])
        {
            cut = self.without_history(events[at], is_encrypted_at(at)).await?;
        }
        let cut_off = joined.filter(|_| cut.is_some()).unwrap_or_default();
        let events = events.split_off(cut_off);

        // Of a room that is new to this device a sync brings the latest events,
        // in the order of the room. Later ones bring what reaches the server,
        // one after the other.
        let known = self.look_up(&events).await?;
        let is_in_order = is_first || joined.is_some();
        let again = match is_in_order {
            true => known.len(),
            false => self.again(&events, &known).await?,
        };

        // The archive has no gap where it has the first of them, unless that
        // came late: then something else can be missing before it.
        let first = events.iter().position(|event| is_message(event));
        let until_first = &known[..first.map_or(again, |at| again.min(at + 1))];
        let is_connected = match until_first.iter().flatten().find(|known| is_proven(known)) {
            Some(known) => is_in_order || !self.came_late(known).await?,
            None => false,
        };
        let gap = stretch.gap.filter(|_| cut.is_none() && !is_connected);
        let mut gap = gap.map(|gap| (self.id_of(gap), gap.clone()));

        // What the user has sent stays behind what comes, for as long as it
        // is not among that.
        let (mut last, tail) = self.tail().await?;
        if gap.is_some() {
            self.inner.queue.has_gap(self.room);
        }

        // Two gaps with nothing between them are one, and what was missing may
        // all have come now.
        if known[..again].iter().all(Option::is_none)
            && let Some(other) = &last
            && let Some(earlier) = other.marks().gap
        {
            let nothing_had_come = earlier == TimelineGap::whole_timeline();
            let is_all_here = match cut {
                Some(_) => nothing_had_come,
                None => stretch.gap.is_none() && events.iter().any(|event| is_creation(event)),
            };
            let both = gap
                .as_ref()
                .and_then(|(_, later)| self.inner.matrix.join_gaps(&earlier, later));
            if is_all_here || both.is_some() {
                if both.is_none() {
                    self.delete(&other.id);
                }
                gap = both.map(|both| (other.id.clone(), both));
                last = self.ahead_of(&other.id).await?;
                if nothing_had_come {
                    // The user has written something before the first sync came.
                    // What that brings is as new to them as it would be
                    // otherwise.
                    self.about.read = None;
                }
            }
        }

        let now = self.inner.clock.now();
        let first_time = events.first().map_or(now, |event| event.origin_server_ts);
        let mut entries = Vec::with_capacity(events.len() + 1);
        if gap.is_some() {
            entries.push(Entry {
                time: just_before(first_time),
                known: None,
                is_gap: true,
            });
        }
        entries.extend(events.iter().zip(&known).enumerate().map(|(at, (event, known))| Entry {
            time: event.origin_server_ts,
            known: known.as_ref().filter(|_| at < again),
            is_gap: false,
        }));
        let last_place = last.as_ref().map(|last| last.timestamp);
        // The user has not seen any of them.
        let after = last_place.max(self.about.read);
        let places = self.lay_out(&entries, after, Next::Nothing).await?;
        let of_events = &places[usize::from(gap.is_some())..];

        let first_place = places.first().copied().or(last_place).unwrap_or(now);
        let turned_on = turned_on.map(|at| at.checked_sub(cut_off).map_or(first_place, |at| of_events[at]));
        if let Some(from) = turned_on.or(is_encrypted_by_now.then_some(first_place)) {
            self.is_encrypted_from(from);
        }

        // Since when the account is there, and what it has not seen since.
        let joined = joined.map(|at| of_events[at - cut_off]);
        let came = match (joined, places.first()) {
            (_, Some(_)) if is_first => places.last().copied(),
            (Some(joined), _) => Some(joined),
            (None, first) => first.copied().map(just_before),
        };
        let came = came.or(last_place).unwrap_or(now);
        self.be_here(came, joined).await?;
        if self.about.read.is_none() {
            let had = last_place.filter(|_| self.is_known);
            self.about.read = Some(had.unwrap_or(came));
        }

        let last_shown = events.iter().zip(of_events).rfind(|(event, _)| self.is_shown(event));
        let last_shown = last_shown.map(|(_, place)| *place);
        if let Some(behind) = last_shown.or(gap.as_ref().map(|_| first_place)) {
            self.put_behind(behind, tail);
        }
        if let Some((id, gap)) = gap {
            self.put_gap(id, &gap, first_place);
        } else if last.is_none() {
            let begins = events.iter().any(|event| is_creation(event));
            let reached = if begins { Start::Beginning } else { Start::Deleted };
            self.about.start = cut.map(Start::Joined).or(self.about.start).or(Some(reached));
        }
        self.take_in(&events, known, of_events).await?;
        Ok(())
    }

    /// How many of `events` have come before, when a sync brings some once more:
    /// all up to the last one that the archive has, of which it has `known`.
    /// None when the archive has something later that does not come: then a page
    /// was quicker than this sync, with what came late to the server.
    async fn again(&self, events: &[&RoomEvent], known: &[Option<MessageRecord>]) -> Result<usize> {
        let known = known
            .iter()
            .enumerate()
            .filter_map(|(at, known)| Some((at, known.as_ref()?)));
        let Some((at, last)) = known.max_by_key(|(_, known)| known.timestamp) else {
            return Ok(0);
        };
        let deleted: HashSet<_> = events.iter().filter_map(|event| deletes(event)).collect();
        let is_later = |message: &MessageRecord| {
            let event = message.event_id.as_ref();
            let is_there = event.is_some_and(|event| !deleted.contains(event.as_str()));
            is_there && is_placed(message) && message.sent_at() > last.sent_at()
        };
        let mut anchor = last.id.clone();
        loop {
            let window = Window::After { anchor, limit: AT_ONCE };
            let page = messages(&*self.inner.archive, &self.id, window).await?;
            let Some(end) = page.last() else {
                return Ok(at + 1);
            };
            if page.iter().any(is_later) {
                return Ok(0);
            }
            anchor = end.id.clone();
        }
    }

    /// Whether `message` came to the server later than some that were sent after
    /// it: the archive has one of these ahead of it.
    async fn came_late(&self, message: &MessageRecord) -> Result<bool> {
        let before = Window::Before {
            anchor: message.id.clone(),
            limit: AT_ONCE,
        };
        let before = messages(&*self.inner.archive, &self.id, before).await?;
        let is_later = |other: &MessageRecord| is_placed(other) && other.sent_at() > message.sent_at();
        Ok(before.iter().any(is_later))
    }

    /// Finds out since when this device is in the channel, where it `came` at
    /// that place if this is the first that it hears of it. `joined` is where
    /// the account came into it just now.
    async fn be_here(&mut self, came: Timestamp, joined: Option<Timestamp>) -> Result<()> {
        let archive = &*self.inner.archive;
        let known = Here::read(archive, self.room, &self.inner.device).await?;
        let known = known.map(|here| here.since);
        self.since = known.max(known.and(joined)).unwrap_or(came);
        if known != Some(self.since) {
            let here = Here {
                device: self.inner.device.clone(),
                since: self.since,
            };
            self.change(here.write(self.room)?);
        }
        Ok(())
    }
}

/// Whether `events` are the beginning of a room in which nobody has said
/// anything yet.
pub(super) fn begins_with_nothing(events: &[&RoomEvent]) -> bool {
    events.iter().any(|event| is_creation(event)) && !events.iter().any(|event| is_message(event))
}

pub(super) fn just_before(time: Timestamp) -> Timestamp {
    Timestamp::from_millis(time.as_millis().saturating_sub(1))
}
