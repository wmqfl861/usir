// SPDX-License-Identifier: AGPL-3.0-only

//! Requests of other accounts: they show once both halves are here, the
//! invitation and the encrypted request, and the identity of the account
//! vouches for the device that sent it.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use usir_types::identity::IdentityCheck;
use usir_types::matrix::ToDeviceEvent;
use usir_types::{DeviceKey, MasterKey, RoomId, Timestamp, UserId};

use super::state::{Core, Kept, keys_where};
use super::tasks::Task;
use crate::chat::{Chat, ChatRequest, ChatState, Registration, Standing};
use crate::events::Request;

/// How long a request waits for its invitation, which may take its own way
/// between servers.
const REQUEST_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How many requests without an invitation are kept, for each sender and in
/// all. The server does not limit them as it does invitations.
const REQUESTS_PER_SENDER: usize = 5;
const REQUESTS_KEPT: usize = 500;
/// How many invitations without a request are kept, for each inviter and in
/// all. Most are to communities, whose channels may all come at once.
const INVITES_PER_INVITER: usize = 100;
const INVITES_KEPT: usize = 1_000;

/// An invitation to a room that is no chat yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Invite {
    pub room_id: RoomId,
    pub inviter: UserId,
    pub at: Timestamp,
}

/// A request whose sender is not checked or whose invitation is not here
/// yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Waiting {
    pub room_id: RoomId,
    pub sender: UserId,
    /// The device that sent it. Its ID would not tell: the server can show
    /// a device of its own under the ID of the sender's.
    pub device: DeviceKey,
    /// The master key that vouched for the device when the request came, if
    /// this phone knew the sender's identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signed_by: Option<MasterKey>,
    pub request: ChatRequest,
}

impl Waiting {
    pub fn key(&self) -> (RoomId, UserId) {
        (self.room_id.clone(), self.sender.clone())
    }
}

impl Core {
    /// Whether `room` is a chat or being left, so that nothing new starts
    /// from it.
    pub fn knows(&self, room: &RoomId) -> bool {
        self.leaving.contains_key(room) || self.chats.contains_key(&Chat::id_of(room))
    }

    pub async fn on_invite(&mut self, room: RoomId, inviter: UserId) {
        if self.blocks.contains_key(&inviter) || self.knows(&room) {
            return;
        }
        let invite = Invite {
            room_id: room.clone(),
            inviter: inviter.clone(),
            at: self.now(),
        };
        self.invites.insert(room.clone(), invite);
        self.unsaved.insert(Kept::Invite(room.clone()));
        let same = |invite: &Invite| invite.inviter == inviter;
        for old in surplus(&self.invites, |i| i.at, same, INVITES_PER_INVITER, INVITES_KEPT) {
            self.forget_invite(&old);
        }
        self.match_halves(&room).await;
    }

    pub async fn on_request(&mut self, event: &ToDeviceEvent) {
        // Only an encrypted message says which device sent it.
        let Some(device) = &event.sender_key else {
            return;
        };
        let Ok(request) = Request::from_content(&event.content) else {
            return;
        };
        let (room, sender) = (request.room_id, event.sender.clone());
        if sender == self.me || self.blocks.contains_key(&sender) || self.knows(&room) {
            return;
        }
        let waiting = Waiting {
            room_id: room.clone(),
            sender: sender.clone(),
            device: device.clone(),
            signed_by: event.sender_master_key.clone(),
            request: ChatRequest {
                note: request.note,
                source: request.source,
                at: self.now(),
            },
        };
        self.unsaved.insert(Kept::Request(room.clone(), sender.clone()));
        self.requests.insert(waiting.key(), waiting);
        self.drop_old_requests();
        let same = |waiting: &Waiting| waiting.sender == sender;
        let at = |waiting: &Waiting| waiting.request.at;
        for (room, sender) in surplus(&self.requests, at, same, REQUESTS_PER_SENDER, REQUESTS_KEPT) {
            self.forget_request(&room, &sender);
        }
        self.match_halves(&room).await;
    }

    /// Checks the sender of the request for `room` once its invitation is
    /// here too, from the same account.
    pub async fn match_halves(&mut self, room: &RoomId) {
        let Some(invite) = self.invites.get(room) else {
            return;
        };
        let (room, sender) = (room.clone(), invite.inviter.clone());
        if !self.requests.contains_key(&(room.clone(), sender.clone())) {
            return;
        }
        match self.can_be_chat_of(&room, &sender).await {
            Some(true) => self.tasks.schedule(Task::CheckRequest(room, sender), self.now()),
            Some(false) => {
                self.forget_invite(&room);
                self.forget_request(&room, &sender);
            }
            // Nobody knows who created the room: that shows nothing.
            None => {}
        }
    }

