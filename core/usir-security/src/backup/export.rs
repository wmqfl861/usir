// SPDX-License-Identifier: AGPL-3.0-only

//! Writing a backup from what this phone has (contracts/formats/backup.md,
//! "导出").
//!
//! Whoever writes the file, or sends to the other phone, asks for the bytes
//! one step at a time ([`Export::next`]), so that a slow disk or connection
//! holds the reading back and a backup of any size takes little memory.

use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use futures::stream::{BoxStream, StreamExt as _};
use serde_json::Value as Json;
use usir_types::archive::{ArchiveRow, ConversationRecord, FileReader, MessageRecord, codes};
use usir_types::{Archive, ErrorKind, Result, UsirError};
use zeroize::Zeroizing;

use super::body::BackupWriter;
use super::files::{self, FileItem, FileName, OwnFile, OwnFiles};
use super::rows::{is_to_be_read, to_line};

/// How many rows of the archive are read at a time.
const ROWS: usize = 500;
/// How many room keys are written at a time.
const ROOM_KEYS: usize = 256;

/// What an [`Export`] has written so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exported {
    /// The conversations with messages.
    pub conversations: u64,
    /// The messages.
    pub messages: u64,
    /// The room keys.
    pub room_keys: u64,
    /// The pictures, voice messages and files, without the small ones of
    /// pictures.
    pub files: u64,
    /// Those that the other phone has already, see [`Export::without`]. They
    /// are not in the backup, and the small ones are not counted here either.
    pub skipped: u64,
    /// What a reader could not read and is not in the backup, for example a
    /// message that its sender nested too deep, or a file that is damaged.
    pub left_out: u64,
    /// Those of them of which the beginning is in the backup, so that a reader
    /// counts them too.
    pub cut_short: u64,
}

/// Writes one backup. Dropping it before the end stops it; what was written
/// by then is no backup.
pub struct Export {
    /// `None` once the backup has its end.
    writer: Option<BackupWriter>,
    /// `None` once they are written, and when there are none to write.
    room_keys: Option<BoxStream<'static, Result<Json>>>,
    archive: Arc<dyn Archive>,
    /// Only what an archive has that is only to be read.
    only_to_read: bool,
    /// Whether the files of the messages go along.
    with_files: bool,
    /// The last row that was read, without what is in it.
    after: Option<ArchiveRow>,
    /// Whether the conversation that the rows are at has a message already.
    has_message: bool,
    /// What the other phone has.
    there: HashSet<FileName>,
    /// `None` until everything else is written.
    files: Option<Files>,
    exported: Exported,
}

impl Export {
    /// The backup that `writer` has begun, of everything in `archive`, the
    /// one of the account, and of `room_keys`
    /// ([`CryptoGateway::export_room_keys`](usir_types::CryptoGateway)).
    /// `None` for them when the account is not logged in any more and its keys
    /// are gone.
    pub fn new(
        writer: BackupWriter,
        room_keys: Option<BoxStream<'static, Result<Json>>>,
        archive: Arc<dyn Archive>,
    ) -> Self {
        Self {
            writer: Some(writer),
            room_keys,
            archive,
            only_to_read: false,
            with_files: true,
            after: None,
            has_message: false,
            there: HashSet::new(),
            files: None,
            exported: Exported::default(),
        }
    }

    /// Leaves out all pictures, voice messages and files, because there is no
    /// room for them. Their messages are in it.
    #[must_use]
    pub fn without_files(self) -> Self {
        Self {
            with_files: false,
            ..self
        }
    }

    /// Leaves out the files that go by these names: the other phone has them.
    #[must_use]
    pub fn without(self, there: HashSet<FileName>) -> Self {
        Self { there, ..self }
    }

    /// The backup that `writer` has begun, of what
    /// [`Import::to_read`](super::import::Import::to_read) put into `archive`,
    /// whatever else is there, and of the files of the messages. `writer` began
    /// with the account and the time of the first backup and without any keys
    /// (contracts/formats/backup.md, "只读存档").
    pub fn again(writer: BackupWriter, archive: Arc<dyn Archive>) -> Self {
        Self {
            only_to_read: true,
            ..Self::new(writer, None, archive)
        }
    }

