// SPDX-License-Identifier: AGPL-3.0-only

//! The files of an archive: images, voice messages and other files of
//! messages, and copies of what servers have (docs/adr/0038).
//!
//! A file comes into the archive in two steps. [`Archive::create_file`] gives
//! a [`FileWriter`], which takes its bytes, and [`Mutation::PutFile`] says
//! what it belongs to, in the same commit as that. In between it belongs to
//! nothing: when the app ends there, the archive throws it away the next time
//! that it is opened. So nothing is left over, and no message has a file that
//! is not there. Whoever finds out that a complete one is of no use deletes it
//! ([`Mutation::DeleteFile`]).
//!
//! [`Archive::create_file`]: super::Archive::create_file
//! [`Mutation::PutFile`]: super::Mutation::PutFile
//! [`Mutation::DeleteFile`]: super::Mutation::DeleteFile

use std::collections::BTreeMap;

use async_trait::async_trait;
use serde_json::Value;

use crate::{ConversationId, FileId, MessageId, Result};

/// A file of an archive that belongs to something.
#[derive(Clone, Debug, PartialEq)]
pub struct FileRecord {
    /// Its name.
    pub id: FileId,
    /// What it belongs to.
    pub owner: FileOwner,
    /// How many bytes it has; `None` as long as some of them are missing.
    pub size: Option<u64>,
    /// What the modules of the core library still have to do with it, by
    /// module ([`Mutation::SetFileNote`]): how far it is on its way to a
    /// server, for one. Never in a backup.
    ///
    /// [`Mutation::SetFileNote`]: super::Mutation::SetFileNote
    pub notes: BTreeMap<String, Value>,
}

/// What a file belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FileOwner {
    /// A message. The file goes when the message goes, and when it is taken
    /// back ([`MessageRecord::recalled_by`]).
    ///
    /// [`MessageRecord::recalled_by`]: super::MessageRecord::recalled_by
    Message {
        /// The conversation.
        conversation: ConversationId,
        /// The message.
        id: MessageId,
        /// What the file is to it. Besides a [`FileRole::Small`] one a
        /// message has one file.
        role: FileRole,
    },
    /// Nobody. It is a copy of what a server has, such as the picture of a
    /// community, and comes from there again when it is gone.
    Copy {
        /// How whoever got it finds it again.
        name: String,
    },
}

/// What a file is to its message. That says how it counts when the user looks
/// at what takes up space on the phone, and when it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileRole {
    /// Its image or video. The user can clear those of a conversation.
    Picture,
    /// Its file of any other kind. The user can clear those of a
    /// conversation.
    Document,
    /// Its voice. Counts as the message itself does, and stays as long.
    Voice,
    /// A small version of its image. Counts as the message itself does, and
    /// stays as long, also when the image is cleared.
    Small,
}

impl FileRole {
    /// Every one of them.
    pub const ALL: [Self; 4] = [Self::Picture, Self::Document, Self::Voice, Self::Small];
}

/// How much space the files of one role take in one conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSpace {
    /// The conversation.
    pub conversation: ConversationId,
    /// The role.
    pub role: FileRole,
    /// How many there are that are complete.
    pub files: u64,
    /// How many bytes those have together.
    pub bytes: u64,
    /// How many bytes have come of the others, about.
    pub begun_bytes: u64,
}

/// Writes a file of an archive, from its beginning to its end.
///
/// Its bytes are encrypted before they get to the storage. When this is
/// dropped before [`Self::finish`], a file that belongs to nothing is thrown
/// away; with one that belongs to something [`Archive::resume_file`] goes on.
///
/// The file can be deleted meanwhile, by itself or with its message. From then
/// on everything here fails with `NotFound`, and nothing brings it back.
///
/// [`Archive::resume_file`]: super::Archive::resume_file
#[async_trait]
pub trait FileWriter: Send {
    /// The name of the file.
    fn id(&self) -> &FileId;

    /// How many bytes it has so far: the next ones come after them.
    fn size(&self) -> u64;

    /// Adds `bytes` at its end.
    ///
    /// Fails with [`codes::STORAGE_FULL`] when there is no space left for
    /// them. After a failure nothing more can be written with this writer, and
    /// a call that is dropped before it has answered counts as one.
    ///
    /// [`codes::STORAGE_FULL`]: super::codes::STORAGE_FULL
    async fn write(&mut self, bytes: &[u8]) -> Result<()>;

    /// These were all of its bytes: from now on it is complete, and stays,
    /// however the app ends. Fails as [`Self::write`] does.
    async fn finish(&mut self) -> Result<()>;
}

/// Reads a file of an archive, from anywhere in it.
///
/// It goes on reading a file that is deleted meanwhile.
#[async_trait]
pub trait FileReader: Send + Sync {
    /// How many bytes there are to read: all that the file has, or had when
    /// this was opened.
    fn size(&self) -> u64;

    /// The bytes from `offset` on: `len` of them, fewer where they end, and
    /// none beyond.
    ///
    /// Fails with [`codes::FILE_DAMAGED`] when what is on the storage is not
    /// what was written there.
    ///
    /// [`codes::FILE_DAMAGED`]: super::codes::FILE_DAMAGED
    async fn read_at(&self, offset: u64, len: usize) -> Result<Vec<u8>>;
}
