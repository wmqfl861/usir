// SPDX-License-Identifier: AGPL-3.0-only

//! Messages that were taken back, by the user or by the peer.
//!
//! The peer's phone hears of a recall from this phone, in an encrypted
//! message, whatever way the message went. The [`Delivery`] of the chat sees
//! to that as it does for messages. Besides, the server deletes every copy it
//! has. When the user deletes the chat right after, both come first and this
//! account leaves the room after them.
//!
//! The user asks for this alone, and it says nothing but which message is
//! meant. So it does not wait for what the two sides think of the server, and
//! it also goes to an account that the user blocked: once, as long as a phone
//! of it is there. That account's server cannot make this phone try again and
//! again, which would tell it when the phone is online.

use futures::FutureExt;
use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};
use usir_types::archive::{MessageRecord, Mutation};
use usir_types::content::files_of;
use usir_types::matrix::{RoomEvent, ToDeviceEvent};
use usir_types::{ConversationId, EventId, MasterKey, MessageId, Result, RoomId, UserId, UsirError};

use super::jobs::{Finding, Outcome, Remote};
use super::messages::Note;
use super::state::{Core, Kept};
use super::tasks::Task;
use crate::chat::{Chat, Standing};
use crate::delivery::{Delivery, IncomingMsg, IncomingRecall, OutgoingStatus, Path, RECORD_MODULE, Unfinished};
use crate::view;

/// What the user took back in a chat that is gone, as far as the others do
/// not know of it yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct TakenBack {
    pub peer: UserId,
    /// The identity of the peer that the chat went by. Without one there is
    /// nobody to tell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered: Option<MasterKey>,
    #[serde(flatten)]
    pub rest: Unfinished,
}

impl TakenBack {
    /// What comes next, in `room`; `None` when nothing is left. The peer's
    /// phone comes first: the server lets an account delete only a few
    /// messages a minute.
    pub fn step(&self, remote: Remote, room: &RoomId) -> Option<BoxFuture<'static, Outcome<Finding>>> {
        if let (Some(recall), Some(registered)) = (self.rest.recalls.first(), &self.registered) {
            let (peer, registered) = (self.peer.clone(), registered.clone());
            return Some(remote.send_last_recall(peer, registered, recall.clone()).boxed());
        }
        let copy = self.rest.redactions.first().cloned()?;
        Some(remote.redact(room.clone(), copy, None).boxed())
    }

    /// That is done, or cannot be done. `false` when nothing was left.
    fn pass(&mut self) -> bool {
        let Unfinished { recalls, redactions } = &mut self.rest;
        if !recalls.is_empty() {
            recalls.remove(0);
        } else if !redactions.is_empty() {
            redactions.remove(0);
        } else {
            return false;
        }
        true
    }
}

impl Core {
    // --- By the user -------------------------------------------------------

    /// The user takes a message back. The archive has that before this
    /// answers, so that it stays taken back.
    pub async fn take_back(&mut self, id: &ConversationId, message: &MessageId) -> Result<()> {
        self.chat(id)?;
        // The archive may lack what a sync or a post brought just now, such
        // as a copy on the server.
        self.save().await?;
        let record = self.message(id, message).await?;
        let record = record.filter(|record| record.sender == self.me && !record.is_note());
        let (Some(record), Some(mut line)) = (record, self.lines.get(id).cloned()) else {
            return Err(no_such_message());
        };
        if record.recalled_by().is_some() {
            return Ok(());
        }
        let step = line.recall(&record, self.outgoing_status(id, message).await?);
        let is_gone = |mutation: &Mutation| matches!(mutation, Mutation::DeleteMessage { .. });
        if step.mutations.iter().any(is_gone) {
            self.read_no_further(id, message).await?;
        }
        let mut mutations = Vec::new();
        if !files_of(&record.content).is_empty() {
            // Nobody is to get these any more, whether an event shows them or
            // not.
            self.tasks.cancel(&Task::Upload(id.clone(), message.clone()));
            mutations = self.deps.uploads.let_go(id, message).await?;
        }
        mutations.extend(step.mutations);
        self.deps.archive.commit(mutations).await?;
        self.lines.insert(id.clone(), line);
        self.send_frames(id, step.actions);
        self.stop_giving(id, message);
        // The next message does not wait for what this one failed for.
        let post = Task::Post(id.clone());
        if !self.tasks.is_running(&post) {
            self.tasks.start_over(&post, self.now());
        }
        Ok(())
    }

