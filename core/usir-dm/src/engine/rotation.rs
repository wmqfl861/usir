// SPDX-License-Identifier: AGPL-3.0-only

//! Telling the peers that this account has replaced its key (`identity.md`,
//! "更换通知").
//!
//! The identity provider has the notice, from when the profile of the account
//! shows the new key. A phone that gets it looks there at once instead of
//! within a day, and finds out a server that goes on showing the old key. It
//! goes to every peer that the user wants to hear from, also to one whose
//! answer to a request is still to come; whoever gets a request later finds
//! the new key with it. Nobody else is told, and what it tells besides is that
//! this phone was online then.

use std::collections::BTreeSet;

use usir_types::UserId;

use super::state::{Core, Kept};
use super::tasks::Task;
use crate::chat::Chat;

impl Core {
    /// Finds out how often this account has replaced its key.
    pub async fn count_rotations(&mut self) {
        // Without an answer the next start of the app asks again.
        let Ok(Some(notice)) = self.deps.identity.rotation_notice().await else {
            return;
        };
        if self.rotations != notice.rotations {
            self.rotations = notice.rotations;
            // While the key was being replaced there was nothing to send.
            let peers: BTreeSet<_> = self.chats.values().map(|chat| chat.peer.clone()).collect();
            peers.iter().for_each(|peer| self.tell_rotation_now(peer));
        }
    }

    /// What kept the notice from `peer` may be over: when a try was to come
    /// later, it comes now. One that is under way still counts.
    pub fn tell_rotation_now(&mut self, peer: &UserId) {
        let task = Task::SendRotation(peer.clone());
        if self.tasks.has(&task) {
            self.tasks.schedule(task, self.now());
        }
    }

    /// Whether the peer of `chat` is to hear of the last time. The user may
    /// have ended a chat that came with a backup since: the first sync says
    /// so.
    pub fn owes_rotation(&self, chat: &Chat) -> bool {
        let is_wanted = chat.state.is_wanted() && !self.unknown_rooms.contains(&chat.room_id);
        chat.rotations_told < self.rotations && is_wanted && self.talks_in(chat)
    }

    /// `peer` has the notice of so many `rotations`.
    pub fn told_rotation(&mut self, peer: &UserId, rotations: u32) {
        for id in self.with_peer(peer) {
            if let Some(chat) = self.chats.get_mut(&id) {
                chat.rotations_told = rotations;
                self.unsaved.insert(Kept::Chat(id));
            }
        }
    }
}
