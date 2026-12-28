// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures, voice messages and files of messages: what a backup says
//! about each before its content (contracts/formats/backup.md,
//! "图片、语音和文件"), and which ones this phone has.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use futures::future::try_join_all;
use serde_json::Value as Json;
use sha2::{Digest as _, Sha256};
use usir_types::archive::{Archive, ConversationKind, FileOwner, FileRecord, FileRole, MessageRecord};
use usir_types::{ConversationId, EventId, FileId, MessageId, Result};

use super::body::read_object;
use super::rows::Line;
use super::tar;
use crate::canonical_json::{Object, Value};

/// How many bytes a piece of a file has. The last one has what is left.
pub const PIECE_BYTES: usize = 1024 * 1024;

/// The largest size that a backup can tell.
const MAX_SIZE: u64 = (1 << 53) - 1;

/// The highest number of a piece.
const LAST_PIECE: u64 = 999_999;

/// How many files are looked up at a time, and their messages with them: one
/// after the other takes more than twice as long, and there can be a hundred
/// thousand.
const FILES: usize = 100;

/// What a file takes in a backup besides its bytes and the headers of whole
/// pieces: what is said about it with its header, the header of the last
/// piece, and half a block after that.
const ABOUT_A_FILE: u64 = 7 * tar::BLOCK_BYTES as u64 / 2;

/// A file of a message, as a backup tells of it before its content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileItem {
    /// The conversation that the message is in.
    pub conversation: ConversationId,
    /// The message.
    pub message: MessageId,
    /// The event of the message, if it has one.
    pub event_id: Option<EventId>,
    /// What the file is to the message.
    pub role: FileRole,
    /// How many bytes it has.
    pub size: u64,
    /// Why nobody vouches for who wrote the message on the phone that wrote
    /// the backup. `None` when somebody does.
    pub unproven: Option<Unproven>,
}

/// Why nobody vouches for who wrote the message of a file. A file never goes
/// to a message of which this phone is more certain than the one that wrote
/// the backup: what is later here is less certain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unproven {
    /// It is not certain who did (`Marks::doubt`).
    Doubt,
    /// It is from a backup from before a change of the key. Whoever had the
    /// old key may have made it up, with its files.
    OldBackup,
}

impl Unproven {
    /// What this phone knows about `message`.
    pub(super) fn of(message: &MessageRecord) -> Option<Self> {
        if message.is_from_old_backup() {
            return Some(Self::OldBackup);
        }
        message.is_unproven().then_some(Self::Doubt)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Doubt => "doubt",
            Self::OldBackup => "old_backup",
        }
    }

    /// What this version does not know is trusted least.
    fn from_name(name: &str) -> Self {
        if name == Self::Doubt.name() {
            Self::Doubt
        } else {
            Self::OldBackup
        }
    }
}

/// Whether `message`, as this phone has it, may have a file that was with it on
/// the phone that wrote the backup, where it was `unproven`. Such a file may be
/// made up, and nothing here would say so.
pub(super) fn may_have(message: &MessageRecord, unproven: Option<Unproven>) -> bool {
    message.recalled_by().is_none() && Unproven::of(message) >= unproven
}

/// What the two phones of a migration call a file of a message, so that the
/// old one leaves out what the new one has (docs/protocol/wp4-migration.md,
/// section 5).
pub type FileName = [u8; 16];

impl FileItem {
    /// What the two phones of a migration call it. `kind` is the
    /// conversation's: in a channel they may have the same message under two
    /// IDs.
    pub fn name(&self, kind: ConversationKind) -> FileName {
        let event_id = self.event_id.as_ref().filter(|_| kind == ConversationKind::Channel);
        let message = event_id.map_or(self.message.as_str(), EventId::as_str);
        let named = Object::from([
            ("conversation".to_owned(), Value::from(self.conversation.as_str())),
            ("message".to_owned(), Value::from(message)),
            ("small".to_owned(), Value::Bool(self.role == FileRole::Small)),
            (
                "unproven".to_owned(),
                self.unproven.map_or(Value::Null, |why| Value::from(why.name())),
            ),
        ]);
        let named = Value::from(named).to_canonical().expect("texts are canonical JSON");
        let digest = Sha256::digest(named.as_bytes());
        digest[..16].try_into().expect("a hash is longer")
    }

    /// How many bytes it takes in a backup before that is encrypted.
    pub fn bytes_in_backup(&self) -> u64 {
        let of_items = |items: u64, bytes: u64| items * tar::BLOCK_BYTES as u64 + bytes + tar::padding(bytes) as u64;
        let pieces = self.size.div_ceil(PIECE_BYTES as u64);
        of_items(1, self.to_json().len() as u64) + of_items(pieces, self.size)
    }

    pub(super) fn to_json(&self) -> String {
        let fields = [
            ("conversation", self.conversation.as_str().into()),
            ("message", self.message.as_str().into()),
            (
                "event_id",
                self.event_id.as_ref().map_or(Json::Null, |id| id.as_str().into()),
            ),
            ("role", role_name(self.role).into()),
            ("size", self.size.into()),
            ("unproven", self.unproven.map_or(Json::Null, |why| why.name().into())),
        ];
        let object = fields.into_iter().map(|(name, value)| (name.to_owned(), value));
        Json::Object(object.collect()).to_string()
    }
}

/// What the item before the content of a file says.
pub(super) enum Description {
    /// Which file it is.
    Of(FileItem),
    /// It is something to its message that a later version knows.
    Later(String),
    /// It cannot be read.
    Unreadable,
}

