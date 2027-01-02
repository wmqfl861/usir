// SPDX-License-Identifier: AGPL-3.0-only

//! The account's own server can lose the room of a chat. One that goes back
//! to a backup knows nothing of the chats that began after that. It refuses
//! what this phone does in the room, and nobody tells the phone, while the
//! peer's server still has the account in there.
//!
//! As soon as the peer writes, the server finds out by itself and brings the
//! account back (`usir_synapse/common/lost_rooms.py`). Until then only this
//! phone knows whom to ask: it joins once more by way of the peer's server,
//! which lets in whom it has in the room. It does so
//!
//! - once the server's list of the account's rooms has the room no more
//!   ([`SyncItem::Gone`]), or the first sync of a device does not bring it. The
//!   user may have left it on another phone, but then the peer's server says so;
//! - when the server refuses something in the room, and then says that it does
//!   not know how the account came there either.
//!
//! Until that server has answered, the chat shows as before. What goes through
//! the room waits, and goes over a channel when there is one. What was said in
//! the room meanwhile comes with the next sync, like after a long absence.
//!
//! When the account is not let in, the chat is over: the peer removed it. When
//! the peer has left, it sounds as if its server did not answer, so the chat is
//! over as well once there has been no answer for a day. Both are only what
//! this phone goes by: if a sync says that the two are in the room, the chat
//! goes on.
//!
//! A chat of two accounts of the same server is lost for both, and only a new
//! request helps. So it is with a request that the peer has not answered: its
//! server is not in the room yet. When the peer did say yes, and only the
//! answer went with the room, the peer's phone lets this one know, and the chat
//! goes on.
//!
//! [`SyncItem::Gone`]: usir_types::matrix::SyncItem::Gone

use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ConversationId, ErrorKind, RoomId, UserId, UsirError};

use super::jobs::{Finding, InRoom, Outcome};
use super::state::{Core, Kept};
use super::tasks::{Failed, Task};
use crate::chat::{Chat, ChatState, RoomLost};

/// How long the peer's server may not answer before the chat is over. A phone
/// that is off counts as well, so this one asks twice at least.
const ANSWERS_WITHIN: Duration = Duration::from_secs(24 * 60 * 60);

impl Core {
    /// The server by way of which this account comes back into the room of a
    /// chat that its own has lost: the peer's, unless it is the same. `None`
    /// for a chat that is not active.
    pub fn way_back(&self, id: &ConversationId) -> Option<String> {
        let chat = self.chats.get(id).filter(|chat| chat.state == ChatState::Active)?;
        self.other_server(chat)
    }

    /// The server by way of which it comes back only to leave, so that the
    /// peer hears of that. The peer can have said yes to a request without this
    /// phone knowing. `None` for one to which the user has not.
    pub fn way_out(&self, id: &ConversationId) -> Option<String> {
        let may_be_in = |chat: &&Chat| chat.state != ChatState::Incoming || chat.may_be_in;
        self.other_server(self.chats.get(id).filter(may_be_in)?)
    }

    /// The server of the peer of a chat, unless it is the one of this account.
    fn other_server(&self, chat: &Chat) -> Option<String> {
        let server = chat.peer.server_name().filter(|server| !server.is_empty())?;
        (self.me.server_name() != Some(server)).then(|| server.to_owned())
    }

    /// This account, if it has a way back into the room of a chat: then a
    /// refusal may only mean that its server has lost the room.
    pub fn me_if_way_back(&self, id: &ConversationId) -> Option<UserId> {
        self.way_back(id).map(|_| self.me.clone())
    }

    /// The server does not have this account in `room`, and no sync said that
    /// it got out of there.
    pub fn on_gone(&mut self, room: &RoomId) {
        let id = Chat::id_of(room);
        if self.way_back(&id).is_some() {
            return self.lose(&id);
        }
        // The user can still accept it, by way of the peer's server.
        let waits = |chat: &&Chat| chat.state == ChatState::Incoming && self.other_server(chat).is_some();
        if self.chats.get(&id).filter(waits).is_some() {
            return;
        }
        let was_open = |chat: &Chat| matches!(chat.state, ChatState::Requested | ChatState::Active);
        let was_open = self.chats.get(&id).is_some_and(was_open);
        self.out_of(room);
        if was_open {
            self.over_by_loss(&id);
            self.accepted_after_all(&id);
        }
    }

