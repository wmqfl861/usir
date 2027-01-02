// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of the events of one channel in the archive. All that follows
//! from a sync or from an answer of the server is written at once.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use serde_json::{Value, json};
use usir_community::view::SinceJoinedReason;
use usir_types::archive::{Doubt, Marks, MessageRecord, Mutation, Unreadable, Window};
use usir_types::matrix::{EventEncryption, RoomEvent, TimelineGap};
use usir_types::{ConversationId, EventId, MessageId, Result, RoomId, RoomKeyId, Timestamp, UserId};

use super::kept::{About, Held, Here, Waiting, changes};
use super::queue::{Back, Out};
use super::recalls::is_recall;
use super::stamp::{Suspect, is_proven, stamp};
use super::{Channel, Inner, counts_as_unread, messages, places};

/// How many messages are read at a time to count them.
const AT_ONCE: usize = 200;

/// The field of a member event with which a server says why it acted
/// (`field.org.usir.cause`).
const CAUSE: &str = "org.usir.cause";

/// A channel while something of it is taken in. There is only one at a time
/// ([`Inner::writing`]).
pub(super) struct Work<'a> {
    pub(super) inner: &'a Inner,
    pub(super) room: &'a RoomId,
    pub(super) channel: Option<Arc<Channel>>,
    pub(super) id: ConversationId,
    pub(super) about: About,
    /// The archive has the conversation.
    pub(super) is_known: bool,
    last_activity: Timestamp,
    /// The unread messages that the archive has.
    unread: u32,
    /// The own messages that the server has not confirmed.
    pub(super) outs: Vec<Out>,
    /// The messages that were taken back, for as long as there is something to
    /// do about it.
    pub(super) backs: Vec<Back>,
    /// Those of the user that are among the events which come now, by the
    /// event ([`Self::look_up`]).
    pub(super) echoes: HashMap<EventId, MessageRecord>,
    /// This phone is there since then ([`Here::since`]).
    pub(super) since: Timestamp,
    /// What goes into the archive besides the conversation.
    mutations: Vec<Mutation>,
    /// The messages that are new, those of the archive that say something else
    /// by now, those that do not count as unread any more, and those that are
    /// not to be there.
    pub(super) added: Vec<MessageRecord>,
    opened: Vec<MessageRecord>,
    counted_out: HashSet<MessageId>,
    dropped: HashSet<MessageId>,
    /// Who wrote the messages that came, also those that the archive has.
    pub(super) senders: BTreeSet<UserId>,
    /// What the archive has of the conversation, of the messages on their way,
    /// and of those that were taken back.
    before: (About, Timestamp, u32),
    outs_before: Vec<Out>,
    backs_before: Vec<Back>,
}

/// Something that gets a place: an event, or the gap in front of others.
pub(super) struct Entry<'a> {
    /// When it was, as its server says.
    pub(super) time: Timestamp,
    /// What the archive has of it, at the place where it is.
    pub(super) known: Option<&'a MessageRecord>,
    pub(super) is_gap: bool,
}

/// Where some get places that follow each other.
#[derive(Clone, Copy)]
pub(super) enum Where<'a> {
    /// After everything else, of which the last is there.
    Last(Option<Timestamp>),
    /// Before what is at that place, and after what is ahead of this message.
    Before(Timestamp, &'a MessageId),
}

impl<'a> Work<'a> {
    /// `channel` is what `room` is, as far as this phone can tell.
    pub(super) async fn on(inner: &'a Inner, room: &'a RoomId, channel: Option<Arc<Channel>>) -> Result<Self> {
        let id = ConversationId::of_channel(room);
        let conversation = inner.archive.conversation(&id).await?;
        let about = conversation.as_ref().map(About::of).unwrap_or_default();
        let last_activity = conversation.as_ref().map(|kept| kept.last_activity);
        let last_activity = last_activity.unwrap_or(Timestamp::from_millis(0));
        let unread = match conversation {
            Some(_) => inner.archive.unread(&id).await?,
            None => 0,
        };
        let (outs, backs) = inner.queue.of(&*inner.archive, room).await?;
        Ok(Self {
            inner,
            room,
            is_known: conversation.is_some(),
            before: (about.clone(), last_activity, unread),
            about: match &channel {
                Some(channel) => About {
                    space: Some(channel.space.clone()),
                    ..about
                },
                None => about,
            },
            channel,
            id,
            last_activity,
            unread,
            outs_before: outs.clone(),
            outs,
            backs_before: backs.clone(),
            backs,
            echoes: HashMap::new(),
            since: Timestamp::from_millis(i64::MIN),
            mutations: Vec::new(),
            added: Vec::new(),
            opened: Vec::new(),
            counted_out: HashSet::new(),
            dropped: HashSet::new(),
            senders: BTreeSet::new(),
        })
    }