impl Description {
    pub(super) fn read(content: &[u8]) -> Self {
        let Some(mut line) = read_object(content).map(Line) else {
            return Self::Unreadable;
        };
        let Some(role) = line.text("role") else {
            return Self::Unreadable;
        };
        // The other fields may be written in another way with those of a later
        // version.
        let Some(role) = role_of(&role) else {
            return Self::Later(role);
        };
        let mut read = || {
            Some(FileItem {
                conversation: ConversationId::new(line.text("conversation")?),
                message: MessageId::new(line.text("message")?),
                event_id: line.text_or_null("event_id")?.map(EventId::new),
                role,
                size: line.0.get("size")?.as_u64().filter(|size| *size <= MAX_SIZE)?,
                unproven: line.text_or_null("unproven")?.map(|why| Unproven::from_name(&why)),
            })
        };
        read().map_or(Self::Unreadable, Self::Of)
    }
}

fn role_name(role: FileRole) -> &'static str {
    match role {
        FileRole::Picture => "picture",
        FileRole::Document => "document",
        FileRole::Voice => "voice",
        FileRole::Small => "small",
    }
}

fn role_of(name: &str) -> Option<FileRole> {
    FileRole::ALL.into_iter().find(|role| role_name(*role) == name)
}

/// How many files the user has with one that is that to its message. The small
/// one of a picture is none of its own.
pub(super) fn counted(role: FileRole) -> u64 {
    u64::from(role != FileRole::Small)
}

/// How many bytes the next piece of a file has that `missing` are still
/// missing of.
pub(super) fn next_piece(missing: u64) -> usize {
    usize::try_from(missing).map_or(PIECE_BYTES, |missing| missing.min(PIECE_BYTES))
}

/// Whether there are numbers for all pieces of a file with `size` bytes.
pub(super) fn has_numbers(size: u64) -> bool {
    size.div_ceil(PIECE_BYTES as u64) <= LAST_PIECE
}

/// About how many bytes the files of the messages in `archive` take in a
/// backup before that is encrypted, all but those that are `there` already.
/// 0 only when there is none.
pub async fn bytes_in_backup(archive: &Arc<dyn Archive>, there: &HashSet<FileName>) -> Result<u64> {
    let mut bytes = 0_u64;
    if there.is_empty() {
        // Without looking at each of them.
        for space in archive.file_space().await? {
            bytes = bytes.saturating_add(space.files * ABOUT_A_FILE);
            let headers = (space.bytes / PIECE_BYTES as u64) * tar::BLOCK_BYTES as u64;
            bytes = bytes.saturating_add(space.bytes).saturating_add(headers);
        }
        return Ok(bytes);
    }
    let mut files = OwnFiles::of(archive.clone());
    while let Some(file) = files.next().await? {
        if !there.contains(&file.name()) {
            bytes = bytes.saturating_add(file.item.bytes_in_backup());
        }
    }
    Ok(bytes)
}

/// A file of a message on this phone.
#[derive(Debug)]
pub struct OwnFile {
    /// The file.
    pub id: FileId,
    /// What a backup says about it.
    pub item: FileItem,
    /// What the conversation of its message is.
    pub kind: ConversationKind,
}

impl OwnFile {
    /// What the two phones of a migration call it.
    pub fn name(&self) -> FileName {
        self.item.name(self.kind)
    }
}

/// The complete files of the messages in an archive, one after the other. What
/// comes in or goes meanwhile may be among them or not.
pub struct OwnFiles {
    archive: Arc<dyn Archive>,
    /// The last one that was looked up.
    after: Option<FileId>,
    found: VecDeque<OwnFile>,
    kinds: HashMap<ConversationId, ConversationKind>,
}

impl OwnFiles {
    /// Those in `archive`.
    pub fn of(archive: Arc<dyn Archive>) -> Self {
        Self {
            archive,
            after: None,
            found: VecDeque::new(),
            kinds: HashMap::new(),
        }
    }

    /// The next one, `None` after the last. After an error it can be asked for
    /// again.
    pub async fn next(&mut self) -> Result<Option<OwnFile>> {
        while self.found.is_empty() {
            let found = self.archive.message_files(self.after.as_ref(), FILES).await?;
            let Some(last) = found.last() else {
                return Ok(None);
            };
            let files = try_join_all(found.iter().map(|record| self.look_up(record))).await?;
            self.after = Some(last.id.clone());
            self.found = files.into_iter().flatten().collect();
            let kinds = self
                .found
                .iter()
                .map(|file| (file.item.conversation.clone(), file.kind));
            self.kinds.extend(kinds);
        }
        Ok(self.found.pop_front())
    }

    /// What a backup says about it. `None` when its message is gone by now.
    async fn look_up(&self, record: &FileRecord) -> Result<Option<OwnFile>> {
        let (FileOwner::Message { conversation, id, role }, Some(size)) = (&record.owner, record.size) else {
            return Ok(None);
        };
        let message = self.archive.message(conversation, id).await?;
        let Some(message) = message.filter(|message| message.recalled_by().is_none()) else {
            return Ok(None);
        };
        let kind = match self.kinds.get(conversation) {
            Some(kind) => Some(*kind),
            None => self.archive.conversation(conversation).await?.map(|record| record.kind),
        };
        Ok(kind.map(|kind| OwnFile {
            id: record.id.clone(),
            item: FileItem {
                conversation: conversation.clone(),
                message: id.clone(),
                unproven: Unproven::of(&message),
                event_id: message.event_id,
                role: *role,
                size,
            },
            kind,
        }))
    }
}