    /// A chat is over, or a request, because the server has lost its room. So
    /// the peer's phone may have it still, and hears what the user takes back.
    pub fn over_by_loss(&mut self, id: &ConversationId) {
        if let Some(chat) = self.chats.get_mut(id) {
            chat.room_lost = Some(RoomLost::default());
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// A request whose room the server has lost shows as declined, although
    /// nobody said so. Whoever was asked tells the settings of the chat as soon
    /// as the answer is yes, and never before.
    pub fn accepted_after_all(&mut self, id: &ConversationId) {
        let seems_declined = |chat: &Chat| chat.state == ChatState::Declined && chat.room_lost.is_some();
        let accepted = |chat: &Chat| seems_declined(chat) && chat.peer_policy.is_some();
        if self.chats.get(id).is_some_and(accepted) {
            self.take_as_accepted(id);
        }
    }

    /// The server refused something in the room of a chat. It may have lost
    /// the room.
    pub fn look_for_room(&mut self, id: &ConversationId) {
        if self.way_back(id).is_some() {
            self.tasks.schedule(Task::Rejoin(id.clone()), self.now());
        }
    }

    /// The server has lost the room of a chat that has a way back.
    pub fn lose(&mut self, id: &ConversationId) {
        if let Some(chat) = self.chats.get_mut(id).filter(|chat| chat.room_lost.is_none()) {
            chat.room_lost = Some(RoomLost::default());
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        self.tasks.schedule(Task::Rejoin(id.clone()), self.now());
    }

    /// The step of [`Task::Rejoin`]; `None` when there is nothing to do for it
    /// now.
    pub fn step_back_in(&self, id: &ConversationId) -> Option<BoxFuture<'static, Outcome<Finding>>> {
        let server = self.way_back(id)?;
        let chat = &self.chats[id];
        // The server lets a suspended account in nowhere. The one of a blocked
        // peer would see that this phone is online. The first sync may still
        // bring the room.
        let waits = self.deps.suspended || self.unknown_rooms.contains(&chat.room_id);
        if waits || self.blocks.contains_key(&chat.peer) {
            return None;
        }
        let (remote, room, me) = (self.remote(), chat.room_id.clone(), self.me.clone());
        Some(match chat.room_lost {
            Some(_) => remote.rejoin(room, server).boxed(),
            None => remote.look_for_room(room, me).boxed(),
        })
    }

    /// What became of the room of a chat, as the server or the peer's says.
    pub fn looked_for_room(&mut self, id: &ConversationId, room: InRoom) {
        match room {
            // It refused something for another reason.
            InRoom::Known => {}
            InRoom::Lost if self.way_back(id).is_some() => self.lose(id),
            InRoom::Lost => {}
            InRoom::Back => self.back_in(id),
            InRoom::Out => self.not_let_in(id),
        }
    }

    /// The step of [`Task::Rejoin`] failed for `error`.
    pub fn not_back(&mut self, id: &ConversationId, error: &UsirError, failed: Failed) {
        let (task, now) = (Task::Rejoin(id.clone()), self.now());
        // The next refusal has it asked again whether the room is lost.
        let Some(lost) = self.chats.get_mut(id).and_then(|chat| chat.room_lost.as_mut()) else {
            return;
        };
        if *error == not_back_yet() {
            let since = *lost.unanswered.get_or_insert_with(|| {
                self.unsaved.insert(Kept::Chat(id.clone()));
                now
            });
            if now >= since.saturating_add(ANSWERS_WITHIN) {
                return self.not_let_in(id);
            }
        }
        if failed == Failed::GivenUp {
            self.once_more(task, error);
        }
    }

    /// The server has the room of a chat, and this account is in there.
    pub fn back_in(&mut self, id: &ConversationId) {
        let Some(chat) = self.chats.get_mut(id).filter(|chat| chat.room_lost.is_some()) else {
            return;
        };
        chat.room_lost = None;
        self.unsaved.insert(Kept::Chat(id.clone()));
        self.tasks.cancel(&Task::Rejoin(id.clone()));
        self.resume(id);
    }

    /// A sync is over. A server that had lost a room brings it from the
    /// beginning, whether or not this phone knew of the loss, and does not have
    /// the peer record that the account kept with it any more.
    pub fn write_lost_records(&mut self) {
        let recorded = std::mem::take(&mut self.recorded);
        for room in std::mem::take(&mut self.brought) {
            let id = Chat::id_of(&room);
            let had_one = |chat: &&mut Chat| chat.state != ChatState::Incoming && !recorded.contains(&room);
            if let Some(chat) = self.chats.get_mut(&id).filter(had_one) {
                chat.record_due = true;
                self.unsaved.insert(Kept::Chat(id.clone()));
                self.tasks.ensure(Task::WriteRecord(id), self.now());
            }
        }
    }

    /// This account does not come back into the room of a chat.
    fn not_let_in(&mut self, id: &ConversationId) {
        if let Some(room) = self.chats.get(id).map(|chat| chat.room_id.clone()) {
            self.out_of(&room);
            self.over_by_loss(id);
        }
    }
}

/// Why nothing goes through the room of a chat for now: the server has lost
/// it, and that of the peer has not answered.
pub(super) fn not_back_yet() -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        matrix_codes::OTHER_SERVER_UNREACHABLE,
        "the server has lost the room of this chat, and the peer's did not answer yet",
    )
}
