// SPDX-License-Identifier: AGPL-3.0-only

//! [`Media`] as the direct chats know it.

use async_trait::async_trait;
use serde_json::Value;
use usir_types::archive::Mutation;
use usir_types::media::{MediaUse, Uploads};
use usir_types::{ConversationId, EventId, MessageId, Result, RoomId};

use crate::media::Media;

/// Nothing goes out in a direct chat that is not encrypted.
const IS_ENCRYPTED: bool = true;

#[async_trait]
impl Uploads for Media {
    async fn upload(&self, conversation: &ConversationId, message: &MessageId) -> Result<Value> {
        Self::upload(self, conversation, message, &MediaUse::DirectChat, IS_ENCRYPTED).await
    }

    async fn uploaded(&self, conversation: &ConversationId, message: &MessageId) -> Result<Option<Value>> {
        Self::uploaded(self, conversation, message, IS_ENCRYPTED).await
    }

    async fn shown(
        &self,
        conversation: &ConversationId,
        message: &MessageId,
        room: &RoomId,
        event: &EventId,
    ) -> Result<Vec<Mutation>> {
        Self::shown(self, conversation, message, room, event).await
    }

    async fn let_go(&self, conversation: &ConversationId, message: &MessageId) -> Result<Vec<Mutation>> {
        Self::let_go(self, conversation, message).await
    }
}
