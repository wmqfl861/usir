// SPDX-License-Identifier: AGPL-3.0-only

//! The conversations as C1 shows them ([`crate::api::conversation`]).
//!
//! A private chat, a channel and what a backup file holds each have two
//! things here. A [`Timeline`] says what a [`Window`] shows of their messages,
//! and a [`Backend`] does what the user does there.
//!
//! [`Timeline`]: timeline::Timeline

use async_trait::async_trait;
use futures::stream::BoxStream;
#[cfg(doc)]
use usir_core::Online;
use usir_types::UsirError;

use crate::api::conversation::{ConversationState, FileRoute, NewMessage, WindowStart};
use crate::conversation::window::Window;

pub(crate) mod timeline;
pub(crate) mod window;

/// What there is behind a [`Conversation`] of one kind. That says what each of
/// these does, and how it fails.
///
/// It lasts for as long as the page is open, whoever logs in or out in the
/// meantime. So it keeps nothing of the account: a call goes through
/// [`Online::with`], and a stream through [`Online::follow`]. What has to be
/// there while the page is open ends when this is dropped.
///
/// [`Conversation`]: crate::api::conversation::Conversation
#[async_trait]
pub(crate) trait Backend: Send + Sync {
    /// What the app shows besides the messages: now, and after every change.
    fn state(&self) -> BoxStream<'static, ConversationState>;

    /// Opens a window with [`Window::open`].
    async fn open_window(&self, start: WindowStart) -> Result<Window, UsirError>;

    async fn mark_read(&self, message_id: String) -> Result<(), UsirError>;

    async fn send(&self, message: NewMessage) -> Result<String, UsirError>;

    async fn send_now(&self, message_id: String) -> Result<(), UsirError>;

    async fn recall(&self, message_id: String) -> Result<(), UsirError>;

    async fn file_route(&self) -> Result<FileRoute, UsirError>;

    // Only in channels.

    async fn delete(&self, message_id: String) -> Result<(), UsirError> {
        let _ = message_id;
        Err(not_here())
    }

    // Only in private chats.

    async fn answer_server_question(&self, message_id: String, allow: bool) -> Result<(), UsirError> {
        let _ = (message_id, allow);
        Err(not_here())
    }

    async fn choose_peer(&self, user_id: String) -> Result<(), UsirError> {
        let _ = user_id;
        Err(not_here())
    }
}

fn not_here() -> UsirError {
    UsirError::unsupported("a conversation of another kind can do that")
}
