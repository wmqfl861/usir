// SPDX-License-Identifier: AGPL-3.0-only

//! What the two wrote before the chat came to this phone. The server has it
//! for some days, and this phone goes back over all of that
//! ([`super::gaps`]) once it finds the chat ([`super::found`]) or a backup
//! brings it ([`super::import`]). It is the same with a phone that has the
//! chat, when the user comes back to it from another one: its first sync
//! leaves a gap that goes back as far.
//!
//! The messages went to the phone before this one, so their keys come from
//! the key backup of the account or from a backup file, often later than the
//! messages. When some do not open and keys of the room come, this phone goes
//! back once more. Some never open, those that came while the account had no
//! phone, and none of that holds up the receipts.
//!
//! Such a key does not say who wrote the message, and the server can add one
//! of its own. So the archive has these messages with a mark, they do not
//! count as unread, and neither what they say nor that they are there decides
//! anything: a request is not accepted by them, and the peer hears nothing of
//! them. A message that the peer had no receipt for it sends anew, and that
//! copy takes the place of the marked one ([`Core::receive`]). It is unread
//! then, unless the user has seen the other one.

use std::collections::BTreeSet;

use usir_types::matrix::{EventEncryption, RoomEvent, TimelineGap};
use usir_types::{ConversationId, RoomId, RoomKeyId};

use super::state::{Core, Kept};
use crate::chat::Chat;
use crate::delivery::IncomingMsg;

impl Core {
    /// Whether an event is a message from before its chat came to this phone,
    /// as far as anybody can tell: it does not open, or with a key that does
    /// not say whose it is. Of this account it is, then, whatever phone it
    /// names. One that opens with a key that the peer's phone sent to this
    /// one is like any other.
    pub fn is_past(&self, event: &RoomEvent) -> bool {
        let id = Chat::id_of(&event.room_id);
        let (now, config) = (self.server_said(), &self.deps.delivery);
        let is_theirs = |chat: &Chat| {
            let is_heard = chat.registration.is_some() && !self.blocks.contains_key(&chat.peer);
            is_heard && [&self.me, &chat.peer].contains(&&event.sender)
        };
        let covers = |chat: &Chat| {
            let past = chat.past.as_ref().filter(|past| past.is_on_server(now, config));
            past.is_some_and(|past| past.covers(event.origin_server_ts, config))
        };
        let has_no_phone = match &event.encryption {
            EventEncryption::UnableToDecrypt => true,
            EventEncryption::Decrypted {
                sender_device,
                sender_master_key,
                ..
            } => event.sender == self.me || (sender_device.is_none() && sender_master_key.is_none()),
            // The server can write such a one itself.
            EventEncryption::Plain => false,
        };
        let chat = self.chats.get(&id).filter(|_| self.lines.contains_key(&id));
        has_no_phone && chat.is_some_and(|chat| is_theirs(chat) && covers(chat))
    }

    /// An event from then as it is now, when it did not open: its key may
    /// have come while the event was on its way.
    pub async fn seen_again(&self, event: &RoomEvent) -> Option<RoomEvent> {
        if event.encryption != EventEncryption::UnableToDecrypt || !self.is_past(event) {
            return None;
        }
        self.deps.matrix.look_again(event).await.ok()
    }

    /// Takes in a message from then.
    pub async fn on_past(&mut self, id: &ConversationId, event: &RoomEvent) {
        self.forget_later(id, &event.event_id);
        if event.encryption == EventEncryption::UnableToDecrypt {
            if let Some(past) = self.chats.get_mut(id).and_then(|chat| chat.past.as_mut()) {
                past.lacks_keys = true;
                self.unsaved.insert(Kept::Chat(id.clone()));
            }
            return;
        }
        let Ok(msg) = IncomingMsg::from_room_event(event) else {
            return;
        };
        let is_own = event.sender == self.me;
        match self.message(id, &msg.id).await {
            Ok(None) => {}
            Ok(Some(_)) if is_own => return self.on_copy(id, &msg.id, &event.event_id).await,
            _ => return,
        }
        let (at, message) = (event.origin_server_ts, msg.id.clone());
        let is_news = !is_own && self.is_news(id, &msg, None);
        self.deliver(id, |line, _| line.on_past(msg, is_own, at));
        if is_news {
            // It counts from when the peer's phone sends it, unless the user
            // has seen it here by then.
            self.note_unread(id, &message).await;
        }
        let time = self.time_of(at);
        if let Some(chat) = self.chats.get_mut(id) {
            chat.last_activity = chat.last_activity.max(time);
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// This phone has these room keys now, or has learned whose they are.
    pub fn on_room_keys(&mut self, keys: Vec<(RoomId, RoomKeyId)>) {
        let rooms: BTreeSet<_> = keys.into_iter().map(|(room, _)| room).collect();
        for room in rooms {
            self.look_back(&Chat::id_of(&room));
        }
    }

    /// Goes back over the messages from before the chat came to this phone
    /// when some of them did not open: there may be keys for them now. While
    /// the user blocks the peer, that waits ([`Self::next_gap`]).
    pub fn look_back(&mut self, id: &ConversationId) {
        let (now, config) = (self.server_said(), &self.deps.delivery);
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        let Some(past) = chat.past.as_mut().filter(|past| past.lacks_keys) else {
            return;
        };
        past.lacks_keys = false;
        if past.is_on_server(now, config) {
            // All that is missing by now is in there.
            chat.gaps = vec![TimelineGap::whole_timeline()];
        }
        self.unsaved.insert(Kept::Chat(id.clone()));
    }
}
