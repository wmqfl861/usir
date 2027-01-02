// SPDX-License-Identifier: AGPL-3.0-only

//! The registered peers and what is found about their identities.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use usir_types::identity::{IdentityCheck, IdentityEvent};
use usir_types::matrix::TimelineGap;
use usir_types::{ConversationId, Timestamp, UserId};

use super::Registered;
use super::found::FoundRoom;
use super::state::{Core, Kept, keys_where};
use super::tasks::Task;
use crate::chat::{Chat, ChatState, OtherAccount, Registration, Standing, accepted_declaration, is_updating};
use crate::delivery::Delivery;
use crate::events::clock_after;

/// How long a check of an identity holds while nothing hints at a change:
/// each one tells the server that this phone looks at the account.
const CHECK_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
/// How long an account that changes its identity gets to publish its new
/// declaration before the old one is a warning (`identity.md`, "核对的结论").
const UPDATE_TIME: Duration = Duration::from_secs(60);
/// When this phone looks again for that declaration, from when it first saw
/// that the account changes its identity. It usually comes within seconds,
/// and until this phone has it the chat stands still.
pub(super) const LOOKS: [Duration; 5] = [
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(40),
    UPDATE_TIME,
];

/// An account whose identity the user goes by without a chat: the peer of
/// one that is gone, or an account that the user confirmed or met in person.
/// A server could otherwise pass off its own identity as the account's in
/// the next chat: after it made the peer look as if it had left, or between
/// the meeting and the first chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Known {
    pub user: UserId,
    /// `None` when the user had a chat with it, and what was registered then
    /// is lost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration: Option<Registration>,
}

impl Core {
    /// The peers of all chats.
    pub fn peers(&self) -> BTreeSet<UserId> {
        let known = self.chats.values().filter(|chat| chat.has_peer());
        known.map(|chat| chat.peer.clone()).collect()
    }

    /// The chats with `user`. Those whose peer nobody knows have nothing in
    /// common.
    pub fn with_peer(&self, user: &UserId) -> Vec<ConversationId> {
        keys_where(&self.chats, |chat| chat.peer == *user && chat.has_peer())
    }

    /// Whether the user wants to hear from `peer`: has a chat with it, or
    /// asked for one, and has not blocked it. No other account may see when
    /// this phone is online. So whatever it or its server does, this phone
    /// does not ask for its identity or its devices, which its server may
    /// notice; only a request is checked before it shows.
    pub fn listens_to(&self, peer: &UserId) -> bool {
        let mut chats = self.with_peer(peer).into_iter();
        !self.blocks.contains_key(peer) && chats.any(|id| self.chats[&id].state.is_wanted())
    }

    /// The identity that the chats with `user` go by, or went by. When there
    /// was none, it is the one that the user confirmed, if any.
    pub fn registered(&self, user: &UserId) -> Option<Registration> {
        let chats = self.chats.values().filter(|chat| chat.peer == *user);
        let known = self.known.get(user).and_then(|known| known.registration.as_ref());
        let all = chats.filter_map(|chat| chat.registration.as_ref()).chain(known);
        all.cloned().reduce(Registration::or)
    }

    /// What the chats go by for a check of `user`, here and in the other
    /// modules of the app. As long as the user has not said who the peer of a
    /// chat is, the account that it seems to be counts as lost, whatever is
    /// registered for it elsewhere: that is what the user is asked.
    pub fn goes_by(&self, user: &UserId) -> Registered {
        let chats = self.with_peer(user).into_iter().map(|id| &self.chats[&id]);
        let chats: Vec<_> = chats.collect();
        if chats.iter().any(|chat| chat.registration.is_none()) {
            return Registered::Lost;
        }
        let by_the_user = self.known.contains_key(user) || chats.iter().any(|chat| chat.state != ChatState::Incoming);
        match self.registered(user).map(|r| r.master_key) {
            Some(key) if by_the_user => Registered::Key(key),
            Some(key) => Registered::Asked(key),
            None if self.may_have_known(user) => Registered::Lost,
            None => Registered::Nothing,
        }
    }

