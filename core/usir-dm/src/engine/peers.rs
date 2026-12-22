// SPDX-License-Identifier: AGPL-3.0-only

//! The registered peers and what is found about their identities.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use usir_types::identity::{IdentityCheck, IdentityEvent};
use usir_types::{ConversationId, UserId};

use super::state::{Core, Kept, keys_where};
use super::tasks::Task;
use crate::chat::{Chat, ChatState, Registration, Standing, accepted_declaration, is_updating};

/// How long a check of an identity holds while nothing hints at a change:
/// each one tells the server that this phone looks at the account.
const CHECK_AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
/// How long an account that changes its identity gets to publish its new
/// declaration before the old one is a warning (`identity.md`, "核对的结论").
pub(super) const UPDATE_TIME: Duration = Duration::from_secs(60);

/// The peer of a chat that is gone. A server that makes the peer look as if
/// it had left would otherwise only have to wait until the user deletes the
/// chat and starts another one, to pass off its own identity as the peer's.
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

    /// The identity that the chats with `user` go by, or went by.
    pub fn registered(&self, user: &UserId) -> Option<&Registration> {
        let chats = self.chats.values().filter(|chat| chat.peer == *user);
        let known = self.known.get(user).map(|known| &known.registration);
        chats
            .map(|chat| &chat.registration)
            .chain(known)
            .max_by_key(|registration| registration.updated)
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
            IdentityEvent::DevicesChanged { user_id } => {
                let now = self.now();
                for id in self.with_peer(&user_id) {
                    self.tasks.schedule(Task::CheckPeer(user_id.clone()), now);
                    if self.chats[&id].state == ChatState::Requested {
                        self.tasks.schedule(Task::SendRequest(id), now);
                    }
                }
            }
            // About this account, not about a peer.
            IdentityEvent::UpdateNeeded => {}
        }
    }

    /// Checks `peer` again when the last check is old. One that stopped the
    /// chat is old soon: nothing else says that the cause is gone.
    pub fn check_again(&mut self, peer: &UserId) {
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
        if is_updating(check) {
            self.updating.entry(peer.clone()).or_insert(now);
        } else {
            self.updating.remove(peer);
        }
        let overdue = self.is_overdue(peer);
        for id in self.with_peer(peer) {
            let Some(chat) = self.chats.get_mut(&id) else {
                continue;
            };
            // A warning stays one: the app may have started again meanwhile.
            let overdue = overdue || chat.standing == Standing::Refuse;
            let standing = Standing::of(check, Some(&chat.registration.master_key), overdue);
            if standing == Standing::Updating {
                let task = Task::CheckPeer(peer.clone());
                self.tasks.schedule(task, now.saturating_add(UPDATE_TIME));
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
    /// that identity from now on.
    async fn confirmed(&mut self, user: &UserId, registration: Registration) {
        for id in self.with_peer(user) {
            let Some(chat) = self.chats.get_mut(&id) else {
                continue;
            };
            if chat.registration.master_key != registration.master_key {
                // The devices of the other identity do not count.
                chat.requested.clear();
            }
            chat.registration = registration.clone();
            chat.standing = Standing::Proceed;
            // Until now no request went out.
            chat.looked = None;
            chat.record_due = chat.state != ChatState::Incoming;
            self.unsaved.insert(Kept::Chat(id.clone()));
            self.set_rule(&id).await;
            self.resume(&id);
        }
        if let Some(known) = self.known.get_mut(user) {
            known.registration = registration;
            self.unsaved.insert(Kept::Known(user.clone()));
        }
    }
}
