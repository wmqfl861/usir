// SPDX-License-Identifier: AGPL-3.0-only

//! Messages whose key comes later than they do, or of whose key it turns out
//! later whose it is.

use std::collections::BTreeSet;

use usir_types::archive::{Doubt, Marks, MessageRecord, Unreadable};
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::{ConversationId, Result, RoomId, RoomKeyId};

use super::Inner;
use super::kept::Waiting;
use super::recalls::is_recall;
use super::work::{Work, is_message};

impl Inner {
    /// Looks again at all messages of `room` that wait for news of their keys.
    ///
    /// Whoever lets the account in hands the keys over with the invitation, so
    /// they are there before a sync says that it has come in. Until then the
    /// phone may not know what the room is, when it was opened meanwhile, and
    /// does not know since when it is there.
    pub(super) async fn open_all(&self, room: &RoomId) -> Result<()> {
        let waiting = Waiting::in_room(&*self.archive, room).await?;
        let keys: BTreeSet<_> = waiting.into_iter().map(|waiting| waiting.key).collect();
        for key in &keys {
            self.open(room, key).await?;
        }
        Ok(())
    }

    /// See [`super::Channels::open`].
    pub(super) async fn open(&self, room: &RoomId, key: &RoomKeyId) -> Result<()> {
        let Some(channel) = self.channel(room).await? else {
            return Ok(());
        };
        // One that is taken in right now waits from the end of that on.
        let _writing = self.writing.lock().await;
        let all_waiting = Waiting::for_key(&*self.archive, room, key).await?;
        if all_waiting.is_empty() {
            return Ok(());
        }
        let id = ConversationId::of_channel(room);
        let mut work = Work::on(self, room, Some(channel)).await?;
        work.look_around().await?;
        let (notices, all_waiting): (Vec<_>, Vec<_>) =
            all_waiting.into_iter().partition(|waiting| waiting.notice.is_some());
        let mut messages = Vec::new();
        for waiting in all_waiting {
            let message = self.archive.message(&id, &waiting.message).await?;
            match message.and_then(|message| Some((sealed(&message, room, key)?, message))) {
                Some((event, message)) => messages.push((message, event, waiting)),
                None => work.change(waiting.ends()?),
            }
        }
        // Of a message and its copy, the first one is the message.
        messages.sort_by_key(|(message, ..)| message.timestamp);
        for (message, event, waiting) in messages {
            let seen = self.matrix.look_again(&event).await?;
            // The account can have come back since the message came.
            let (doubt, _) = work.doubt_about(&seen, message.timestamp);
            if seen != event || doubt != message.marks().doubt {
                work.see_again(&message, &seen, &waiting).await?;
            }
        }
        for waiting in &notices {
            if let Some(notice) = &waiting.notice {
                work.hear_again(waiting, notice).await?;
            }
        }
        work.finish().await
    }
}

/// The event that `message` was made of, as far as it takes to look at it
/// again; `None` when it does not wait for `key`.
fn sealed(message: &MessageRecord, room: &RoomId, key: &RoomKeyId) -> Option<RoomEvent> {
    let marks = message.marks();
    let (event_type, content, encryption) = match (marks.unreadable, marks.doubt, marks.sealed) {
        (Some(Unreadable::KeyMissing), _, Some(sealed)) => {
            ("m.room.encrypted", sealed, EventEncryption::UnableToDecrypt)
        }
        (None, Some(Doubt::UnknownDevice), _) if message.recalled_by().is_none() => {
            let encryption = EventEncryption::Decrypted {
                sender_device: None,
                sender_master_key: None,
                room_key: key.clone(),
            };
            let mut message = message.clone();
            message.remove_marks();
            ("m.room.message", message.content, encryption)
        }
        _ => return None,
    };
    Some(RoomEvent {
        room_id: room.clone(),
        event_id: message.event_id.clone()?,
        sender: message.sender.clone(),
        event_type: event_type.to_owned(),
        state_key: None,
        origin_server_ts: message.sent_at(),
        content,
        encryption,
        replaces: None,
        sent_as: None,
    })
}

impl Work<'_> {
    /// `message` is `seen` as something else by now.
    async fn see_again(&mut self, message: &MessageRecord, seen: &RoomEvent, waiting: &Waiting) -> Result<()> {
        if let Some(own) = self.sent_as(seen, false).await? {
            // One of the user, of which nobody knew whether it had gone.
            self.drop_message(message);
            self.change(waiting.ends()?);
            return self.put_at(own, seen, message.timestamp);
        }
        let record = Some(seen).filter(|seen| is_message(seen));
        let Some((mut record, waits_for)) = record.and_then(|seen| self.record(seen, message.timestamp)) else {
            // It never was a message.
            self.drop_message(message);
            self.change(waiting.ends()?);
            return match is_recall(seen) {
                true => self.hear_of_recall(seen, message.timestamp).await,
                false => Ok(()),
            };
        };
        record.id = message.id.clone();
        // What it is made of does not say who has deleted it.
        let noted = message.marks();
        let marked = record.set_marks(&Marks {
            deleted_by_operator: noted.deleted_by_operator,
            deleted_by: noted.deleted_by,
            claimed_by: noted.claimed_by,
            ..record.marks()
        });
        debug_assert!(marked, "an object has room for them");
        if waits_for.is_none() {
            self.change(waiting.ends()?);
        }
        if self.is_copy(&record).await? {
            self.drop_message(message);
        } else if record != *message {
            self.replace(record);
        }
        Ok(())
    }
}