    /// Whether a record may still say who `user` is to the owner of this
    /// phone: it has not looked into a room yet that can be a chat with it.
    pub fn waits_for_word_of(&self, user: &UserId) -> bool {
        let is_there = |found: &FoundRoom| found.accounts.iter().flatten().any(|account| account == user);
        self.found.values().any(is_there)
    }

    /// Whether the user may have had a chat with `user` of which this phone
    /// has no registration, or none yet.
    fn may_have_known(&self, user: &UserId) -> bool {
        let is_it = |other: &OtherAccount| other.user_id == *user;
        let can_be = |chat: &Chat| !chat.has_peer() && chat.others.iter().any(is_it);
        let can_be_there = |found: &FoundRoom| found.accounts.as_ref().is_none_or(|accounts| accounts.contains(user));
        self.known.contains_key(user) || self.chats.values().any(can_be) || self.found.values().any(can_be_there)
    }

    /// The chats with `peer` go by the same identity, and hide the address
    /// from it or not: the strictest choice counts, and a chat without one
    /// follows the default. A chat without a registration has the user say
    /// first who the peer is.
    pub fn fit_together_with(&mut self, peer: &UserId) {
        let registration = self.registered(peer);
        let ids = self.with_peer(peer);
        let choices: Vec<_> = ids.iter().map(|id| self.chats[id].hide_ip).collect();
        let mut strictest_first = [Some(true), None, Some(false)].into_iter();
        let hide_ip = strictest_first.find(|choice| choices.contains(choice)).flatten();
        for id in ids {
            let Some(chat) = self.chats.get_mut(&id) else {
                continue;
            };
            let differs = |counts: &Registration| chat.registration.as_ref().is_some_and(|ours| ours != counts);
            let registration = registration.clone().filter(differs);
            if registration.is_none() && chat.hide_ip == hide_ip {
                continue;
            }
            chat.hide_ip = hide_ip;
            self.unsaved.insert(Kept::Chat(id.clone()));
            if let Some(counts) = registration {
                chat.go_by(counts);
                self.rules_due.insert(id.clone());
            }
        }
    }

    /// Keeps the identity of the peer of `chat`, which is gone. An account
    /// that only asked stays unknown.
    pub fn remember(&mut self, chat: &Chat) {
        let is_better = chat.registration.is_some() || !self.known.contains_key(&chat.peer);
        if chat.state == ChatState::Incoming || !chat.has_peer() || !is_better {
            return;
        }
        let known = Known {
            user: chat.peer.clone(),
            registration: chat.registration.clone(),
        };
        self.known.insert(chat.peer.clone(), known);
        self.unsaved.insert(Kept::Known(chat.peer.clone()));
    }

    pub async fn on_identity(&mut self, event: IdentityEvent) {
        match event {
            IdentityEvent::ContactChanged(check) => self.checked(&check.user_id).await,
            IdentityEvent::ContactConfirmed {
                user_id,
                master_key,
                chain_end,
                declaration_ts,
                in_person: _,
            } => {
                // Later than what it takes the place of, whichever phone
                // registered that and whatever its clock said.
                let before = self.registered(&user_id).map(|before| before.updated);
                let registration = Registration {
                    master_key,
                    declared: chain_end.zip(declaration_ts),
                    confirmed: true,
                    updated: clock_after(before.unwrap_or(Timestamp::UNIX_EPOCH), self.now()),
                };
                self.confirmed(&user_id, registration).await;
            }
            IdentityEvent::DevicesChanged { user_id } => self.look_again(&user_id),
            IdentityEvent::RecordKeyChanged => {
                self.tasks.schedule(Task::FindRecordKey, self.now());
            }
            IdentityEvent::RotationDeclared => self.count_rotations().await,
            // About this account, not about a peer.
            IdentityEvent::UpdateNeeded => {}
        }
    }

