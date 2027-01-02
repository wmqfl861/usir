// SPDX-License-Identifier: AGPL-3.0-only

//! What the syncs bring of a channel.

use std::collections::{HashMap, HashSet};

use usir_community::KeptCommunity;
use usir_types::archive::{MessageRecord, Mutation, Window};
use usir_types::matrix::{KeyRule, RoomEvent, SyncItem, TimelineGap};
use usir_types::{ConversationId, Result, RoomId, Timestamp, UserId};

use super::kept::{About, Here};
use super::stamp::is_proven;
use super::work::{
    Entry, Where, Work, is_creation, is_join_of, is_member_event, is_message, says_encrypted, turns_encryption_on,
};
use super::{Inner, Start, messages};

/// How many events of the last sync of a channel a phone knows again. The
/// server leaves out those that somebody has deleted since.
const LATEST: usize = 10;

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

    /// Whether it says where `me` came into the room.
    fn has_join_of(&self, me: &UserId) -> bool {
        let mut events = self.stretches.iter().flat_map(|stretch| &stretch.timeline);
        events.any(|event| is_join_of(event, me))
    }

    /// Whether `me` is not in the room any more.
    fn is_over_for(&self, me: &UserId) -> bool {
        let last = self.events().rfind(|event| is_member_event(event, me));
        let has_left = last.is_some_and(|event| event.content["membership"] != "join");
        self.is_gone || has_left
    }

    /// Whether `me` may do something in the room by now that the server did
    /// not allow before: they are back in it, or its rights are others.
    fn may_allow_more(&self, me: &UserId) -> bool {
        self.events()
            .any(|event| event.event_type == "m.room.power_levels" || is_join_of(event, me))
    }

    fn events(&self) -> impl DoubleEndedIterator<Item = &'a RoomEvent> {
        let all = self.stretches.iter().flat_map(|s| s.timeline.iter().chain(&s.state));
        all.copied()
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
            if news.has_join_of(&self.me) {
                self.open_all(news.room).await?;
            }
        }
        if is_over {
            self.leave(news.room).await?;
        }
        if news.may_allow_more(&self.me) {
            self.queue.may_allow_more(news.room);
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
        // one after the other. When the app had ended before it noted how far
        // it was, that begins with what has come before.
        let here = Here::read(&*self.inner.archive, self.room, &self.inner.device).await?;
        let known = self.look_up(&events).await?;
        let is_in_order = is_first || joined.is_some();
        let has_come = |event: &&RoomEvent| here.as_ref().is_some_and(|here| here.latest.contains(&event.event_id));
        let again = match is_in_order {
            true => known.len(),
            false => events.iter().rposition(has_come).map_or(0, |last| last + 1),
        };

        // Where the archive has the first of the latest in the room, it has what
        // was before that, or there is a gap. So it is when the same comes
        // again: some of what was missing can have come since.
        let first = events.iter().position(|event| is_message(event));
        let up_to_first = first.map_or(known.len(), |at| at + 1);
        let has_first = up_to_first <= again && known[..up_to_first].iter().flatten().any(is_proven);
        let gap = stretch.gap.filter(|_| cut.is_none() && !has_first);
        let mut gap = gap.map(|gap| (self.id_of(gap), gap.clone()));

        // What the user has sent stays behind what comes, for as long as it
        // is not among that.
        let (mut last, tail) = self.tail().await?;
        if gap.is_some() {
            self.inner.queue.has_gap(self.room);
        }

        // Two gaps with nothing between them are one, and what was missing may
        // all have come now.
        let next = first_in_place(known[..again].iter().flatten());
        let mut ahead = match next {
            Some(next) => self.ahead_of(&next.id).await?,
            None => last.clone(),
        };
        let mut closed = None;
        if let Some(other) = &ahead
            && let Some(earlier) = other.marks().gap
        {
            let nothing_had_come = earlier == TimelineGap::whole_timeline();
            let is_all_here = match cut {
                Some(_) => nothing_had_come,
                None => events.iter().any(|event| is_creation(event)),
            };
            let both = gap
                .as_ref()
                .and_then(|(_, later)| self.inner.matrix.join_gaps(&earlier, later));
            if is_all_here || both.is_some() {
                closed = both.is_none().then(|| other.id.clone());
                gap = both.map(|both| (other.id.clone(), both));
                ahead = self.ahead_of(&other.id).await?;
                if next.is_none() {
                    last.clone_from(&ahead);
                }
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
        let places = self.lay_out(&entries, Where::Last(after)).await?;
        if let Some(gap) = closed {
            self.delete(&gap);
        }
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
        self.be_here(here, came, joined, &events)?;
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
        } else if ahead.is_none() {
            let begins = events.iter().any(|event| is_creation(event));
            let reached = cut.map(Start::Joined).or(begins.then_some(Start::Beginning));
            self.about.start = reached.or(self.about.start).or(Some(Start::Deleted));
        }
        self.take_in(&events, known, of_events).await?;
        Ok(())
    }

    /// Finds out since when this device is in the channel, where it `came` at
    /// that place if this is the first that it hears of it. `joined` is where
    /// the account came into it just now.
    fn be_here(
        &mut self,
        here: Option<Here>,
        came: Timestamp,
        joined: Option<Timestamp>,
        events: &[&RoomEvent],
    ) -> Result<()> {
        let known = here.as_ref().map(|here| here.since);
        self.since = known.max(known.and(joined)).unwrap_or(came);
        let latest = events.iter().rev().take(LATEST).map(|event| event.event_id.clone());
        let latest = match events {
            [] => here.as_ref().map(|here| here.latest.clone()).unwrap_or_default(),
            _ => latest.collect(),
        };
        let now = Here {
            device: self.inner.device.clone(),
            since: self.since,
            latest,
        };
        if here.as_ref() != Some(&now) {
            self.change(now.write(self.room)?);
        }
        Ok(())
    }
}

/// The first of `known`, which follow each other on the server, as far as they
/// do so in the archive: one that came late stands behind others that come
/// after it.
fn first_in_place<'a>(known: impl DoubleEndedIterator<Item = &'a MessageRecord>) -> Option<&'a MessageRecord> {
    known
        .rev()
        .reduce(|next, message| match message.timestamp <= next.timestamp {
            true => message,
            false => next,
        })
}

/// Whether `events` are the beginning of a room in which nobody has said
/// anything yet.
pub(super) fn begins_with_nothing(events: &[&RoomEvent]) -> bool {
    events.iter().any(|event| is_creation(event)) && !events.iter().any(|event| is_message(event))
}

pub(super) fn just_before(time: Timestamp) -> Timestamp {
    Timestamp::from_millis(time.as_millis().saturating_sub(1))
}
