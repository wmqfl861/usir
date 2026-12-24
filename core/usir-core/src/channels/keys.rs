// SPDX-License-Identifier: AGPL-3.0-only

//! Messages whose key comes later than they do, or of whose key it turns out
//! later whose it is.

use std::collections::BTreeSet;

use usir_types::archive::{Doubt, MessageRecord, Unreadable};
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::{ConversationId, Result, RoomId, RoomKeyId};

use super::Inner;
use super::kept::Waiting;
use super::work::{Work, is_message};

impl Inner {
    /// Looks at all messages again that wait for a key. It may have come while
    /// the app was not there.
    pub(super) async fn open_all(&self) -> Result<()> {
        let waiting = Waiting::all(&*self.archive).await?;
        let keys: BTreeSet<_> = waiting.into_iter().map(|waiting| (waiting.room, waiting.key)).collect();
        let mut outcome = Ok(());
        for (room, key) in keys {
            // One that does not work must not hold up the others.
            outcome = self.open(&room, &key).await.and(outcome);
        }
        outcome
    }

    /// Looks at the messages of `room` again that wait for `key`.
    pub(super) async fn open(&self, room: &RoomId, key: &RoomKeyId) -> Result<()> {
        if Waiting::for_key(&*self.archive, room, key).await?.is_empty() {
            return Ok(());
        }
        let Some(channel) = self.channel(room).await? else {
            return Ok(());
        };
        let _writing = self.writing.lock().await;
        let id = ConversationId::of_channel(room);
        let mut work = Work::on(self, room, Some(channel)).await?;
        work.look_around().await?;
        let mut messages = Vec::new();
        for waiting in Waiting::for_key(&*self.archive, room, key).await? {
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
            if seen != event {
                work.see_again(&message, &seen, &waiting).await?;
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
    })
}

impl Work<'_> {
    /// `message` is `seen` as something else by now.
    async fn see_again(&mut self, message: &MessageRecord, seen: &RoomEvent, waiting: &Waiting) -> Result<()> {
        let record = Some(seen).filter(|seen| is_message(seen));
        let Some((mut record, waits_for)) = record.and_then(|seen| self.record(seen, message.timestamp)) else {
            // It never was a message.
            self.drop_message(message);
            self.change(waiting.ends()?);
            return Ok(());
        };
        record.id = message.id.clone();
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
