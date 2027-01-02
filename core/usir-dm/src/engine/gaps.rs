// SPDX-License-Identifier: AGPL-3.0-only

//! The messages that a sync left out. A sync gives only the latest few
//! events of each room, so a phone that was away for long gets the rest from
//! the server page by page, the latest first. In the same way it gets what
//! the two wrote before the chat came to this phone ([`super::past`]), and
//! what the peer wrote while the user blocked it.
//!
//! While that goes well, the peer gets no receipt through the server: it
//! would send everything again that the receipt does not name, although the
//! server still has it. What the server does not give any more, or what this
//! phone cannot open, the peer sends again, once the receipt says that it is
//! missing.

use usir_types::ConversationId;
use usir_types::matrix::{GapPage, TimelineGap};

use super::messages::Look;
use super::state::{Core, Kept};
use super::tasks::{Failed, Run, Task};
use crate::chat::{Chat, ChatState};

/// How many events this phone asks for at a time.
pub(super) const PAGE: usize = 100;

impl Core {
    /// The server has messages of a chat that this phone did not get. Those
    /// of an account that is blocked by then are not heard, and all of them
    /// come once the user has said who the peer is.
    pub fn on_gap(&mut self, id: &ConversationId, gap: TimelineGap) {
        let hears = |chat: &&mut Chat| chat.registration.is_some() && !self.blocks.contains_key(&chat.peer);
        if let Some(chat) = self.chats.get_mut(id).filter(hears) {
            chat.gaps.push(gap);
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// The user hears from the peer of a chat again, and so does the server.
    /// This phone did not get what the peer wrote meanwhile, and the peer's
    /// phone does not know that: for it, the server has the message and will
    /// hand it over.
    pub fn go_over_again(&mut self, id: &ConversationId) {
        let is_answered = |chat: &&mut Chat| chat.state != ChatState::Incoming;
        if let Some(chat) = self.chats.get_mut(id).filter(is_answered) {
            // All that is missing by now is in there.
            chat.gaps = vec![TimelineGap::whole_timeline()];
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }

    /// The gap of a chat to fill next: the latest one. `None` while the
    /// user blocks the peer, or the server still keeps it away, before the
    /// answer to its request, as long as nobody has said who the peer is, and
    /// until the server has the room.
    pub fn next_gap(&self, id: &ConversationId) -> Option<&TimelineGap> {
        let chat = self.chats.get(id).filter(|chat| chat.room_lost.is_none())?;
        let is_known = chat.state != ChatState::Incoming && chat.registration.is_some();
        let hears = is_known && !self.blocks.contains_key(&chat.peer) && !self.is_kept_away(&chat.peer);
        chat.gaps.last().filter(|_| hears)
    }

    /// Whether messages of a chat are on their way that a receipt would not
    /// name yet.
    pub fn is_filling(&self, id: &ConversationId) -> bool {
        let Some(chat) = self.chats.get(id) else {
            return false;
        };
        let gap = self.next_gap(id).map(|gap| Task::FillGap(id.clone(), gap.clone()));
        let later = self.later_of(id).filter_map(|later| match later.look {
            Look::NotYet => None,
            // They come once the phone that wrote them is known.
            Look::Begun => Some(Task::FindPhones(chat.peer.clone())),
            Look::Over => Some(later.task()),
        });
        gap.into_iter().chain(later).any(|task| self.tasks.goes_well(&task)) || self.will_go_over(id)
    }

    /// Takes in a page of what was missing. When this phone cannot open all
    /// of it, the whole page comes again: there may be hundreds of messages
    /// behind one key. Those whose key does not come in time are left to the
    /// receipt.
    pub async fn on_page(&mut self, run: &Run, page: GapPage) {
        let Task::FillGap(id, gap) = &run.task else {
            return;
        };
        let mut opens = true;
        for event in &page.events {
            if self.is_sealed(event).await {
                opens = false;
            } else {
                self.on_message(event).await;
            }
        }
        let ends = if opens {
            self.tasks.done(run)
        } else {
            self.tasks.not_yet(run, self.now()) == Failed::GivenUp
        };
        if ends {
            self.keep_gap(id, gap, page.left);
        }
    }

    /// Of `gap` only `left` is still missing.
    pub fn keep_gap(&mut self, id: &ConversationId, gap: &TimelineGap, left: Option<TimelineGap>) {
        let Some(chat) = self.chats.get_mut(id) else {
            return;
        };
        if let Some(place) = chat.gaps.iter().position(|known| known == gap) {
            drop(chat.gaps.splice(place..=place, left));
            self.unsaved.insert(Kept::Chat(id.clone()));
        }
    }
}
