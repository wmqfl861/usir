// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages: where the one of each message is, and what the app
//! gets of them. [`Media`] brings them. Those in a backup file that the user
//! reads are there or not.

use std::future::ready;
use std::path::PathBuf;
use std::sync::Arc;

use futures::stream::{BoxStream, empty, once, pending};
use futures::{FutureExt, StreamExt};
use tokio::sync::watch;
use usir_core::files::export;
use usir_core::online::{Connection, Modules, Present};
use usir_media::content::{self as said, MAX_SHOWN_BYTES};
use usir_media::picture::Picture;
use usir_media::{Media, Progress, State, here};
use usir_types::archive::{Archive, FileRecord, MessageRecord};
use usir_types::{ConversationId, MessageId, UsirError};

use super::content::{content, file_of};
use crate::api::conversation::{AttachmentState, MessageContent};
use crate::api::task::TaskProgress;
use crate::core::Core;

/// What the progress of a file is at that comes to this phone.
const DOWNLOAD: &str = "download";

/// The files of a conversation. What each of these does says
/// [`Conversation`].
///
/// [`Conversation`]: crate::api::conversation::Conversation
pub(crate) struct Files<'a> {
    pub(crate) core: &'a Core,
    pub(crate) conversation: &'a ConversationId,
    /// The archive of a backup file, if the conversation is in one: what is not
    /// there comes from nowhere. Otherwise it is in that of the account.
    pub(crate) backup: Option<&'a Arc<dyn Archive>>,
}

impl Files<'_> {
    pub(crate) async fn thumbnail(&self, message: String) -> Result<Vec<u8>, UsirError> {
        let (conversation, message) = self.of(message);
        if let Some(backup) = self.backup {
            let small = here::small(&**backup, &conversation, &message).await?;
            return small.ok_or_else(not_here);
        }
        let account = self.core.account.states();
        let connection = self.core.online.connection();
        let mut answers = self.core.online.follow(move |present| {
            let (conversation, message) = (conversation.clone(), message.clone());
            let connection = connection.clone();
            let is_logged_in = account.borrow().login.is_some();
            let answer = async move {
                let archive = match present {
                    Present::AtWork(Modules { media, .. }) => {
                        return Some(small(&media, connection, &conversation, &message).await);
                    }
                    Present::Kept(kept) => kept.archive,
                    Present::Nothing => return Some(Err(UsirError::no_session())),
                };
                match here::small(&*archive, &conversation, &message).await {
                    // Everything only rests: it comes once that is over.
                    Ok(None) if is_logged_in => None,
                    small => Some(small.and_then(|small| small.ok_or_else(UsirError::no_session))),
                }
            };
            answer.into_stream().filter_map(ready)
        });
        answers.next().await.unwrap_or_else(|| Err(closes()))
    }

    pub(crate) async fn media(&self, message: String) -> Result<Vec<u8>, UsirError> {
        let (conversation, message) = self.of(message);
        let archive = self.archive().await?;
        let record = archive.message(&conversation, &message).await?;
        let is_picture = match content(&record.ok_or_else(not_here)?) {
            MessageContent::Image { .. } => true,
            MessageContent::Voice { .. } => false,
            MessageContent::Recalled { .. } => return Err(not_here()),
            _ => return Err(UsirError::invalid_input("neither an image nor a voice message")),
        };
        let file = kept(&*archive, &conversation, &message).await?;
        let bytes = here::read(&*archive, &file, MAX_SHOWN_BYTES).await?;
        // The app unpacks all of it, whatever the message says about it.
        if is_picture && !Picture::of(&bytes).is_some_and(|picture| picture.is_bearable()) {
            return Err(UsirError::invalid_input("no image that can be shown"));
        }
        Ok(bytes)
    }

    pub(crate) async fn download(&self, message: String) -> Result<(), UsirError> {
        let (conversation, message) = self.of(message);
        if let Some(backup) = self.backup {
            return kept(&**backup, &conversation, &message).await.map(drop);
        }
        let brings = |modules: Modules| async move { modules.media.fetch(&conversation, &message).await };
        self.core.online.with(brings).await
    }

    pub(crate) async fn cancel(&self, message: String) -> Result<(), UsirError> {
        if self.backup.is_some() {
            return Ok(());
        }
        let (conversation, message) = self.of(message);
        let stops = |modules: Modules| async move {
            modules.media.cancel(&conversation, &message);
            Ok(())
        };
        self.core.online.with(stops).await
    }

    pub(crate) fn progress(&self, message: String) -> BoxStream<'static, TaskProgress> {
        if self.backup.is_some() {
            return empty().boxed();
        }
        let (conversation, message) = self.of(message);
        let account = self.core.account.states();
        let progress = self.core.online.follow(move |present| match present {
            Present::AtWork(Modules { media, .. }) => {
                let progress = media.progress(&conversation, &message);
                // `None` ends it.
                progress.map(Some).chain(once(ready(None))).boxed()
            }
            // Everything only rests, and so does the file.
            Present::Kept(_) if account.borrow().login.is_some() => pending().boxed(),
            Present::Kept(_) | Present::Nothing => once(ready(None)).boxed(),
        });
        let progress = progress.take_while(|progress| ready(progress.is_some()));
        progress.filter_map(|progress| ready(progress.map(Into::into))).boxed()
    }

    pub(crate) async fn export(&self, message: String, path: String) -> Result<(), UsirError> {
        let (conversation, message) = self.of(message);
        let archive = self.archive().await?;
        let file = kept(&*archive, &conversation, &message).await?;
        export(&*archive, &file, PathBuf::from(path)).await
    }

    fn of(&self, message: String) -> (ConversationId, MessageId) {
        (self.conversation.clone(), MessageId::new(message))
    }

    async fn archive(&self) -> Result<Arc<dyn Archive>, UsirError> {
        if let Some(backup) = self.backup {
            return Ok(Arc::clone(backup));
        }
        let present = self.core.online.present().await?;
        Ok(present.archive().cloned().ok_or_else(not_here)?)
    }
}

