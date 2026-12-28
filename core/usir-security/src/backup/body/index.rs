// SPDX-License-Identifier: AGPL-3.0-only

//! Where the pictures, voice messages and files of messages are in a backup
//! file. A backup that the user only reads does not bring them into an
//! archive: each is read from the file when it is to be seen
//! (contracts/formats/backup.md, "只读存档").
//!
//! [`Indexing`] goes from the header of one item to that of the next. So it
//! reads little of a file with large pictures, and all of one with small ones.

use std::{fmt, io};

use sha2::{Digest as _, Sha256};
use usir_types::archive::{FileRole, MessageRecord};
use usir_types::{ConversationId, MessageId};

use super::{Items, Stage};
use crate::backup::file::{Body, CHUNK_BYTES, HEADER_BYTES, LastChunk, ReadAt, is_damage, sealed_len};
use crate::backup::files::{Description, FileItem, PIECE_BYTES, Unproven, counted, may_have};
use crate::backup::{BackupError, tar};

/// How many files are found. Each takes about fifty bytes of memory, however
/// large it is.
const MAX_FILES: usize = 1_000_000;

/// About how much [`FileIndex::descriptions`] reads at once. What a backup
/// says about a file has some hundred bytes, and can have megabytes in one
/// that somebody made up.
const DESCRIPTIONS_BYTES: usize = 1 << 20;

/// What a message goes by here: enough of a hash that no two have the same,
/// whoever chose their IDs.
type MessageKey = [u8; 16];

fn key(conversation: &ConversationId, message: &MessageId) -> MessageKey {
    let conversation = conversation.as_str().as_bytes();
    let digest = Sha256::new()
        .chain_update((conversation.len() as u64).to_be_bytes())
        .chain_update(conversation)
        .chain_update(message.as_str())
        .finalize();
    digest[..16].try_into().expect("a hash is longer")
}

/// A file of a message in a backup file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndexedFile {
    /// Which one of them it is, from 0 on, in the order of the backup.
    pub number: u32,
    /// What it is to its message.
    pub role: FileRole,
    /// How many bytes it has.
    pub size: u64,
    unproven: Option<Unproven>,
}

impl IndexedFile {
    /// Whether `message` may have it, which has the IDs that the backup says.
    pub fn may_go_to(&self, message: &MessageRecord) -> bool {
        may_have(message, self.unproven)
    }
}

/// What is kept of a file.
#[derive(Clone, Copy)]
struct Kept {
    /// Where the item begins that says which one it is.
    at: u64,
    size: u64,
    /// Which one of [`FileIndex::pieces`] is its first.
    piece: u32,
    role: FileRole,
    unproven: Option<Unproven>,
}

/// The files of the messages in a backup file.
///
/// What reads here fails with an error of the disk, or as [`is_damage`] says.
pub struct FileIndex<F> {
    body: Body<F>,
    files: Vec<Kept>,
    /// The numbers of those that [`Self::files_of`] has, by their messages,
    /// sorted.
    by_message: Vec<(MessageKey, u32)>,
    /// Where the content of each piece begins, file after file.
    pieces: Vec<u64>,
}

impl<F: ReadAt> FileIndex<F> {
    /// How many there are.
    pub fn count(&self) -> u32 {
        self.files.len() as u32
    }

    /// The one with this number.
    pub fn file(&self, number: u32) -> Option<IndexedFile> {
        let kept = self.files.get(number as usize)?;
        Some(IndexedFile {
            number,
            role: kept.role,
            size: kept.size,
            unproven: kept.unproven,
        })
    }

    /// Those that a message may get, in the order of the backup.
    ///
    /// It gets one small file and one other, each the first that it may have.
    /// Which ones it may have depends only on how certain they are, so these
    /// are the first two of each certainty: six at most, however many somebody
    /// has made up for one message.
    pub fn files_of(&self, conversation: &ConversationId, message: &MessageId) -> Vec<IndexedFile> {
        let key = key(conversation, message);
        let first = self.by_message.partition_point(|(other, _)| *other < key);
        let its = self.by_message[first..].iter().take_while(|(other, _)| *other == key);
        its.filter_map(|(_, number)| self.file(*number)).collect()
    }

