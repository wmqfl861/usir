// SPDX-License-Identifier: AGPL-3.0-only

//! The conversations as C1 shows them ([`crate::api::conversation`]).
//!
//! A private chat, a channel and what a backup file holds each have two
//! things here. A [`Timeline`] says what a [`Window`] shows of their messages,
//! and a [`Backend`] does what the user does there.
//!
//! [`Timeline`]: timeline::Timeline

use std::sync::Arc;

use async_trait::async_trait;
use futures::stream::BoxStream;
#[cfg(doc)]
use usir_core::Online;
use usir_types::archive::MessageRecord;
use usir_types::{Archive, ConversationId, UsirError};

use crate::api::conversation::{ConversationState, Draft, FileRoute, MessageDeletion, NewMessage, WindowStart};
use crate::conversation::files::ToSend;
use crate::conversation::window::Window;

pub(crate) mod archived;
mod channel;
mod chat;
mod content;
mod draft;
pub(crate) mod files;
mod forward;
mod mentions;
mod on_screen;
pub(crate) mod timeline;
pub(crate) mod window;

pub(crate) use self::channel::{Channel, Messages, Phone, Place, until_answered};
pub(crate) use self::chat::Chat;
pub(crate) use self::forward::forward;
pub(crate) use self::on_screen::OnScreen;

/// What there is behind a [`Conversation`] of one kind, whose documentation
/// says what each of these does and how it fails. A message goes by the ID
/// that the app has for it.
///
/// It lasts for as long as the page is open, whoever logs in or out in the
/// meantime. So it keeps nothing of the account: a call goes through
/// [`Online::with`], and a stream through [`Online::follow`]. What has to be
/// there while the page is open ends with [`Self::close`], or when this is
/// dropped.
///
/// [`Conversation`]: crate::api::conversation::Conversation
#[async_trait]
pub(crate) trait Backend: Send + Sync {
    /// What the app shows besides the messages: now, and after every change.
    fn state(&self) -> BoxStream<'static, ConversationState>;

    /// Opens a window with [`Window::open`].
    async fn open_window(&self, start: WindowStart) -> Result<Window, UsirError>;

    /// The message as the archive has it.
    async fn message(&self, message_id: &str) -> Result<MessageRecord, UsirError>;

    /// The draft that [`draft::read`] gives.
    async fn draft(&self) -> Result<Option<Draft>, UsirError>;

    /// The page closes. This may last longer, for as long as a call runs.
    fn close(&self) {}

    /// The conversation in its archive.
    fn conversation(&self) -> &ConversationId;

    /// The archive that it is in, if that is what a backup file holds, with the
    /// files. Otherwise it is in that of the account.
    fn backup(&self) -> Option<&Arc<dyn Archive>> {
        None
    }

    // What is in a backup file stays as it is.

    /// Keeps the draft with [`draft::write`].
    async fn save_draft(&self, draft: Option<Draft>) -> Result<(), UsirError> {
        let _ = draft;
        Err(not_here())
    }

    async fn mark_read(&self, message_id: String) -> Result<(), UsirError> {
        let _ = message_id;
        Err(not_here())
    }

    async fn send(&self, message: NewMessage) -> Result<String, UsirError> {
        self.post(message.content.into(), message.reply_to).await
    }

    /// Sends `what`, as an answer to the message `reply_to` if there is one.
    /// Gives the ID of the new message.
    async fn post(&self, what: ToSend, reply_to: Option<String>) -> Result<String, UsirError> {
        let _ = (what, reply_to);
        Err(not_here())
    }

    async fn send_now(&self, message_id: String) -> Result<(), UsirError> {
        let _ = message_id;
        Err(not_here())
    }

    async fn recall(&self, message_id: String) -> Result<(), UsirError> {
        let _ = message_id;
        Err(not_here())
    }

    async fn set_muted(&self, muted: bool) -> Result<(), UsirError> {
        let _ = muted;
        Err(not_here())
    }

    async fn file_route(&self) -> Result<FileRoute, UsirError> {
        Err(not_here())
    }

    // Only in channels.

    async fn delete(&self, message_id: String) -> Result<(), UsirError> {
        let _ = message_id;
        Err(not_here())
    }

    async fn deletion(&self, message_id: String) -> Result<Option<MessageDeletion>, UsirError> {
        let _ = message_id;
        Ok(None)
    }

    async fn set_mention_alerts(&self, enabled: bool) -> Result<(), UsirError> {
        let _ = enabled;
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
    UsirError::unsupported("this conversation does not have that")
}

#[cfg(test)]
mod tests;