impl From<Progress> for TaskProgress {
    fn from(progress: Progress) -> Self {
        let Progress { done, total } = progress;
        Self {
            done,
            total,
            stage: DOWNLOAD.to_owned(),
        }
    }
}

/// The small version of an image. When the server cannot be reached this waits
/// until it can: the app says so, and nobody can do anything about the image
/// until then.
async fn small(
    media: &Media,
    mut connection: watch::Receiver<Connection>,
    conversation: &ConversationId,
    message: &MessageId,
) -> Result<Vec<u8>, UsirError> {
    let is_there = |connection: &Connection| *connection == Connection::Connected;
    loop {
        match media.small(conversation, message).await {
            Err(error) if error.is_retryable() && !is_there(&connection.borrow()) => {
                connection.wait_for(is_there).await.map_err(|_| closes())?;
            }
            answer => return answer,
        }
    }
}

fn closes() -> UsirError {
    UsirError::closed("the app is closing")
}

/// The file of `message`, which is on this phone.
async fn kept(
    archive: &dyn Archive,
    conversation: &ConversationId,
    message: &MessageId,
) -> Result<FileRecord, UsirError> {
    let file = here::file(archive, conversation, message).await?;
    file.ok_or_else(not_here)
}

fn not_here() -> UsirError {
    UsirError::not_found("the attachment is not on this phone")
}

/// Says in what the app shows of messages of `conversation` where the file of
/// each is that has one. `media` is there while something works for the
/// account.
pub(super) async fn locate(
    archive: &dyn Archive,
    media: Option<&Media>,
    conversation: &ConversationId,
    shown: Vec<(&MessageRecord, &mut MessageContent)>,
) -> Result<(), UsirError> {
    let elsewhere = |record: &MessageRecord| match media.and_then(|media| media.state(conversation, &record.id)) {
        Some(State::Coming) => AttachmentState::Transferring,
        Some(State::Failed(error)) => AttachmentState::Failed { error },
        Some(State::Gone) => AttachmentState::Gone,
        None if said::file_of(&record.content).is_some() => AttachmentState::Remote,
        None => AttachmentState::Gone,
    };
    let (mut messages, mut files) = (Vec::new(), Vec::new());
    for (record, content) in shown {
        if let Some(file) = file_of(content) {
            // Before the look into the archive, which has a file before that
            // is not coming any more.
            file.state = elsewhere(record);
            messages.push(record.id.clone());
            files.push(file);
        }
    }
    if messages.is_empty() {
        return Ok(());
    }
    let here = here::those_with_files(archive, conversation, &messages).await?;
    for (message, file) in messages.iter().zip(files) {
        if here.contains(message) {
            file.state = AttachmentState::Local;
        }
    }
    Ok(())
}
