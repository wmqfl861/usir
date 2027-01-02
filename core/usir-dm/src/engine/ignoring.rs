// SPDX-License-Identifier: AGPL-3.0-only

//! Whom the user blocks, as the account's homeserver has it: the account's
//! ignore list.
//!
//! The server gives the account nothing of what those on it write, in a
//! community either, and does not wake its phone for that. The list comes
//! with the first sync of a device, and whoever the user blocked on the phone
//! before stays blocked. From then on the server has the list that this phone
//! says: it gets the whole of it whenever the user blocks or unblocks
//! somebody, and at a start when it has another one.
//!
//! The server does not say that it leaves something out. So once the user
//! unblocks a peer, this phone goes over the chat again when the server has a
//! list without the peer, and not before.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use usir_types::{ConversationId, UserId};

use super::state::{Core, Kept};
use super::tasks::Task;

/// What this device knows of the ignore list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct IgnoreList {
    /// The accounts that were on it are blocked here.
    is_taken_in: bool,
    /// The server may not have the list that it should.
    is_due: bool,
    /// Who may be on it: whoever was when this phone last heard of it, and
    /// whom the user blocked or unblocked since.
    listed: BTreeSet<UserId>,
}

impl Core {
    /// The user blocks `user` now, or not any more.
    pub fn block_changed(&mut self, user: &UserId) {
        self.unsaved.insert(Kept::Block(user.clone()));
        let mut known = self.ignoring.clone();
        known.is_due = true;
        known.listed.insert(user.clone());
        self.keep_ignore_list(known);
    }

    fn keep_ignore_list(&mut self, known: IgnoreList) {
        if known.is_due {
            self.tasks.schedule(Task::KeepIgnoreList, self.now());
        }
        if self.ignoring != known {
            self.ignoring = known;
            self.unsaved.insert(Kept::Device);
        }
    }

    /// The list that the server is to have, when it may have another one.
    /// Before this device knows what the server has, nothing is written over
    /// that.
    pub fn due_ignore_list(&self) -> Option<BTreeSet<UserId>> {
        let known = &self.ignoring;
        (known.is_taken_in && known.is_due).then(|| self.blocks.keys().cloned().collect())
    }

    /// Takes in the list that the sync brought, unless this device has done
    /// that: whom the user blocked before it was there, they block here.
    pub async fn take_in_ignore_list(&mut self) {
        if self.ignoring.is_taken_in {
            return;
        }
        // When it cannot be read, the next sync has it as well.
        let Ok(list) = self.deps.matrix.ignore_list().await else {
            return;
        };
        let list = list.unwrap_or_default();
        for user in list.difference(&self.ignoring.listed.clone()) {
            // Another app can have put the account itself there.
            drop(self.block(user.clone(), None, true).await);
        }
        self.on_ignore_list(&list);
    }

    /// At a start: the last sync may have brought a list that somebody else
    /// wrote, or a backup whom the user blocked elsewhere.
    pub async fn compare_ignore_list(&mut self) {
        if !self.ignoring.is_taken_in {
            return;
        }
        let list = self.deps.matrix.ignore_list().await;
        let list = list.map(Option::unwrap_or_default);
        let other = list.ok().filter(|list| !self.is_wanted(list));
        let mut known = self.ignoring.clone();
        known.is_due |= other.is_some();
        // What this phone wrote since that sync is not in there.
        known.listed.extend(other.into_iter().flatten());
        self.keep_ignore_list(known);
    }

    /// The server has just this list now.
    pub fn on_ignore_list(&mut self, list: &BTreeSet<UserId>) {
        let heard: Vec<_> = self.ignoring.listed.difference(list).cloned().collect();
        self.keep_ignore_list(IgnoreList {
            is_taken_in: true,
            is_due: !self.is_wanted(list),
            listed: list.clone(),
        });
        for id in heard.iter().flat_map(|user| self.with_peer(user)).collect::<Vec<_>>() {
            self.go_over_again(&id);
        }
    }

    fn is_wanted(&self, list: &BTreeSet<UserId>) -> bool {
        list.iter().eq(self.blocks.keys())
    }

    /// Whether the server may leave out what `user` writes.
    pub fn is_kept_away(&self, user: &UserId) -> bool {
        self.ignoring.listed.contains(user)
    }

    /// Whether this phone goes over a chat again in a moment, when the server
    /// lets through what the peer wrote.
    pub fn will_go_over(&self, id: &ConversationId) -> bool {
        let is_waiting = self.chats.get(id).is_some_and(|chat| self.is_kept_away(&chat.peer));
        is_waiting && self.tasks.goes_well(&Task::KeepIgnoreList)
    }
}
