// SPDX-License-Identifier: AGPL-3.0-only

//! [`Media`] as the direct chats know it.

use async_trait::async_trait;
use serde_json::Value;
use usir_types::archive::Mutation;
use usir_types::error::codes::CANCELLED;
use usir_types::media::{Downloads, MediaUse, Uploads};
use usir_types::{ConversationId, ErrorKind, EventId, MessageId, Result, RoomId, UsirError};

use crate::expected::{State, Which};
use crate::here;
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

    fn went(&self, conversation: &ConversationId, message: &MessageId) -> u64 {
        self.moved(conversation, message, true)
    }
}

#[async_trait]
impl Downloads for Media {
    async fn download(&self, conversation: &ConversationId, message: &MessageId) -> Result<()> {
        let content = self.content(conversation, message).await?;
        self.fetch(conversation, message).await?;
        let which = Which::of(conversation, message, false);
        match self.outcome(&which, &content).await {
            Some(state) if state.is_final() => Err(UsirError::not_found("no server has the file as it was sent")),
            Some(State::Failed(error)) => Err(error),
            _ if here::file(&*self.parts.archive, conversation, message).await?.is_some() => Ok(()),
            _ => Err(UsirError::new(
                ErrorKind::Cancelled,
                CANCELLED,
                "the file is not wanted any more",
            )),
        }
    }

    fn came(&self, conversation: &ConversationId, message: &MessageId) -> u64 {
        self.moved(conversation, message, false)
    }

    fn cancel(&self, conversation: &ConversationId, message: &MessageId) {
        Self::cancel(self, conversation, message);
    }
}
