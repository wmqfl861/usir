// SPDX-License-Identifier: AGPL-3.0-only

//! [`Conversation`]: The conversation object that private chats and channels share: messages by window, sending text, images, voice and files, quoting, recalling, forwarding, retrying, muting, attachments with download progress; for private chats also the delivery state and the security states.
//!
//! Defined and implemented by WP3 做通用部分和频道，WP5 做私聊, which adds the functions with their
//! mock in `app/lib/core_api/mock/`. Opened with
//! [`crate::api::chats::ChatsApi::open_conversation`], and for channels from
//! [`crate::api::community::Community`].

use std::sync::Arc;

use flutter_rust_bridge::frb;

use crate::core::Core;

/// See the module documentation.
#[frb(opaque)]
pub struct Conversation {
    #[allow(dead_code, reason = "used once the defining work package adds functions")]
    core: Arc<Core>,
}
