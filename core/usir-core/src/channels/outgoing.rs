// SPDX-License-Identifier: AGPL-3.0-only

//! The messages that the user writes in the channels, on their way to the
//! server.
//!
//! One is in the archive from the moment on that the user sends it, under an
//! ID of this phone that it keeps, and beside it a record of how far it is
//! ([`Out`]) until the server has confirmed it. So none gets lost when the app
//! ends. In each channel one goes after the other, in the order in which the
//! user wrote them.
//!
//! Files have to be there before the message that shows them goes
//! (`uploads.rs`). Those that come after it do not wait for that.
//!
//! And none goes twice. When there was no answer, nobody knows whether the
//! server has the message. It goes again under the same ID, of which the
//! server takes only one from this device
//! ([`MatrixGateway::send_message_as`]). Once the server has forgotten the ID,
//! only the user can decide that it goes again ([`MAY_BE_SENT`]).
//!
//! When the user takes back such a message, a notice that says nothing goes
//! out under its ID (`recalls.rs`). Then the message cannot get there any
//! more, or the answer says as which event it did.
//!
//! [`MatrixGateway::send_message_as`]: usir_types::MatrixGateway::send_message_as

use std::collections::HashSet;
use std::future::pending;
use std::sync::Arc;

use futures::stream::{self, BoxStream, FuturesUnordered, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{OwnedRwLockWriteGuard, RwLockReadGuard, watch};
use usir_dm::delivery::MAX_CONTENT_LEN;
use usir_media::content::role_of;
use usir_types::archive::{Marks, MessageRecord, Mutation};
use usir_types::error::codes::M_FORBIDDEN;
use usir_types::error_codes::USIR_MEDIA_CLAIM_EXPIRED;
use usir_types::matrix::{KeyRule, Membership, SentMessage, TimelineGap, check_encryptable, codes};
use usir_types::{DeviceId, ErrorKind, MessageId, Result, RoomId, Timestamp, UsirError};

use super::arrivals::just_before;
use super::kept::{read, write};
use super::queue::{Out, Outlook, Row, Rows, Tries, did_not_arrive};
use super::recalls::{RECALL, empty_notice};
use super::stamp::{NUMBER, digest, is_proven, said, stamp};
use super::work::Work;
use super::{Inner, Outgoing, OutgoingState, not_there, places};
use crate::online::changes_only;

/// The code of an own message that does not go again by itself: an earlier
/// attempt may have reached the server, which would not know it for the same
/// any more.
pub const MAY_BE_SENT: &str = "USIR_CHANNEL_MAY_BE_SENT";

/// The type of the events with messages.
const MESSAGE: &str = "m.room.message";

/// The number of the last message that a device has sent in a channel
/// (`field.org.usir.number.schema.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Number {
    device: DeviceId,
    epoch: u64,
    seq: u64,
}

impl Number {
    pub(super) fn key(room: &RoomId) -> String {
        format!("number/{room}")
    }

    /// The one after `last`. Another device begins with a new epoch.
    fn after(last: Option<Self>, device: &DeviceId, now: Timestamp) -> Self {
        match last {
            Some(last) if last.device == *device => Self {
                seq: last.seq + 1,
                ..last
            },
            last => {
                let now = u64::try_from(now.as_millis()).unwrap_or_default();
                Self {
                    device: device.clone(),
                    epoch: now.max(last.map_or(1, |last| last.epoch + 1)),
                    seq: 1,
                }
            }
        }
    }
}

/// A message that goes to the server now, or an empty notice in its place if
/// the user has taken it back.
struct Attempt {
    id: MessageId,
    event_type: &'static str,
    content: Value,
    /// The server may have the message from an earlier one.
    may_be_there: bool,
}

/// Held for as long as one is under way ([`Inner::under_way`]).
type UnderWay<'a> = RwLockReadGuard<'a, ()>;

/// What is done in a channel by itself, for as long as it takes. Each of these
/// waits for nothing but its own failures.
#[derive(Clone, PartialEq, Eq, Hash)]
enum What {
    /// The messages that can go do that, one after the other.
    Messages,
    /// The files of this message go to the server.
    Files(MessageId),
    /// Those that were taken back are deleted, and the others hear of it.
    Recalls,
}

