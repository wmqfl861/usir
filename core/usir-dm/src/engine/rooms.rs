// SPDX-License-Identifier: AGPL-3.0-only

//! The rooms of the chats: what the server says about them, their key rules,
//! and leaving them.

use serde::{Deserialize, Serialize};
use usir_types::matrix::{KeyRule, KeyRuleAlert, RoomEvent, SyncItem};
use usir_types::{ConversationId, RoomId, UserId, UsirError};

use super::state::{Core, Kept};
use super::tasks::Task;
use crate::chat::{Change, Chat, ChatState};
use crate::events::REQUEST;

/// A room this account still has to leave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Leaving {
    pub room_id: RoomId,
    /// The peer whose invitation is taken back first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invited: Option<UserId>,
}

impl Core {
    pub async fn on_item(&mut self, item: SyncItem) {
        match item {
            SyncItem::Invited {
                room_id,
                inviter: Some(inviter),
            } => self.on_invite(room_id, inviter).await,
            // A sync that leaves events out of the timeline gives what they
            // changed.
            SyncItem::Timeline(event) | SyncItem::State(event) if event.event_type == "m.room.member" => {
                self.on_member(&event).await;
            }
            SyncItem::ToDevice(event) if event.event_type == REQUEST => self.on_request(&event).await,
            SyncItem::KeyRuleAlert(KeyRuleAlert::ExtraMember { room_id, .. }) => {
                self.refresh(&Chat::id_of(&room_id)).await;
            }
            SyncItem::KeyRuleAlert(KeyRuleAlert::PeerKeyChanged { room_id, .. }) => {
                if let Some(chat) = self.chats.get(&Chat::id_of(&room_id)) {
                    self.tasks.schedule(Task::CheckPeer(chat.peer.clone()), self.now());
                }
            }
            SyncItem::Invited { inviter: None, .. }
            | SyncItem::Knocked { .. }
            | SyncItem::State(_)
            | SyncItem::Timeline(_)
            | SyncItem::ToDevice(_)
            | SyncItem::RoomAccountData { .. }
            | SyncItem::KeyRuleAlert(KeyRuleAlert::CreatorDevice { .. }) => {}
        }
    }

    async fn on_member(&mut self, event: &RoomEvent) {
        let id = Chat::id_of(&event.room_id);
        if self.chats.contains_key(&id) {
            self.refresh(&id).await;
        } else if event.state_key.as_deref() == Some(self.me.as_str()) && event.content["membership"] != "invite" {
            // The invitation was withdrawn, or answered elsewhere.
            self.forget_invite(&event.room_id);
        }
    }

    /// Whether `room` can become a chat that `starter` starts: `starter`
    /// created it, and no other module of the app uses it. `None` while
    /// this phone does not know who created it.
    ///
    /// The server says which rooms this account is invited to or just
    /// created. Without this check it could pass off a channel of a
    /// community as a direct chat: the chat's key rule would take the place
    /// of the channel's, and with the chat the user would leave the channel.
    pub async fn can_be_chat_of(&self, room: &RoomId, starter: &UserId) -> Option<bool> {
        let rule = self.deps.matrix.key_rule(room);
        if matches!(rule, Some(KeyRule::Community | KeyRule::Unencrypted)) {
            return Some(false);
        }
        self.is_room_of(room, starter).await
    }

    /// Whether `user` created `room`.
    async fn is_room_of(&self, room: &RoomId, user: &UserId) -> Option<bool> {
        let creator = self.deps.matrix.room_creator(room).await.ok()??;
        Some(creator == *user)
    }

    /// Takes in a new chat and what follows from it.
    pub async fn add(&mut self, chat: Chat) -> ConversationId {
        let (id, peer) = (chat.id(), chat.peer.clone());
        self.chats.insert(id.clone(), chat);
        self.unsaved.insert(Kept::Chat(id.clone()));
        self.recall(&peer).await;
        self.rules_due.insert(id.clone());
        self.request_from_here(&id);
        // The other side may have been quicker than this phone.
        self.refresh(&id).await;
        self.resume(&id);
        id
    }

