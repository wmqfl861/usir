// SPDX-License-Identifier: AGPL-3.0-only

//! [`ChatsApi`]: The list of private chats; starting, accepting and declining chat requests; blocking; and per chat the "never through the server" and "hide IP" settings.
//!
//! Defined and implemented by WP5, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::api::conversation::Conversation;
use crate::core::Core;

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct ChatsApi {
    core: Arc<Core>,
}

impl ChatsApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// The conversation of a private chat.
    pub async fn open_conversation(&self, chat_id: String) -> Result<Conversation, UsirError> {
        let _ = (chat_id, &self.core);
        Err(UsirError::unsupported("private chats are not implemented yet"))
    }
}