    /// Whether the peer's phone still has to hear of a message that the user
    /// took back.
    fn tells_recall(&self, id: &ConversationId) -> bool {
        self.hears_recalls(id).is_some() && self.lines.get(id).is_some_and(Delivery::owes_recall)
    }

    /// A chat whose messages the peer's phone may have, as long as the peer is
    /// who it was.
    pub fn hears_recalls(&self, id: &ConversationId) -> Option<&Chat> {
        let hears = |chat: &&Chat| chat.is_with_peer() && chat.standing == Standing::Proceed;
        self.chats.get(id).filter(hears)
    }

    /// Whether this phone keeps track of the phones of `peer`.
    pub fn looks_for(&self, peer: &UserId) -> bool {
        self.listens_to(peer) || self.with_peer(peer).iter().any(|id| self.tells_recall(id))
    }

    /// Whether the user blocked the peer of a chat.
    pub fn is_blocked(&self, id: &ConversationId) -> bool {
        self.chats
            .get(id)
            .is_some_and(|chat| self.blocks.contains_key(&chat.peer))
    }

    /// Schedules what a chat owes for the messages that the user took back.
    pub fn schedule_recalls(&mut self, id: &ConversationId) {
        let now = self.now();
        let (Some(chat), Some(line)) = (self.chats.get(id), self.lines.get(id)) else {
            return;
        };
        if line.owed_redaction().is_some() {
            self.tasks.ensure(Task::Redact(id.clone()), now);
        }
        if line.recalling().is_some() {
            self.tasks.ensure(Task::SendRecall(id.clone()), now);
        }
        if self.tells_recall(id) && self.phones_of(chat).is_none() {
            self.tasks.ensure(Task::FindPhones(chat.peer.clone()), now);
        }
    }

    /// The server has `event`, a copy of a message of this account.
    pub async fn on_copy(&mut self, id: &ConversationId, message: &MessageId, event: &EventId) {
        // Without the archive this phone cannot tell what the user did with
        // the message. The server deletes the copy after some days anyway.
        let Ok(Some(record)) = self.message(id, message).await else {
            return;
        };
        let status = self.outgoing_status(id, message).await.unwrap_or_default();
        self.deliver(id, |line, _| line.on_copy(&record, status, event));
    }

    /// A sync brought a message of this account. This phone may not know that
    /// the server has it: an answer got lost, or another phone sent it.
    pub async fn on_own_message(&mut self, id: &ConversationId, event: &RoomEvent) {
        if self.lines.contains_key(id)
            && let Ok(message) = IncomingMsg::from_room_event(event)
        {
            // The account's own server took it.
            self.deliver(id, |line, _| line.on_own_msg(&message, event.origin_server_ts));
            self.on_shown(id, &message, &event.event_id).await;
            self.on_copy(id, &message.id, &event.event_id).await;
        }
    }

    // --- When the user deletes the chat ------------------------------------

    /// Ends the delivery of a chat that the user deletes. Gives what is left
    /// to do for the messages that the user took back.
    pub fn end_line(&mut self, id: &ConversationId) -> Option<TakenBack> {
        self.part(id);
        self.forget_files(id);
        let mut rest = self.lines.remove(id)?.end();
        let chat = self.chats.get(id)?;
        if !chat.is_with_peer() || chat.registration.is_none() {
            rest.recalls.clear();
        }
        (rest != Unfinished::default()).then(|| TakenBack {
            peer: chat.peer.clone(),
            registered: chat.master_key().cloned(),
            rest,
        })
    }

