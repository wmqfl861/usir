// SPDX-License-Identifier: AGPL-3.0-only

//! Requests of other accounts: they show once both halves are here, the
//! invitation and the encrypted request, and the identity of the account
//! vouches for the device that sent it.
//!
//! One that came through the member list of a community names it, which shows
//! if both accounts are in it. When the user does not want such requests,
//! this phone declines them by itself. The other side then sees that the
//! phone is online, so it does that for few accounts a day, and only for
//! those that are in the community: anybody can name one. The others get no
//! answer.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use usir_types::identity::IdentityCheck;
use usir_types::matrix::{Member, ToDeviceEvent};
use usir_types::{DeviceKey, MasterKey, RoomId, Timestamp, UserId};

use super::Registered;
use super::state::{Core, Kept, keys_where};
use super::tasks::Task;
use crate::chat::{Chat, ChatRequest, ChatState, Registration, Standing};
use crate::events::{POLICY, Policy, PolicyMessage, Request};

/// How long a request waits for its invitation, which may take its own way
/// between servers.
const REQUEST_KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How long this phone waits after each check of a requester that came to
/// nothing. A check may show the requester's server that this phone is
/// online, and the user sees nothing of a request that does not pass, so
/// there are few of them.
const CHECK_AFTER: [Duration; 6] = [
    Duration::from_secs(60),
    Duration::from_secs(10 * 60),
    Duration::from_secs(60 * 60),
    Duration::from_secs(6 * 60 * 60),
    Duration::from_secs(24 * 60 * 60),
    LAST_WAIT,
];
const LAST_WAIT: Duration = Duration::from_secs(3 * 24 * 60 * 60);
/// How many requests without an invitation are kept, for each sender and in
/// all. The server does not limit them as it does invitations.
const REQUESTS_PER_SENDER: usize = 5;
const REQUESTS_KEPT: usize = 500;
/// How many invitations without a request are kept, for each inviter and in
/// all. Most are to communities, whose channels may all come at once.
const INVITES_PER_INVITER: usize = 100;
const INVITES_KEPT: usize = 1_000;
/// How long this phone declines no other request of an account by itself,
/// and of how many accounts it does within that time.
const DECLINED_FOR: Duration = Duration::from_secs(24 * 60 * 60);
const DECLINED_ACCOUNTS: usize = 10;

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
    /// The community in it is what the sender says.
    pub request: ChatRequest,
    /// The sender's delivery settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<Policy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<FailedChecks>,
}

/// The checks of an account that came to nothing, since it first sent a
/// request that still waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct FailedChecks {
    pub count: usize,
    /// When the last one did.
    pub at: Timestamp,
}

/// An account whose request this phone declined by itself, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Declined {
    pub user: UserId,
    pub at: Timestamp,
}

impl Waiting {
    pub fn key(&self) -> (RoomId, UserId) {
        (self.room_id.clone(), self.sender.clone())
    }

    /// Everything in here that says when something was.
    pub fn times(&mut self) -> impl Iterator<Item = &mut Timestamp> {
        let failed = self.failed.as_mut().map(|failed| &mut failed.at);
        [&mut self.request.at].into_iter().chain(failed)
    }

    /// Whether what the check of `other` found out holds for this one too: it
    /// is from the same device, by way of the same community.
    fn is_checked_with(&self, other: &Self) -> bool {
        self.device == other.device && self.request.source == other.request.source
    }

    /// Until when it waits.
    fn until(&self) -> Timestamp {
        self.request.at.saturating_add(REQUEST_KEPT)
    }

