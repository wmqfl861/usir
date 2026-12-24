// SPDX-License-Identifier: AGPL-3.0-only

//! Sends what a message says to another conversation.

use std::sync::Arc;

use usir_types::UsirError;

use super::content::to_forward;
use super::{Backend, Channel, Chat};
use crate::api::conversation::{ForwardTarget, NewMessage};
use crate::communities;
use crate::core::Core;

/// Sends what the message `message_id` of the conversation `from` says to
/// another one.
pub(crate) async fn forward(
    core: &Arc<Core>,
    from: &dyn Backend,
    message_id: &str,
    to: ForwardTarget,
) -> Result<(), UsirError> {
    let content = to_forward(&from.message(message_id).await?)?;
    let core = core.clone();
    let to: Box<dyn Backend> = match to {
        ForwardTarget::Channel { community_id, key } => {
            Box::new(Channel::open(core, communities::named(&community_id)?, key).await?)
        }
        ForwardTarget::Chat { chat_id } => Box::new(Chat::find(core, chat_id).await?),
    };
    let message = NewMessage {
        content,
        reply_to: None,
    };
    to.send(message).await.map(drop)
}