    /// What comes next in the backup; `None` after its end. An error can be
    /// tried again: nothing of the backup is lost.
    pub async fn next(&mut self) -> Result<Option<Zeroizing<Vec<u8>>>> {
        while let Some(writer) = &mut self.writer {
            let ready = writer.take();
            if !ready.is_empty() {
                return Ok(Some(ready));
            }
            if let Some(room_keys) = &mut self.room_keys {
                for _ in 0..ROOM_KEYS {
                    let Some(room_key) = room_keys.next().await.transpose()? else {
                        self.room_keys = None;
                        break;
                    };
                    match room_key {
                        Json::Object(room_key) if writer.room_key(&room_key) => self.exported.room_keys += 1,
                        _ => self.exported.left_out += 1,
                    }
                }
                continue;
            }
            let is_over = if let Some(files) = &mut self.files {
                !files.step(writer, &mut self.exported).await?
            } else {
                let rows = self.archive.export(self.after.as_ref(), ROWS).await?;
                if let Some(last) = rows.last() {
                    self.after = Some(place(last));
                    for row in rows {
                        self.row(row);
                    }
                    false
                } else {
                    writer.end_archive();
                    let there = std::mem::take(&mut self.there);
                    self.files = Some(Files::new(self.archive.clone(), there));
                    !self.with_files
                }
            };
            if is_over && let Some(writer) = self.writer.take() {
                return Ok(Some(writer.finish()));
            }
        }
        Ok(None)
    }

    /// Whether all keys are written and the rest is from the archive.
    pub fn has_keys(&self) -> bool {
        self.room_keys.is_none()
    }

    /// Whether only files are left to write.
    pub fn has_messages(&self) -> bool {
        self.files.is_some()
    }

    /// About how many bytes the files take in the backup before it is
    /// encrypted. 0 only when there is none to write.
    pub async fn bytes_of_files(&mut self) -> Result<u64> {
        if !self.with_files {
            return Ok(0);
        }
        let there = self.files.as_ref().map_or(&self.there, |files| &files.there);
        files::bytes_in_backup(&self.archive, there).await
    }

    /// What was written so far, all of it once [`Self::next`] gave `None`.
    pub fn exported(&self) -> Exported {
        self.exported
    }

    fn row(&mut self, row: ArchiveRow) {
        if self.only_to_read && !is_to_be_read(&row) {
            return;
        }
        // One that stands for those that are missing in a channel is none.
        let is_message = matches!(&row, ArchiveRow::Message(message) if message.marks().gap.is_none());
        if matches!(row, ArchiveRow::Conversation(_)) {
            self.has_message = false;
        }
        let (kind, line) = to_line(row);
        let writer = self.writer.as_mut().expect("not at the end");
        if !writer.archive(kind, &line) {
            self.exported.left_out += 1;
            return;
        }
        if is_message {
            self.exported.messages += 1;
            if !std::mem::replace(&mut self.has_message, true) {
                self.exported.conversations += 1;
            }
        }
    }
}

/// Writes the files of an archive, a piece at a time.
struct Files {
    archive: Arc<dyn Archive>,
    own: OwnFiles,
    /// What the other phone has.
    there: HashSet<FileName>,
    /// The one after the open one, once it was looked up.
    upcoming: Option<OwnFile>,
    open: Option<OpenFile>,
}

/// The file that is being written.
struct OpenFile {
    item: FileItem,
    reader: Arc<dyn FileReader>,
    /// How many of its bytes are written; `None` when nothing is yet, not
    /// even which file it is.
    written: Option<u64>,
}

impl Files {
    fn new(archive: Arc<dyn Archive>, there: HashSet<FileName>) -> Self {
        Self {
            own: OwnFiles::of(archive.clone()),
            archive,
            there,
            upcoming: None,
            open: None,
        }
    }

