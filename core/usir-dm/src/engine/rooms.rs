// SPDX-License-Identifier: AGPL-3.0-only

//! The rooms of the chats: what the server says about them, their key rules,
//! and leaving them.

use std::time::Duration;

use futures::channel::oneshot;
use serde::{Deserialize, Serialize};
use usir_types::archive::TimelineNote;
use usir_types::matrix::{KeyRule, KeyRuleAlert, Member, Membership, RoomEvent, SyncItem};
use usir_types::{ConversationId, ErrorKind, RoomId, Timestamp, UserId, UsirError};

use super::recalls::TakenBack;
use super::state::{Core, Kept, keys_where};
use super::tasks::Task;
use crate::chat::{Change, Chat, ChatRequest, ChatState, Place, candidates, has_left, others};
use crate::events::{PEER_RECORD, POLICY, RECALL, RECEIPT, REQUEST, is_server_blocked};

/// While the server answers, a sync is over at least every half a minute.
/// When none was for longer than this, the server was away, or the app.
const AWAY_AFTER: Duration = Duration::from_secs(60);

fn is_membership(event: &RoomEvent, membership: &str) -> bool {
    event.content["membership"] == membership
}

/// A room this account still has to leave.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Leaving {
    pub room_id: RoomId,
    /// The peer whose invitation is taken back first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invited: Option<UserId>,
    /// The account whose request this was, until another one of it took its
    /// place. The room is left once the user answers the account: before
    /// that it does not see when this phone is online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unanswered: Option<UserId>,
    /// The server by way of which this account comes back into the room
    /// before anything else, if its own has lost it ([`Core::way_out`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub way_back: Option<String>,
    /// What comes before this account leaves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken_back: Option<TakenBack>,
}

impl Core {
    /// Whether the engine has something to do with an item. Most are the
    /// messages of communities.
    pub fn concerns(&self, item: &SyncItem) -> bool {
        match item {
            SyncItem::Timeline(event) | SyncItem::State(event) => {
                let room = &event.room_id;
                self.invites.contains_key(room) || self.knows(room) || self.is_of_found(event)
            }
            SyncItem::Gone { room_id: room } => self.knows(room),
            SyncItem::RoomAccountData { event_type, .. } => event_type == PEER_RECORD,
            SyncItem::Gap { room_id, .. } | SyncItem::Members { room_id } => {
                self.chats.contains_key(&Chat::id_of(room_id))
            }
            SyncItem::ToDevice(event) => {
                matches!(event.event_type.as_str(), REQUEST | RECEIPT | POLICY | RECALL)
            }
            SyncItem::Invited { .. } | SyncItem::KeyRuleAlert(_) => true,
            // Of the peers' devices the identity tells.
            SyncItem::Knocked { .. } | SyncItem::OwnDevices | SyncItem::PushRules | SyncItem::PeerDevices { .. } => {
                false
            }
        }
    }