    /// The first message of `window`.
    async fn first_of(&self, window: Window) -> Result<Option<MessageRecord>> {
        Ok(messages(&*self.inner.archive, &self.id, window)
            .await?
            .into_iter()
            .next())
    }

    /// The last message of the channel.
    pub(super) async fn last(&self) -> Result<Option<MessageRecord>> {
        self.first_of(Window::Latest { limit: 1 }).await
    }

    /// The message right before `message`.
    pub(super) async fn ahead_of(&self, message: &MessageId) -> Result<Option<MessageRecord>> {
        let anchor = message.clone();
        self.first_of(Window::Before { anchor, limit: 1 }).await
    }

    /// The message right after `message`.
    pub(super) async fn behind(&self, message: &MessageId) -> Result<Option<MessageRecord>> {
        let anchor = message.clone();
        self.first_of(Window::After { anchor, limit: 1 }).await
    }

    pub(super) fn change(&mut self, mutation: Mutation) {
        self.mutations.push(mutation);
    }

    /// Where `entries` go, which follow each other, the oldest first.
    pub(super) async fn lay_out<'e>(&mut self, entries: &'e [Entry<'_>], at: Where<'e>) -> Result<Vec<Timestamp>> {
        let now = self.inner.clock.now().as_millis();
        let mut laid_out = vec![0; entries.len()];
        let (mut end, mut at) = (entries.len(), at);
        loop {
            // Those that the archive has stay where they are, and what comes
            // before one of them goes right in front of it. But one that came
            // late stands behind others that come after it here.
            let is_in_order = |message: &MessageRecord| match at {
                Where::Before(next, _) => message.timestamp <= next,
                Where::Last(_) => true,
            };
            let known = entries[..end]
                .iter()
                .rposition(|entry| entry.known.is_some_and(is_in_order));
            let begin = known.map_or(0, |known| known + 1);
            let times: Vec<i64> = entries[begin..end].iter().map(|e| e.time.as_millis()).collect();
            let found = match at {
                Where::Before(..) if times.is_empty() => times,
                Where::Before(next, message) => self.make_room(next, message, times).await?,
                Where::Last(last) if entries[begin..end].first().is_some_and(|first| first.is_gap) => {
                    let first = times.get(1).copied().unwrap_or(now);
                    let gap = places::gap_after(last.map(Timestamp::as_millis), first, now);
                    let others = places::after(Some(gap), times[1..].iter().copied(), now);
                    [vec![gap], others].concat()
                }
                Where::Last(last) => places::after(last.map(Timestamp::as_millis), times, now),
            };
            laid_out[begin..end].copy_from_slice(&found);
            let Some((before, message)) = known.and_then(|at| Some((at, entries[at].known?))) else {
                return Ok(laid_out.into_iter().map(Timestamp::from_millis).collect());
            };
            laid_out[before] = message.timestamp.as_millis();
            end = before;
            at = Where::Before(message.timestamp, &message.id);
        }
    }

    /// Where some from `times` go, right before `next` and after what is ahead
    /// of `message`. If there are gaps, what is missing there is still before
    /// them: the gaps go in front of them.
    async fn make_room(&mut self, next: Timestamp, message: &MessageId, times: Vec<i64>) -> Result<Vec<i64>> {
        let (mut gaps, mut last) = (Vec::new(), self.ahead_of(message).await?);
        while let Some(gap) = last.take_if(|last| last.marks().gap.is_some()) {
            last = self.ahead_of(&gap.id).await?;
            gaps.insert(0, gap);
        }
        let last = last.map(|last| last.timestamp.as_millis());
        let all = gaps.iter().map(|gap| gap.timestamp.as_millis()).chain(times);
        let mut found = places::before(next.as_millis(), last, &all.collect::<Vec<_>>());
        let places = found.split_off(gaps.len());
        for (mut gap, place) in gaps.into_iter().zip(found) {
            gap.timestamp = Timestamp::from_millis(place);
            self.mutations.push(Mutation::PutMessage(gap));
        }
        Ok(places)
    }

