// SPDX-License-Identifier: AGPL-3.0-only

//! The registered peers and what is found about their identities.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use usir_types::identity::{IdentityCheck, IdentityEvent};
use usir_types::{ConversationId, UserId};

use super::Registered;
use super::state::{Core, Kept, keys_where};
use super::tasks::Task;
use crate::chat::{Chat, ChatState, Registration, Standing, accepted_declaration, is_updating};
use crate::delivery::Delivery;

/// How long a check of an identity holds while nothing hints at a change:
/// each one tells the server that this phone looks at the account.
const CHECK_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
/// How long an account that changes its identity gets to publish its new
/// declaration before the old one is a warning (`identity.md`, "核对的结论").
pub(super) const UPDATE_TIME: Duration = Duration::from_secs(60);

/// An account whose identity the user goes by without a chat: the peer of
/// one that is gone, or an account that the user confirmed or met in person.
/// A server could otherwise pass off its own identity as the account's in
/// the next chat: after it made the peer look as if it had left, or between
/// the meeting and the first chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Known {
    pub user: UserId,
    pub registration: Registration,
}

impl Core {
    /// The chats with `user`.
    pub fn with_peer(&self, user: &UserId) -> Vec<ConversationId> {
        keys_where(&self.chats, |chat| chat.peer == *user)
    }

    /// Whether the user wants to hear from `peer`: has a chat with it, or
    /// asked for one, and has not blocked it. No other account may see when
    /// this phone is online. So whatever it or its server does, this phone
    /// does not ask for its identity or its devices, which its server may
    /// notice; only a request is checked before it shows.
    pub fn listens_to(&self, peer: &UserId) -> bool {
        let mut chats = self.chats.values().filter(|chat| chat.peer == *peer);
        !self.blocks.contains_key(peer) && chats.any(|chat| chat.state.is_wanted())
    }

    /// The identity that the chats with `user` go by, or went by. When there
    /// was none, it is the one that the user confirmed, if any.
    pub fn registered(&self, user: &UserId) -> Option<&Registration> {
        let chats = self.chats.values().filter(|chat| chat.peer == *user);
        let known = self.known.get(user).map(|known| &known.registration);
        chats
            .map(|chat| &chat.registration)
            .chain(known)
            .max_by_key(|registration| registration.updated)
    }

    /// The same for other modules of the app.
    pub fn goes_by(&self, user: &UserId) -> Registered {
        let mut chats = self.chats.values().filter(|chat| chat.peer == *user);
        let by_the_user = self.known.contains_key(user) || chats.any(|chat| chat.state != ChatState::Incoming);
        match self.registered(user).map(|r| r.master_key.clone()) {
            None => Registered::Nothing,
            Some(key) if by_the_user => Registered::Key(key),
            Some(key) => Registered::Asked(key),
        }
    }

    /// Keeps the identity of the peer of `chat`, which is gone. An account
    /// that only asked stays unknown.
    pub fn remember(&mut self, chat: &Chat) {
        if chat.state == ChatState::Incoming {
            return;
        }
        let known = self.known.entry(chat.peer.clone()).or_insert_with(|| Known {
            user: chat.peer.clone(),
            registration: chat.registration.clone(),
        });
        if known.registration.updated < chat.registration.updated {
            known.registration = chat.registration.clone();
        }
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
                let registration = Registration {
                    master_key,
                    declared: chain_end.zip(declaration_ts),
                    updated: self.now(),
                };
                self.confirmed(&user_id, registration).await;
            }
            IdentityEvent::DevicesChanged { user_id } => self.look_again(&user_id),
            IdentityEvent::RecordKeyChanged => self.write_records_again(),
            // About this account, not about a peer.
            IdentityEvent::UpdateNeeded => {}
        }
    }

    /// This phone seals with another record key from now on, and the peer
    /// records on the server do not open with it: every one is written again,
    /// from what this phone registered. One that is on its way may have been
    /// sealed before.
    fn write_records_again(&mut self) {
        let now = self.now();
        self.record_keys += 1;
        for (id, chat) in &mut self.chats {
            if chat.state != ChatState::Incoming {
                chat.record_due = true;
                self.unsaved.insert(Kept::Chat(id.clone()));
                self.tasks.schedule(Task::WriteRecord(id.clone()), now);
            }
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
        let now = self.now();
        let peer = &check.user_id;
        let updating = is_updating(check).then(|| *self.updating.entry(peer.clone()).or_insert(now));
        if updating.is_none() {
            self.updating.remove(peer);
        }
        let time_is_up = updating.map(|since| since.saturating_add(UPDATE_TIME));
        let wanted = self.listens_to(peer);
        for id in self.with_peer(peer) {
            let Some(chat) = self.chats.get_mut(&id) else {
                continue;
            };
            if chat.updating != updating {
                chat.updating = updating;
                self.unsaved.insert(Kept::Chat(id.clone()));
            }
            // The declaration may have come since a check that was too early.
            // What was a warning stays one.
            let overdue = time_is_up.is_some_and(|up| up <= chat.checked) || chat.standing == Standing::Refuse;
            let standing = Standing::of(check, Some(&chat.registration.master_key), overdue);
            if let (Standing::Updating, Some(up)) = (standing, time_is_up) {
                // This phone looks at an account that only asked once more,
                // and not again at every start.
                let once_more = chat.state == ChatState::Incoming && now < up;
                if wanted || once_more {
                    self.tasks.schedule(Task::CheckPeer(peer.clone()), up.max(now));
                }
            }
            let proceeds = standing == Standing::Proceed;
            // A key identity registered before it declared itself: the first
            // declaration counts, as at the first contact.
            let declared = accepted_declaration(check).filter(|_| proceeds && chat.registration.declared.is_none());
            let changed = chat.standing != standing || declared.is_some();
            if !changed {
                continue;
            }
            if declared.is_some() {
                chat.registration.declared = declared;
                chat.registration.updated = now;
                chat.record_due = chat.state != ChatState::Incoming;
            }
            chat.standing = standing;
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
        if self.registered(user).map(|known| &known.master_key) != Some(&registration.master_key) {
            // This identity may vouch for them.
            self.strangers.remove(user);
        }
        for id in self.with_peer(user) {
            let Some(chat) = self.chats.get_mut(&id) else {
                continue;
            };
            let is_new = chat.registration.master_key != registration.master_key;
            let is_active = chat.state == ChatState::Active;
            if is_new {
                // The devices of the other identity do not count.
                chat.requested.clear();
            }
            chat.registration = registration.clone();
            chat.standing = Standing::Proceed;
            // Until now no request went out.
            chat.looked = None;
            chat.record_due = chat.state != ChatState::Incoming;
            self.unsaved.insert(Kept::Chat(id.clone()));
            if is_new && is_active {
                self.deliver(&id, Delivery::note_confirmed);
            }
            self.set_rule(&id).await;
            self.resume(&id);
        }
        let known = Known {
            user: user.clone(),
            registration,
        };
        self.known.insert(user.clone(), known);
        self.unsaved.insert(Kept::Known(user.clone()));
    }
}