    pub async fn on_item(&mut self, item: SyncItem) {
        match &item {
            SyncItem::Timeline(event) => self.on_event_of_found(event, true),
            SyncItem::State(event) => self.on_event_of_found(event, false),
            _ => {}
        }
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
            SyncItem::Timeline(event) | SyncItem::State(event) if event.event_type == "m.room.create" => {
                self.brought.insert(event.room_id);
            }
            SyncItem::Timeline(event) => self.on_message(&event).await,
            SyncItem::Gap { room_id, gap } => self.on_gap(&Chat::id_of(&room_id), gap),
            SyncItem::Gone { room_id } => self.on_gone(&room_id),
            SyncItem::RoomAccountData { room_id, .. } => {
                self.on_peer_record(&room_id);
                self.recorded.insert(room_id);
            }
            SyncItem::ToDevice(event) if event.event_type == REQUEST => self.on_request(&event).await,
            SyncItem::ToDevice(event) => self.on_note(event).await,
            SyncItem::Members { room_id } | SyncItem::KeyRuleAlert(KeyRuleAlert::ExtraMember { room_id, .. }) => {
                self.refresh(&Chat::id_of(&room_id)).await;
            }
            SyncItem::KeyRuleAlert(KeyRuleAlert::PeerKeyChanged { room_id, .. }) => {
                let chat = self.chats.get(&Chat::id_of(&room_id));
                if let Some(peer) = chat.map(|chat| chat.peer.clone()) {
                    self.look_again(&peer);
                }
            }
            SyncItem::Invited { inviter: None, .. }
            | SyncItem::Knocked { .. }
            | SyncItem::State(_)
            | SyncItem::OwnDevices
            | SyncItem::PushRules
            | SyncItem::PeerDevices { .. }
            | SyncItem::KeyRuleAlert(KeyRuleAlert::CreatorDevice { .. } | KeyRuleAlert::OutsideCommunity { .. }) => {}
        }
    }

    async fn on_member(&mut self, event: &RoomEvent) {
        let id = Chat::id_of(&event.room_id);
        if self.chats.contains_key(&id) {
            if event.state_key.as_deref() == Some(self.me.as_str()) && is_membership(event, "join") {
                self.back_in(&id);
            }
            if let Some(members) = self.members_of(&event.room_id).await {
                self.take_members(&event.room_id, members, Some(event));
            }
            self.on_server_blocked(&id, event);
        } else if event.state_key.as_deref() == Some(self.me.as_str()) && !is_membership(event, "invite") {
            // The invitation was withdrawn, or answered elsewhere.
            self.forget_invite(&event.room_id);
            if !is_membership(event, "join") {
                self.forget_set_aside(&event.room_id);
                self.forget_found(&event.room_id);
            }
        }
    }

    /// Whether `room` can become a chat with `peer` that `starter` starts:
    /// `starter` created it, no other module of the app uses it, and there is
    /// nobody else in it. `None` while this phone does not know who created
    /// it.
    ///
    /// The server says which rooms this account is invited to or just
    /// created. Without this check it could pass off a channel of a
    /// community as a direct chat: the chat's key rule would take the place
    /// of the channel's, and with the chat the user would leave the channel.
    pub async fn can_be_chat(&self, room: &RoomId, starter: &UserId, peer: &UserId) -> Option<bool> {
        let rule = self.deps.matrix.key_rule(room);
        if matches!(rule, Some(KeyRule::Community { .. } | KeyRule::Unencrypted)) {
            return Some(false);
        }
        // Of a room that it is only invited to this phone knows few members.
        let members = self.deps.matrix.members(room).await.unwrap_or_default();
        if !others(&members, [&self.me, peer]).is_empty() {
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
    pub async fn add(&mut self, mut chat: Chat) -> ConversationId {
        let (id, peer) = (chat.id(), chat.peer.clone());
        self.forget_found(&chat.room_id);
        // Whether to hide the address is a choice about the peer.
        let others = self.with_peer(&peer);
        if let Some(choice) = others.iter().find_map(|other| self.chats[other].hide_ip) {
            chat.hide_ip = Some(choice);
            chat.policy.hide_ip = choice;
        }
        self.chats.insert(id.clone(), chat);
        self.unsaved.insert(Kept::Chat(id.clone()));
        self.fit_together_with(&peer);
        self.recall(&peer).await;
        self.rules_due.insert(id.clone());
        self.request_from_here(&id);
        // The other side may have been quicker than this phone.
        self.refresh(&id).await;
        self.resume(&id);
        id
    }

    /// The members of `room`, as the gateway has them from the last sync. A
    /// room that this device does not know says nothing before the next one.
    async fn members_of(&mut self, room: &RoomId) -> Option<Vec<Member>> {
        match self.deps.matrix.members(room).await {
            Ok(members) => Some(members),
            Err(error) => {
                if error.kind == ErrorKind::NotFound {
                    self.unknown_rooms.insert(room.clone());
                }
                None
            }
        }
    }

    /// Finds out whether this device knows a room that comes from the
    /// archive.
    pub async fn look_for(&mut self, room: &RoomId) {
        if let Some(members) = self.members_of(room).await {
            self.take_members(room, members, None);
        }
    }

    /// A sync is over, and what it brought has been taken in. `saved` waits
    /// until the archive has it.
    pub async fn on_synced(&mut self, saved: oneshot::Sender<()>) {
        self.on_server();
        self.take_in_ignore_list().await;
        self.look_at_nudge_rule().await;
        self.place_rooms().await;
        self.place_found().await;
        self.write_lost_records();
        self.look_for_strangers();
        self.synced.push(saved);
    }

    /// The server answered a sync. When it was away before, while this phone
    /// had a network all along, what failed meanwhile is tried again now. Not
    /// after every sync: what fails again and again waits longer each time.
    fn on_server(&mut self) {
        let uptime = self.deps.clock.uptime();
        let before = self.heard.replace(uptime);
        if before.is_none_or(|before| uptime.saturating_sub(before) > AWAY_AFTER) {
            self.tasks.back_online(self.now());
        }
    }

    /// A sync is over. The first one of a device brings every room that the
    /// account is in or invited to. So the account is out of a room that is
    /// still unknown: it left, or was not invited any more, while its user
    /// moved to this phone. Or its server has lost the room.
    async fn place_rooms(&mut self) {
        for room in std::mem::take(&mut self.unknown_rooms) {
            match self.deps.matrix.members(&room).await {
                Ok(members) => self.take_members(&room, members, None),
                Err(error) if error.kind == ErrorKind::NotFound => self.on_gone(&room),
                Err(_) => {
                    self.unknown_rooms.insert(room);
                    continue;
                }
            }
            self.resume(&Chat::id_of(&room));
            if self.leaving.contains_key(&room) {
                self.tasks.schedule(Task::Leave(room), self.now());
            }
        }
    }

    /// This account is not in `room` any more, and the gateway knows nothing
    /// else about it.
    pub fn out_of(&mut self, room: &RoomId) {
        let member = Member {
            user_id: self.me.clone(),
            membership: Membership::Leave,
            display_name: None,
        };
        self.take_members(room, vec![member], None);
    }

    /// Brings a chat up to date with the members of its room; an event only
    /// says that they changed.
    pub async fn refresh(&mut self, id: &ConversationId) {
        if let Some(room) = self.chats.get(id).map(|chat| chat.room_id.clone()) {
            self.look_for(&room).await;
        }
    }

    /// `members` are those of `room` now. `event` is one of the events that
    /// changed them, if this phone has any.
    fn take_members(&mut self, room: &RoomId, members: Vec<Member>, event: Option<&RoomEvent>) {
        if has_left(&self.me, &members) {
            self.forget_invite(room);
            self.forget_set_aside(room);
        }
        let id = &Chat::id_of(room);
        let Some(chat) = self.chats.get(id) else {
            return;
        };
        let change = match chat.change(&self.me, &members) {
            // This device still has both in a room that its server has lost.
            Change::Joined if chat.is_over() && event.is_none() => Change::None,
            change => change,
        };
        let others = match chat.has_peer() {
            true => others(&members, [&self.me, &chat.peer]),
            false => candidates(&members, &self.me),
        };
        let membership = if change == Change::Joined { "join" } else { "leave" };
        let says_when = |event: &&RoomEvent| {
            event.state_key.as_deref() == Some(chat.peer.as_str()) && is_membership(event, membership)
        };
        // The clock of a server can be ahead of the one of this phone.
        let now = self.time();
        let at = event
            .filter(says_when)
            .map_or(now, |event| event.origin_server_ts.min(now));
        let peer = members.into_iter().find(|member| member.user_id == chat.peer);
        let display_name = peer.and_then(|peer| peer.display_name);

        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        if chat.others != others || (display_name.is_some() && chat.display_name != display_name) {
            chat.others = others;
            chat.display_name = display_name.or(chat.display_name.take());
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
        match change {
            Change::None => {}
            Change::Joined => self.activate(id, at),
            Change::Declined => self.over(id, ChatState::Declined, at),
            Change::Left => self.over(id, ChatState::PeerLeft, at),
            Change::Withdrawn => drop(self.remove(id)),
            Change::Deserted => self.leave(id),
        }
    }

    /// Both accounts are in the chat, since `at` as far as this phone knows.
    pub fn activate(&mut self, id: &ConversationId, at: Timestamp) {
        let (now, time) = (self.now(), self.time());
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        let before = std::mem::replace(&mut chat.state, ChatState::Active);
        chat.server_blocked = false;
        if before == ChatState::Incoming {
            chat.may_be_in = false;
            chat.record_due = true;
            self.tasks.schedule(Task::WriteRecord(id.clone()), now);
        }
        let request = chat.request.take();
        chat.requested.clear();
        chat.last_activity = time;
        let peer = chat.peer.clone();
        self.tasks.cancel(&Task::SendRequest(id.clone()));
        self.unsaved.insert(Kept::Chat(id.clone()));
        self.rules_due.insert(id.clone());
        self.answered(&peer);
        if before != ChatState::Requested {
            // The request brought those of the account that asked.
            self.tell_settings(id);
        }
        self.open_line(id);
        // Only the account that got the request can have accepted it.
        let own = before != ChatState::Incoming;
        if let Some(ChatRequest {
            note: Some(note),
            at: sent,
            ..
        }) = request
        {
            self.deliver(id, |line, _| line.begin(&note, own, sent));
            // The user wrote it, or saw it before they answered.
            let at = self.lines[id].earliest().saturating_sub(Duration::from_millis(1));
            if let Some(chat) = self.chats.get_mut(id) {
                chat.read_up_to(Place { at, id: note.id });
            }
        }
        let accepted_by = if own { peer } else { self.me.clone() };
        self.deliver(id, |line, _| line.note_started(&accepted_by, at));
        self.take_up_later(id);
    }

    /// The peer declined or left, `at` that time as far as this phone knows.
    /// The chat stays in the list, and this account in the room, until the
    /// user deletes it.
    pub fn over(&mut self, id: &ConversationId, state: ChatState, at: Timestamp) {
        self.part(id);
        self.no_more_files(id);
        if let Some(chat) = self.chats.get_mut(id) {
            chat.state = state;
            chat.room_lost = None;
            self.tasks.cancel(&Task::SendRequest(id.clone()));
            self.unsaved.insert(Kept::Chat(id.clone()));
            let peer = chat.peer.clone();
            self.deliver(id, |line, _| line.note_over(TimelineNote::PeerLeft, &peer, at));
            // This phone does not look for the peer's any more.
            self.take_up_later(id);
        }
    }

    /// The server of this account says that it was the one who ended the
    /// chat. It does that in the account's own name.
    fn on_server_blocked(&mut self, id: &ConversationId, event: &RoomEvent) {
        if event.sender == self.me && is_server_blocked(&event.content) {
            self.ended_by_server(id, event.origin_server_ts.min(self.time()));
        }
    }

    /// A chat that is over was ended `at` that time by the server of this
    /// account, and not by the peer.
    pub fn ended_by_server(&mut self, id: &ConversationId, at: Timestamp) {
        let Some(chat) = self.chats.get_mut(id).filter(|chat| chat.is_over()) else {
            return;
        };
        chat.server_blocked = true;
        self.unsaved.insert(Kept::Chat(id.clone()));
        let me = self.me.clone();
        self.deliver(id, |line, _| line.note_over(TimelineNote::ServerBlocked, &me, at));
    }

    /// Takes a chat out of the list and leaves its room.
    pub fn leave(&mut self, id: &ConversationId) {
        let (taken_back, way_back) = (self.end_line(id), self.way_out(id));
        if let Some(chat) = self.remove(id) {
            self.answered(&chat.peer);
            let invited = (chat.state == ChatState::Requested).then_some(chat.peer);
            self.leave_room(chat.room_id.clone(), invited);
            if let Some(leaving) = self.leaving.get_mut(&chat.room_id) {
                (leaving.taken_back, leaving.way_back) = (taken_back, way_back);
            }
        }
    }

    pub fn leave_room(&mut self, room: RoomId, invited: Option<UserId>) {
        self.tasks.schedule(Task::Leave(room.clone()), self.now());
        self.unsaved.insert(Kept::Leaving(room.clone()));
        let leaving = Leaving {
            room_id: room.clone(),
            invited,
            unanswered: None,
            way_back: None,
            taken_back: None,
        };
        self.leaving.insert(room, leaving);
    }

    /// Leaves the room of a request of `peer` once the user answered the
    /// later one that shows in its place.
    pub fn set_aside(&mut self, room: RoomId, peer: UserId) {
        self.unsaved.insert(Kept::Leaving(room.clone()));
        let leaving = Leaving {
            room_id: room.clone(),
            invited: None,
            unanswered: Some(peer),
            way_back: None,
            taken_back: None,
        };
        self.leaving.insert(room, leaving);
    }

    /// The requests of `peer` that were set aside.
    pub fn set_aside_of(&self, peer: &UserId) -> Vec<RoomId> {
        keys_where(&self.leaving, |leaving| leaving.unanswered.as_ref() == Some(peer))
    }

    /// Does not leave the room of a request that was set aside after all.
    pub fn forget_set_aside(&mut self, room: &RoomId) {
        if self
            .leaving
            .get(room)
            .is_some_and(|leaving| leaving.unanswered.is_some())
        {
            self.leaving.remove(room);
            self.unsaved.insert(Kept::Leaving(room.clone()));
        }
    }

    /// The user answered a request of `peer`, which answers its earlier ones
    /// as well.
    fn answered(&mut self, peer: &UserId) {
        for room in self.set_aside_of(peer) {
            self.leave_room(room, None);
        }
    }

    /// Takes a chat out of the list.
    pub fn remove(&mut self, id: &ConversationId) -> Option<Chat> {
        self.part(id);
        let chat = self.chats.remove(id)?;
        self.connections.remove(id);
        self.rules_due.remove(id);
        self.lines.remove(id);
        self.writes.remove(id);
        for (id, event) in keys_where(&self.later, |later| later.chat == *id) {
            self.forget_later(&id, &event);
        }
        for task in [
            Task::SendRequest(id.clone()),
            Task::WriteRecord(id.clone()),
            Task::ReadRecord(id.clone()),
            Task::Accept(id.clone()),
            Task::Rejoin(id.clone()),
        ] {
            self.tasks.cancel(&task);
        }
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
        // The gateway gives nobody the keys of a room without one.
        let Some(rule) = chat.key_rule() else {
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
