// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures, voice messages and files in a backup file that the user
//! reads. They stay in it: with all the pictures of somebody it can be larger
//! than what is free on the phone. Each is read from there when it is to be
//! seen (contracts/formats/backup.md, "只读存档").

use std::collections::BTreeMap;
use std::fs::File;
use std::os::unix::fs::FileExt as _;
use std::sync::Arc;
use std::{io, mem};

use async_trait::async_trait;
use futures::future::try_join_all;
use futures::stream::BoxStream;
use serde_json::Value;
use usir_security::backup::body::index::{FileIndex, Indexed, IndexedFile, Indexing};
use usir_security::backup::file::{ReadAt, is_damage};
use usir_security::backup::files::FileItem;
use usir_store::SqlArchive;
use usir_types::archive::{
    ArchiveChange, ArchiveRow, ConversationRecord, FileOwner, FileReader, FileRecord, FileRole, FileSpace,
    MessageRecord, Mutation, Window, codes,
};
use usir_types::{Archive, ConversationId, ErrorKind, EventId, FileId, MessageId, Result, UsirError};

use super::{BackupFile, Failure, on_disk};

/// How many items of a backup are passed before somebody hears of it.
const ITEMS: usize = 256;

/// How many files are looked up at a time, with their messages.
const FILES: usize = 100;

/// A backup file that stays open. So it can be read for as long as somebody
/// has this, also after the app has deleted its copy of what the user picked.
pub(super) struct Opened(File);

impl ReadAt for Opened {
    fn read_exact_at(&self, buffer: &mut [u8], at: u64) -> io::Result<()> {
        self.0.read_exact_at(buffer, at)
    }
}

impl BackupFile {
    /// Finds the files of messages in it. `step` hears up to which byte it has
    /// come, and stops it with an error.
    pub(super) async fn find_files(&self, step: impl Fn(u64) -> Result<()>) -> Result<Indexed<Opened>> {
        let (path, unlocked) = (self.path.clone(), Arc::clone(&self.unlocked));
        let begin = move || {
            let file = File::open(path)?;
            let size = file.metadata()?.len();
            Ok(Indexing::new(unlocked.body(Opened(file), size)))
        };
        let mut indexing = on_disk("open a backup file", begin).await?;
        loop {
            let goes_on;
            let go_on = move || {
                for _ in 0..ITEMS {
                    if !indexing.step()? {
                        return Ok((indexing, false));
                    }
                }
                Ok((indexing, true))
            };
            (indexing, goes_on) = on_disk("look for files in a backup file", go_on).await?;
            step(indexing.done())?;
            if !goes_on {
                return Ok(indexing.finish());
            }
        }
    }
}

/// The archive that the messages of a backup file were read into, with their
/// files, which are read from the backup file itself. Nothing of it changes.
pub(super) struct WithFiles {
    archive: Arc<SqlArchive>,
    index: Arc<FileIndex<Opened>>,
}

impl WithFiles {
    pub(super) fn new(archive: Arc<SqlArchive>, index: FileIndex<Opened>) -> Self {
        Self {
            archive,
            index: Arc::new(index),
        }
    }

    /// The files of a message that an import would take: a small one and
    /// another one, each the first that the message may have.
    fn files_of_message(&self, message: &MessageRecord) -> Vec<IndexedFile> {
        let mut files = self.index.files_of(&message.conversation, &message.id);
        let mut has_one = [false; 2];
        files.retain(|file| {
            let is_small = usize::from(file.role == FileRole::Small);
            file.may_go_to(message) && !mem::replace(&mut has_one[is_small], true)
        });
        files
    }

    /// The files of a message that the archive has.
    async fn files_here(&self, conversation: &ConversationId, id: &MessageId) -> Result<Vec<IndexedFile>> {
        if self.index.files_of(conversation, id).is_empty() {
            return Ok(Vec::new());
        }
        let message = self.archive.message(conversation, id).await?;
        Ok(message.map_or_else(Vec::new, |message| self.files_of_message(&message)))
    }

    /// Whether `file` is one of them, which is of the message that `item` says.
    async fn is_here(&self, file: IndexedFile, item: &FileItem) -> Result<bool> {
        let (conversation, id) = (&item.conversation, &item.message);
        // Before the message is read: it can be long, with many that it does
        // not get.
        Ok(self.index.files_of(conversation, id).contains(&file)
            && self.files_here(conversation, id).await?.contains(&file))
    }
}

fn record_of(conversation: &ConversationId, message: &MessageId, file: IndexedFile) -> FileRecord {
    FileRecord {
        id: FileId::new(format!("{:07}", file.number)),
        owner: FileOwner::Message {
            conversation: conversation.clone(),
            id: message.clone(),
            role: file.role,
        },
        size: Some(file.size),
        notes: BTreeMap::new(),
    }
}

/// The number of the file that [`record_of`] calls so.
fn number_of(id: &FileId) -> Option<u32> {
    id.as_str().parse().ok()
}