    /// Brings a chat up to date with the members of its room. The gateway
    /// has them from the last sync; an event only says that they changed.
    pub async fn refresh(&mut self, id: &ConversationId) {
        let Some(chat) = self.chats.get(id) else {
            return;
        };
        // A room this device does not know yet says nothing.
        let Ok(members) = self.deps.matrix.members(&chat.room_id).await else {
            return;
        };
        let change = chat.change(&self.me, &members);
        let extra = chat.has_extra(&self.me, &members);
        let peer = members.into_iter().find(|member| member.user_id == chat.peer);
        let display_name = peer.and_then(|peer| peer.display_name);

        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        if chat.extra_account != extra || (display_name.is_some() && chat.display_name != display_name) {
            chat.extra_account = extra;
            chat.display_name = display_name.or(chat.display_name.take());
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        match change {
            Change::None => {}
            Change::Joined => self.activate(id),
            Change::Declined => self.over(id, ChatState::Declined),
            Change::Left => self.over(id, ChatState::PeerLeft),
            Change::Withdrawn => drop(self.remove(id)),
            Change::Deserted => self.leave(id),
        }
    }

    /// Both accounts are in the chat.
    pub fn activate(&mut self, id: &ConversationId) {
        let now = self.now();
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        if chat.state == ChatState::Incoming {
            chat.record_due = true;
            self.tasks.schedule(Task::WriteRecord(id.clone()), now);
        }
        chat.state = ChatState::Active;
        chat.request = None;
        chat.requested.clear();
        chat.last_activity = now;
        self.tasks.cancel(&Task::SendRequest(id.clone()));
        self.unsaved.insert(Kept::Chat(id.clone()));
        self.rules_due.insert(id.clone());
    }

    /// The peer declined or left. The chat stays in the list, and this
    /// account in the room, until the user deletes it.
    fn over(&mut self, id: &ConversationId, state: ChatState) {
        if let Some(chat) = self.chats.get_mut(id) {
            chat.state = state;
            self.tasks.cancel(&Task::SendRequest(id.clone()));
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// Takes a chat out of the list and leaves its room.
    pub fn leave(&mut self, id: &ConversationId) {
        if let Some(chat) = self.remove(id) {
            let invited = (chat.state == ChatState::Requested).then_some(chat.peer);
            self.leave_room(chat.room_id, invited);
        }
    }

    pub fn leave_room(&mut self, room: RoomId, invited: Option<UserId>) {
        self.tasks.schedule(Task::Leave(room.clone()), self.now());
        self.unsaved.insert(Kept::Leaving(room.clone()));
        let leaving = Leaving {
            room_id: room.clone(),
            invited,
        };
        self.leaving.insert(room, leaving);
    }

    /// Takes a chat out of the list.
    pub fn remove(&mut self, id: &ConversationId) -> Option<Chat> {
        let chat = self.chats.remove(id)?;
        self.rules_due.remove(id);
        self.tasks.cancel(&Task::SendRequest(id.clone()));
        self.tasks.cancel(&Task::WriteRecord(id.clone()));
        self.tasks.cancel(&Task::Accept(id.clone()));
        self.answer_accepts(id, Err(UsirError::not_found("the direct chat is gone")));
        self.unsaved.insert(Kept::Chat(id.clone()));
        self.remember(&chat);
        Some(chat)
    }

    /// Sets the key rules that are due. Once a chat is saved: other modules
    /// of the app go by the archive, so none takes the room of a chat for
    /// its own meanwhile.
    pub async fn set_rules(&mut self) {
        for id in std::mem::take(&mut self.rules_due) {
            self.set_rule(&id).await;
        }
    }

    /// Makes the gateway give the room keys of a chat to the registered peer
    /// alone. It forgets the rules when the app ends, so every start sets
    /// them again. An incoming request gets none before the user accepts it.
    ///
    /// The rule takes the place of any other: whatever the server says about
    /// the room of a chat later, such as that it is a channel of a
    /// community, the chat keeps it.
    pub async fn set_rule(&mut self, id: &ConversationId) {
        let Some(chat) = self.chats.get(id).filter(|chat| chat.state != ChatState::Incoming) else {
            return;
        };
        if !chat.room_checked {
            // This account started the chat, and the server named the room.
            match self.is_room_of(&chat.room_id, &self.me).await {
                Some(true) => {}
                Some(false) => {
                    // Whatever this room is, leaving it is not up to this chat.
                    self.remove(id);
                    return;
                }
                // The device does not know the room before the next sync.
                None => {
                    self.rules_due.insert(id.clone());
                    return;
                }
            }
        }
        let rule = KeyRule::Direct {
            peer: chat.peer.clone(),
            master_key: chat.registration.master_key.clone(),
        };
        // Setting the same rule again would repeat its alerts.
        if self.deps.matrix.key_rule(&chat.room_id).as_ref() != Some(&rule)
            && self.deps.matrix.set_key_rule(&chat.room_id, rule).await.is_err()
        {
            self.rules_due.insert(id.clone());
            return;
        }
        if let Some(chat) = self.chats.get_mut(id).filter(|chat| !chat.room_checked) {
            chat.room_checked = true;
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }
}