    /// `peer` may have other devices now, or another identity.
    pub fn look_again(&mut self, peer: &UserId) {
        if !self.listens_to(peer) {
            return;
        }
        let now = self.now();
        self.tasks.schedule(Task::CheckPeer(peer.clone()), now);
        self.tasks.schedule(Task::FindPhones(peer.clone()), now);
        for id in self.with_peer(peer) {
            if self.chats[&id].state == ChatState::Requested {
                self.tasks.schedule(Task::SendRequest(id), now);
            }
        }
    }

    /// Checks `peer` again when the last check is old. One that stopped the
    /// chat is old soon: nothing else says that the cause is gone.
    pub fn check_again(&mut self, peer: &UserId) {
        if !self.listens_to(peer) {
            return;
        }
        let now = self.now();
        let chats = self.with_peer(peer).into_iter().map(|id| &self.chats[&id]);
        let Some(last) = chats.max_by_key(|chat| chat.checked) else {
            return;
        };
        let stopped = matches!(last.standing, Standing::Updating | Standing::Refuse);
        let holds = if stopped { UPDATE_TIME } else { CHECK_AGAIN };
        if last.checked.saturating_add(holds) <= now {
            self.tasks.schedule(Task::CheckPeer(peer.clone()), now);
        }
    }

    /// Checks `peer` when a chat with it waits for that and nothing else goes
    /// on with it: the app was closed before this phone could, or a backup
    /// brought the chat as it was on the other phone.
    pub fn go_on_checking(&mut self, peer: &UserId) {
        let waits = |chat: &Chat| chat.checked == Timestamp::UNIX_EPOCH || chat.standing == Standing::Updating;
        if self.with_peer(peer).iter().any(|id| waits(&self.chats[id])) {
            self.look_again(peer);
        }
    }

    /// Whether `peer` has had the time to publish the declaration of its new
    /// identity, so that the next check that does not find it is a warning.
    pub fn is_overdue(&self, peer: &UserId) -> bool {
        let since = self.updating.get(peer);
        since.is_some_and(|since| since.saturating_add(UPDATE_TIME) <= self.now())
    }

    /// `peer` was checked just now.
    pub async fn checked(&mut self, peer: &UserId) {
        let now = self.now();
        for id in self.with_peer(peer) {
            if let Some(chat) = self.chats.get_mut(&id) {
                chat.checked = now;
                self.unsaved.insert(Kept::Chat(id));
            }
        }
        self.recall(peer).await;
    }

    /// Takes up the last check of `peer`, without asking a server. The
    /// identity provider puts the checks in order, also with those of other
    /// modules, and with what the user confirmed since.
    pub async fn recall(&mut self, peer: &UserId) {
        // Without an answer the chats keep what they last knew.
        if let Ok(Some(check)) = self.deps.identity.last_check(peer).await {
            self.apply_check(&check);
        }
    }