    /// Finds out since when this phone is in the channel.
    pub(super) async fn look_around(&mut self) -> Result<()> {
        let here = Here::read(&*self.inner.archive, self.room, &self.inner.device).await?;
        self.since = here.map_or(self.since, |here| here.since);
        Ok(())
    }

    /// The account came into the channel at `place`, as a page of what was
    /// missing says. The sync left that out when much was said since.
    pub(super) async fn came_at(&mut self, place: Timestamp) -> Result<()> {
        let here = Here::read(&*self.inner.archive, self.room, &self.inner.device).await?;
        if let Some(here) = here.filter(|here| here.since < place) {
            self.since = place;
            self.change(Here { since: place, ..here }.write(self.room)?);
        }
        Ok(())
    }

    /// Whether it was created encrypted.
    pub(super) fn is_always_encrypted(&self) -> bool {
        self.channel.as_ref().is_some_and(|channel| channel.encrypted)
    }

    /// Everything is encrypted from `place` on.
    pub(super) fn is_encrypted_from(&mut self, place: Timestamp) {
        if !self.is_always_encrypted() {
            let from = self.about.encrypted_from.map_or(place, |from| from.min(place));
            self.about.encrypted_from = Some(from);
        }
    }

    /// Whether everything at `place` is encrypted.
    pub(super) fn is_encrypted_at(&self, place: Timestamp) -> bool {
        self.is_always_encrypted() || self.about.encrypted_from.is_some_and(|from| from <= place)
    }

    /// Why the account does not get what is older than `join`, with which it
    /// came into the channel, encrypted by then or not; `None` when it does.
    pub(super) async fn without_history(
        &self,
        join: &RoomEvent,
        is_encrypted: bool,
    ) -> Result<Option<SinceJoinedReason>> {
        let state = self.inner.matrix.state(self.room, "m.room.history_visibility", "");
        let visibility = state.await?.unwrap_or_default();
        if ["joined", "invited"]
            .map(Value::from)
            .contains(&visibility["history_visibility"])
        {
            return Ok(Some(SinceJoinedReason::HistoryOff));
        }
        // An invitation brings the keys along. Those whom their server joins
        // have been in the community for longer than there is the channel.
        let before = join.replaces.as_ref().and_then(|before| before.content.as_ref());
        let was_invited = before.is_some_and(|before| before["membership"] == "invite");
        let is_without_keys = is_encrypted && !was_invited && join.content.get(CAUSE).is_none();
        Ok(is_without_keys.then_some(SinceJoinedReason::WithoutHistoryKeys))
    }

    /// The ID of what stands for `gap` in the archive. Another login can get the
    /// same one, for what is missing somewhere else. Among IDs it is ahead of
    /// those of messages: when there is no room left before one of them, the gap
    /// is at the same place, and still in front of it.
    pub(super) fn id_of(&self, gap: &TimelineGap) -> MessageId {
        MessageId::new(format!("!gap/{}/{gap}", self.inner.device))
    }

    /// Notes that some are missing, and what stands for them, in the place of
    /// the first of those that follow.
    pub(super) fn put_gap(&mut self, id: MessageId, gap: &TimelineGap, place: Timestamp) {
        let mut record = MessageRecord {
            conversation: self.id.clone(),
            id,
            sender: self.inner.me.clone(),
            timestamp: place,
            event_id: None,
            content: json!({}),
        };
        let marked = record.set_marks(&Marks {
            gap: Some(gap.clone()),
            ..Marks::default()
        });
        debug_assert!(marked, "an object has room for them");
        self.mutations.push(Mutation::PutMessage(record));
    }

    pub(super) fn delete(&mut self, message: &MessageId) {
        self.mutations.push(Mutation::DeleteMessage {
            conversation: self.id.clone(),
            id: message.clone(),
        });
    }