    /// The files from the number `first` on, and what the backup says about
    /// each: at most `most` of them, and none only after the last.
    pub fn descriptions(&self, first: u32, most: usize) -> io::Result<Vec<(IndexedFile, FileItem)>> {
        let mut last = LastChunk::default();
        let (mut found, mut bytes) = (Vec::new(), 0);
        for file in (first..self.count()).map_while(|number| self.file(number)).take(most) {
            if bytes >= DESCRIPTIONS_BYTES {
                break;
            }
            let at = self.files[file.number as usize].at;
            let header = self.body.read(at, tar::BLOCK_BYTES, &mut last)?;
            let Ok((used, tar::Step::Item { size, .. })) = tar::Reader::new().step(&header) else {
                return Err(io::ErrorKind::InvalidData.into());
            };
            let description = self.body.read(at + used as u64, size as usize, &mut last)?;
            bytes += description.len();
            let Description::Of(item) = Description::read(&description) else {
                return Err(io::ErrorKind::InvalidData.into());
            };
            found.push((file, item));
        }
        Ok(found)
    }

    /// The bytes of `file` from `offset` on: `len` of them, fewer where they
    /// end, and none beyond.
    pub fn read(&self, file: IndexedFile, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let end = file.size.min(offset.saturating_add(len as u64));
        let first = self
            .files
            .get(file.number as usize)
            .map_or(0, |kept| kept.piece as usize);
        let mut last = LastChunk::default();
        let mut content = Vec::with_capacity(usize::try_from(end.saturating_sub(offset)).unwrap_or_default());
        let mut offset = offset;
        while offset < end {
            let (piece, skip) = (offset / PIECE_BYTES as u64, offset % PIECE_BYTES as u64);
            let wanted = (PIECE_BYTES as u64 - skip).min(end - offset);
            let piece = self.pieces.get(first + piece as usize);
            let piece = piece.ok_or(io::ErrorKind::InvalidData)?;
            let bytes = self.body.read(piece + skip, wanted as usize, &mut last)?;
            if bytes.len() as u64 != wanted {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            content.extend_from_slice(&bytes);
            offset += wanted;
        }
        Ok(content)
    }

    /// Makes [`Self::files_of`] find what it says.
    fn sort_by_message(&mut self) {
        let files = &self.files;
        let class = |(message, number): &(MessageKey, u32)| {
            let file = &files[*number as usize];
            (*message, file.role == FileRole::Small, file.unproven)
        };
        self.by_message.sort_unstable_by_key(|of| (class(of), of.1));
        self.by_message.dedup_by_key(|of| class(of));
        self.by_message.sort_unstable();
    }
}

impl<F> fmt::Debug for FileIndex<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileIndex({} files)", self.files.len())
    }
}

/// What an [`Indexing`] found.
#[derive(Debug)]
pub struct Indexed<F> {
    /// The files.
    pub index: FileIndex<F>,
    /// How many there are, without the small ones of pictures.
    pub files: u64,
    /// How many cannot be read, or have no place in the index.
    pub left_out: u64,
    /// There is something in the backup that only a later version of the app
    /// can read.
    pub needs_update: bool,
    /// The backup is not whole: these are the files before the damage.
    pub damaged: bool,
}

/// Finds the files in a backup file, one item after the other.
pub struct Indexing<F> {
    index: FileIndex<F>,
    /// How many files it finds at most.
    most: usize,
    /// Where it is in the body.
    at: u64,
    /// Where the last chunk begins that can be opened, once that is known.
    end: Option<u64>,
    last: LastChunk,
    tar: tar::Reader,
    items: Items,
    /// The file whose pieces come now, and its message.
    open: Option<(Kept, MessageKey)>,
    files: u64,
    /// How many more than [`Self::most`] there are.
    beyond: u64,
    damaged: bool,
}

impl<F: ReadAt> Indexing<F> {
    /// Begins at the beginning of `body`.
    pub fn new(body: Body<F>) -> Self {
        Self {
            index: FileIndex {
                body,
                files: Vec::new(),
                by_message: Vec::new(),
                pieces: Vec::new(),
            },
            most: MAX_FILES,
            at: 0,
            end: None,
            last: LastChunk::default(),
            tar: tar::Reader::new(),
            items: Items::default(),
            open: None,
            files: 0,
            beyond: 0,
            damaged: false,
        }
    }

