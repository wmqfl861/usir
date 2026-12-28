// SPDX-License-Identifier: AGPL-3.0-only

//! The files of a [`MemoryArchive`](super::MemoryArchive).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use serde_json::Value;
use usir_types::archive::{
    ArchiveChange, FileOwner, FileReader, FileRecord, FileRole, FileSpace, FileWriter, MessageRecord, codes,
};
use usir_types::{ConversationId, ErrorKind, FileId, MessageId, Result, UsirError};

use super::{Data, Inner, no_conversation};

/// What is left of a file that broke off are whole chunks of this many bytes,
/// as in the SQLCipher archive.
const CHUNK_BYTES: usize = 65_536;

/// The files of an archive, also those that belong to nothing.
#[derive(Clone, Default)]
pub(super) struct Files {
    all: BTreeMap<FileId, File>,
    /// How many have come to belong to something so far.
    came: u64,
}

#[derive(Clone)]
struct File {
    /// Whoever writes or reads the file has it as well.
    content: Content,
    /// `None` as long as it belongs to nothing.
    owner: Option<FileOwner>,
    /// Its place among the files that belong to something.
    place: u64,
    size: Option<u64>,
    notes: BTreeMap<String, Value>,
}

type Content = Arc<Mutex<Vec<u8>>>;

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn no_file() -> UsirError {
    UsirError::not_found("no such file")
}

/// How much of `len` bytes is in whole chunks.
fn in_whole_chunks(len: usize) -> usize {
    len / CHUNK_BYTES * CHUNK_BYTES
}

/// Whether a message has at most one file of these two roles.
fn share_a_place(one: FileRole, other: FileRole) -> bool {
    (one == FileRole::Small) == (other == FileRole::Small)
}

impl File {
    fn record(&self, id: &FileId) -> Option<FileRecord> {
        Some(FileRecord {
            id: id.clone(),
            owner: self.owner.clone()?,
            size: self.size,
            notes: self.notes.clone(),
        })
    }

    /// The conversation, the message and the role, unless it is a copy or
    /// belongs to nothing.
    fn of_message(&self) -> Option<(&ConversationId, &MessageId, FileRole)> {
        match self.owner.as_ref()? {
            FileOwner::Message { conversation, id, role } => Some((conversation, id, *role)),
            FileOwner::Copy { .. } => None,
        }
    }

    fn is_copy(&self) -> bool {
        matches!(self.owner, Some(FileOwner::Copy { .. }))
    }
}

/// The files of `owner` are not what they were.
fn changed(owner: Option<FileOwner>, changes: &mut Vec<ArchiveChange>) {
    if let Some(FileOwner::Message { conversation, id, .. }) = owner {
        ArchiveChange::files_changed(changes, conversation, id);
    }
}

impl Files {
    /// Files, the first one to come first.
    fn in_order(&self, are_wanted: impl Fn(&File) -> bool) -> Vec<(&FileId, &File)> {
        let mut files: Vec<_> = self.all.iter().filter(|(_, file)| are_wanted(file)).collect();
        files.sort_by_key(|(_, file)| file.place);
        files
    }

    pub(super) fn of_messages(&self, conversation: &ConversationId, messages: &[MessageId]) -> Vec<FileRecord> {
        let is_one = |file: &File| {
            file.of_message()
                .is_some_and(|(of, message, _)| of == conversation && messages.contains(message))
        };
        let files = self.in_order(is_one).into_iter();
        files.filter_map(|(id, file)| file.record(id)).collect()
    }

    pub(super) fn copy(&self, name: &str) -> Option<FileRecord> {
        let is_it = |file: &File| matches!(&file.owner, Some(FileOwner::Copy { name: this }) if this == name);
        let (id, file) = self.all.iter().find(|(_, file)| is_it(file))?;
        file.record(id)
    }

    pub(super) fn noted(&self, module: &str) -> Vec<FileRecord> {
        let files = self.in_order(|file| file.notes.contains_key(module)).into_iter();
        files.filter_map(|(id, file)| file.record(id)).collect()
    }

    pub(super) fn after(&self, after: Option<&FileId>, limit: usize) -> Vec<FileRecord> {
        let files = self.all.iter().filter(|(id, _)| after.is_none_or(|after| *id > after));
        let complete = files.filter(|(_, file)| file.size.is_some() && file.of_message().is_some());
        complete.take(limit).filter_map(|(id, file)| file.record(id)).collect()
    }

    pub(super) fn space(&self) -> Vec<FileSpace> {
        let mut spaces: BTreeMap<_, FileSpace> = BTreeMap::new();
        for file in self.all.values() {
            if let Some((conversation, _, role)) = file.of_message() {
                let space = spaces.entry((conversation.clone(), role)).or_insert_with(|| FileSpace {
                    conversation: conversation.clone(),
                    role,
                    files: 0,
                    bytes: 0,
                    begun_bytes: 0,
                });
                match file.size {
                    Some(size) => {
                        space.files += 1;
                        space.bytes += size;
                    }
                    None => space.begun_bytes += lock(&file.content).len() as u64,
                }
            }
        }
        spaces.into_values().collect()
    }

