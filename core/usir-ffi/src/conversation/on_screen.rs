// SPDX-License-Identifier: AGPL-3.0-only

//! Which conversations the user has open: a notification would tell them
//! nothing about a message there.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use usir_types::{ConversationId, RoomId};

/// The conversations that the app shows a page of.
#[derive(Clone, Default)]
pub(crate) struct OnScreen(Arc<Mutex<Vec<ConversationId>>>);

/// The page of a conversation. It closes when this is dropped.
pub(crate) struct Page {
    id: ConversationId,
    on_screen: OnScreen,
}

impl OnScreen {
    /// Opens a page of the conversation `id`.
    pub(crate) fn open(&self, id: &ConversationId) -> Page {
        self.pages().push(id.clone());
        Page {
            id: id.clone(),
            on_screen: self.clone(),
        }
    }

    /// Whether there is a page of the private chat or the channel in `room`.
    /// It counts below another page as well.
    pub(crate) fn has(&self, room: &RoomId) -> bool {
        let ids = [ConversationId::of_direct_chat(room), ConversationId::of_channel(room)];
        self.pages().iter().any(|id| ids.contains(id))
    }

    fn pages(&self) -> MutexGuard<'_, Vec<ConversationId>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let mut pages = self.on_screen.pages();
        // One of them, when the conversation has several.
        if let Some(this) = pages.iter().position(|id| *id == self.id) {
            pages.swap_remove(this);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_is_there_until_its_last_page_closes() {
        let (on_screen, [here, there]) = (OnScreen::default(), ["!a", "!b"].map(RoomId::new));
        for id in [ConversationId::of_channel(&here), ConversationId::of_direct_chat(&here)] {
            assert!(!on_screen.has(&here));
            let (first, second) = (on_screen.open(&id), on_screen.open(&id));
            let elsewhere = on_screen.open(&ConversationId::of_channel(&there));
            assert!(on_screen.has(&here) && on_screen.has(&there));
            drop(first);
            assert!(on_screen.has(&here));
            drop(elsewhere);
            assert!(on_screen.has(&here) && !on_screen.has(&there));
            drop(second);
        }
        assert!(!on_screen.has(&here));
    }
}