impl Inner {
    /// See [`super::Channels::send_with`].
    pub(super) async fn send(
        &self,
        room: &RoomId,
        content: Value,
        files: impl FnOnce(&MessageId) -> Vec<Mutation>,
    ) -> Result<MessageId> {
        self.unless_suspended()?;
        let channel = self.channel(room).await?.ok_or_else(not_there)?;
        let _writing = self.writing.lock().await;
        let mut work = Work::on(self, room, Some(channel)).await?;
        let id = work.write(content).await?;
        files(&id).into_iter().for_each(|file| work.change(file));
        work.finish().await?;
        Ok(id)
    }

    /// See [`super::Channels::send_again`].
    pub(super) async fn send_again(&self, room: &RoomId, message: &MessageId) -> Result<()> {
        self.unless_suspended()?;
        let channel = self.channel(room).await?.ok_or_else(not_there)?;
        let _writing = self.writing.lock().await;
        let mut work = Work::on(self, room, Some(channel)).await?;
        let message = work.own(message).await?;
        let out = work.outs.iter().find(|out| out.message == message.id);
        if !is_unsent(&message) || out.is_some_and(Out::waits) {
            return Ok(());
        }
        // Only who knows that the server may have it can want that it goes
        // all the same.
        let is_known = |out: &&Out| out.failed.as_ref().is_some_and(|error| error.code == MAY_BE_SENT);
        let before = out.filter(|out| !is_known(out)).cloned();
        work.put_last(message, before).await?;
        work.finish().await
    }

    pub(super) fn unless_suspended(&self) -> Result<()> {
        match self.suspended {
            true => Err(UsirError::suspended()),
            false => Ok(()),
        }
    }