    pub(super) fn of_nobody(&self) -> usize {
        self.all.values().filter(|file| file.owner.is_none()).count()
    }

    pub(super) fn copied_bytes(&self) -> u64 {
        let copies = self.all.values().filter(|file| file.is_copy());
        copies.filter_map(|file| file.size).sum()
    }

    /// Deletes the files that go with what they belong to.
    pub(super) fn go_with(&mut self, conversation: &ConversationId, message: Option<&MessageId>) {
        self.all.retain(|_, file| {
            file.of_message()
                .is_none_or(|(of, id, _)| of != conversation || message.is_some_and(|message| message != id))
        });
    }
}

/// What a commit does with files.
impl Data {
    pub(super) fn put_file(&mut self, id: FileId, owner: FileOwner, changes: &mut Vec<ArchiveChange>) -> Result<()> {
        if let FileOwner::Message { conversation, id, .. } = &owner {
            let there = self.conversations.get(conversation);
            let there = there.ok_or_else(|| no_conversation(conversation))?.messages.get(id);
            if there.is_none_or(|message: &MessageRecord| message.recalled_by().is_some()) {
                return Err(UsirError::not_found("no message for a file"));
            }
        }
        let before = self.files.all.get(&id).ok_or_else(no_file)?.owner.clone();
        if before.as_ref() == Some(&owner) {
            return Ok(());
        }
        self.files.all.retain(|other, file| {
            let is_in_its_place = match (&owner, &file.owner) {
                (
                    FileOwner::Message { conversation, id, role },
                    Some(FileOwner::Message {
                        conversation: other_conversation,
                        id: other_id,
                        role: other_role,
                    }),
                ) => (conversation, id) == (other_conversation, other_id) && share_a_place(*role, *other_role),
                (FileOwner::Copy { name }, Some(FileOwner::Copy { name: other_name })) => name == other_name,
                _ => false,
            };
            *other == id || !is_in_its_place
        });
        if let Some(file) = self.files.all.get_mut(&id) {
            if before.is_none() {
                self.files.came += 1;
                file.place = self.files.came;
            }
            file.owner = Some(owner.clone());
        }
        for owner in [before, Some(owner)] {
            changed(owner, changes);
        }
        Ok(())
    }

    pub(super) fn note_file(&mut self, id: &FileId, module: String, value: Option<Value>) -> Result<()> {
        let Some(file) = self.files.all.get_mut(id) else {
            return Ok(());
        };
        if file.owner.is_none() {
            return Err(UsirError::invalid_input("a note with a file that belongs to nothing"));
        }
        match value {
            Some(value) => file.notes.insert(module, value),
            None => file.notes.remove(&module),
        };
        Ok(())
    }

    pub(super) fn delete_file(&mut self, id: &FileId, changes: &mut Vec<ArchiveChange>) {
        if let Some(file) = self.files.all.remove(id) {
            changed(file.owner, changes);
        }
    }

    pub(super) fn clear_files(
        &mut self,
        conversation: &ConversationId,
        role: FileRole,
        changes: &mut Vec<ArchiveChange>,
    ) {
        let goes = |file: &File| {
            let is_one = |(of, _, this)| of == conversation && this == role;
            file.of_message().is_some_and(is_one) && file.notes.is_empty()
        };
        let messages = self.files.all.values().filter(|file| goes(file));
        let mut messages: Vec<_> = messages.filter_map(|file| Some(file.of_message()?.1.clone())).collect();
        self.files.all.retain(|_, file| !goes(file));
        messages.sort();
        for message in messages {
            ArchiveChange::files_changed(changes, conversation.clone(), message);
        }
    }

    pub(super) fn trim_copies(&mut self, bytes: u64) {
        let copies = self.files.in_order(File::is_copy).into_iter();
        let copies: Vec<_> = copies.map(|(id, file)| (id.clone(), file.size.unwrap_or(0))).collect();
        let mut left = self.files.copied_bytes();
        for (id, size) in copies {
            if left <= bytes {
                break;
            }
            left -= size;
            self.files.all.remove(&id);
        }
    }
}

/// Writes a file of a [`MemoryArchive`](super::MemoryArchive).
pub(super) struct MemoryFileWriter {
    id: FileId,
    content: Content,
    size: u64,
    /// Nothing more can be written.
    has_ended: bool,
    archive: Arc<Mutex<Inner>>,
}

impl Inner {
    /// Fails when there is no space for so many bytes of a file.
    fn check_space(&self, bytes: u64) -> Result<()> {
        if self.space.is_some_and(|space| bytes > space) {
            let text = "archive: no space for a file";
            return Err(UsirError::new(ErrorKind::Conflict, codes::STORAGE_FULL, text));
        }
        Ok(())
    }

