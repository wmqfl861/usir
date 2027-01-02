// SPDX-License-Identifier: AGPL-3.0-only

//! Messages that are taken back: by who wrote them, by the owner or an admin
//! of the community, or by the operator of its server.
//!
//! The server deletes a message with an `m.room.redaction`, and nobody gets it
//! from there any more. In an encrypted channel a phone that has it already
//! does not go by that, because the server alone could make it up. There
//! whoever takes a message back says so in an encrypted event as well
//! (`org.usir.community.recall.schema.json`), a notice for the phones that
//! nobody gets to see.
//!
//! What the user takes back is gone from this phone at once. Beside it the
//! archive has what is still to do ([`Back`]): first the server deletes the
//! message, and then the notice goes out. When the server refuses to delete
//! it, the message stands again.

use std::collections::HashSet;

use serde_json::{Value, json};
use usir_types::archive::{Doubt, Marks, MessageRecord, Mutation, RecalledBy};
use usir_types::matrix::{EventEncryption, KeyRule, RoomEvent, codes};
use usir_types::room_creation::creation_event;
use usir_types::{ConversationId, ErrorKind, EventId, MessageId, Result, RoomId, Timestamp, UserId, UsirError};

use super::Inner;
use super::kept::{Held, Waiting, read, write};
use super::queue::{Back, Deletion, Tries};
use super::stamp::{NUMBER, digest, said, stamp};
use super::work::Work;

/// The type of the events with the notices.
pub(super) const RECALL: &str = "org.usir.community.recall";

/// What the keys of the records begin with that have what own messages said,
/// for as long as the server may refuse to delete them.
pub(super) const WAS: &str = "was/";

fn was(room: &RoomId, message: &MessageId) -> String {
    format!("{WAS}{room}/{message}")
}

/// What a notice says.
struct Notice<'a> {
    /// Who has sent it.
    sender: &'a UserId,
    /// The message, and its stamp.
    event: Option<&'a str>,
    stamp: Option<&'a str>,
    /// Who wrote it.
    of: UserId,
}

impl<'a> Notice<'a> {
    /// The one that is `event`; `None` for one that this phone cannot read, or
    /// that this version of the app does not know.
    fn read(event: &'a RoomEvent) -> Option<Self> {
        let content = &event.content;
        let text = |name: &str| content[name].as_str();
        let is_known = event.event_type == RECALL && content["v"].as_u64().is_some_and(|version| version > 0);
        is_known.then(|| Self {
            sender: &event.sender,
            event: text("event_id"),
            stamp: text("stamp"),
            of: text("sender").map_or_else(|| event.sender.clone(), UserId::new),
        })
    }
}

/// The content of a notice that takes nothing back. For the servers it changes
/// the event that has created the room, as an edit does a message: so nobody's
/// phone wakes up for it.
pub(super) fn empty_notice(room: &RoomId) -> Result<Value> {
    let creation = creation_event(room).ok_or_else(|| UsirError::invalid_input("the room is not a channel"))?;
    Ok(json!({ "v": 1, "m.relates_to": { "rel_type": "m.replace", "event_id": creation } }))
}

/// Whether `event` is a notice. One that this phone cannot read says so with
/// what it changes.
pub(super) fn is_recall(event: &RoomEvent) -> bool {
    let is_sealed = || {
        let relation = &event.content["m.relates_to"];
        let creation = creation_event(&event.room_id);
        event.encryption == EventEncryption::UnableToDecrypt
            && relation["rel_type"] == "m.replace"
            && creation.is_some_and(|creation| relation["event_id"] == creation.as_str())
    };
    event.state_key.is_none() && (event.event_type == RECALL || is_sealed())
}

impl Held {
    fn of(event: &RoomEvent, place: Timestamp) -> Self {
        Self {
            sender: event.sender.clone(),
            event_type: event.event_type.clone(),
            content: event.content.clone(),
            place,
        }
    }