    /// When this phone checks the sender; `None` when it does not any more.
    fn next_check(&self, now: Timestamp) -> Option<Timestamp> {
        let Some(FailedChecks { count, at }) = self.failed else {
            return Some(now);
        };
        let wait = count.checked_sub(1).and_then(|last| CHECK_AFTER.get(last));
        if self.request.at <= at {
            return wait.map(|wait| at.saturating_add(*wait));
        }
        // It came since. However often the account asks, that makes no more
        // checks.
        Some(if wait.is_some() {
            now
        } else {
            at.saturating_add(LAST_WAIT)
        })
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
        if self.knows(&room) {
            // A new phone that got the chat from a backup is sent the
            // request again. The settings may have changed since.
            if let Some(policy) = request.policy {
                let have = None;
                let content = PolicyMessage {
                    room_id: room,
                    policy,
                    have,
                }
                .to_content();
                self.on_note(ToDeviceEvent {
                    event_type: POLICY.to_owned(),
                    content,
                    ..event.clone()
                })
                .await;
            }
            return;
        }
        if sender == self.me || self.blocks.contains_key(&sender) {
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
                at: self.comes_after(&sender),
            },
            policy: request.policy,
            failed: self.failed_checks(&sender),
        };
        self.unsaved.insert(Kept::Request(room.clone(), sender.clone()));
        self.requests.insert(waiting.key(), waiting);
        let same = |waiting: &Waiting| waiting.sender == sender;
        let at = |waiting: &Waiting| waiting.request.at;
        for (room, sender) in surplus(&self.requests, at, same, REQUESTS_PER_SENDER, REQUESTS_KEPT) {
            self.forget_request(&room, &sender);
        }
        self.match_halves(&room).await;
    }

    /// The time of a request of `sender` that comes now. It is later than
    /// those of the others that are here, also when one sync brought them all.
    fn comes_after(&self, sender: &UserId) -> Timestamp {
        let waiting = self.requests.values().filter(|waiting| waiting.sender == *sender);
        let shown = self.chats.values().filter(|chat| is_open(chat, sender));
        let others = waiting
            .map(|waiting| &waiting.request)
            .chain(shown.filter_map(|chat| chat.request.as_ref()));
        let after = others.map(|request| request.at + Duration::from_millis(1));
        after.fold(self.now(), Ord::max)
    }

    fn failed_checks(&self, sender: &UserId) -> Option<FailedChecks> {
        let of_sender = self.requests.values().filter(|waiting| waiting.sender == *sender);
        of_sender
            .filter_map(|waiting| waiting.failed)
            .max_by_key(|failed| failed.count)
    }

    /// Checks the sender of the request for `room` once its invitation is
    /// here too, from the same account.
    pub async fn match_halves(&mut self, room: &RoomId) {
        let Some(invite) = self.invites.get(room) else {
            return;
        };
        let (room, sender) = (room.clone(), invite.inviter.clone());
        let Some(waiting) = self.requests.get(&(room.clone(), sender.clone())) else {
            return;
        };
        let due = self.next_check(waiting);
        match self.can_be_chat(&room, &sender, &sender).await {
            Some(true) => {
                if let Some(due) = due {
                    self.tasks.schedule(Task::CheckRequest(room, sender), due);
                }
            }
            Some(false) => {
                self.forget_invite(&room);
                self.forget_request(&room, &sender);
            }
            // Nobody knows who created the room: that shows nothing.
            None => {}
        }
    }

    /// The check of a request gave no answer yet, for example because the
    /// sender's server is down or its identity does not vouch for the
    /// device. The next one is not before `retry_after_ms`.
    pub fn not_checked(&mut self, room: &RoomId, sender: &UserId, retry_after_ms: Option<u64>) {
        let now = self.now();
        let count = self.failed_checks(sender).map_or(0, |failed| failed.count);
        let Some(waiting) = self.requests.get_mut(&(room.clone(), sender.clone())) else {
            return;
        };
        waiting.failed = Some(FailedChecks {
            count: count + 1,
            // The time of a request can be a little ahead of the clock.
            at: now.max(waiting.request.at),
        });
        let waiting = waiting.clone();
        if let Some(next) = self.next_check(&waiting) {
            let check = Task::CheckRequest(room.clone(), sender.clone());
            let not_before = now.saturating_add(Duration::from_millis(retry_after_ms.unwrap_or(0)));
            self.tasks.schedule(check, next.max(not_before));
        }
        self.unsaved.insert(Kept::Request(room.clone(), sender.clone()));
    }

    /// When this phone checks the sender of `waiting`; `None` when it does
    /// not any more.
    fn next_check(&self, waiting: &Waiting) -> Option<Timestamp> {
        let next = waiting.next_check(self.now())?;
        Some(if self.is_unwanted(waiting) {
            next.max(self.may_decline(&waiting.sender))
        } else {
            next
        })
    }

    /// Whether the user does not want to see `waiting`, which came through
    /// the member list of a community.
    fn is_unwanted(&self, waiting: &Waiting) -> bool {
        waiting.request.source.is_some() && !self.settings.community_requests
    }

    /// From when on this phone may decline a request of `sender` by itself.
    fn may_decline(&self, sender: &UserId) -> Timestamp {
        let mut times: Vec<_> = self.declined.values().map(|declined| declined.at).collect();
        times.sort_unstable();
        let all = times.len().checked_sub(DECLINED_ACCOUNTS).map(|first| times[first]);
        let of_sender = self.declined.get(sender).map(|declined| declined.at);
        let last = of_sender.max(all);
        last.map_or(Timestamp::UNIX_EPOCH, |last| last.saturating_add(DECLINED_FOR))
    }

    /// Declines `waiting`, which the user does not want to see, unless the
    /// two accounts are not both in the community that it names (`shared`).
    fn turn_down(&mut self, waiting: &Waiting, shared: bool) {
        let (now, (room, sender)) = (self.now(), waiting.key());
        if !shared {
            self.not_checked(&room, &sender, None);
            return;
        }
        let due = self.may_decline(&sender);
        if due > now {
            // Others were declined while this one was checked.
            self.tasks.schedule(Task::CheckRequest(room, sender), due);
            return;
        }
        self.forget_invite(&room);
        self.forget_request(&room, &sender);
        self.leave_room(room, None);
        self.unsaved.insert(Kept::Declined(sender.clone()));
        let declined = Declined {
            user: sender.clone(),
            at: now,
        };
        self.declined.insert(sender, declined);
    }

    /// The user wants requests through communities again: those that this
    /// phone neither showed nor declined are checked now.
    pub fn wanted_again(&mut self) {
        let now = self.now();
        for (room, sender) in keys_where(&self.requests, |waiting| waiting.request.source.is_some()) {
            if self.is_invited_by(&room, &sender) {
                self.tasks.schedule(Task::CheckRequest(room, sender), now);
            }
        }
    }

    fn is_invited_by(&self, room: &RoomId, sender: &UserId) -> bool {
        self.invites.get(room).is_some_and(|invite| invite.inviter == *sender)
    }

    /// The identity of the sender vouches for the device that sent `checked`:
    /// the request shows, unless something changed meanwhile or the user does
    /// not want it. `member` is the sender in the community that it names,
    /// when both accounts are in it.
    pub async fn requested(&mut self, checked: Waiting, member: Option<Member>, check: &IdentityCheck) {
        let (room, sender) = checked.key();
        let invited = self.is_invited_by(&room, &sender);
        // A request of another device that took the place of the checked one
        // has its own check coming.
        let waiting = self.requests.get(&checked.key());
        let waiting = waiting.filter(|waiting| waiting.is_checked_with(&checked));
        let Some(waiting) = waiting.cloned() else {
            return;
        };
        if !invited || self.knows(&room) || self.can_be_chat(&room, &sender, &sender).await != Some(true) {
            return;
        }
        if self.settings_due {
            // They cannot be read: the user may not want to see it.
            self.not_checked(&room, &sender, None);
            return;
        }
        if self.is_unwanted(&waiting) {
            self.turn_down(&waiting, member.is_some());
            return;
        }
        // The identity the user already knows this account by, if any: when
        // it is another one now, the request shows that. It also shows when
        // the user knew the account, and nobody can tell any more by which.
        let known = match self.waits_for_word_of(&sender) {
            true => Registered::Lost,
            false => self.goes_by(&sender),
        };
        let overdue = self.is_overdue(&sender);
        let standing = Standing::of(check, known.as_registration(), overdue);
        let registered = self.registered(&sender);
        let Some(registration) = registered.or_else(|| Registration::from_check(check, self.now())) else {
            return;
        };
        let is_lost = known == Registered::Lost && standing != Standing::Proceed;
        let registration = (!is_lost).then_some(registration);
        self.forget_invite(&room);
        self.forget_request(&room, &sender);
        // Only the last request of an account shows, whichever of them was
        // checked first.
        let open = keys_where(&self.chats, |chat| is_open(chat, &sender));
        let came = |id| self.chats[id].request.as_ref().map(|request| request.at);
        if open.iter().filter_map(came).any(|at| at > waiting.request.at) {
            self.set_aside(room, sender);
            return;
        }
        for id in open {
            if let Some(chat) = self.remove(&id) {
                self.set_aside(chat.room_id, chat.peer);
            }
        }
        let mut request = waiting.request;
        let came = self.time_here(request.at);
        request.source = request.source.filter(|_| member.is_some());
        let (state, policy) = (ChatState::Incoming, self.new_policy());
        let mut chat = Chat::new(room, sender, state, registration, request, policy);
        chat.name = member.and_then(|member| member.display_name);
        chat.peer_policy = waiting.policy;
        chat.requested.insert(waiting.device);
        chat.checked = self.now();
        chat.stands(standing, self.time());
        chat.last_activity = came;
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

    /// Forgets the requests that waited long enough, and those whose room is
    /// a chat by now: the peer sends its request to a new phone as well, which
    /// may not have the chat yet. Forgets, too, the accounts whose requests it
    /// declined by itself long enough ago.
    pub fn drop_old_requests(&mut self) {
        let now = self.now();
        let is_old = |waiting: &Waiting| {
            let room = &waiting.room_id;
            waiting.until() <= now || self.knows(room) || self.found.contains_key(room)
        };
        for (room, sender) in keys_where(&self.requests, is_old) {
            self.forget_request(&room, &sender);
        }
        let is_over = |declined: &Declined| declined.at.saturating_add(DECLINED_FOR) <= now;
        for user in keys_where(&self.declined, is_over) {
            self.declined.remove(&user);
            self.unsaved.insert(Kept::Declined(user));
        }
    }

    /// When the next request is forgotten.
    pub fn requests_until(&self) -> Option<Timestamp> {
        self.requests.values().map(Waiting::until).min()
    }
}

/// Whether `chat` is a request of `sender` that the user did not answer yet.
fn is_open(chat: &Chat, sender: &UserId) -> bool {
    chat.peer == *sender && chat.state == ChatState::Incoming && !chat.accepted
}

/// The oldest entries beyond `each` of those that are the `same`, and beyond
/// `all` in total.
pub(super) fn surplus<K: Clone + Ord, T>(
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