    /// The identity of the sender vouches for the device that sent `checked`:
    /// the request shows, unless something changed meanwhile.
    pub async fn requested(&mut self, checked: Waiting, check: &IdentityCheck) {
        let (room, sender) = checked.key();
        let invited = self.invites.get(&room).is_some_and(|invite| invite.inviter == sender);
        // A request that took the place of the checked one, maybe from
        // another device, has its own check coming.
        let waits = self.requests.get(&checked.key()) == Some(&checked);
        if !invited || !waits || self.knows(&room) || self.can_be_chat_of(&room, &sender).await != Some(true) {
            return;
        }
        // The identity the user already knows this account by, if any: when
        // it is another one now, the request shows that.
        let registration = self
            .registered(&sender)
            .cloned()
            .or_else(|| Registration::from_check(check, self.now()));
        let Some(registration) = registration else {
            return;
        };
        let older = keys_where(&self.chats, |chat| {
            chat.peer == sender && chat.state == ChatState::Incoming && !chat.accepted
        });
        for id in older {
            self.leave(&id);
        }
        self.forget_invite(&room);
        self.forget_request(&room, &sender);
        let mut chat = Chat::new(room, sender, ChatState::Incoming, registration, checked.request);
        let overdue = self.is_overdue(&check.user_id);
        chat.standing = Standing::of(check, Some(&chat.registration.master_key), overdue);
        self.add(chat).await;
    }

    pub fn forget_invite(&mut self, room: &RoomId) {
        if self.invites.remove(room).is_some() {
            self.unsaved.insert(Kept::Invite(room.clone()));
        }
    }

    pub fn forget_request(&mut self, room: &RoomId, sender: &UserId) {
        let (room, sender) = (room.clone(), sender.clone());
        if self.requests.remove(&(room.clone(), sender.clone())).is_some() {
            self.tasks.cancel(&Task::CheckRequest(room.clone(), sender.clone()));
            self.unsaved.insert(Kept::Request(room, sender));
        }
    }

    pub fn drop_old_requests(&mut self) {
        let now = self.now();
        let old = |waiting: &Waiting| waiting.request.at.saturating_add(REQUEST_KEPT) < now;
        for (room, sender) in keys_where(&self.requests, old) {
            self.forget_request(&room, &sender);
        }
    }
}

/// The oldest entries beyond `each` of those that are the `same`, and beyond
/// `all` in total.
fn surplus<K: Clone + Ord, T>(
    entries: &BTreeMap<K, T>,
    at: impl Fn(&T) -> Timestamp,
    same: impl Fn(&T) -> bool,
    each: usize,
    all: usize,
) -> Vec<K> {
    let oldest_beyond = |mut keys: Vec<(Timestamp, &K)>, limit: usize| {
        keys.sort();
        let surplus = keys.len().saturating_sub(limit);
        let oldest = keys.into_iter().take(surplus);
        oldest.map(|(_, key)| key.clone()).collect::<Vec<_>>()
    };
    let of_one = entries.iter().filter(|(_, e)| same(e));
    let mut found = oldest_beyond(of_one.map(|(k, e)| (at(e), k)).collect(), each);
    let rest = entries.iter().filter(|(k, _)| !found.contains(k));
    let beyond_all = oldest_beyond(rest.map(|(k, e)| (at(e), k)).collect(), all);
    found.extend(beyond_all);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_of_one_sender_and_then_of_all_go() {
        let at = |secs: i64| Timestamp::from_millis(secs * 1_000);
        // Keys in another order than times.
        let entries: BTreeMap<&str, (char, i64)> = [
            ("a", ('x', 5)),
            ("b", ('x', 1)),
            ("c", ('x', 3)),
            ("d", ('y', 2)),
            ("e", ('y', 4)),
        ]
        .into();
        let find = |sender: char, each, all| surplus(&entries, |e| at(e.1), |e| e.0 == sender, each, all);
        assert_eq!(find('x', 3, 5), Vec::<&str>::new());
        assert_eq!(find('x', 2, 5), ["b"]);
        assert_eq!(find('x', 1, 5), ["b", "c"]);
        assert_eq!(find('x', 3, 3), ["b", "d"]);
        assert_eq!(find('x', 2, 3), ["b", "d"], "what the first limit took counts");
        assert_eq!(find('y', 2, 1), ["b", "d", "c", "e"]);
    }
}