    /// The event, as far as it takes to look at it again.
    fn event(&self, waiting: &Waiting) -> RoomEvent {
        let encryption = match self.event_type == RECALL {
            true => EventEncryption::Decrypted {
                sender_device: None,
                sender_master_key: None,
                room_key: waiting.key.clone(),
            },
            false => EventEncryption::UnableToDecrypt,
        };
        RoomEvent {
            room_id: waiting.room.clone(),
            event_id: EventId::new(waiting.message.as_str()),
            sender: self.sender.clone(),
            event_type: self.event_type.clone(),
            state_key: None,
            origin_server_ts: self.place,
            content: self.content.clone(),
            encryption,
            replaces: None,
            sent_as: None,
        }
    }
}

impl Back {
    /// What the others hear of it.
    fn notice(&self) -> Result<Value> {
        let mut content = empty_notice(&self.room)?;
        content["event_id"] = json!(self.event);
        if let Some(stamp) = &self.stamp {
            content["stamp"] = json!(stamp);
        }
        if let Some(sender) = &self.sender {
            content["sender"] = json!(sender);
        }
        Ok(content)
    }

    /// Whether the server may still refuse to delete the message, which then
    /// says again what it did.
    fn is_open(&self) -> bool {
        self.failed.is_none() && !self.is_deleted
    }
}

/// Who says that something is of its sender, from what the least depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Trust {
    /// Nobody but the server.
    Server,
    /// Somebody who had the key that it is encrypted with.
    Key,
    /// A phone of that account.
    Account,
}

impl Trust {
    fn in_event(event: &RoomEvent) -> Self {
        match &event.encryption {
            EventEncryption::Decrypted {
                sender_device: Some(_),
                sender_master_key: Some(_),
                ..
            } => Self::Account,
            EventEncryption::Decrypted { .. } => Self::Key,
            EventEncryption::Plain | EventEncryption::UnableToDecrypt => Self::Server,
        }
    }
}

/// What came of one step for a message that was taken back.
enum Step {
    /// The event of which only the server says that it is the message; `None`
    /// when somebody has deleted that.
    Seen(Option<Box<RoomEvent>>),
    /// The server does not have the message any more. Whether it has deleted
    /// it just now, so that everybody hears of it.
    Deleted(bool),
    /// The notice went out.
    Told,
}

impl Inner {
    /// See [`super::Channels::recall`].
    pub(super) async fn recall(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let channel = self.channel(room).await?;
        let _writing = self.writing.lock().await;
        let mut work = Work::on(self, room, channel).await?;
        let message = work.own(message).await?;
        if message.recalled_by().is_some() {
            return Ok(());
        }
        let out = work.outs.iter_mut().find(|out| out.message == message.id);
        if let Some(event) = &message.event_id {
            // The files go from here, but the server still has to hear which
            // event shows them: it deletes them with that one.
            let files = self.media.shown(&work.id, &message.id, room, event).await?;
            files.into_iter().for_each(|file| work.change(file));
            let was = message.content.clone();
            // Without the stamp nobody has seen yet that the event is it.
            let is_unsure = message.marks().stamp.is_none() && was.get(NUMBER).is_some();
            let says = is_unsure.then(|| digest(&said(&message)));
            let message = work.take_back(message, RecalledBy::Sender);
            work.want_back(&message, Some(&was), says)?;
        } else if let Some(out) = out.filter(|out| out.tried.is_some()) {
            (out.taken_back, out.failed) = (Some(digest(&said(&message))), None);
            work.take_back(message, RecalledBy::Sender);
        } else {
            // Nobody but this phone has it, so it goes without a trace.
            work.without_files(&message.id).await?;
            work.vanish(&message);
        }
        work.finish().await
    }