    /// What a check found, for every chat with that account.
    fn apply_check(&mut self, check: &IdentityCheck) {
        let (now, time) = (self.now(), self.time());
        let peer = &check.user_id;
        let updating = is_updating(check).then(|| *self.updating.entry(peer.clone()).or_insert(now));
        if updating.is_none() {
            self.updating.remove(peer);
        }
        let time_is_up = updating.map(|since| since.saturating_add(UPDATE_TIME));
        let wanted = self.listens_to(peer);
        let ids = self.with_peer(peer);
        // Whom a chat without a registration is with, the user has to say
        // first. Who sent a request is certain.
        let is_open = |chat: &Chat| chat.registration.is_none() && chat.state != ChatState::Incoming;
        let is_open = self.waits_for_word_of(peer) || ids.iter().any(|id| is_open(&self.chats[id]));
        let registered = self.registered(peer).filter(|_| !is_open);
        for id in ids {
            let Some(chat) = self.chats.get_mut(&id) else {
                continue;
            };
            // The record of another chat may have said since by which identity
            // the user knew the account that sent it.
            if chat.state == ChatState::Incoming
                && chat.registration.is_none()
                && let Some(registered) = &registered
            {
                chat.go_by(registered.clone());
                self.unsaved.insert(Kept::Chat(id.clone()));
            }
            if chat.updating != updating {
                chat.updating = updating;
                self.unsaved.insert(Kept::Chat(id.clone()));
            }
            // The declaration may have come since a check that was too early.
            // What was a warning stays one.
            let overdue = time_is_up.is_some_and(|up| up <= chat.checked) || chat.standing == Standing::Refuse;
            let standing = Standing::of(check, chat.registered(), overdue);
            if let (Standing::Updating, Some(since)) = (standing, updating) {
                let mut looks = LOOKS.iter().map(|after| since.saturating_add(*after));
                let next = match (wanted, chat.state) {
                    (true, _) => Some(looks.find(|look| now < *look).unwrap_or(now)),
                    // This phone looks at an account that only asked once
                    // more, and not again at every start.
                    (false, ChatState::Incoming) => looks.next_back().filter(|look| now < *look),
                    (false, _) => None,
                };
                if let Some(next) = next {
                    self.tasks.schedule(Task::CheckPeer(peer.clone()), next);
                }
            }
            let proceeds = standing == Standing::Proceed;
            let Some(registration) = &mut chat.registration else {
                match Registration::from_check(check, now) {
                    // The user verified the identity that the account has.
                    Some(registration) if proceeds => self.identified(&id, registration),
                    _ => {
                        chat.stands(standing, time);
                        self.unsaved.insert(Kept::Chat(id));
                    }
                }
                continue;
            };
            // A key identity registered before it declared itself: the first
            // declaration counts, as at the first contact.
            let declared = accepted_declaration(check).filter(|_| proceeds && registration.declared.is_none());
            let changed = chat.standing != standing || declared.is_some();
            if !changed {
                continue;
            }
            if declared.is_some() {
                registration.declared = declared;
                chat.record_due = chat.state != ChatState::Incoming;
            }
            chat.stands(standing, time);
            // While the identity stood against it, no request went out.
            chat.looked = None;
            self.unsaved.insert(Kept::Chat(id.clone()));
            if proceeds {
                self.resume(&id);
            }
        }
    }

    /// The user confirmed the peer's identity: every chat with it goes by
    /// that identity from now on, also one that starts later.
    async fn confirmed(&mut self, user: &UserId, registration: Registration) {
        if self.registered(user).map(|known| known.master_key).as_ref() != Some(&registration.master_key) {
            // This identity may vouch for them.
            self.strangers.remove(user);
        }
        let now = self.now();
        for id in self.with_peer(user) {
            let Some(chat) = self.chats.get_mut(&id) else {
                continue;
            };
            if chat.registration.is_none() {
                self.identified(&id, registration.clone());
                self.set_rule(&id).await;
                continue;
            }
            let (is_active, checked) = (chat.state == ChatState::Active, chat.checked);
            let is_new = chat.go_by(registration.clone());
            // What the user confirms is what that check has found.
            chat.checked = checked;
            chat.stands(Standing::Proceed, now);
            self.unsaved.insert(Kept::Chat(id.clone()));
            if is_new && is_active {
                self.deliver(&id, Delivery::note_confirmed);
            }
            self.set_rule(&id).await;
            self.resume(&id);
            self.take_up_later(&id);
        }
        let known = Known {
            user: user.clone(),
            registration: Some(registration),
        };
        self.known.insert(user.clone(), known);
        self.unsaved.insert(Kept::Known(user.clone()));
    }

    /// The user said who the peer of a chat is that had no registration. All
    /// that the server has of the chat comes in from now on: what the syncs
    /// brought of it, this phone passed over.
    pub fn identified(&mut self, id: &ConversationId, registration: Registration) {
        let now = self.now();
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        chat.go_by(registration);
        chat.stands(Standing::Proceed, now);
        let is_heard = chat.state != ChatState::Incoming && !self.blocks.contains_key(&chat.peer);
        chat.gaps = is_heard.then(TimelineGap::whole_timeline).into_iter().collect();
        self.unsaved.insert(Kept::Chat(id.clone()));
        self.rules_due.insert(id.clone());
        self.tell_settings(id);
        self.resume(id);
    }
}