    /// What came first before this account leaves `room` is over.
    pub fn go_on_leaving(&mut self, room: &RoomId) {
        let Some(leaving) = self.leaving.get_mut(room) else {
            return;
        };
        if leaving.way_back.take().is_some() || leaving.taken_back.as_mut().is_some_and(TakenBack::pass) {
            self.unsaved.insert(Kept::Leaving(room.clone()));
            self.tasks.schedule(Task::Leave(room.clone()), self.now());
        }
    }

    // --- By the peer -------------------------------------------------------

    /// The peer took a message back, as its phone says on the channel or in
    /// an encrypted message. What the server says about that does not count.
    pub async fn on_recall(&mut self, id: &ConversationId, recall: &IncomingRecall, path: Path) {
        // It may have written and taken back before this phone hears of the
        // answer to the request.
        self.take_as_accepted(id);
        // When the archive cannot say whose the message is, there is no
        // receipt either, and the peer tells again.
        if let Ok(known) = self.message(id, &recall.id).await {
            let counts = |message: &&MessageRecord| message.sender != self.me && view::counts_as_unread(message);
            if let Some(message) = known.as_ref().filter(counts) {
                self.unread_no_more(id, message).await;
            }
            self.forget_want(id, &recall.id);
            // Nobody vouches for whose message that is.
            let known = known.filter(|message| !message.is_unproven());
            self.deliver(id, |line, now| line.on_recall(recall, path, known.as_ref(), now));
        }
    }

    /// The same as it came through the server, from a device that the
    /// registered identity of the peer vouches for.
    pub async fn on_recall_note(&mut self, id: &ConversationId, note: &ToDeviceEvent) {
        let (Some(chat), Some(key)) = (self.chats.get(id), &note.sender_key) else {
            return;
        };
        let phone = self.phones_of(chat).and_then(|phones| phones.devices.get(key));
        let is_new = phone.is_none() && self.listens_to(&chat.peer);
        let device = phone.map(|phone| &phone.device_id).or(note.sender_device.as_ref());
        let recall = device.map(|device| IncomingRecall::from_content(&chat.room_id, &note.content, device));
        let Some(Ok(recall)) = recall else {
            return;
        };
        let peer = chat.peer.clone();
        if self.phone(id).is_some_and(|(phone, _)| phone == key) {
            // When the known phone is gone, this one has to hear that the
            // recall counts.
            self.turn_to(id, key);
        }
        self.on_recall(id, &recall, Path::Server).await;
        if is_new {
            // The message is gone at once, but the receipt waits until this
            // phone found that one.
            self.look_for_sender(&peer, key.clone(), Note::Event(note.clone()));
        }
    }

    // --- The archive -------------------------------------------------------

    /// A message as the archive has it once everything is saved.
    pub async fn message(&self, id: &ConversationId, message: &MessageId) -> Result<Option<MessageRecord>> {
        let mut record = self.deps.archive.message(id, message).await?;
        for mutation in self.writes.get(id).into_iter().flatten() {
            match mutation {
                Mutation::InsertMessage(waiting) if waiting.id == *message => {
                    record.get_or_insert_with(|| waiting.clone());
                }
                Mutation::PutMessage(waiting) if waiting.id == *message => record = Some(waiting.clone()),
                Mutation::DeleteMessage { id: deleted, .. } if deleted == message => record = None,
                _ => {}
            }
        }
        Ok(record)
    }

    /// The same for how far a message of this side is; `None` for any other.
    pub async fn outgoing_status(&self, id: &ConversationId, message: &MessageId) -> Result<Option<OutgoingStatus>> {
        let name = Delivery::outgoing_key(id, message);
        let mut latest = self.writes.get(id).into_iter().flatten().rev();
        let waiting = latest.find_map(|mutation| match mutation {
            Mutation::SetRecord { key, value, .. } if *key == name => Some(value.clone()),
            _ => None,
        });
        let record = match waiting {
            Some(record) => record,
            None => self.deps.archive.record(RECORD_MODULE, &name).await?,
        };
        Ok(record.and_then(|record| serde_json::from_slice(&record).ok()))
    }
}

pub(super) fn no_such_message() -> UsirError {
    UsirError::not_found("no such message of this account")
}