    /// Up to which byte of the file it has come.
    pub fn done(&self) -> u64 {
        HEADER_BYTES as u64 + sealed_len(self.at)
    }

    /// Goes on to the next item. `false` when there is none, or nobody can
    /// read any further. Fails when the disk does not give the file.
    pub fn step(&mut self) -> io::Result<bool> {
        match self.next_item() {
            Ok(goes_on) => Ok(goes_on),
            Err(Stopped::Damaged) => {
                self.damaged = true;
                Ok(false)
            }
            Err(Stopped::Disk(error)) => Err(error),
        }
    }

    /// The files that it has come past.
    pub fn finish(mut self) -> Indexed<F> {
        self.index.sort_by_message();
        let left_out = &self.items.left_out;
        Indexed {
            files: self.files,
            left_out: left_out.files + self.beyond,
            needs_update: !left_out.unknown_items.is_empty() || !left_out.unknown_roles.is_empty(),
            damaged: self.damaged,
            index: self.index,
        }
    }

    fn next_item(&mut self) -> Result<bool, Stopped> {
        let end = match self.end {
            Some(end) => end,
            None => self.find_end()?,
        };
        if self.at >= end {
            self.tar.end()?;
            self.items.end()?;
            return Ok(false);
        }
        let header = self.at;
        let block = self.read(tar::BLOCK_BYTES)?;
        let (used, step) = self.tar.step(&block)?;
        self.at += used as u64;
        let tar::Step::Item { name, size } = step else {
            return Ok(true);
        };
        let item = self.items.next(&name, size)?;
        if self.at + size > end {
            return Err(Stopped::Damaged);
        }
        if let Some((place, size)) = item.filter(|(place, _)| place.stage == Stage::Files) {
            if place.piece.is_none() {
                self.begin(header, size)?;
            } else {
                self.index.pieces.push(self.at);
                self.items.piece(size);
            }
            self.keep_when_whole();
        }
        self.at += self.tar.pass();
        Ok(true)
    }

    /// Finds out where the body ends. If the file was cut short, nobody can
    /// open its last chunk, and what is in there does not count.
    fn find_end(&mut self) -> Result<u64, Stopped> {
        let size = self.index.body.size();
        let start = size.saturating_sub(1) / CHUNK_BYTES as u64 * CHUNK_BYTES as u64;
        let end = match self.index.body.read(start, 1, &mut self.last) {
            Ok(_) => size,
            Err(error) if is_damage(&error) => start,
            Err(error) => return Err(Stopped::Disk(error)),
        };
        self.end = Some(end);
        Ok(end)
    }

    /// `len` bytes from where it is on, or what is left of the body.
    fn read(&mut self, len: usize) -> io::Result<Vec<u8>> {
        self.index.body.read(self.at, len, &mut self.last)
    }

    /// A file begins. The item at `header` says which one, in `size` bytes.
    fn begin(&mut self, header: u64, size: usize) -> io::Result<()> {
        let description = self.read(size)?;
        self.open = self.items.file(&description).map(|file| {
            let kept = Kept {
                at: header,
                size: file.size,
                piece: self.index.pieces.len() as u32,
                role: file.role,
                unproven: file.unproven,
            };
            (kept, key(&file.conversation, &file.message))
        });
        Ok(())
    }

    /// The file whose pieces come gets into the index once all are there.
    fn keep_when_whole(&mut self) {
        let Some((kept, message)) = self.open.take_if(|_| self.items.is_whole()) else {
            return;
        };
        if self.index.files.len() == self.most {
            self.index.pieces.truncate(kept.piece as usize);
            self.beyond += 1;
            return;
        }
        self.index.by_message.push((message, self.index.files.len() as u32));
        self.index.files.push(kept);
        self.files += counted(kept.role);
    }
}

/// Why an [`Indexing`] does not go on.
enum Stopped {
    /// Nobody can read any further.
    Damaged,
    Disk(io::Error),
}

impl From<BackupError> for Stopped {
    fn from(_: BackupError) -> Self {
        Self::Damaged
    }
}

impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        if is_damage(&error) {
            Self::Damaged
        } else {
            Self::Disk(error)
        }
    }
}

#[cfg(test)]
mod tests;
