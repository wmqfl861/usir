// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages: where the one of each message is, and what the app
//! gets of them. [`Media`] brings them. Those in a backup file that the user
//! reads are there or not.

use std::fs;
use std::future::ready;
use std::path::PathBuf;
use std::sync::Arc;

use futures::StreamExt;
use futures::stream::{BoxStream, empty, once, pending};
use serde_json::{Map, Value};
use tokio::task::spawn_blocking;
use usir_core::files::export;
use usir_core::online::{Modules, Present};
use usir_media::content::{self as said, MAX_SHOWN_BYTES};
use usir_media::picture::Picture;
use usir_media::{Media, NewFile, Progress, State, TakenIn, here};
use usir_types::archive::{Archive, FileRecord, MessageRecord, Mutation};
use usir_types::{ConversationId, MessageId, UsirError};

use super::chat;
use super::content::{content, file_of};
use crate::api::conversation::{AttachmentState, Mention, MessageContent, NewContent};
use crate::api::task::TaskProgress;
use crate::core::Core;
use crate::pictures::{Small, small};

/// What the progress of a file is at that comes to this phone.
const DOWNLOAD: &str = "download";
const UPLOAD: &str = "upload";

/// Where the files of a conversation come from that are not on this phone.
#[derive(Clone, Copy)]
pub(crate) enum Origin<'a> {
    /// The server: those of a channel.
    Server,
    /// The peer's phone or the server: those of a private chat. The engine
    /// finds out which.
    Engine,
    /// Nowhere: the conversation is in a backup file, which has this archive.
    /// The others are in that of the account.
    Backup(&'a Arc<dyn Archive>),
}

/// The files of a conversation. What each of these does says
/// [`Conversation`].
///
/// [`Conversation`]: crate::api::conversation::Conversation
pub(crate) struct Files<'a> {
    pub(crate) core: &'a Core,
    pub(crate) conversation: &'a ConversationId,
    pub(crate) origin: Origin<'a>,
}

impl Files<'_> {
    pub(crate) async fn thumbnail(&self, message: String) -> Result<Vec<u8>, UsirError> {
        let (conversation, message) = self.of(message);
        let picture = match self.origin {
            Origin::Server => Small::Image(conversation, message),
            Origin::Engine => Small::InChat(conversation, message),
            Origin::Backup(archive) => {
                let small = here::small(&**archive, &conversation, &message).await?;
                return small.ok_or_else(not_here);
            }
        };
        small(self.core, picture).await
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
        let record = archive.message(&conversation, &id).await?.ok_or_else(not_here)?;
        let is_direct = matches!(self.origin, Origin::Engine);
        let error = |modules: Modules| async move {
            Ok(match is_direct {
                true => chat::files::error(&modules, &conversation, &id).await,
                false => match modules.media.state(&record) {
                    Some(State::Failed(error)) => Some(error),
                    _ => None,
                },
            })
        };
        Err(self.core.online.with(error).await?.unwrap_or_else(not_here))
    }

    pub(crate) async fn download(&self, message: String) -> Result<(), UsirError> {
        let (conversation, message) = self.of(message);
        let is_direct = match self.origin {
            Origin::Server => false,
            Origin::Engine => true,
            Origin::Backup(archive) => return kept(&**archive, &conversation, &message).await.map(drop),
        };
        let brings = |Modules { chats, media, .. }: Modules| async move {
            match is_direct {
                true => chats.download(&conversation, &message).await,
                false => media.fetch(&conversation, &message).await,
            }
        };
        self.core.online.with(brings).await
    }

    pub(crate) async fn cancel(&self, message: String) -> Result<(), UsirError> {
        let is_direct = match self.origin {
            Origin::Server => false,
            Origin::Engine => true,
            Origin::Backup(_) => return Ok(()),
        };
        let (conversation, message) = self.of(message);
        let stops = |Modules { chats, media, .. }: Modules| async move {
            if is_direct {
                return chats.cancel_download(&conversation, &message).await;
            }
            media.cancel(&conversation, &message);
            Ok(())
        };
        self.core.online.with(stops).await
    }

    pub(crate) fn progress(&self, message: String) -> BoxStream<'static, TaskProgress> {
        let is_direct = match self.origin {
            Origin::Server => false,
            Origin::Engine => true,
            Origin::Backup(_) => return empty().boxed(),
        };
        let (conversation, message) = self.of(message);
        let (account, clock) = (self.core.account.states(), self.core.clock.clone());
        let progress = self.core.online.follow(move |present| match present {
            Present::AtWork(modules) => {
                let progress = match is_direct {
                    true => chat::files::progress(modules, clock.clone(), &conversation, &message),
                    false => modules.media.progress(&conversation, &message),
                };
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
        if let Origin::Backup(archive) = self.origin {
            return Ok(Arc::clone(archive));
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
        let taken = Arc::new(taken);
        Ok(Attached { copy, taken })
    }
}

/// The same once it is in the archive, where it belongs to nobody yet.
pub(super) struct Attached {
    copy: Option<PathBuf>,
    taken: Arc<TakenIn>,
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

    /// The same for a private chat, whose engine says when it goes to the
    /// server, if it does.
    pub(super) fn belongs_to_chat(
        &self,
    ) -> impl FnOnce(&ConversationId, &MessageId) -> Vec<Mutation> + Send + use<> + 'static {
        let taken = self.taken.clone();
        move |conversation, id| taken.belong_to(conversation, id)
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

/// Where the file of a message is, as far as the archive does not say so.
pub(super) enum Whereabouts {
    /// It leaves this phone. So it is here as well, which goes without saying.
    Leaves,
    /// It is like this, unless it is here.
    UnlessHere(AttachmentState),
}

impl Whereabouts {
    /// How the file of a message in a channel is. `media` is there while
    /// something works for the account.
    pub(super) fn of(media: Option<&Media>, record: &MessageRecord) -> Self {
        let state = media.and_then(|media| media.state(record));
        Self::UnlessHere(match state {
            Some(State::Leaving) => return Self::Leaves,
            Some(State::Coming) => AttachmentState::Transferring,
            // Its server has deleted the file along with the message.
            _ if record.marks().deleted_by_operator => AttachmentState::Gone,
            Some(State::Failed(error)) => AttachmentState::Failed { error },
            Some(State::Gone) => AttachmentState::Gone,
            None if has_place(&record.content) => AttachmentState::Remote,
            None => AttachmentState::Gone,
        })
    }
}

/// Whether a message with this content says where on a server its file is.
pub(super) fn has_place(content: &Value) -> bool {
    said::file_of(content).is_some()
}

/// Says in what the app shows of messages of `conversation` where the file of
/// each is that has one; `whereabouts` says what the archive does not know.
pub(super) async fn locate(
    archive: &dyn Archive,
    conversation: &ConversationId,
    shown: Vec<(&MessageRecord, &mut MessageContent)>,
    whereabouts: impl Fn(&MessageRecord) -> Whereabouts,
) -> Result<(), UsirError> {
    let (mut messages, mut files) = (Vec::new(), Vec::new());
    for (record, content) in shown {
        let Some(file) = file_of(content) else {
            continue;
        };
        // Before the look into the archive, which has a file before that is
        // not coming any more.
        match whereabouts(record) {
            Whereabouts::Leaves => file.state = AttachmentState::Transferring,
            Whereabouts::UnlessHere(state) => {
                file.state = state;
                messages.push(record.id.clone());
                files.push(file);
            }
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