    /// Takes in `events` at their `places`, of which the archive has `known`
    /// ([`Self::look_up`]), and says whether there is something to see that was
    /// not there before.
    pub(super) async fn take_in(
        &mut self,
        events: &[&RoomEvent],
        known: Vec<Option<MessageRecord>>,
        places: &[Timestamp],
    ) -> Result<bool> {
        let before = self.added.len();
        let messages = events.iter().filter(|event| is_message(event));
        self.senders.extend(messages.map(|event| event.sender.clone()));
        for ((event, known), place) in events.iter().zip(known).zip(places) {
            if let Some(own) = self.echoes.remove(&event.event_id) {
                self.put_at(own, event, *place)?;
                continue;
            }
            match known {
                // What was taken back stays so, whoever says that it was.
                Some(message) if is_proven(&message) || message.recalled_by().is_some() => {}
                instead if is_message(event) => self.add(event, *place, instead).await?,
                _ if is_redaction(event) => self.redact(event, *place).await?,
                _ if is_recall(event) => {
                    let event = self.as_seen_now(event).await;
                    self.hear_of_recall(&event, *place).await?;
                }
                _ => self.say(event, *place),
            }
        }
        Ok(self.added.len() > before)
    }

    /// Takes in `event` at `place`, where the archive does not have it, or
    /// only `instead` of it. Nothing for one that says nothing, and for a copy
    /// of another one.
    async fn add(&mut self, event: &RoomEvent, place: Timestamp, instead: Option<MessageRecord>) -> Result<()> {
        let event = self.as_seen_now(event).await;
        let Some((mut record, waits_for)) = self.record(&event, place) else {
            return Ok(());
        };
        if let Some(instead) = &instead {
            record.id = instead.id.clone();
        }
        if self.is_copy(&record).await? {
            return Ok(());
        }
        self.was_active_at(event.origin_server_ts);
        self.wait(record.id.clone(), waits_for, None)?;
        if instead.is_none() {
            self.added.push(record.clone());
        }
        self.mutations.push(Mutation::PutMessage(record));
        Ok(())
    }

    /// Somebody has written something at `time`, as their server says.
    pub(super) fn was_active_at(&mut self, time: Timestamp) {
        self.last_activity = self.last_activity.max(time.min(self.inner.clock.now()));
    }

    /// `event` as this phone sees it by now: its key may have come since. From
    /// then on whoever waits for the key looks for the message in the archive.
    async fn as_seen_now(&self, event: &RoomEvent) -> RoomEvent {
        let is_done = match &event.encryption {
            EventEncryption::Plain => true,
            EventEncryption::Decrypted { sender_master_key, .. } => sender_master_key.is_some(),
            EventEncryption::UnableToDecrypt => false,
        };
        let seen = match is_done {
            true => None,
            false => self.inner.matrix.look_again(event).await.ok(),
        };
        seen.unwrap_or_else(|| event.clone())
    }

    /// Notes that `message` waits for news of its key, which is an event that
    /// takes another one back if there is a `notice`.
    pub(super) fn wait(&mut self, message: MessageId, key: Option<RoomKeyId>, notice: Option<Held>) -> Result<()> {
        if let Some(key) = key {
            let waiting = Waiting {
                room: self.room.clone(),
                key,
                message,
                notice,
            };
            self.mutations.push(waiting.begins()?);
        }
        Ok(())
    }

    /// What is doubtful about whose `event` is, at `place`, and the key of
    /// which some news would say more about it.
    pub(super) fn doubt_about(&self, event: &RoomEvent, place: Timestamp) -> (Option<Doubt>, Option<RoomKeyId>) {
        match &event.encryption {
            EventEncryption::UnableToDecrypt => (None, event.content["session_id"].as_str().map(RoomKeyId::new)),
            EventEncryption::Plain => (self.is_encrypted_at(place).then_some(Doubt::NotEncrypted), None),
            EventEncryption::Decrypted {
                sender_device,
                sender_master_key,
                room_key,
            } => match (sender_device, sender_master_key) {
                (Some(_), Some(_)) => (None, None),
                (None, _) if place <= self.since => (Some(Doubt::HandedOver), None),
                _ => (Some(Doubt::UnknownDevice), Some(room_key.clone())),
            },
        }
    }

