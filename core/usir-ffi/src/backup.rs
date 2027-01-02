// SPDX-License-Identifier: AGPL-3.0-only

//! Between C1 and the backup files of `usir-core`.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::future::BoxFuture;
use usir_community::KeptCommunities;
use usir_core::backup_files::{Progress, Stage};
use usir_core::online::{self, ContactsListed};
use usir_dm::view;
use usir_security::backup::body::Front;
use usir_security::backup::export::Exported;
use usir_security::backup::file::NewFileError;
use usir_security::backup::import::Imported;
use usir_security::backup::origin::Origin;
use usir_security::password::Password;
use usir_types::archive::{Archive, ConversationKind, ConversationRecord, Window};
use usir_types::{CommunityRef, ConversationId, DeviceId, RoomId, Timestamp, UserId, UsirError};
use zeroize::Zeroizing;

use crate::api::backup::{
    ArchivedConversation, ArchivedKind, BackupOrigin, ContactsReport, ContactsWords, MissingParts, TransferReport,
};
use crate::api::task::{TaskHandle, TaskProgress};
use crate::core::Core;
use crate::task::{TaskReporter, cancelled_error};

pub(crate) mod migration;

/// What a task gives once it has ended well.
pub(crate) type Given<T> = Arc<Mutex<Option<T>>>;

pub(crate) fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Does `work` as a task. It goes on until it has ended, whether or not the
/// app keeps the task, so it must not keep the core library.
pub(crate) fn run<T: Send + 'static>(
    core: &Core,
    work: impl for<'a> FnOnce(&'a TaskReporter) -> BoxFuture<'a, Result<T, UsirError>> + Send + 'static,
) -> (TaskHandle, Given<T>) {
    let (task, reporter) = TaskHandle::start();
    let given = Given::default();
    let result = Arc::clone(&given);
    core.runtime.spawn(async move {
        let outcome = work(&reporter).await;
        reporter.finish(outcome.map(|gives| *lock(&result) = Some(gives)));
    });
    (task, given)
}

/// Tells the app how far a task is, and stops it once the app wants that.
/// Nothing else stops it: when it ends, the file that it had begun is gone.
pub(crate) fn steps<P: Into<TaskProgress>>(
    reporter: &TaskReporter,
) -> impl Fn(P) -> Result<(), UsirError> + Send + use<P> {
    let task = reporter.task();
    move |progress| {
        if task.is_cancelled() {
            return Err(cancelled_error());
        }
        task.progress(progress.into());
        Ok(())
    }
}

impl From<Progress> for TaskProgress {
    fn from(progress: Progress) -> Self {
        let Progress { stage, done, total } = progress;
        let stage = match stage {
            Stage::Check => "check",
            Stage::Keys => "keys",
            Stage::Messages => "messages",
            Stage::Files => "files",
        };
        Self {
            done,
            total,
            stage: stage.to_owned(),
        }
    }
}

/// How many there are, for the app.
fn count(many: impl TryInto<u32>) -> u32 {
    many.try_into().unwrap_or(u32::MAX)
}

impl From<ContactsWords> for online::ContactsWords {
    fn from(words: ContactsWords) -> Self {
        Self {
            title: words.title,
            contacts: words.contacts,
            communities: words.communities,
        }
    }
}

impl From<ContactsListed> for ContactsReport {
    fn from(listed: ContactsListed) -> Self {
        Self {
            contacts: count(listed.contacts),
            communities: count(listed.communities),
        }
    }
}

impl From<Exported> for TransferReport {
    fn from(exported: Exported) -> Self {
        Self {
            conversations: count(exported.conversations),
            messages: count(exported.messages),
            message_keys: count(exported.room_keys),
            files: count(exported.files),
            left_out: count(exported.left_out),
            needs_update: false,
            unsent: 0,
            no_message_keys: false,
        }
    }
}

/// What a phone has got back from the server: `room_keys` of them, or `None`
/// when the server has none that this phone can open.
pub(crate) fn restored(room_keys: Option<u64>) -> TransferReport {
    TransferReport {
        conversations: 0,
        messages: 0,
        message_keys: count(room_keys.unwrap_or(0)),
        files: 0,
        left_out: 0,
        needs_update: false,
        unsent: 0,
        no_message_keys: room_keys.is_none(),
    }
}

impl From<Imported> for TransferReport {
    fn from(imported: Imported) -> Self {
        Self {
            conversations: count(imported.conversations),
            messages: count(imported.messages),
            message_keys: count(imported.room_keys),
            files: count(imported.files),
            left_out: count(imported.left_out),
            needs_update: imported.needs_update,
            unsent: count(imported.unsent),
            no_message_keys: false,
        }
    }
}