    /// Writes the next piece. `false` when there is none.
    async fn step(&mut self, writer: &mut BackupWriter, exported: &mut Exported) -> Result<bool> {
        if self.open.is_none() {
            self.open = self.open_next(exported).await?;
        }
        let Some(open) = &mut self.open else {
            return Ok(false);
        };
        let piece = open.next_piece().await?;
        // A file that turns out to be damaged with its first piece does not
        // get into the backup at all.
        let is_in = open.written.is_some() || (piece.is_some() && writer.file(&open.item));
        let Some(piece) = piece.filter(|_| is_in) else {
            exported.left_out += 1;
            exported.cut_short += u64::from(open.written.is_some());
            self.open = None;
            return Ok(true);
        };
        if !piece.is_empty() {
            writer.piece(&piece);
        }
        let written = open.written.unwrap_or(0) + piece.len() as u64;
        open.written = Some(written);
        if written == open.item.size {
            exported.files += files::counted(open.item.role);
            self.open = None;
        }
        Ok(true)
    }

    /// Opens the next file that the other phone does not have.
    async fn open_next(&mut self, exported: &mut Exported) -> Result<Option<OpenFile>> {
        loop {
            if self.upcoming.is_none() {
                self.upcoming = self.own.next().await?;
            }
            let Some(file) = &self.upcoming else {
                return Ok(None);
            };
            let mut reader = None;
            if !self.there.is_empty() && self.there.contains(&file.name()) {
                exported.skipped += files::counted(file.item.role);
            } else {
                match self.archive.open_file(&file.id).await {
                    Ok(opened) => reader = Some(opened),
                    // Deleted just now.
                    Err(error) if error.kind == ErrorKind::NotFound => {}
                    Err(error) if is_damaged(&error) => exported.left_out += 1,
                    Err(error) => return Err(error),
                }
            }
            if let (Some(OwnFile { item, .. }), Some(reader)) = (self.upcoming.take(), reader) {
                return Ok(Some(OpenFile {
                    item,
                    reader,
                    written: None,
                }));
            }
        }
    }
}

impl OpenFile {
    /// What comes after the bytes that are written: nothing of an empty file.
    /// `None` when it is damaged.
    async fn next_piece(&self) -> Result<Option<Vec<u8>>> {
        let at = self.written.unwrap_or(0);
        let len = files::next_piece(self.item.size - at);
        match self.reader.read_at(at, len).await {
            Ok(piece) => Ok(Some(piece).filter(|piece| piece.len() == len)),
            Err(error) if is_damaged(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn is_damaged(error: &UsirError) -> bool {
    error.code == codes::FILE_DAMAGED
}

impl fmt::Debug for Export {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Export({:?})", self.exported)
    }
}

/// `row` without what is in it: enough for [`Archive::export`] to go on
/// after it.
fn place(row: &ArchiveRow) -> ArchiveRow {
    match row {
        ArchiveRow::Setting { key, .. } => ArchiveRow::Setting {
            key: key.clone(),
            value: Json::Null,
        },
        ArchiveRow::Record { module, key, .. } => ArchiveRow::Record {
            module: module.clone(),
            key: key.clone(),
            value: Vec::new(),
        },
        ArchiveRow::Conversation(record) => ArchiveRow::Conversation(ConversationRecord {
            id: record.id.clone(),
            kind: record.kind,
            room_id: None,
            last_activity: record.last_activity,
            data: Json::Null,
        }),
        ArchiveRow::Unread { conversation, count } => ArchiveRow::Unread {
            conversation: conversation.clone(),
            count: *count,
        },
        ArchiveRow::Message(record) => ArchiveRow::Message(MessageRecord {
            conversation: record.conversation.clone(),
            id: record.id.clone(),
            sender: record.sender.clone(),
            timestamp: record.timestamp,
            event_id: None,
            content: Json::Null,
        }),
    }
}