    /// The message that is `event`, at `place`, and the key of which some news
    /// would say more about it. `None` when it says nothing.
    pub(super) fn record(&self, event: &RoomEvent, place: Timestamp) -> Option<(MessageRecord, Option<RoomKeyId>)> {
        let mut record = MessageRecord {
            conversation: self.id.clone(),
            id: MessageId::of_event(&event.event_id),
            sender: event.sender.clone(),
            timestamp: place,
            event_id: Some(event.event_id.clone()),
            content: json!({}),
        };
        let sent_at = event.origin_server_ts;
        let (doubt, mut waits_for) = self.doubt_about(event, place);
        let mut marks = Marks {
            sent_at: (sent_at != place).then_some(sent_at),
            doubt,
            ..Marks::default()
        };
        match &event.encryption {
            EventEncryption::UnableToDecrypt => {
                marks.unreadable = Some(match waits_for {
                    Some(_) => Unreadable::KeyMissing,
                    None => Unreadable::Damaged,
                });
                marks.sealed = waits_for.is_some().then(|| event.content.clone());
            }
            EventEncryption::Decrypted { room_key, .. } => marks.stamp = stamp(room_key, &event.content),
            EventEncryption::Plain => {}
        }
        if marks.unreadable.is_none() {
            if event.content.is_object() && !event.content["msgtype"].is_string() {
                return None;
            }
            record.content = event.content.clone();
            record.remove_marks();
        }
        let marked = record.set_marks(&marks);
        if !marked || Mutation::PutMessage(record.clone()).check().is_err() {
            waits_for = None;
            record.content = json!({});
            let marked = record.set_marks(&Marks {
                sent_at: marks.sent_at,
                unreadable: Some(Unreadable::Damaged),
                ..Marks::default()
            });
            debug_assert!(marked, "an object has room for them");
        }
        Some((record, waits_for))
    }

    /// Whether `message` is one that this phone has as another event already,
    /// or that was taken back there.
    pub(super) async fn is_copy(&self, message: &MessageRecord) -> Result<bool> {
        let Some(suspect) = Suspect::of(message) else {
            return Ok(false);
        };
        let is_new = self.changed().any(|other| suspect.is_copy_of(other));
        Ok(is_new || suspect.is_copy_in(&*self.inner.archive).await?)
    }

    /// The messages that are new or say something else by now: of each first
    /// what it says now.
    pub(super) fn changed(&self) -> impl Iterator<Item = &MessageRecord> {
        self.opened.iter().rev().chain(&self.added)
    }

    /// Whether a message of the archive with this ID is not to be there any
    /// more.
    pub(super) fn is_dropped(&self, message: &MessageId) -> bool {
        self.dropped.contains(message)
    }

    /// Whether `message` is one that the user has not seen.
    pub(super) fn is_unread(&self, message: &MessageRecord) -> bool {
        let is_seen = self.about.read.is_some_and(|read| message.timestamp <= read);
        !is_seen && counts_as_unread(message, &self.inner.me)
    }

    /// `message` is like this from now on.
    pub(super) fn replace(&mut self, message: MessageRecord) {
        if let Some(new) = self.added.iter_mut().find(|new| new.id == message.id) {
            *new = message.clone();
        }
        self.opened.push(message.clone());
        self.mutations.push(Mutation::PutMessage(message));
    }

    /// `message` of the archive goes, and does not count any more.
    pub(super) fn drop_message(&mut self, message: &MessageRecord) {
        self.count_out(message);
        self.dropped.insert(message.id.clone());
        self.delete(&message.id);
    }

    /// `message`, as it was up to now, does not wait for the user any more. New
    /// ones are counted only in the end.
    pub(super) fn count_out(&mut self, message: &MessageRecord) {
        let is_new = self.added.iter().any(|new| new.id == message.id);
        if !is_new && self.is_unread(message) {
            self.counted_out.insert(message.id.clone());
            self.unread = self.unread.saturating_sub(1);
        }
    }

    /// The user has seen everything up to `place`. Does nothing when they had
    /// seen more.
    pub(super) async fn read_up_to(&mut self, place: Timestamp) -> Result<()> {
        if self.about.read.is_some_and(|read| place <= read) {
            return Ok(());
        }
        self.unread = self.left_after(place).await?;
        self.about.read = Some(place);
        Ok(())
    }

    /// How many unread messages the archive has after `place`, which is after
    /// what the user has seen.
    async fn left_after(&self, place: Timestamp) -> Result<u32> {
        let after = Window::Since {
            position: place,
            limit: 1,
        };
        if self.unread == 0 || self.first_of(after).await?.is_none() {
            return Ok(0);
        }
        let is_seen = |message: &&MessageRecord| {
            let counted = self.is_unread(message) && !self.counted_out.contains(&message.id);
            counted && message.timestamp <= place
        };
        let mut left = self.unread;
        let mut window = Window::Since {
            position: self.about.read.unwrap_or(Timestamp::from_millis(i64::MIN)),
            limit: AT_ONCE,
        };
        loop {
            let page = messages(&*self.inner.archive, &self.id, window).await?;
            let seen = page.iter().filter(is_seen).count();
            left = left.saturating_sub(u32::try_from(seen).unwrap_or(u32::MAX));
            window = match page.last() {
                Some(last) if last.timestamp < place => Window::After {
                    anchor: last.id.clone(),
                    limit: AT_ONCE,
                },
                _ => return Ok(left),
            };
        }
    }