    /// See [`super::Channels::outgoing`].
    pub(super) fn outgoing(self: Arc<Self>, room: RoomId) -> BoxStream<'static, Vec<Outgoing>> {
        let (mut rows, suspended) = (self.queue.rows(), self.suspended);
        rows.mark_changed();
        let begin = async move {
            // Whoever shows the messages hears of an archive that cannot be
            // read.
            let _ = self.queue.read(&*self.archive).await;
        };
        let next = move |(mut rows, room): (watch::Receiver<Rows>, RoomId)| async move {
            rows.changed().await.ok()?;
            let all = rows.borrow_and_update().get(&room).map(|row| row.all(suspended));
            Some((all.unwrap_or_default(), (rows, room)))
        };
        let all = stream::once(begin).flat_map(move |()| stream::unfold((rows.clone(), room.clone()), next));
        changes_only(all.boxed())
    }

    /// See [`super::Channels::state_of`].
    pub(super) fn state_of(&self, room: &RoomId, message: &MessageRecord) -> Option<OutgoingState> {
        self.queue.state_of(room, message, self.suspended)
    }

    /// See [`super::Channels::keep_sending`].
    pub(super) async fn keep_sending<T, F>(&self, look: impl Fn() -> T, pause: impl Fn(T, UsirError, u32) -> F)
    where
        F: Future<Output = ()>,
    {
        let (mut failures, look, pause) = (0, &look, &pause);
        loop {
            let seen = look();
            let Err(e) = self.queue.read(&*self.archive).await else {
                break;
            };
            failures += 1;
            pause(seen, e, failures).await;
        }
        let (mut rows, mut at_work) = (self.queue.rows(), HashSet::new());
        let mut working = FuturesUnordered::new();
        loop {
            let all = to_do(&rows.borrow_and_update(), self.suspended);
            for to_do in all {
                if at_work.insert(to_do.clone()) {
                    working.push(async move {
                        let (room, what) = &to_do;
                        self.work_off(room, what, look, pause).await;
                        to_do
                    });
                }
            }
            tokio::select! {
                biased;
                Ok(()) = rows.changed() => {}
                Some(done) = working.next() => {
                    at_work.remove(&done);
                }
            }
        }
    }

    /// Does `what` there is to do in `room`, one thing after the other.
    async fn work_off<T, F>(
        &self,
        room: &RoomId,
        what: &What,
        look: &impl Fn() -> T,
        pause: &impl Fn(T, UsirError, u32) -> F,
    ) where
        F: Future<Output = ()>,
    {
        let (mut failures, mut tries) = (0, Tries::default());
        loop {
            let seen = look();
            let is_done = match what {
                What::Messages => self.send_next(room).await,
                What::Files(message) => self.upload(room, message).await.map(|()| false),
                What::Recalls => self.recall_next(room, &mut tries).await,
            };
            match is_done {
                Ok(true) => failures = 0,
                Ok(false) => return,
                Err(e) => {
                    failures += 1;
                    pause(seen, e, failures).await;
                }
            }
        }
    }

    /// Makes one attempt to send the first message of `room` that waits;
    /// `false` when there is none. Fails when that is to go later. One that
    /// does not go at all is out of the way of the others.
    pub(super) async fn send_next(&self, room: &RoomId) -> Result<bool> {
        let Some((attempt, _under_way)) = self.begin(room).await? else {
            return Ok(false);
        };
        let sent = self.request(room, &attempt).await;
        self.settle(room, &attempt, sent).await?;
        Ok(true)
    }

    /// See [`super::Channels::stop_sending`].
    pub(super) async fn stop_sending(&self) -> OwnedRwLockWriteGuard<()> {
        self.under_way.clone().write_owned().await
    }

    /// The first message of `room` that waits, after the archive has that the
    /// server may have it from now on.
    async fn begin(&self, room: &RoomId) -> Result<Option<(Attempt, UnderWay<'_>)>> {
        let mut heard = self.heard.subscribe();
        loop {
            let _writing = self.writing.lock().await;
            let mut work = Work::on(self, room, None).await?;
            let next = self.queue.next(room);
            let Some(at) = work.outs.iter().position(|out| next.as_ref() == Some(&out.message)) else {
                return Ok(None);
            };
            let Some(message) = self.archive.message(&work.id, &work.outs[at].message).await? else {
                work.outs.remove(at);
                work.finish().await?;
                continue;
            };
            let is_encrypted = match self.is_encrypted(room).await {
                Ok(is_encrypted) => is_encrypted,
                Err(error) if self.queue.has_failed(room, &message.id, &error) => {
                    work.outs[at].failed = Some(error);
                    work.finish().await?;
                    self.queue.goes_on(room);
                    continue;
                }
                Err(error) => return Err(error),
            };
            let out = &work.outs[at];
            let says = match out.is_same_for(&self.device, self.clock.now()) {
                true if out.taken_back.is_some() => Some(empty_notice(room)?),
                true => self.with_files(&message, is_encrypted).await?,
                false => None,
            };
            if let Some(says) = says {
                let Ok(under_way) = self.under_way.try_read() else {
                    drop((work, _writing));
                    return pending().await;
                };
                let attempt = work.attempt(at, message, says, is_encrypted).await?;
                work.finish().await?;
                return Ok(Some((attempt, under_way)));
            }
            if work.outs[at].tried.is_none() {
                // They were there, and it cannot show them any more.
                let text = "the server does not keep the files any longer";
                let error = UsirError::new(ErrorKind::Conflict, USIR_MEDIA_CLAIM_EXPIRED, text);
                if self.queue.is_without_files(room, &message.id, &error) {
                    work.outs[at].failed = Some(error);
                    work.finish().await?;
                }
                continue;
            }
            if *heard.borrow() {
                let text = "the server may have the message, and would not know it for the same";
                work.outs[at].failed = Some(UsirError::new(ErrorKind::Conflict, MAY_BE_SENT, text));
                work.finish().await?;
                self.queue.goes_on(room);
                continue;
            }
            // If the server has it, the next sync may bring it.
            drop((work, _writing));
            self.queue.is_held_up(room);
            // It cannot end before this does.
            let _ = heard.wait_for(|heard| *heard).await;
        }
    }

    /// Whether what goes out in `room` is encrypted. Fails for good when the
    /// account is not there any more.
    pub(super) async fn is_encrypted(&self, room: &RoomId) -> Result<bool> {
        if let Some(rule) = self.matrix.key_rule(room) {
            return Ok(matches!(rule, KeyRule::Community { .. }));
        }
        let has_heard = *self.heard.borrow();
        Err(match has_heard && self.is_out(room).await {
            true => {
                let text = "the account is not in the channel any more";
                UsirError::new(ErrorKind::Forbidden, M_FORBIDDEN, text)
            }
            false => {
                let text = "nobody has said yet who gets the keys of the channel";
                UsirError::new(ErrorKind::Conflict, codes::KEY_RULE_MISSING, text)
            }
        })
    }

    /// Whether the account is not in `room`, as the syncs tell it. Then nobody
    /// says who gets the keys there once the app was opened again.
    pub(super) async fn is_out(&self, room: &RoomId) -> bool {
        let own = self.matrix.state(room, "m.room.member", self.me.as_str()).await;
        match own {
            Ok(own) => {
                let own = own.unwrap_or_default();
                let membership = own["membership"].as_str().and_then(Membership::parse);
                matches!(membership, Some(Membership::Leave | Membership::Ban))
            }
            // The first sync of a new login has brought all that it is in.
            Err(e) => e.kind == ErrorKind::NotFound,
        }
    }

    async fn request(&self, room: &RoomId, attempt: &Attempt) -> Result<SentMessage> {
        let send = || {
            let (event_type, content) = (attempt.event_type, attempt.content.clone());
            self.matrix.send_message_as(room, &attempt.id, event_type, content)
        };
        self.ask(room, send).await
    }

    /// Asks the server for something in `room`. When it refuses because it had
    /// lost that the account is there, asks once more.
    pub(super) async fn ask<T, F>(&self, room: &RoomId, request: impl Fn() -> F) -> Result<T>
    where
        F: Future<Output = Result<T>>,
    {
        let answer = request().await;
        let is_refused = answer.as_ref().is_err_and(|e| Outlook::of(e) == Outlook::Never);
        match is_refused && self.people.come_back(room).await? {
            true => request().await,
            false => answer,
        }
    }

    /// Has the archive know what came of `attempt`. Fails when the message is
    /// to go later.
    async fn settle(&self, room: &RoomId, attempt: &Attempt, sent: Result<SentMessage>) -> Result<()> {
        let channel = self.channel(room).await?;
        let _writing = self.writing.lock().await;
        let mut work = Work::on(self, room, channel).await?;
        // When it is not there, a sync has brought it meanwhile.
        if let Some(at) = work.outs.iter().position(|out| out.message == attempt.id) {
            let failed = match sent {
                Ok(sent) => {
                    let can_be = work.confirm(at, attempt, sent).await?;
                    (!can_be).then(|| UsirError::internal("the server has another message for this one"))
                }
                Err(e) => Some(e),
            };
            if let Some(e) = failed {
                let out = &mut work.outs[at];
                if !attempt.may_be_there && did_not_arrive(&e) {
                    out.tried = None;
                }
                if out.tried.is_none() && out.taken_back.is_some() {
                    work.lose(at).await?;
                } else if self.queue.has_failed(room, &attempt.id, &e) {
                    out.failed = Some(e);
                } else {
                    work.finish().await?;
                    return Err(e);
                }
            }
            work.finish().await?;
        }
        self.queue.goes_on(room);
        Ok(())
    }
}

