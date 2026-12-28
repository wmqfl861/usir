// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages: where the one of each message is, and what the app
//! gets of them. [`Media`] brings them. Those in a backup file that the user
//! reads are there or not.

use std::fs;
use std::future::ready;
use std::path::PathBuf;
use std::sync::Arc;

use futures::stream::{BoxStream, empty, once, pending};
use futures::{FutureExt, StreamExt};
use serde_json::{Map, Value};
use tokio::sync::watch;
use tokio::task::spawn_blocking;
use usir_core::files::export;
use usir_core::online::{Connection, Modules, Present};
use usir_media::content::{self as said, MAX_SHOWN_BYTES};
use usir_media::picture::Picture;
use usir_media::{Media, NewFile, Progress, State, TakenIn, here};
use usir_types::archive::{Archive, FileRecord, MessageRecord, Mutation};
use usir_types::{ConversationId, MessageId, UsirError};

use super::content::{content, file_of};
use crate::api::conversation::{AttachmentState, Mention, MessageContent, NewContent};
use crate::api::task::TaskProgress;
use crate::core::Core;

/// What the progress of a file is at that comes to this phone.
const DOWNLOAD: &str = "download";
const UPLOAD: &str = "upload";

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

    /// The file of `message` in the archive. If it is not on this phone, it
    /// comes first.
    pub(super) async fn here(&self, message: String) -> Result<FileRecord, UsirError> {
        let archive = self.archive().await?;
        let (conversation, id) = self.of(message.clone());
        if let Some(file) = here::file(&*archive, &conversation, &id).await? {
            return Ok(file);
        }
        self.download(message.clone()).await?;
        // This ends when it is here, and when it does not come.
        self.progress(message).for_each(|_| ready(())).await;
        if let Some(file) = here::file(&*archive, &conversation, &id).await? {
            return Ok(file);
        }
        let state = |modules: Modules| async move { Ok(modules.media.state(&conversation, &id)) };
        match self.core.online.with(state).await? {
            Some(State::Failed(error)) => Err(error),
            _ => Err(not_here()),
        }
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
        let Progress { done, total, leaves } = progress;
        let stage = if leaves { UPLOAD } else { DOWNLOAD };
        Self {
            done,
            total,
            stage: stage.to_owned(),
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

/// What the user sends.
#[derive(Debug, PartialEq)]
pub(crate) enum ToSend {
    Text { text: String, mentions: Vec<Mention> },
    File(Chosen),
}

impl From<NewContent> for ToSend {
    fn from(content: NewContent) -> Self {
        let (path, what) = match content {
            NewContent::Text { text, mentions } => return Self::Text { text, mentions },
            NewContent::Image { path, original, name } => (path, NewFile::Image { original, name }),
            NewContent::Voice {
                path,
                duration_ms,
                waveform,
            } => (path, NewFile::Voice { duration_ms, waveform }),
            NewContent::File { path, name } => (path, NewFile::Other { name }),
        };
        Self::File(Chosen {
            from: Source::Copy(path.into()),
            what,
        })
    }
}

/// A file that the user sends.
#[derive(Debug, PartialEq)]
pub(crate) struct Chosen {
    from: Source,
    what: NewFile,
}

#[derive(Debug, PartialEq)]
enum Source {
    /// A copy, which the app has made for that.
    Copy(PathBuf),
    /// Another message, which keeps it.
    Message(FileRecord),
}

impl Chosen {
    /// The `file` of a message, which the user sends on as `what`.
    pub(super) fn sent_on(file: FileRecord, what: NewFile) -> Self {
        let from = Source::Message(file);
        Self { from, what }
    }

    /// Puts it into the archive.
    pub(super) async fn take_in(self, media: &Media) -> Result<Attached, UsirError> {
        let Self { from, what } = self;
        let (taken, copy) = match from {
            Source::Copy(copy) => (media.take_in(&copy, what).await?, Some(copy)),
            Source::Message(file) => (media.take_again(&file, what).await?, None),
        };
        Ok(Attached { copy, taken })
    }
}

/// The same once it is in the archive, where it belongs to nobody yet.
pub(super) struct Attached {
    copy: Option<PathBuf>,
    taken: TakenIn,
}

impl Attached {
    /// What the message says about it.
    pub(super) fn says(&self) -> Map<String, Value> {
        self.taken.content.as_object().cloned().unwrap_or_default()
    }

    /// Gives it to the new message `id`, in the same commit.
    pub(super) fn belongs_to(&self, conversation: &ConversationId, id: &MessageId) -> Vec<Mutation> {
        [self.taken.belong_to(conversation, id), self.taken.to_upload()].concat()
    }

    /// Clears away what nobody needs any more when the message is `sent`: the
    /// copy of the app, or else what is in the archive.
    pub(super) async fn settle<T>(self, archive: &dyn Archive, sent: Result<T, UsirError>) -> Result<T, UsirError> {
        let Self { copy, taken } = self;
        // When that fails, the app clears its cache, and the archive what
        // belongs to nobody, when they are opened next.
        match copy {
            _ if sent.is_err() => drop(archive.commit(taken.throw_away()).await),
            Some(copy) => drop(spawn_blocking(move || fs::remove_file(copy)).await),
            None => {}
        }
        sent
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
    let (mut messages, mut files) = (Vec::new(), Vec::new());
    for (record, content) in shown {
        let Some(file) = file_of(content) else {
            continue;
        };
        // Before the look into the archive, which has a file before that is
        // not coming any more.
        let state = media.and_then(|media| media.state(conversation, &record.id));
        // One that leaves is here as well, which goes without saying.
        let is_leaving = state == Some(State::Leaving);
        file.state = match state {
            Some(State::Coming | State::Leaving) => AttachmentState::Transferring,
            // Its server has deleted the file along with the message.
            _ if record.marks().deleted_by_operator => AttachmentState::Gone,
            Some(State::Failed(error)) => AttachmentState::Failed { error },
            Some(State::Gone) => AttachmentState::Gone,
            None if said::file_of(&record.content).is_some() => AttachmentState::Remote,
            None => AttachmentState::Gone,
        };
        if !is_leaving {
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
