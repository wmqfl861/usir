// SPDX-License-Identifier: AGPL-3.0-only

//! What takes up space on this phone, and the user who makes room.

use futures::FutureExt as _;
use usir_core::online::{self, ConversationUse, Kept, Present};
use usir_types::archive::{Archive as _, ConversationKind, FileRole};
use usir_types::{ConversationId, UsirError};

use crate::api::settings::{ConversationStorage, StorageUse, StoredKind};
use crate::api::task::{TaskHandle, TaskProgress};
use crate::backup;
use crate::core::Core;

/// See [`crate::api::settings::SettingsApi::storage_use`].
pub(crate) async fn in_use(core: &Core) -> Result<StorageUse, UsirError> {
    let online::StorageUse {
        messages,
        conversations: uses,
        copies,
    } = core.online.storage_use().await?;
    let (user, archive) = match core.online.present().await? {
        Present::Nothing => return Err(UsirError::no_session()),
        Present::Kept(Kept { user_id, archive }) => (user_id, archive),
        Present::AtWork(modules) => (modules.user_id, modules.archive),
    };
    let channels = backup::channels(&*archive, &user, core.clock.now()).await?;
    let mut conversations = Vec::with_capacity(uses.len());
    for ConversationUse {
        conversation,
        pictures,
        files,
    } in uses
    {
        // It may have been deleted meanwhile.
        let Some(record) = archive.conversation(&conversation).await? else {
            continue;
        };
        let (name, community_name) = backup::names(&*archive, &channels, &record).await?;
        conversations.push(ConversationStorage {
            conversation_id: conversation.into_string(),
            kind: match record.kind {
                ConversationKind::Direct => StoredKind::Chat,
                ConversationKind::Channel => StoredKind::Channel,
            },
            name,
            community_name,
            pictures_bytes: bytes(pictures),
            files_bytes: bytes(files),
        });
    }
    Ok(StorageUse {
        messages_bytes: bytes(messages),
        conversations,
        cache_bytes: bytes(copies),
    })
}

/// How many there are, for the app.
fn bytes(many: u64) -> i64 {
    many.try_into().unwrap_or(i64::MAX)
}

/// See [`crate::api::settings::SettingsApi::clear_files`].
pub(crate) fn clear_files(core: &Core, conversations: Vec<String>, pictures: bool, files: bool) -> TaskHandle {
    let conversations: Vec<_> = conversations.into_iter().map(ConversationId::new).collect();
    let roles = [(pictures, FileRole::Picture), (files, FileRole::Document)];
    let roles: Vec<_> = roles.into_iter().filter_map(|(go, role)| go.then_some(role)).collect();
    let room = core.online.making_room();
    let (task, _) = backup::run(core, |reporter| {
        let step = backup::steps(reporter);
        let step = move |done, total| {
            step(TaskProgress {
                done,
                total: Some(total),
                stage: "files".to_owned(),
            })
        };
        async move { room.clear_files(&conversations, &roles, step).await }.boxed()
    });
    task
}

#[cfg(test)]
mod tests;