    /// Writes all of it.
    pub(super) async fn finish(mut self) -> Result<()> {
        // First of all, so that no message is there without a name. When the
        // app ended in between, the server gives them once more.
        if let Some(channel) = self.channel.as_ref().filter(|_| !self.senders.is_empty()) {
            self.inner.people.keep(&channel.space, &self.senders).await?;
        }
        // Whoever writes something has seen what is before it.
        let own = self.added.iter().filter(|message| self.is_own(message));
        if let Some(place) = own.map(|message| message.timestamp).max() {
            self.read_up_to(place).await?;
        }
        let new = self.added.iter().filter(|message| self.is_unread(message)).count();
        let unread = self.unread.saturating_add(u32::try_from(new).unwrap_or(u32::MAX));

        let mut to_do = changes(&self.outs_before, &self.outs)?;
        to_do.append(&mut changes(&self.backs_before, &self.backs)?);
        to_do.append(&mut self.without_what_was(&self.backs_before)?);
        let (about, last_activity, unread_before) = self.before;
        let mut mutations = Vec::with_capacity(self.mutations.len() + to_do.len() + 2);
        if !self.is_known || (&about, last_activity) != (&self.about, self.last_activity) {
            let conversation = self.about.into_record(self.room, self.last_activity)?;
            mutations.push(Mutation::PutConversation(conversation));
        }
        mutations.append(&mut self.mutations);
        mutations.append(&mut to_do);
        if unread != unread_before {
            mutations.push(Mutation::SetUnread {
                conversation: self.id,
                count: unread,
            });
        }
        if mutations.is_empty() {
            return Ok(());
        }
        // Whoever hears of a message in the archive can ask at once how far it
        // is.
        let has_other = self.outs != self.outs_before || self.backs != self.backs_before;
        if has_other {
            self.inner.queue.put(self.room, self.outs, self.backs);
        }
        let written = self.inner.archive.commit(mutations).await;
        if written.is_err() && has_other {
            self.inner.queue.put(self.room, self.outs_before, self.backs_before);
        }
        written.map(|_| ())
    }
}

/// Whether `event` is one that the archive keeps as a message.
pub(super) fn is_message(event: &RoomEvent) -> bool {
    let is_one = ["m.room.message", "m.room.encrypted"].contains(&event.event_type.as_str());
    is_one && event.state_key.is_none() && !is_recall(event)
}

/// Whether `event` deletes another one. The servers check who may do that, but
/// only of what they can read.
fn is_redaction(event: &RoomEvent) -> bool {
    event.event_type == "m.room.redaction" && event.state_key.is_none() && event.encryption == EventEncryption::Plain
}

/// Whether the room begins with `event`.
pub(super) fn is_creation(event: &RoomEvent) -> bool {
    event.event_type == "m.room.create" && event.state_key.as_deref() == Some("")
}

/// Whether everything after `event` is encrypted.
pub(super) fn says_encrypted(event: &RoomEvent) -> bool {
    event.event_type == "m.room.encryption" && event.state_key.as_deref() == Some("")
}

/// Whether that begins with `event`, and does not just go on.
pub(super) fn turns_encryption_on(event: &RoomEvent) -> bool {
    says_encrypted(event) && event.replaces.is_none()
}

/// Whether `user` comes into the room with `event`, and does not just change
/// their name or picture there.
pub(super) fn is_join_of(event: &RoomEvent, user: &UserId) -> bool {
    let was_there = event.replaces.as_ref().is_some_and(|before| {
        let content = before.content.as_ref();
        content.is_none_or(|content| content["membership"] == "join")
    });
    is_member_event(event, user) && event.content["membership"] == "join" && !was_there
}

/// Whether `event` is about the membership of `user`.
pub(super) fn is_member_event(event: &RoomEvent, user: &UserId) -> bool {
    event.event_type == "m.room.member" && event.state_key.as_deref() == Some(user.as_str())
}