#[async_trait]
impl Archive for WithFiles {
    async fn commit(&self, _: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        Err(UsirError::unsupported("a backup file stays as it is"))
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>> {
        self.archive.conversation(id).await
    }

    async fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        self.archive.conversations().await
    }

    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>> {
        self.archive.message(conversation, id).await
    }

    async fn message_of_event(&self, conversation: &ConversationId, event: &EventId) -> Result<Option<MessageRecord>> {
        self.archive.message_of_event(conversation, event).await
    }

    async fn messages_stamped(&self, conversation: &ConversationId, stamp: &str) -> Result<Vec<MessageRecord>> {
        self.archive.messages_stamped(conversation, stamp).await
    }

    async fn messages(&self, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>> {
        self.archive.messages(conversation, window).await
    }

    async fn unread(&self, conversation: &ConversationId) -> Result<u32> {
        self.archive.unread(conversation).await
    }

    async fn total_unread(&self) -> Result<u64> {
        self.archive.total_unread().await
    }

    async fn setting(&self, key: &str) -> Result<Option<Value>> {
        self.archive.setting(key).await
    }

    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>> {
        self.archive.record(module, key).await
    }

    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>> {
        self.archive.records(module, prefix).await
    }

    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        self.archive.changes()
    }

    async fn export(&self, after: Option<&ArchiveRow>, limit: usize) -> Result<Vec<ArchiveRow>> {
        self.archive.export(after, limit).await
    }

    async fn open_file(&self, id: &FileId) -> Result<Arc<dyn FileReader>> {
        let file = number_of(id).and_then(|number| self.index.file(number));
        let file = file.ok_or_else(|| UsirError::not_found("no such file in the backup"))?;
        Ok(Arc::new(InBackup {
            index: Arc::clone(&self.index),
            file,
        }))
    }

    async fn files_of(&self, conversation: &ConversationId, messages: &[MessageId]) -> Result<Vec<FileRecord>> {
        let mut found = Vec::new();
        for message in messages {
            let files = self.files_here(conversation, message).await?;
            found.extend(files.into_iter().map(|file| record_of(conversation, message, file)));
        }
        Ok(found)
    }

    async fn message_files(&self, after: Option<&FileId>, limit: usize) -> Result<Vec<FileRecord>> {
        let mut next = after.map_or(0, |after| number_of(after).unwrap_or(u32::MAX).saturating_add(1));
        loop {
            let index = Arc::clone(&self.index);
            let describe = move || Ok(index.descriptions(next, limit.min(FILES))?);
            let described = on_disk("read about files in a backup file", describe).await?;
            let Some((last, _)) = described.last() else {
                return Ok(Vec::new());
            };
            next = last.number + 1;
            let found = described.iter().map(|(file, item)| async move {
                let is_here = self.is_here(*file, item).await?;
                Ok::<_, UsirError>(is_here.then(|| record_of(&item.conversation, &item.message, *file)))
            });
            let found: Vec<_> = try_join_all(found).await?.into_iter().flatten().collect();
            if !found.is_empty() {
                return Ok(found);
            }
        }
    }

    /// That of all files in the backup, also of those whose message is not here
    /// or may not have them, which are none in a backup that an app wrote.
    async fn file_space(&self) -> Result<Vec<FileSpace>> {
        let index = Arc::clone(&self.index);
        let sum = move || {
            let (mut spaces, mut next) = (BTreeMap::new(), 0);
            loop {
                let described = index.descriptions(next, FILES)?;
                let Some((last, _)) = described.last() else {
                    break;
                };
                next = last.number + 1;
                for (file, item) in described {
                    let (files, bytes) = spaces.entry((item.conversation, item.role)).or_insert((0, 0));
                    *files += 1;
                    *bytes += file.size;
                }
            }
            let spaces = spaces.into_iter();
            let spaces = spaces.map(|((conversation, role), (files, bytes))| FileSpace {
                conversation,
                role,
                files,
                bytes,
                begun_bytes: 0,
            });
            Ok(spaces.collect())
        };
        on_disk("read about files in a backup file", sum).await
    }
}

/// A file of a message in a backup file.
struct InBackup {
    index: Arc<FileIndex<Opened>>,
    file: IndexedFile,
}

#[async_trait]
impl FileReader for InBackup {
    fn size(&self) -> u64 {
        self.file.size
    }

    async fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>> {
        let (index, file) = (Arc::clone(&self.index), self.file);
        let read = move || {
            index.read(file, offset, len).map_err(|error| {
                if is_damage(&error) {
                    let damaged = "a file in a backup file that is not what was written there";
                    UsirError::new(ErrorKind::Internal, codes::FILE_DAMAGED, damaged).into()
                } else {
                    Failure::from(error)
                }
            })
        };
        on_disk("read a file in a backup file", read).await
    }
}

#[cfg(test)]
mod tests;