    /// See [`super::Channels::delete`].
    pub(super) async fn delete(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        let id = ConversationId::of_channel(room);
        let not_there = || UsirError::not_found("no such message on the server");
        let found = self.archive.message(&id, message).await?.ok_or_else(not_there)?;
        if found.sender == self.me {
            return self.recall(room, message).await;
        }
        let event = found.event_id.clone().ok_or_else(not_there)?;
        if found.recalled_by().is_some() {
            return Ok(());
        }
        self.unless_suspended()?;
        let has_told = self.delete_there(room, &event).await?;

        let channel = self.channel(room).await?;
        let _writing = self.writing.lock().await;
        let mut work = Work::on(self, room, channel).await?;
        // Its key can have come meanwhile, or that the server has deleted it.
        let Some(message) = self.archive.message(&id, message).await? else {
            return Ok(());
        };
        if !(has_told && work.is_plain()) {
            work.backs.retain(|back| back.message != message.id);
            work.backs.push(Back {
                room: room.clone(),
                message: message.id.clone(),
                event,
                says: None,
                stamp: message.marks().stamp,
                sender: Some(message.sender.clone()),
                is_deleted: true,
                failed: None,
            });
        }
        if message.recalled_by().is_none() {
            work.take_back(message, RecalledBy::Admin);
        }
        work.finish().await
    }

    /// Does what is to be done next in `room` for a message that was taken
    /// back; `false` when there is nothing. Fails when that is to go later.
    /// `tries` are the attempts with the same before.
    pub(super) async fn recall_next(&self, room: &RoomId, tries: &mut Tries) -> Result<bool> {
        // A new device does not know any room before its first sync.
        let mut heard = self.heard.subscribe();
        let _ = heard.wait_for(|heard| *heard).await;
        let next = {
            // Whoever writes has it in the queue before the archive has it. If
            // the app ended in between, the server would have deleted what
            // stands here again.
            let _writing = self.writing.lock().await;
            self.queue.next_back(room, self.suspended)
        };
        let Some((back, allowances)) = next else {
            return Ok(false);
        };
        let step = match (&back.says, back.is_deleted) {
            (Some(_), _) => self.look_at(room, &back.event).await,
            (None, false) => self.delete_there(room, &back.event).await.map(Step::Deleted),
            (None, true) => self.tell_the_others(&back).await.map(|()| Step::Told),
        };

        let channel = self.channel(room).await?;
        let _writing = self.writing.lock().await;
        let mut work = Work::on(self, room, channel).await?;
        let Some(at) = work.backs.iter().position(|other| *other == back) else {
            // There is something else to do for it by now, or nothing.
            return Ok(true);
        };
        let went = match step {
            Ok(step) => work.goes_on(at, step).await?,
            Err(e) => Err(e),
        };
        match went {
            Ok(()) => {}
            Err(e) if !tries.have_failed(&e) => return Err(e),
            Err(e) if back.is_deleted && may_pass(&e) => self.queue.stays_untold(room, &back.message, allowances),
            Err(e) => work.gives_up(at, e).await?,
        }
        *tries = Tries::default();
        work.finish().await?;
        Ok(true)
    }

    async fn look_at(&self, room: &RoomId, event: &EventId) -> Result<Step> {
        match self.matrix.event(room, event).await {
            Ok(event) => Ok(Step::Seen(Some(event.into()))),
            Err(e) if e.kind == ErrorKind::NotFound && !self.is_out(room).await => Ok(Step::Seen(None)),
            Err(e) => Err(e),
        }
    }