impl Work<'_> {
    /// The message of the user with this ID.
    pub(super) async fn own(&self, message: &MessageId) -> Result<MessageRecord> {
        let message = self.inner.archive.message(&self.id, message).await?;
        let message = message.filter(|message| self.is_own(message));
        message.ok_or_else(|| UsirError::not_found("the user has no such message"))
    }

    /// Writes a message with `content`, which goes after the others.
    async fn write(&mut self, content: Value) -> Result<MessageId> {
        let now = self.inner.clock.now();
        let mut message = MessageRecord {
            conversation: self.id.clone(),
            id: MessageId::generate(now, &*self.inner.rng),
            sender: self.inner.me.clone(),
            timestamp: now,
            event_id: None,
            content,
        };
        message.remove_marks();
        if let Some(content) = message.content.as_object_mut() {
            content.remove(NUMBER);
        }
        check(&message)?;
        match self.last().await? {
            // Whoever writes something has seen what is before it.
            Some(last) => self.has_seen(last).await?,
            // No sync has brought the channel since there is this archive.
            None if !self.is_known => {
                let (gap, place) = (TimelineGap::whole_timeline(), just_before(now));
                self.put_gap(self.id_of(&gap), &gap, place);
                self.about.read = Some(place);
            }
            None => {}
        }
        let id = message.id.clone();
        self.put_last(message, None).await?;
        Ok(id)
    }

    /// Puts `message` at the end of the channel, and has it go after the
    /// others. The server may have it if it was tried `before`.
    async fn put_last(&mut self, mut message: MessageRecord, before: Option<Out>) -> Result<()> {
        let now = self.inner.clock.now();
        let last = self.last().await?.map(|last| last.timestamp).max(self.about.read);
        let places = places::after(last.map(Timestamp::as_millis), [now.as_millis()], now.as_millis());
        message.timestamp = Timestamp::from_millis(places[0]);
        // Somebody can have said already that they deleted the one that the
        // server may have. Another one has nothing of that.
        let known = before.as_ref().map(|_| message.marks()).unwrap_or_default();
        message.remove_marks();
        let marked = message.set_marks(&Marks {
            sent_at: (now != message.timestamp).then_some(now),
            ..known
        });
        debug_assert!(marked, "what has a msgtype is an object");
        self.outs.retain(|out| out.message != message.id);
        let new = || Out {
            room: self.room.clone(),
            message: message.id.clone(),
            device: self.inner.device.clone(),
            tried: None,
            failed: None,
            file: role_of(&message.content),
            taken_back: None,
            deleted: Vec::new(),
        };
        let failed = None;
        self.outs
            .push(before.map_or_else(new, |before| Out { failed, ..before }));
        self.senders.insert(self.inner.me.clone());
        self.was_active_at(now);
        self.replace(message);
        Ok(())
    }

    /// Notes that `message`, which is the one at `at` in the queue and `says`
    /// this now, goes out, encrypted or not.
    async fn attempt(
        &mut self,
        at: usize,
        mut message: MessageRecord,
        says: Value,
        is_encrypted: bool,
    ) -> Result<Attempt> {
        if self.outs[at].taken_back.is_some() {
            return Ok(Attempt {
                id: message.id,
                event_type: RECALL,
                content: says,
                may_be_there: true,
            });
        }
        let now = self.inner.clock.now();
        message.content = says;
        if is_encrypted && message.content.get(NUMBER).is_none() {
            let key = Number::key(self.room);
            let last = read(&*self.inner.archive, &key).await?;
            let number = Number::after(last, &self.inner.device, now);
            message.content[NUMBER] = json!({ "v": 1, "epoch": number.epoch, "seq": number.seq });
            self.change(write(key, Some(&number))?);
        }
        self.replace(message.clone());
        let out = &mut self.outs[at];
        let may_be_there = out.tried.is_some();
        if !may_be_there {
            out.device = self.inner.device.clone();
            out.tried = Some(now);
            self.inner.queue.goes_out(self.room, &message.id, now);
        }
        Ok(Attempt {
            id: message.id.clone(),
            event_type: MESSAGE,
            content: said(&message),
            may_be_there,
        })
    }

    /// The server has the message at `at` in the queue, as it has `sent` for
    /// this `attempt`. Where that is among the others only a sync tells.
    /// `false` when that is certainly another message.
    async fn confirm(&mut self, at: usize, attempt: &Attempt, sent: SentMessage) -> Result<bool> {
        let archive = &self.inner.archive;
        let there = archive.message_of_event(&self.id, &sent.event_id).await?;
        let taken_back = self.outs[at].taken_back.clone();
        let says = taken_back.clone().unwrap_or_else(|| digest(&attempt.content));
        if there.as_ref().is_some_and(|there| !self.can_be_own(there, &says)) {
            return Ok(false);
        }
        let message = archive.message(&self.id, &attempt.id).await?;
        let deletions = self.outs.remove(at).into_deletions_of(&sent.event_id);
        let Some(mut message) = message else {
            return Ok(true);
        };
        // What the server has from an earlier attempt can have another key.
        let key = sent.room_key.filter(|_| !attempt.may_be_there);
        let by_its_key = key.and_then(|key| stamp(&key, &attempt.content));
        // What an old backup says of it counts for nothing.
        let marks = match there.as_ref().filter(|there| is_proven(there)) {
            // One has, and nobody could tell then that it was this one.
            Some(there) => {
                message.timestamp = there.timestamp;
                if let Some(by) = there.recalled_by() {
                    message.recall(by);
                }
                let its = there.marks();
                Marks {
                    sent_at: its.sent_at,
                    stamp: its.stamp.or(by_its_key),
                    deleted_by_operator: its.deleted_by_operator,
                    deleted_by: its.deleted_by,
                    claimed_by: its.claimed_by,
                    ..Marks::default()
                }
            }
            None => Marks {
                // A notice can have said before that it is this one.
                stamp: by_its_key.or(message.marks().stamp),
                unplaced: true,
                ..message.marks()
            },
        };
        if let Some(there) = there {
            self.drop_message(&there);
        }
        message.event_id = Some(sent.event_id);
        let marked = message.set_marks(&marks);
        debug_assert!(marked, "what has a msgtype is an object");
        self.replace(message.clone());
        if let Some(says) = taken_back {
            // The event can be the empty notice as well, and which key an
            // earlier attempt had, only the event says.
            let was = (attempt.event_type == MESSAGE).then_some(&attempt.content);
            let has_number = was.is_some_and(|was| was.get(NUMBER).is_some());
            let is_unsure = was.is_none() || has_number && marks.stamp.is_none();
            self.want_back(&message, was, is_unsure.then_some(says))?;
            return Ok(true);
        }
        // While this phone does not know the channel, it cannot tell either how
        // much the word of the server counts there.
        if self.channel.is_some() {
            for deletion in deletions {
                message = self.was_deleted(message, &deletion.by, deletion.place);
            }
        }
        if message.recalled_by().is_some() {
            self.without_files(&message.id).await?;
        }
        Ok(true)
    }

    /// Whether `there` can be the own message that `says` this, although
    /// nobody knew it: only the server says that it is.
    fn can_be_own(&self, there: &MessageRecord, says: &str) -> bool {
        let is_readable = there.recalled_by().is_none() && there.marks().unreadable.is_none();
        let says_the_same = || digest(&said(there)) == says;
        !is_proven(there) || self.is_own(there) && (!is_readable || says_the_same())
    }

    /// The server does not have what is at `at` in the queue, which the user
    /// has taken back.
    async fn lose(&mut self, at: usize) -> Result<()> {
        let out = self.outs.remove(at);
        if let Some(message) = self.inner.archive.message(&self.id, &out.message).await? {
            self.vanish(&message);
        }
        Ok(())
    }
}