impl From<Imported> for MissingParts {
    fn from(imported: Imported) -> Self {
        Self {
            damaged: imported.damaged,
            left_out: count(imported.left_out),
            needs_update: imported.needs_update,
        }
    }
}

/// The password that the user typed for a new file. Fails with
/// `USIR_SECURITY_PASSWORD_WEAK` when it will not do.
pub(crate) fn new_password(typed: String) -> Result<Password, UsirError> {
    let password = Password::new(&Zeroizing::new(typed));
    match password.weakness() {
        Some(weakness) => Err(NewFileError::WeakPassword(weakness).into()),
        None => Ok(password),
    }
}

/// Who wrote the file that begins with `front`, and the login that says so.
/// `None` when nobody can tell now: nobody is logged in, or the server that
/// would know does not answer. The user can read their messages all the same,
/// also when their server is gone for good.
pub(crate) async fn origin(core: &Core, front: &Front) -> Option<(DeviceId, Origin)> {
    core.online.backup_origin(front).await.ok()
}

impl From<Origin> for BackupOrigin {
    fn from(origin: Origin) -> Self {
        match origin {
            Origin::Own => Self::Own,
            Origin::BeforeRotation => Self::BeforeKeyReplacement,
            Origin::Unknown => Self::Unknown,
        }
    }
}

/// A channel, as the communities in a file have it.
pub(crate) struct ArchivedChannel {
    pub(crate) community: CommunityRef,
    pub(crate) key: String,
    pub(crate) room: RoomId,
    name: String,
    community_name: String,
}

/// The channels of the communities that `archive` has, which is of `user`.
pub(crate) async fn channels(
    archive: &dyn Archive,
    user: &UserId,
    now: Timestamp,
) -> Result<HashMap<ConversationId, ArchivedChannel>, UsirError> {
    let kept = KeptCommunities::read(archive, user.clone()).await?;
    let mut channels = HashMap::new();
    for view in kept.communities(now) {
        for channel in view.channels {
            let Some(room) = channel.room else {
                continue;
            };
            let id = ConversationId::of_channel(&room);
            let known = ArchivedChannel {
                community: view.community.clone(),
                key: channel.key,
                room,
                name: channel.name,
                community_name: view.name.clone(),
            };
            channels.insert(id, known);
        }
    }
    Ok(channels)
}

/// What the app calls the conversation of `record`: a direct chat by its peer,
/// and a channel by its own name and that of its community. `channels` are the
/// [`channels`] of `archive`.
pub(crate) async fn names(
    archive: &dyn Archive,
    channels: &HashMap<ConversationId, ArchivedChannel>,
    record: &ConversationRecord,
) -> Result<(Option<String>, Option<String>), UsirError> {
    Ok(match record.kind {
        ConversationKind::Direct => {
            let chat = view::read_chat(archive, &record.id).await?;
            (chat.as_ref().and_then(view::ChatView::peer_name).cloned(), None)
        }
        ConversationKind::Channel => {
            let channel = channels.get(&record.id);
            let names = channel.map(|channel| (channel.name.clone(), channel.community_name.clone()));
            names.unzip()
        }
    })
}

/// The conversations that `archive` has, which is of `user`: the one with the
/// latest message first. Whatever else somebody wrote into it, all of them are
/// there, except for channels without a message: the account was in them, and
/// there is nothing to read.
pub(crate) async fn conversations(
    archive: &dyn Archive,
    user: &UserId,
    now: Timestamp,
) -> Result<Vec<ArchivedConversation>, UsirError> {
    let channels = channels(archive, user, now).await?;
    let mut conversations = Vec::new();
    for record in archive.conversations().await? {
        // Where messages are missing there is one that stands for them, never
        // two in a row.
        let latest = archive.messages(&record.id, Window::Latest { limit: 2 }).await?;
        let last = latest.iter().rfind(|message| message.marks().gap.is_none());
        if record.kind == ConversationKind::Channel && last.is_none() && latest.len() < 2 {
            continue;
        }
        let (name, community_name) = names(archive, &channels, &record).await?;
        conversations.push(ArchivedConversation {
            conversation_id: record.id.into_string(),
            kind: match record.kind {
                ConversationKind::Direct => ArchivedKind::Chat,
                ConversationKind::Channel => ArchivedKind::Channel,
            },
            name,
            community_name,
            last_activity_at_ms: last.map(|message| message.timestamp.as_millis()),
        });
    }
    conversations.sort_by_key(|conversation| Reverse(conversation.last_activity_at_ms));
    Ok(conversations)
}

#[cfg(test)]
pub(crate) mod tests;