    fn take_space(&mut self, bytes: u64) -> Result<()> {
        self.check_space(bytes)?;
        self.space = self.space.map(|space| space - bytes);
        Ok(())
    }
}

impl MemoryFileWriter {
    pub(super) fn create(size: Option<u64>, archive: &Arc<Mutex<Inner>>) -> Result<Self> {
        let mut inner = lock(archive);
        inner.check_space(size.unwrap_or(0))?;
        inner.files_begun += 1;
        let id = FileId::new(format!("{:032x}", inner.files_begun));
        let content = Content::default();
        let file = File {
            content: Arc::clone(&content),
            owner: None,
            place: 0,
            size: None,
            notes: BTreeMap::new(),
        };
        inner.data.files.all.insert(id.clone(), file);
        Ok(Self::new(id, content, &mut inner, archive))
    }

    pub(super) fn resume(id: &FileId, archive: &Arc<Mutex<Inner>>) -> Result<Self> {
        let mut inner = lock(archive);
        if inner.written.contains(id) {
            let text = "archive: somebody writes this file";
            return Err(UsirError::new(ErrorKind::Unavailable, codes::BUSY, text));
        }
        let file = inner.data.files.all.get(id);
        let file = file.filter(|file| file.owner.is_some() && file.size.is_none());
        let content = Arc::clone(&file.ok_or_else(no_file)?.content);
        Ok(Self::new(id.clone(), content, &mut inner, archive))
    }

    fn new(id: FileId, content: Content, inner: &mut Inner, archive: &Arc<Mutex<Inner>>) -> Self {
        inner.written.insert(id.clone());
        let size = lock(&content).len() as u64;
        Self {
            id,
            content,
            size,
            has_ended: false,
            archive: Arc::clone(archive),
        }
    }

    /// Fails when nothing more can be written.
    fn check(&mut self) -> Result<()> {
        if !lock(&self.archive).data.files.all.contains_key(&self.id) {
            self.has_ended = true;
            return Err(no_file());
        }
        match self.has_ended {
            true => Err(UsirError::internal("archive: this writer has ended")),
            false => Ok(()),
        }
    }
}

#[async_trait]
impl FileWriter for MemoryFileWriter {
    fn id(&self) -> &FileId {
        &self.id
    }

    fn size(&self) -> u64 {
        self.size
    }

    async fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.check()?;
        let len = bytes.len() as u64;
        if let Err(error) = lock(&self.archive).take_space(len) {
            self.has_ended = true;
            return Err(error);
        }
        lock(&self.content).extend_from_slice(bytes);
        self.size += len;
        Ok(())
    }

    async fn finish(&mut self) -> Result<()> {
        self.check()?;
        self.has_ended = true;
        let mut inner = lock(&self.archive);
        let mut changes = Vec::new();
        if let Some(file) = inner.data.files.all.get_mut(&self.id) {
            file.size = Some(self.size);
            changed(file.owner.clone(), &mut changes);
        }
        inner.tell(&changes);
        Ok(())
    }
}

impl Drop for MemoryFileWriter {
    fn drop(&mut self) {
        let mut inner = lock(&self.archive);
        inner.written.remove(&self.id);
        let files = &mut inner.data.files.all;
        let Some(file) = files.get(&self.id).filter(|file| file.size.is_none()) else {
            return;
        };
        if file.owner.is_none() {
            files.remove(&self.id);
        } else {
            let mut content = lock(&self.content);
            let kept = in_whole_chunks(content.len());
            content.truncate(kept);
        }
    }
}

/// Reads a file of a [`MemoryArchive`](super::MemoryArchive).
pub(super) struct MemoryFileReader {
    id: FileId,
    content: Content,
    size: usize,
    archive: Arc<Mutex<Inner>>,
}

impl MemoryFileReader {
    pub(super) fn open(id: &FileId, archive: &Arc<Mutex<Inner>>) -> Result<Self> {
        let inner = lock(archive);
        let file = inner.data.files.all.get(id).ok_or_else(no_file)?;
        let len = lock(&file.content).len();
        Ok(Self {
            id: id.clone(),
            content: Arc::clone(&file.content),
            size: match file.size {
                Some(_) => len,
                None => in_whole_chunks(len),
            },
            archive: Arc::clone(archive),
        })
    }
}

#[async_trait]
impl FileReader for MemoryFileReader {
    fn size(&self) -> u64 {
        self.size as u64
    }

    async fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>> {
        let start = usize::try_from(offset).unwrap_or(usize::MAX).min(self.size);
        let end = start.saturating_add(len).min(self.size);
        let damaged_from = lock(&self.archive).damaged.get(&self.id).copied();
        if damaged_from.is_some_and(|byte| end as u64 > byte) {
            let text = "archive: a file is damaged";
            return Err(UsirError::new(ErrorKind::Internal, codes::FILE_DAMAGED, text));
        }
        Ok(lock(&self.content)[start..end].to_vec())
    }
}