/// What there is to do in all channels for an account that is `suspended` or
/// not.
fn to_do(rows: &Rows, suspended: bool) -> Vec<(RoomId, What)> {
    let of = |(room, row): (&RoomId, &Row)| {
        let messages = row.has_waiting().then_some(What::Messages);
        let files = row.to_upload().map(|message| What::Files(message.clone()));
        // The server would refuse them.
        let going = messages.into_iter().chain(files).filter(|_| !suspended);
        let all = going.chain(row.next_back(suspended).map(|_| What::Recalls));
        all.map(|what| (room.clone(), what)).collect::<Vec<_>>()
    };
    rows.iter().flat_map(of).collect()
}

/// Whether an own message has never been confirmed, nor taken back.
fn is_unsent(message: &MessageRecord) -> bool {
    message.event_id.is_none() && message.recalled_by().is_none()
}

/// Refuses a message that no server takes, or that this phone cannot keep.
fn check(message: &MessageRecord) -> Result<()> {
    let content = &message.content;
    if !content["msgtype"].is_string() {
        return Err(UsirError::invalid_input("a message without a msgtype"));
    }
    if serde_json::to_vec(content).map_or(usize::MAX, |json| json.len()) > MAX_CONTENT_LEN {
        return Err(UsirError::invalid_input("the message is too long"));
    }
    // The channel can turn to encryption before it goes.
    check_encryptable(MESSAGE, content)?;
    Mutation::PutMessage(message.clone()).check()
}