    /// Has the server delete `event`. `false` when it did not have it any
    /// more, and so nobody hears from it that somebody has deleted that.
    async fn delete_there(&self, room: &RoomId, event: &EventId) -> Result<bool> {
        // Whoever may delete any message is not told that. It matters only
        // without encryption, because otherwise a notice goes out anyway.
        let is_there = match self.matrix.key_rule(room) {
            Some(KeyRule::Community { .. }) => true,
            _ => match self.matrix.event(room, event).await {
                Err(e) if e.kind == ErrorKind::NotFound => e.code == codes::MESSAGE_DELETED,
                seen => seen.map(|_| true)?,
            },
        };
        match self.ask(room, || self.matrix.redact(room, event)).await {
            Ok(()) => Ok(is_there),
            Err(e) if e.kind == ErrorKind::NotFound && !self.is_out(room).await => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Sends the notice of `back`. It does no harm that it can go twice.
    async fn tell_the_others(&self, back: &Back) -> Result<()> {
        let (id, notice) = (MessageId::new(format!("recall-{}", back.message)), back.notice()?);
        let send = || self.matrix.send_message_as(&back.room, &id, RECALL, notice.clone());
        self.ask(&back.room, send).await.map(|_| ())
    }
}

impl Work<'_> {
    /// Whether this phone knows that the channel was never encrypted.
    fn is_plain(&self) -> bool {
        let is_created_so = self.channel.as_ref().is_some_and(|channel| !channel.encrypted);
        is_created_so && self.about.encrypted_from.is_none()
    }

    /// Nobody has the own `message`, nor does this phone from now on.
    pub(super) fn vanish(&mut self, message: &MessageRecord) {
        self.outs.retain(|out| out.message != message.id);
        self.backs.retain(|back| back.message != message.id);
        self.drop_message(message);
    }

    /// `by` has taken `message` back.
    pub(super) fn take_back(&mut self, mut message: MessageRecord, by: RecalledBy) -> MessageRecord {
        self.count_out(&message);
        message.recall(by);
        // It does not matter any more that the server refused that to the user.
        self.backs
            .retain(|back| back.message != message.id || back.failed.is_none());
        self.replace(message.clone());
        message
    }

    /// The server is to delete the own `message`, which has its event and was
    /// taken back, and then the others are to hear of it. `was` is its content
    /// from before, as far as this phone has it. `says` is as in
    /// [`Back::says`].
    pub(super) fn want_back(
        &mut self,
        message: &MessageRecord,
        was: Option<&Value>,
        says: Option<String>,
    ) -> Result<()> {
        let Some(event) = message.event_id.clone() else {
            return Ok(());
        };
        if was.is_some() {
            self.change(write(self::was(self.room, &message.id), was)?);
        }
        self.backs.retain(|back| back.message != message.id);
        self.backs.push(Back {
            room: self.room.clone(),
            message: message.id.clone(),
            event,
            says,
            stamp: message.marks().stamp,
            sender: None,
            is_deleted: false,
            failed: None,
        });
        Ok(())
    }

    /// What takes out of the archive what messages said that do not stand
    /// again any more, after the backs were `before`.
    pub(super) fn without_what_was(&self, before: &[Back]) -> Result<Vec<Mutation>> {
        let is_open = |message: &MessageId| {
            let mut backs = self.backs.iter();
            backs.any(|back| back.message == *message && back.is_open())
        };
        let over = before.iter().filter(|back| back.is_open() && !is_open(&back.message));
        over.map(|back| write(was(self.room, &back.message), None::<&Value>))
            .collect()
    }

    /// Notes what came of the `step` for what is at `at` among
    /// [`Self::backs`]. Fails inside when the server cannot be right.
    async fn goes_on(&mut self, at: usize, step: Step) -> Result<Result<()>> {
        match step {
            Step::Deleted(true) => self.is_deleted_there(at),
            Step::Deleted(false) => self.backs[at].is_deleted = true,
            Step::Told => drop(self.backs.remove(at)),
            // Nobody can tell the others any more which one it was.
            Step::Seen(None) => drop(self.backs.remove(at)),
            Step::Seen(Some(event)) => {
                let id = self.backs[at].message.clone();
                let message = self.inner.archive.message(&self.id, &id).await?;
                if is_recall(&event) {
                    // The message never got there, and cannot any more.
                    match message {
                        Some(message) => self.vanish(&message),
                        None => drop(self.backs.remove(at)),
                    }
                    return Ok(Ok(()));
                }
                if self.backs[at].says.as_ref() != Some(&digest(&event.content)) {
                    let text = "the server has another event for what the user took back";
                    return Ok(Err(UsirError::internal(text)));
                }
                let its_stamp = match &event.encryption {
                    EventEncryption::Decrypted { room_key, .. } => stamp(room_key, &event.content),
                    _ => None,
                };
                let Some(mut message) = message else {
                    // It came with a backup, and this phone knows the message
                    // by the ID of its event: it hears of it like the others.
                    let back = &mut self.backs[at];
                    (back.says, back.stamp) = (None, its_stamp);
                    return Ok(Ok(()));
                };
                let marks = Marks {
                    stamp: its_stamp,
                    ..message.marks()
                };
                let marked = message.set_marks(&marks);
                debug_assert!(marked, "what was taken back has room for them");
                self.replace(message.clone());
                self.want_back(&message, Some(&event.content), None)?;
            }
        }
        Ok(Ok(()))
    }

    /// The server has deleted the message of what is at `at` among
    /// [`Self::backs`], and everybody hears of that.
    fn is_deleted_there(&mut self, at: usize) {
        // Without encryption that is enough.
        match self.is_plain() {
            true => drop(self.backs.remove(at)),
            false => self.backs[at].is_deleted = true,
        }
    }

    /// Nothing more comes of what is at `at` among [`Self::backs`], because of
    /// `error`. When the server still has the message, it stands again.
    async fn gives_up(&mut self, at: usize, error: UsirError) -> Result<()> {
        let back = &self.backs[at];
        let was = match back.is_open() {
            true => read::<Value>(&*self.inner.archive, &was(self.room, &back.message)).await?,
            false => None,
        };
        let message = self.inner.archive.message(&self.id, &back.message).await?;
        let Some((was, mut message)) = was.zip(message) else {
            // The server has deleted it, or this phone has not kept what it
            // said, as after a new login.
            self.backs.remove(at);
            return Ok(());
        };
        let now = message.marks();
        message.content = was;
        let marks = Marks {
            sent_at: now.sent_at,
            stamp: now.stamp,
            unplaced: now.unplaced,
            ..message.marks()
        };
        let marked = message.set_marks(&marks);
        debug_assert!(marked, "what has a msgtype is an object");
        self.backs[at].failed = Some(error);
        self.replace(message);
        Ok(())
    }

    /// Takes back what `event`, an `m.room.redaction` at `place`, deletes. Of
    /// what is encrypted it deletes nothing that this phone can read: the
    /// server alone could make up that somebody did. When its operator did,
    /// the message says so from now on ([`Marks::deleted_by_operator`]). Of
    /// anybody else it is noted, for when a notice says the same
    /// ([`Marks::deleted_by`]).
    pub(super) async fn redact(&mut self, event: &RoomEvent, place: Timestamp) -> Result<()> {
        let Some(target) = event.content["redacts"].as_str() else {
            return Ok(());
        };
        let meant = self.named(Some(target), None).await?;
        if meant.is_empty() {
            // It can be an own message that got no answer yet, which then says
            // what event it is ([`Self::confirm`]).
            let deletion = Deletion {
                event: EventId::new(target),
                by: event.sender.clone(),
                place,
            };
            self.outs.iter_mut().for_each(|out| out.note_deletion(&deletion));
        }
        for message in meant {
            self.was_deleted(message, &event.sender, place);
        }
        Ok(())
    }

    /// What becomes of `message` when the server says with an event at `place`
    /// that `user` has deleted it.
    pub(super) fn was_deleted(&mut self, message: MessageRecord, user: &UserId, place: Timestamp) -> MessageRecord {
        let operator = self.channel.as_ref().map(|channel| &channel.creator);
        let by = match user {
            by if *by == message.sender => RecalledBy::Sender,
            by if Some(by) == operator => RecalledBy::Operator,
            _ => RecalledBy::Admin,
        };
        let is_recalled = message.recalled_by().is_some();
        let mut backs = self.backs.iter();
        if let Some(at) = backs.position(|back| back.message == message.id && back.is_open()) {
            self.is_deleted_there(at);
        }
        let stays = !is_recalled && self.trust_in(&message) > Trust::Server;
        let (mut now, mut marks) = (message.clone(), message.marks());
        if marks.unplaced {
            self.comes_no_more(&mut now, &mut marks, place);
        }
        match by {
            RecalledBy::Operator => marks.deleted_by_operator |= stays,
            RecalledBy::Admin if stays && self.shows_a_right(user, &message.sender) => marks.note_deletion(user),
            RecalledBy::Admin | RecalledBy::Sender => {}
        }
        // From a backup there can be one that has no room for them.
        let _ = now.set_marks(&marks);
        if !is_recalled && !stays || marks.is_deletion_certain() {
            return self.take_back(now, by);
        }
        if now != message {
            self.replace(now.clone());
        }
        now
    }

    /// The event of the own `message`, with these `marks`, does not come any
    /// more, and was before what is at `place`. Nobody says where: it does not
    /// go behind others from now on, and what is around it does not say what is
    /// missing there ([`is_placed`](super::stamp::is_placed)).
    fn comes_no_more(&self, message: &mut MessageRecord, marks: &mut Marks, place: Timestamp) {
        self.inner.queue.stays(self.room, &message.id);
        marks.unplaced = true;
        if place < message.timestamp {
            marks.sent_at = Some(message.sent_at());
            message.timestamp = place;
        }
    }

    /// Whether the word of a server that `user` deleted a message of `author`
    /// shows that they had the right to delete those of others. Servers let that
    /// through without the right when both accounts are of one server (room
    /// version 3), which can then say it of any two of them. Of the server of
    /// the community it counts all the same: that can give the right to anybody.
    fn shows_a_right(&self, user: &UserId, author: &UserId) -> bool {
        let creator = self.channel.as_ref().map(|channel| &channel.creator);
        let server = user.server_name();
        server != author.server_name() || server == creator.and_then(UserId::server_name)
    }

    /// Takes back what `event`, a notice at `place`, says. Nobody gets to see
    /// the notice itself.
    pub(super) async fn hear_of_recall(&mut self, event: &RoomEvent, place: Timestamp) -> Result<()> {
        let is_done = match Notice::read(event) {
            Some(notice) => self.heed(&notice, Trust::in_event(event), place).await?,
            None => event.encryption != EventEncryption::UnableToDecrypt,
        };
        if !is_done {
            let (_, waits_for) = self.doubt_about(event, place);
            let id = MessageId::of_event(&event.event_id);
            self.wait(id, waits_for, Some(Held::of(event, place)))?;
        }
        Ok(())
    }

    /// Looks again at the notice `held` for which `waiting` is there.
    pub(super) async fn hear_again(&mut self, waiting: &Waiting, held: &Held) -> Result<()> {
        let event = held.event(waiting);
        let seen = self.inner.matrix.look_again(&event).await?;
        if seen == event {
            return Ok(());
        }
        self.change(waiting.ends()?);
        match is_recall(&seen) {
            true => self.hear_of_recall(&seen, held.place).await,
            // Whoever sent it did not want it to be seen.
            false => Ok(()),
        }
    }

    /// Takes back what `notice`, at `place`, says, as far as that can be of who
    /// it says it is. `false` when it would do more if somebody vouched for it.
    ///
    /// Whoever deletes the message of somebody else has to be allowed to: now,
    /// or when they did, which this phone can hear of much later. The server
    /// says so when it says who has deleted the message ([`Self::redact`]).
    /// Until then the message has what the notice says
    /// ([`Marks::claimed_by`]).
    async fn heed(&mut self, notice: &Notice<'_>, trust: Trust, place: Timestamp) -> Result<bool> {
        let by = match notice.of == *notice.sender {
            true => RecalledBy::Sender,
            false => RecalledBy::Admin,
        };
        let mut meant = self.named(notice.event, notice.stamp).await?;
        meant.retain(|message| {
            message.recalled_by().is_none() && message.sender == notice.of && self.is_meant(message, notice)
        });
        // Nobody but the server says what a notice without encryption says.
        if meant.is_empty() && trust > Trust::Server {
            meant.extend(self.recognize(notice).await?);
        }
        if meant.is_empty() {
            return Ok(true);
        }
        let may = by == RecalledBy::Sender || self.may_delete(notice.sender).await?;
        let (now, later): (Vec<_>, Vec<_>) = meant.into_iter().partition(|message| trust >= self.trust_in(message));
        for mut message in now {
            let mut marks = message.marks();
            marks.note_claim(notice.sender);
            let at = self.outs.iter().position(|out| out.message == message.id);
            if may || marks.is_deletion_certain() {
                if let Some(at) = at {
                    // It got there without that this phone heard of it.
                    let out = self.outs.remove(at);
                    self.without_files(&message.id).await?;
                    self.comes_no_more(&mut message, &mut marks, place);
                    // The notice could name an event of somebody else, which
                    // would never show here then. Of one that the server has
                    // deleted there is nothing to show.
                    let mut deleted = out.deleted.iter().map(|deletion| &deletion.event);
                    message.event_id = deleted.find(|event| notice.event == Some(event.as_str())).cloned();
                    let marked = message.set_marks(&marks);
                    debug_assert!(marked, "what has a msgtype is an object");
                }
                self.take_back(message, by);
            } else if message.set_marks(&marks) {
                self.replace(message);
            }
        }
        Ok(later.is_empty())
    }

    /// The own message that `notice` is about, when this phone did not know its
    /// stamp, and with that.
    ///
    /// Of a message that went out again, because no answer came to it, it does
    /// not know which of its keys the server's copy has ([`Self::confirm`]),
    /// and while there is no answer not even whether the server has it. The
    /// event says both, but when somebody deletes the message at once, that
    /// does not come any more. Nobody else has written anything with a key of
    /// this phone and its number, so the one that has the stamp with one of
    /// them is that message, and it got there.
    async fn recognize(&self, notice: &Notice<'_>) -> Result<Option<MessageRecord>> {
        let Some(named) = notice.stamp.filter(|_| notice.of == self.inner.me) else {
            return Ok(None);
        };
        let mut unsure = self.named(notice.event, None).await?;
        for out in self.outs.iter().filter(|out| out.tried.is_some()) {
            let changed = self.changed().find(|message| message.id == out.message).cloned();
            unsure.extend(match changed {
                None => self.inner.archive.message(&self.id, &out.message).await?,
                changed => changed,
            });
        }
        // One that was taken back does not have its number any more.
        unsure.retain(|message| {
            let has_number = message.content.get(NUMBER).is_some();
            has_number && self.is_own(message) && message.marks().stamp.is_none()
        });
        if unsure.is_empty() {
            return Ok(None);
        }
        let keys = self.inner.matrix.own_room_keys(self.room).await?;
        let has_it = |message: &MessageRecord| {
            let mut stamps = keys.iter().filter_map(|key| stamp(key, &message.content));
            stamps.any(|its| its == named)
        };
        let Some(mut message) = unsure.into_iter().find(has_it) else {
            return Ok(None);
        };
        let marked = message.set_marks(&Marks {
            stamp: Some(named.to_owned()),
            ..message.marks()
        });
        debug_assert!(marked, "what has a msgtype is an object");
        Ok(Some(message))
    }

    /// No event shows the files of the own `message`, and the server does not
    /// have to keep them.
    pub(super) async fn without_files(&mut self, message: &MessageId) -> Result<()> {
        let files = self.inner.media.let_go(&self.id, message).await?;
        files.into_iter().for_each(|file| self.change(file));
        Ok(())
    }

    /// Whether `notice` is about `message`, which has its event or its stamp.
    /// Which event a message is, only the server says. So for one with a stamp
    /// that alone counts, and for one that this phone knows to have none, that
    /// the notice does not name any.
    fn is_meant(&self, message: &MessageRecord, notice: &Notice<'_>) -> bool {
        match message.marks().stamp {
            Some(stamp) => notice.stamp == Some(&*stamp),
            None => notice.stamp.is_none() || self.trust_in(message) == Trust::Server,
        }
    }

    /// Who says that `message` is of its sender.
    fn trust_in(&self, message: &MessageRecord) -> Trust {
        let marks = message.marks();
        let is_sealed = marks.unreadable.is_none() && marks.doubt != Some(Doubt::NotEncrypted);
        match is_sealed && self.is_encrypted_at(message.timestamp) {
            false => Trust::Server,
            true if message.is_unproven() => Trust::Key,
            true => Trust::Account,
        }
    }

    /// Whether `user` may delete the messages of others here, as the syncs
    /// tell it.
    async fn may_delete(&self, user: &UserId) -> Result<bool> {
        let levels = self.inner.matrix.state(self.room, "m.room.power_levels", "").await;
        let levels = match levels {
            Err(e) if [ErrorKind::NotFound, ErrorKind::Forbidden].contains(&e.kind) => None,
            levels => levels?,
        };
        let Some(levels) = levels else {
            return Ok(false);
        };
        let its = levels["users"][user.as_str()].as_i64();
        let its = its.or_else(|| levels["users_default"].as_i64()).unwrap_or(0);
        Ok(its >= levels["redact"].as_i64().unwrap_or(50))
    }

    /// The messages that are `event` or have `stamp`, as they are by now.
    async fn named(&self, event: Option<&str>, stamp: Option<&str>) -> Result<Vec<MessageRecord>> {
        let archive = &self.inner.archive;
        let mut here = match stamp {
            Some(stamp) => archive.messages_stamped(&self.id, stamp).await?,
            None => Vec::new(),
        };
        if let Some(event) = event {
            here.extend(archive.message_of_event(&self.id, &EventId::new(event)).await?);
        }
        let is_named = |message: &MessageRecord| {
            let its = message.event_id.as_ref().map(EventId::as_str);
            event.is_some() && its == event || stamp.is_some() && message.marks().stamp.as_deref() == stamp
        };
        let mut seen = HashSet::new();
        let newest = self.changed().chain(&here).filter(|message| seen.insert(&message.id));
        let named = newest.filter(|message| !self.is_dropped(&message.id) && is_named(message));
        Ok(named.cloned().collect())
    }
}

/// Whether the server may take what it refused with `error` once the user may
/// do more in the channel.
fn may_pass(error: &UsirError) -> bool {
    error.kind == ErrorKind::Forbidden || error.code == codes::OUTSIDE_COMMUNITY
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What this app sends, and reads, is what the contract gives as examples.
    #[test]
    fn notices_say_what_the_contract_says() {
        let schema = include_str!("../../../../contracts/events/community/org.usir.community.recall.schema.json");
        let schema: Value = serde_json::from_str(schema).unwrap();
        let examples = schema["examples"].as_array().unwrap();
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let creation = text(&examples[0]["m.relates_to"]["event_id"]);
        let back = |example: &Value| Back {
            room: RoomId::new(creation.replacen('$', "!", 1)),
            message: MessageId::new("message"),
            event: EventId::new(text(&example["event_id"])),
            says: None,
            stamp: example.get("stamp").map(text),
            sender: example.get("sender").map(|sender| UserId::new(text(sender))),
            is_deleted: true,
            failed: None,
        };
        let [own, of_another, nothing] = &examples[..] else {
            panic!("{examples:?}");
        };
        for example in [own, of_another] {
            assert_eq!(back(example).notice().unwrap(), *example);
        }
        assert_eq!(empty_notice(&back(own).room).unwrap(), *nothing);

        let alice = UserId::new("@alice:hs1.usir.test");
        let event = |example: &Value| RoomEvent {
            room_id: back(own).room,
            event_id: EventId::new("$notice"),
            sender: alice.clone(),
            event_type: RECALL.to_owned(),
            state_key: None,
            origin_server_ts: Timestamp::UNIX_EPOCH,
            content: example.clone(),
            encryption: EventEncryption::Plain,
            replaces: None,
            sent_as: None,
        };
        for example in examples {
            let event = event(example);
            assert!(is_recall(&event));
            assert!(!is_recall(&RoomEvent {
                state_key: Some(String::new()),
                ..event.clone()
            }));
            let notice = Notice::read(&event).unwrap();
            assert_eq!(notice.event, example["event_id"].as_str());
            assert_eq!(notice.stamp, example["stamp"].as_str());
            assert_eq!(notice.of.as_str(), example["sender"].as_str().unwrap_or(alice.as_str()));
            // One that this phone cannot read.
            let sealed = |relation: &Value| RoomEvent {
                event_type: "m.room.encrypted".to_owned(),
                content: json!({ "session_id": "key", "m.relates_to": relation }),
                encryption: EventEncryption::UnableToDecrypt,
                ..event.clone()
            };
            assert!(is_recall(&sealed(&example["m.relates_to"])));
            for other in [
                Value::Null,
                json!({ "m.in_reply_to": { "event_id": creation } }),
                json!({ "rel_type": "m.replace", "event_id": "$message" }),
                json!({ "rel_type": "m.reference", "event_id": creation }),
            ] {
                assert!(!is_recall(&sealed(&other)), "{other}");
            }
        }
    }
}
