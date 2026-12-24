// SPDX-License-Identifier: AGPL-3.0-only

//! Writing a backup from what this phone has (contracts/formats/backup.md,
//! "导出").
//!
//! Whoever writes the file, or sends to the other phone, asks for the bytes
//! one step at a time ([`Export::next`]), so that a slow disk or connection
//! holds the reading back and a backup of any size takes little memory.

use std::fmt;
use std::sync::Arc;

use futures::stream::{BoxStream, StreamExt as _};
use serde_json::Value as Json;
use usir_types::Archive;
use usir_types::Result;
use usir_types::archive::{ArchiveRow, ConversationRecord, MessageRecord};
use zeroize::Zeroizing;

use super::body::BackupWriter;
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
    /// What a reader could not read and is not in the backup, for example a
    /// message that its sender nested too deep.
    pub left_out: u64,
}

/// Writes one backup. Dropping it before the end stops it; what was written
/// by then is no backup.
pub struct Export {
    /// `None` once the backup has its end.
    writer: Option<BackupWriter>,
    /// `None` once they are written, and when there are none to write.
    room_keys: Option<BoxStream<'static, Json>>,
    archive: Arc<dyn Archive>,
    /// Only what an archive has that is only to be read.
    only_to_read: bool,
    /// The last row that was read, without what is in it.
    after: Option<ArchiveRow>,
    /// Whether the conversation that the rows are at has a message already.
    has_message: bool,
    exported: Exported,
}

impl Export {
    /// The backup that `writer` has begun, of everything in `archive`, the
    /// one of the account, and of `room_keys`
    /// ([`CryptoGateway::export_room_keys`](usir_types::CryptoGateway)).
    /// `None` for them when the account is not logged in any more and its keys
    /// are gone.
    pub fn new(writer: BackupWriter, room_keys: Option<BoxStream<'static, Json>>, archive: Arc<dyn Archive>) -> Self {
        Self {
            writer: Some(writer),
            room_keys,
            archive,
            only_to_read: false,
            after: None,
            has_message: false,
            exported: Exported::default(),
        }
    }

    /// The backup that `writer` has begun, of what
    /// [`Import::to_read`](super::import::Import::to_read) put into `archive`,
    /// whatever else is there. `writer` began with the account and the time of
    /// the first backup and without any keys (contracts/formats/backup.md,
    /// "只读存档").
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
                    let Some(room_key) = room_keys.next().await else {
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
            let rows = self.archive.export(self.after.as_ref(), ROWS).await?;
            let Some(last) = rows.last() else {
                let writer = self.writer.take().expect("the loop has it");
                return Ok(Some(writer.finish()));
            };
            self.after = Some(place(last));
            for row in rows {
                self.row(row);
            }
        }
        Ok(None)
    }

    /// Whether all keys are written and the rest is from the archive.
    pub fn has_keys(&self) -> bool {
        self.room_keys.is_none()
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
