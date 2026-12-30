// SPDX-License-Identifier: AGPL-3.0-only

//! Sends what a message says to another conversation.

use std::sync::Arc;

use usir_types::UsirError;

use super::content::{Forwarded, to_forward};
use super::files::{Chosen, Files, ToSend};
use super::{Backend, Channel, Chat};
use crate::api::conversation::ForwardTarget;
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
    let says = to_forward(&from.message(message_id).await?)?;
    let to: Box<dyn Backend> = match to {
        ForwardTarget::Channel { community_id, key } => {
            Box::new(Channel::find(core.clone(), communities::named(&community_id)?, key).await?)
        }
        ForwardTarget::Chat { chat_id } => Box::new(Chat::find(core.clone(), chat_id).await?),
    };
    let what = match says {
        Forwarded::Text(text) => {
            let mentions = Vec::new();
            ToSend::Text { text, mentions }
        }
        Forwarded::File(what) => {
            let files = Files {
                core,
                conversation: from.conversation(),
                origin: from.origin(),
            };
            ToSend::File(Chosen::sent_on(files.here(message_id.to_owned()).await?, what))
        }
    };
    to.post(what, None).await.map(drop)
}
