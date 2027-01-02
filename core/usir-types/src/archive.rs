// SPDX-License-Identifier: AGPL-3.0-only

//! The local archive: the authoritative record of conversations and
//! messages on the phone. The UI only reads the archive.
//!
//! Defined by WP3. The real implementation is the SQLCipher archive in
//! `usir-store`; the fake is `usir_testkit::archive::MemoryArchive`. Both run
//! the conformance suite in `usir_testkit::archive::conformance`.
//!
//! It has conversations, messages kept once per message ID, windows of a
//! timeline, unread counts, settings, module-private records and the files of
//! messages. Writes are grouped into one transaction with
//! [`Archive::commit`]; after a commit every subscriber gets its changes.
//!
//! [`RECORD_KINDS`] and [`SETTING_KINDS`] name everything that modules may
//! keep as a record or a setting, and whether a backup file (C7 `backup.md`)
//! takes it along. [`Archive::export`] gives the rows for such a file and
//! [`Archive::import`] takes them, except those that say whom messages go to:
//! a module that has such rows takes them in itself ([`ModuleImport`]).
//!
//! Still to add by WP3: caches of communities and members, and opening an
//! archive read-only.

use std::sync::Arc;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ConversationId, ErrorKind, EventId, FileId, MessageId, Result, RoomId, Timestamp, UserId, UsirError};

mod files;
mod marks;

pub use files::{FileOwner, FileReader, FileRecord, FileRole, FileSpace, FileWriter};
pub use marks::{Doubt, Marks, Unreadable};

/// Error codes of the SQLCipher archive. Client codes, never sent by a
/// server.
pub mod codes {
    /// There is an archive, but the [`crate::SecretStore`] has no key for it,
    /// for example because the files moved to another phone without the
    /// platform's key storage. The archive stays as it is.
    pub const KEY_MISSING: &str = "USIR_ARCHIVE_KEY_MISSING";
    /// The archive cannot be read: its key is not the one the file was
    /// written with, or the file is damaged.
    pub const UNREADABLE: &str = "USIR_ARCHIVE_UNREADABLE";
    /// A newer version of the app wrote the archive. It stays as it is.
    pub const TOO_NEW: &str = "USIR_ARCHIVE_TOO_NEW";
    /// The device has no space left for a write; nothing was written.
    pub const STORAGE_FULL: &str = "USIR_ARCHIVE_STORAGE_FULL";
    /// Another process kept the archive locked for too long; nothing was
    /// written. Trying again can succeed.
    pub const BUSY: &str = "USIR_ARCHIVE_BUSY";
    /// The content of a message, the data of a conversation or a setting
    /// would not come back from the archive as it is, for one because it is
    /// nested too deeply; nothing was written. Whoever takes in a message
    /// from somebody else keeps in its place that it cannot be shown.
    pub const NOT_STORABLE: &str = "USIR_ARCHIVE_NOT_STORABLE";
    /// A file of the archive ([`super::FileRecord`]) is not on the phone's
    /// storage as it was written there. The rest of the archive is not
    /// concerned.
    pub const FILE_DAMAGED: &str = "USIR_ARCHIVE_FILE_DAMAGED";

    /// Every code of this module.
    pub const ALL: &[&str] = &[
        KEY_MISSING,
        UNREADABLE,
        TOO_NEW,
        STORAGE_FULL,
        BUSY,
        NOT_STORABLE,
        FILE_DAMAGED,
    ];
}

/// A kind of records that a module keeps with [`Mutation::SetRecord`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordKind {
    /// The module that owns the records, for example `dm`.
    pub module: &'static str,
    /// What their keys start with; the whole key when there is only one.
    pub prefix: &'static str,
    /// Whether a backup file takes them along. It does not for what this
    /// phone is in the middle of, and for what it can get again.
    ///
    /// That alone brings none of them back. Some say whom this phone trusts
    /// or sends messages to, and [`Archive::import`] checks nothing of that:
    /// the module that owns the records decides how those of a file go
    /// together with what it has (C7 `backup.md`, "导入的顺序").
    pub carried: bool,
}

const fn record(module: &'static str, prefix: &'static str, carried: bool) -> RecordKind {
    RecordKind {
        module,
        prefix,
        carried,
    }
}

/// Every kind of records. A module adds its row here together with the code
/// that writes the first one: an archive refuses a record that no row names.
pub const RECORD_KINDS: &[RecordKind] = &[
    // The key identity (WP4).
    record("identity", "accepted/", true),
    record("identity", "check/", false),
    record("identity", "declaration", false),
    record("identity", "declared_ts", false),
    record("identity", "in_person/", true),
    record("identity", "mismatch/", true),
    record("identity", "record_key/", false),
    record("identity", "recovery", false),
    record("identity", "renewal/", false),
    record("identity", "reset", false),
    record("identity", "root/", true),
    record("identity", "scan/", true),
    record("identity", "set_up", false),
    record("identity", "standing", true),
    record("identity", "storage_keys", true),
    record("identity", "typed_keys", false),
    // The direct chats (WP5).
    record("dm", "block/", true),
    record("dm", "clock_lead", false),
    record("dm", "declined/", false),
    record("dm", "delivery/", true),
    record("dm", "device", false),
    record("dm", "files/", false),
    record("dm", "found/", false),
    record("dm", "in/", true),
    record("dm", "invite/", true),
    record("dm", "known/", true),
    record("dm", "later/", true),
    record("dm", "leaving/", true),
    record("dm", "out/", true),
    record("dm", "record_key", false),
    record("dm", "request/", true),
    // The communities (WP6).
    record("community", "device/", false),
    record("community", "person/", true),
    record("community", "report/", true),
    record("community", "space/", true),
    // The messages of the channels (WP3): since when this phone is in them,
    // how it numbers its own ones and which of those have not gone yet, which
    // ones the user has taken back or deleted without everybody knowing yet,
    // and which ones wait for a key.
    record("channel", "back/", true),
    record("channel", "device", false),
    record("channel", "here/", false),
    record("channel", "number/", false),
    record("channel", "out/", false),
    record("channel", "waits/", true),
    record("channel", "was/", false),
    // What the user has begun to write in a conversation, and what the
    // account's server still has to hear about files of messages (WP8).
    record("conversation", "draft/", false),
    record("media", "shown/", false),
    record("media", "unused/", false),
    // The account's server (WP3), what its operator has done to the account
    // (WP10), how the account shows there (WP7), and which files the server
    // keeps for that until the app gives them up (WP6).
    record("server", "info", false),
    record("server", "suspension", false),
    record("profile", "own", false),
    record("profile", "picture/", true),
    // What the user does not want to hear of (WP9). The server has it.
    record("notices", "quiet/", false),
];

/// The module and the key of the record with what the user has begun to write
/// in `conversation`. It goes away with the conversation.
pub fn draft_record(conversation: &ConversationId) -> (&'static str, String) {
    ("conversation", format!("draft/{conversation}"))
}

/// The row of [`RECORD_KINDS`] for the record `key` of `module`.
pub fn record_kind(module: &str, key: &str) -> Option<&'static RecordKind> {
    RECORD_KINDS
        .iter()
        .find(|kind| kind.module == module && key.starts_with(kind.prefix))
}

/// A kind of settings, set with [`Mutation::SetSetting`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingKind {
    /// What their keys start with.
    pub prefix: &'static str,
    /// Whether a backup file takes them along.
    pub carried: bool,
}

/// Every kind of settings. An archive refuses a setting that no row names.
pub const SETTING_KINDS: &[SettingKind] = &[
    // What goes for this phone alone.
    SettingKind {
        prefix: "device.",
        carried: false,
    },
    SettingKind {
        prefix: "privacy.",
        carried: true,
    },
];

/// The row of [`SETTING_KINDS`] for the setting `key`.
pub fn setting_kind(key: &str) -> Option<&'static SettingKind> {
    SETTING_KINDS.iter().find(|kind| key.starts_with(kind.prefix))
}

/// Whether `value` is the same after it was written as text and read again.
/// `serde_json` reads no more than 127 levels, and takes an object whose
/// first key is its own mark of raw JSON for what the text in it says; so
/// somebody can send a value that goes in and never comes out.
fn comes_back(value: &Value) -> bool {
    serde_json::from_str::<Value>(&value.to_string()).is_ok_and(|read| read == *value)
}

/// The kind of a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    /// A channel of a community.
    Channel,
    /// A direct chat between two accounts.
    Direct,
}

/// A conversation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConversationRecord {
    /// The conversation.
    pub id: ConversationId,
    /// Channel or direct chat.
    pub kind: ConversationKind,
    /// The Matrix room behind it, if any.
    pub room_id: Option<RoomId>,
    /// The time of the last activity; the conversation list is sorted by it,
    /// newest first.
    pub last_activity: Timestamp,
    /// Data of the module that owns the conversation.
    pub data: Value,
}

/// A message in a conversation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MessageRecord {
    /// The conversation.
    pub conversation: ConversationId,
    /// The message, unique within its conversation.
    pub id: MessageId,
    /// The account that sent it.
    pub sender: UserId,
    /// The position in the timeline. Messages are ordered by this time, then
    /// by ID.
    pub timestamp: Timestamp,
    /// The Matrix event, when the message went through the server.
    pub event_id: Option<EventId>,
    /// The content, as JSON in the format of C4.
    pub content: Value,
}

/// The field of a message's content that says why nobody vouches for its
/// sender.
const UNPROVEN: &str = "org.usir.unproven";
/// Its value in a message from a backup that was written with a key the
/// account has replaced since.
const OLD_BACKUP: &str = "old_backup";
/// The field of a message's content that says who took the message back.
const RECALLED: &str = "org.usir.recalled";
/// The field of a message's content that makes it a line between the messages.
const NOTE: &str = "org.usir.note";

/// Who took a message back ([`MessageRecord::recall`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecalledBy {
    /// The account that sent it.
    Sender,
    /// Somebody who manages the community.
    Admin,
    /// The operator of the server.
    Operator,
}

impl RecalledBy {
    const ALL: [Self; 3] = [Self::Sender, Self::Admin, Self::Operator];

    /// The value of the field in the content.
    fn as_str(self) -> &'static str {
        match self {
            Self::Sender => "sender",
            Self::Admin => "admin",
            Self::Operator => "operator",
        }
    }
}

/// Something that happened in a conversation. The app shows it as a line
/// between the messages, and the archive has it as one of them
/// ([`MessageRecord::of_note`]): so it has a place in the timeline, and goes
/// into the backups.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum TimelineNote {
    /// A direct chat: its request was accepted.
    ChatStarted,
    /// A direct chat: the peer left it.
    PeerLeft,
    /// A direct chat: the server of this account ended it, because its
    /// operator has blocked the server of the peer.
    ServerBlocked,
    /// A direct chat: the user confirmed a new identity of the peer.
    PeerConfirmed,
    /// A channel: some were taken into its community or out of it, one right
    /// after the other.
    Members {
        /// Who, in the order in which this phone heard of it: at least one.
        users: Vec<UserId>,
        /// What happened to them.
        change: MemberChange,
        /// The operator of the community's server did it, and neither the
        /// owner nor an admin.
        by_operator: bool,
    },
    /// A channel: it got another name.
    Renamed {
        /// The new one.
        name: String,
    },
    /// A channel: its messages are end-to-end encrypted from here on, and
    /// were not before.
    Encrypted,
}

/// What happened to the membership of somebody in a community
/// ([`TimelineNote::Members`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberChange {
    /// They were invited to it. The keys of the messages go to them from then
    /// on.
    Invited,
    /// They were removed from it.
    Removed,
    /// They were banned from it.
    Banned,
}

impl MessageRecord {
    /// The line `note` between the messages of `conversation`. What happened
    /// makes the `id`, so that it is there once however often this phone hears
    /// of it. It must not look like the ID of a message. `sender` is the
    /// account that did it.
    pub fn of_note(
        conversation: ConversationId,
        id: MessageId,
        sender: UserId,
        timestamp: Timestamp,
        note: TimelineNote,
    ) -> Self {
        Self {
            conversation,
            id,
            sender,
            timestamp,
            event_id: None,
            content: json!({ NOTE: note }),
        }
    }

    /// Whether this is a line between the messages ([`Self::of_note`]) and no
    /// message: nobody can quote it or take it back, and it is not unread.
    /// Its content is what [`Self::of_note`] writes and nothing else, except
    /// for [`Self::mark_from_old_backup`] and [`Self::marks`].
    pub fn is_note(&self) -> bool {
        self.only(NOTE).is_some()
    }

    /// What the line says. `None` for a message, for a line that a later
    /// version of the app wrote, and for one that nobody vouches for
    /// ([`Self::is_from_old_backup`]): the app shows neither of these two.
    pub fn note(&self) -> Option<TimelineNote> {
        let note = self.only(NOTE).filter(|_| !self.is_from_old_backup())?;
        TimelineNote::deserialize(note).ok()
    }

    /// The value of `field` when the content has nothing else, except for
    /// [`Self::mark_from_old_backup`] and [`Self::marks`].
    fn only(&self, field: &str) -> Option<&Value> {
        let content = self.content.as_object()?;
        let has_marks = content.contains_key(marks::FIELD);
        let others = content.len() - usize::from(self.is_from_old_backup()) - usize::from(has_marks);
        content.get(field).filter(|_| others == 1)
    }

    /// Takes the marks of this phone out of what a sender wrote: the one of
    /// [`Self::recall`], the one of [`Self::mark_from_old_backup`], that of
    /// [`Self::of_note`] and all of [`Self::marks`]. Every module does this
    /// with a message that came in, before it goes into the archive. Otherwise
    /// its sender could have it show as taken back by the operator, as one
    /// that nobody vouches for and that a later message with the same ID
    /// replaces, or as something that happened.
    pub fn remove_marks(&mut self) {
        if let Some(content) = self.content.as_object_mut() {
            for mark in [RECALLED, UNPROVEN, NOTE, marks::FIELD] {
                content.remove(mark);
            }
        }
    }

    /// Leaves nothing of what the message says but that `by` took it back.
    /// It keeps its place in the timeline, and of [`Self::marks`] when it was
    /// sent, its stamp, the doubt about who wrote it, and that only this phone
    /// has put it there.
    pub fn recall(&mut self, by: RecalledBy) {
        let Marks {
            sent_at,
            stamp,
            doubt,
            unplaced,
            ..
        } = self.marks();
        let kept = Marks {
            sent_at,
            stamp,
            doubt,
            unplaced,
            ..Marks::default()
        };
        self.content = json!({ RECALLED: by.as_str() });
        // There is room for them.
        let _ = self.set_marks(&kept);
    }

    /// Who took the message back; `None` when it stands. The content is what
    /// [`Self::recall`] writes and nothing else, except for
    /// [`Self::mark_from_old_backup`]: a sender who writes the field into a
    /// message of their own takes nothing back.
    pub fn recalled_by(&self) -> Option<RecalledBy> {
        let by = self.only(RECALLED)?.as_str()?;
        RecalledBy::ALL.into_iter().find(|known| known.as_str() == by)
    }

    /// Marks the message as one from a backup that was written with a key
    /// which the account has replaced since: whoever had that key could have
    /// written the message into the file. `false`, and nothing changes, when
    /// the content is no object and cannot say so.
    ///
    /// The mark is part of the content, so it stays through later backups,
    /// until the message itself arrives and takes the place of this one.
    #[must_use]
    pub fn mark_from_old_backup(&mut self) -> bool {
        let Some(content) = self.content.as_object_mut() else {
            return false;
        };
        content.insert(UNPROVEN.to_owned(), OLD_BACKUP.into());
        true
    }

    /// Whether [`Self::mark_from_old_backup`] marked it.
    pub fn is_from_old_backup(&self) -> bool {
        self.content.get(UNPROVEN).and_then(Value::as_str) == Some(OLD_BACKUP)
    }

    /// Whether it keeps the files of `before` when it takes its place
    /// ([`Mutation::PutMessage`]). Not when it is taken back now, and not when
    /// nobody vouched for who wrote `before` and somebody does for this one:
    /// nothing would say any more that somebody may have made up those files.
    /// They stay where it is certain that they are those of this message:
    /// when `before` said the same, and is not from an old backup, whose
    /// files are whatever its writer put there.
    pub fn keeps_files_of(&self, before: &Self) -> bool {
        if self.recalled_by().is_some() {
            return false;
        }
        if before.is_from_old_backup() {
            return self.is_from_old_backup();
        }
        let says = |message: &Self| {
            let mut message = message.clone();
            message.remove_marks();
            message.content
        };
        !before.is_unproven() || self.is_unproven() || says(self) == says(before)
    }
}

/// A part of the timeline of one conversation. Results are always oldest
/// first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Window {
    /// The newest `limit` messages.
    Latest {
        /// At most this many messages.
        limit: usize,
    },
    /// Up to `limit` messages right before `anchor`, not including it.
    Before {
        /// A message of the conversation.
        anchor: MessageId,
        /// At most this many messages.
        limit: usize,
    },
    /// Up to `limit` messages right after `anchor`, not including it.
    After {
        /// A message of the conversation.
        anchor: MessageId,
        /// At most this many messages.
        limit: usize,
    },
    /// The first messages that come later in the timeline than `position`, up
    /// to `limit`.
    Since {
        /// A place in the timeline ([`MessageRecord::timestamp`]), whether or
        /// not there is a message.
        position: Timestamp,
        /// At most this many messages.
        limit: usize,
    },
}

/// One write in a transaction.
#[derive(Clone, Debug, PartialEq)]
pub enum Mutation {
    /// Adds a conversation or replaces it.
    PutConversation(ConversationRecord),
    /// Deletes a conversation with its messages and their files, its unread
    /// count and what the user has begun to write there ([`draft_record`]).
    DeleteConversation(ConversationId),
    /// Adds a message unless its conversation already has one with this ID;
    /// a message that arrives on two paths is kept once.
    InsertMessage(MessageRecord),
    /// Adds a message or replaces the one with this ID, whose files it keeps
    /// unless [`MessageRecord::keeps_files_of`] says that they go.
    PutMessage(MessageRecord),
    /// Deletes a message with its files; does nothing if there is none.
    DeleteMessage {
        /// The conversation.
        conversation: ConversationId,
        /// The message.
        id: MessageId,
    },
    /// Sets the unread count of a conversation.
    SetUnread {
        /// The conversation.
        conversation: ConversationId,
        /// The new count.
        count: u32,
    },
    /// Sets a setting; `None` removes it.
    SetSetting {
        /// The setting, for example `privacy.never_use_server`.
        key: String,
        /// The new value.
        value: Option<Value>,
    },
    /// Sets a record of a module; `None` removes it.
    SetRecord {
        /// The module that owns the record, for example `dm`.
        module: String,
        /// The key within the module.
        key: String,
        /// The new value.
        value: Option<Vec<u8>>,
    },
    /// Says what a file belongs to ([`Archive::create_file`]). When the owner
    /// has another file in this place, that one goes: a message has one file
    /// that is [`FileRole::Small`] and one that is not.
    PutFile {
        /// The file.
        id: FileId,
        /// What it belongs to.
        owner: FileOwner,
    },
    /// Notes with a file what a module still has to do with it; `None` removes
    /// the note. Whoever has one there needs the file: [`Self::ClearFiles`]
    /// leaves it alone.
    ///
    /// Does nothing when the file is gone. It has to belong to something
    /// already, by a [`Self::PutFile`] of the same commit at the latest.
    SetFileNote {
        /// The file.
        id: FileId,
        /// The module that owns the note, for example `media`.
        module: String,
        /// The note, for [`FileRecord::notes`].
        value: Option<Value>,
    },
    /// Deletes a file, also one that belongs to nothing; does nothing if there
    /// is none.
    DeleteFile {
        /// The file.
        id: FileId,
    },
    /// Deletes the files of this role in a conversation, but for those that a
    /// module still needs ([`Self::SetFileNote`]).
    ClearFiles {
        /// The conversation.
        conversation: ConversationId,
        /// The role.
        role: FileRole,
    },
    /// Deletes copies ([`FileOwner::Copy`]), the oldest first, until those
    /// that are left have at most this many bytes together.
    TrimCopies {
        /// How many bytes may be left.
        bytes: u64,
    },
}

impl Mutation {
    /// What every archive checks before it writes.
    ///
    /// # Errors
    ///
    /// `InvalidInput` when a setting or a record is of no kind that
    /// [`SETTING_KINDS`] or [`RECORD_KINDS`] names (removing one is fine), and
    /// with [`codes::NOT_STORABLE`] when a value would not come back as it is.
    pub fn check(&self) -> Result<()> {
        let value = match self {
            Self::PutConversation(record) => Some(&record.data),
            Self::InsertMessage(record) | Self::PutMessage(record) => Some(&record.content),
            Self::SetSetting { key, value } => {
                if value.is_some() && setting_kind(key).is_none() {
                    return Err(UsirError::invalid_input("a setting that SETTING_KINDS does not name"));
                }
                value.as_ref()
            }
            Self::SetRecord { module, key, value } => {
                if value.is_some() && record_kind(module, key).is_none() {
                    let text = format!("a record of {module} that RECORD_KINDS does not name");
                    return Err(UsirError::invalid_input(text));
                }
                None
            }
            Self::SetFileNote { value, .. } => value.as_ref(),
            Self::DeleteConversation(_)
            | Self::DeleteMessage { .. }
            | Self::SetUnread { .. }
            | Self::PutFile { .. }
            | Self::DeleteFile { .. }
            | Self::ClearFiles { .. }
            | Self::TrimCopies { .. } => None,
        };
        if value.is_some_and(|value| !comes_back(value)) {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                codes::NOT_STORABLE,
                "a value that would not come back from the archive as it is",
            ));
        }
        Ok(())
    }
}

/// One row of an archive in a backup file: a line of `archive/` in C7
/// `backup.md`.
#[derive(Clone, Debug, PartialEq)]
pub enum ArchiveRow {
    /// A setting.
    Setting {
        /// The setting.
        key: String,
        /// Its value.
        value: Value,
    },
    /// A record of a module.
    Record {
        /// The module that owns it.
        module: String,
        /// The key within the module.
        key: String,
        /// Its value.
        value: Vec<u8>,
    },
    /// A conversation.
    Conversation(ConversationRecord),
    /// The unread count of a conversation, when it is not 0.
    Unread {
        /// The conversation.
        conversation: ConversationId,
        /// The count.
        count: u32,
    },
    /// A message.
    Message(MessageRecord),
}

impl ArchiveRow {
    /// Whether a backup file has such a row: a setting or a record that the
    /// tables carry, with values that an archive can keep.
    pub fn is_carried(&self) -> bool {
        match self {
            Self::Setting { key, value } => setting_kind(key).is_some_and(|kind| kind.carried) && comes_back(value),
            Self::Record { module, key, .. } => record_kind(module, key).is_some_and(|kind| kind.carried),
            Self::Conversation(record) => comes_back(&record.data),
            Self::Unread { .. } => true,
            Self::Message(record) => comes_back(&record.content),
        }
    }
}

/// What [`Archive::import`] did with the rows. The others were there
/// already.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// The rows that the archive did not have, or not as good.
    pub added: u64,
    /// The rows that it does not take: not [`ArchiveRow::is_carried`], or of
    /// a conversation that it does not have.
    pub skipped: u64,
}

/// Where the rows that a [`ModuleImport`] takes in come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportSource {
    /// A backup file. It may be old: what was waiting to be sent then may be
    /// out of date, or have gone out from the old phone since, so it waits
    /// for the user.
    File,
    /// The old phone, face to face. It hands over what it has right now and
    /// sends nothing any more, so what was waiting to be sent goes on from
    /// here.
    OldPhone,
}

/// What [`ModuleImport::import`] did with the rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModuleImported {
    /// The rows that the module does not take, for example because it cannot
    /// read them. What this phone has already is not one of them.
    pub skipped: u64,
    /// The messages among the rows that now wait for the user to send or
    /// delete them: those of a file, and those that waited for that on the
    /// old phone already. The same rows once more give the same number.
    pub unsent: u64,
}

/// Takes the rows of a module from a backup into what the module has on this
/// phone. For a module whose rows say whom messages go to or whom this phone
/// trusts: the backup can be old, and only the module can tell what of it
/// still counts. The rows of the other modules go through
/// [`Archive::import`].
#[async_trait]
pub trait ModuleImport: Send + Sync {
    /// Takes `rows`: records of the module ([`ArchiveRow::Record`]) and its
    /// conversations ([`ArchiveRow::Conversation`]), in the order of
    /// [`Archive::export`]. They come in several calls, the records before
    /// the conversations, and the messages and the unread count of a
    /// conversation go straight into the archive after it.
    ///
    /// Only the user's own backup gets here (C7 `backup.md`,
    /// "先认出是谁写的"), and only while nothing else of the module runs on
    /// this archive.
    ///
    /// Each call is one transaction. The same rows once more change nothing,
    /// so that an import that was interrupted can start again from the
    /// beginning, and nothing goes wrong when it never does.
    async fn import(&self, rows: Vec<ArchiveRow>, from: ImportSource) -> Result<ModuleImported>;
}

/// What a commit changed. Subscribers read the new values from the archive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ArchiveChange {
    /// A conversation was added or replaced.
    ConversationPut {
        /// The conversation.
        id: ConversationId,
    },
    /// A conversation was deleted with its messages.
    ConversationDeleted {
        /// The conversation.
        id: ConversationId,
    },
    /// A message was added.
    MessageAdded {
        /// The conversation.
        conversation: ConversationId,
        /// The message.
        id: MessageId,
    },
    /// A message was replaced, or one of its files came, was completed or
    /// went.
    MessageUpdated {
        /// The conversation.
        conversation: ConversationId,
        /// The message.
        id: MessageId,
    },
    /// A message was deleted.
    MessageDeleted {
        /// The conversation.
        conversation: ConversationId,
        /// The message.
        id: MessageId,
    },
    /// The unread count of a conversation changed.
    UnreadChanged {
        /// The conversation.
        conversation: ConversationId,
        /// The new count.
        count: u32,
    },
    /// A setting changed.
    SettingChanged {
        /// The setting.
        key: String,
    },
    /// A record of a module changed.
    RecordChanged {
        /// The module.
        module: String,
        /// The key.
        key: String,
    },
}

impl ArchiveChange {
    /// Adds to the `changes` of a commit, for the archive that makes it, that
    /// a file of this message came, was completed or went. Not when the last
    /// one says already that the message is new or another one: a message and
    /// its files that come in one commit are one change.
    pub fn files_changed(changes: &mut Vec<Self>, conversation: ConversationId, id: MessageId) {
        let is_known = matches!(
            changes.last(),
            Some(Self::MessageAdded { conversation: c, id: i } | Self::MessageUpdated { conversation: c, id: i })
                if (c, i) == (&conversation, &id)
        );
        if !is_known {
            changes.push(Self::MessageUpdated { conversation, id });
        }
    }
}

/// The local archive.
#[async_trait]
pub trait Archive: Send + Sync {
    /// Applies all `mutations` in order as one transaction: all of them or
    /// none. Fails with `NotFound` when a message, a deletion of a message
    /// or an unread count refers to a conversation that does not exist at
    /// that point, or a file is not there or is to belong to a message that
    /// is not there or was taken back, with `InvalidInput` for a note with a
    /// file that belongs to nothing, and as [`Mutation::check`] says.
    /// Returns the changes, in order, without no-ops; every subscriber then
    /// gets the same list.
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>>;

    /// One conversation.
    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>>;

    /// All conversations, newest activity first, then by ID.
    async fn conversations(&self) -> Result<Vec<ConversationRecord>>;

    /// One message.
    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>>;

    /// The message that is the event `event`, whatever its ID is: one that
    /// this account sent keeps the ID that it got before the server gave it
    /// the one of the event ([`MessageId::of_event`]).
    async fn message_of_event(&self, conversation: &ConversationId, event: &EventId) -> Result<Option<MessageRecord>> {
        let _ = (conversation, event);
        Err(UsirError::unsupported("message_of_event"))
    }

    /// The messages with this [`Marks::stamp`]: more than one only when they
    /// say different things. In the order of the timeline.
    async fn messages_stamped(&self, conversation: &ConversationId, stamp: &str) -> Result<Vec<MessageRecord>> {
        let _ = (conversation, stamp);
        Err(UsirError::unsupported("messages_stamped"))
    }

    /// A window of the timeline of `conversation`, oldest first. Fails with
    /// `NotFound` when the conversation or the anchor does not exist.
    async fn messages(&self, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>>;

    /// The unread count of a conversation; 0 if none was set.
    async fn unread(&self, conversation: &ConversationId) -> Result<u32>;

    /// The sum of all unread counts.
    async fn total_unread(&self) -> Result<u64>;

    /// A setting.
    async fn setting(&self, key: &str) -> Result<Option<Value>>;

    /// A record of a module.
    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>>;

    /// All records of a module whose key starts with `prefix`, by key.
    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>>;

    /// The changes of every later commit, one list per commit.
    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>>;

    /// The rows for a backup file that come after `after`, at most `limit`;
    /// from the start for `None`. No rows: that was all.
    ///
    /// First the settings by key, then the records by module and key, both
    /// as far as they are carried; then every conversation by ID, each
    /// followed by its unread count, unless that is 0, and by its messages in
    /// the order of the timeline.
    ///
    /// Each call reads what is there at that moment, and nothing is locked
    /// in between. `after` need not be there any more.
    async fn export(&self, after: Option<&ArchiveRow>, limit: usize) -> Result<Vec<ArchiveRow>> {
        let _ = (after, limit);
        Err(UsirError::unsupported("export"))
    }

    /// Adds those of `rows` that the archive does not have, as one
    /// transaction. What it has stays as it is, so that taking the same
    /// backup twice is like taking it once. An unread count only goes to a
    /// conversation without messages, as one from a backup is before its
    /// messages come. Subscribers get the changes as after a commit.
    ///
    /// Messages go by their IDs. The archive also has one of a channel that is
    /// there as the same event with another ID ([`Self::message_of_event`]):
    /// what one phone sent, and the other one got from the server. Not so in a
    /// direct chat, where a message has the same ID on all phones. There the
    /// server, which says what the events are, could make the messages of a
    /// backup disappear with that.
    ///
    /// One message does not stay as it is: that of which this phone does not
    /// know who wrote it, or what it says, and the backup does
    /// ([`MessageRecord::better_copy`]). It got that from the server, before
    /// the backup came.
    ///
    /// The caller has found out who wrote the backup, and leaves out what is
    /// for the modules to take in (C7 `backup.md`, "导入").
    async fn import(&self, rows: Vec<ArchiveRow>) -> Result<Imported> {
        let _ = rows;
        Err(UsirError::unsupported("import"))
    }

    /// Begins a new file. It belongs to nothing until [`Mutation::PutFile`]
    /// says so. `size` is how many bytes it is going to have, where that is
    /// known: only to see whether they fit.
    ///
    /// Fails with [`codes::STORAGE_FULL`] when there is no space for it, or
    /// too little would be left for all else.
    async fn create_file(&self, size: Option<u64>) -> Result<Box<dyn FileWriter>> {
        let _ = size;
        Err(UsirError::unsupported("create_file"))
    }

    /// Goes on with a file that belongs to something and is not complete.
    /// [`FileWriter::size`] says from where: a little of what was written last
    /// can be gone.
    ///
    /// Waits for a writer that was just dropped. Fails with [`codes::BUSY`]
    /// while there is another one, and with `NotFound` when there is no such
    /// file.
    async fn resume_file(&self, id: &FileId) -> Result<Box<dyn FileWriter>> {
        let _ = id;
        Err(UsirError::unsupported("resume_file"))
    }

    /// Opens a file to read it, whether or not it belongs to something; of one
    /// that is not complete, what [`Self::resume_file`] would go on from. That
    /// can be read while somebody goes on writing: it stays as it is. Fails
    /// with `NotFound` when there is none.
    async fn open_file(&self, id: &FileId) -> Result<Arc<dyn FileReader>> {
        let _ = id;
        Err(UsirError::unsupported("open_file"))
    }

    /// The files of these messages, in no order.
    async fn files_of(&self, conversation: &ConversationId, messages: &[MessageId]) -> Result<Vec<FileRecord>> {
        let _ = (conversation, messages);
        Err(UsirError::unsupported("files_of"))
    }

    /// The copy with this name ([`FileOwner::Copy`]).
    async fn copied_file(&self, name: &str) -> Result<Option<FileRecord>> {
        let _ = name;
        Err(UsirError::unsupported("copied_file"))
    }

    /// The files with a note of this module ([`Mutation::SetFileNote`]), the
    /// first one to come first.
    async fn noted_files(&self, module: &str) -> Result<Vec<FileRecord>> {
        let _ = module;
        Err(UsirError::unsupported("noted_files"))
    }

    /// The complete files of messages, for a backup file, also those with
    /// notes: a message that waits to be sent takes its file along. At most
    /// `limit` of those that come after `after`, by their names. None: that
    /// was all.
    /// `after` need not be there any more, and what comes in between two
    /// calls can be missing, as with [`Self::export`].
    async fn message_files(&self, after: Option<&FileId>, limit: usize) -> Result<Vec<FileRecord>> {
        let _ = (after, limit);
        Err(UsirError::unsupported("message_files"))
    }

    /// How many bytes the archive takes on the phone's storage, without its
    /// files. After a conversation was deleted it can take a moment until
    /// they are fewer.
    async fn bytes(&self) -> Result<u64> {
        Err(UsirError::unsupported("bytes"))
    }

    /// How much space the files of messages take: one entry for each role that
    /// has any in a conversation, in no order.
    async fn file_space(&self) -> Result<Vec<FileSpace>> {
        Err(UsirError::unsupported("file_space"))
    }

    /// How many bytes all copies have together ([`FileOwner::Copy`]).
    async fn copied_bytes(&self) -> Result<u64> {
        Err(UsirError::unsupported("copied_bytes"))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Each key is of one kind at most, whatever the order of the rows.
    #[test]
    fn kinds_do_not_overlap() {
        for (n, kind) in RECORD_KINDS.iter().enumerate() {
            assert!(!kind.prefix.is_empty() && !kind.module.is_empty());
            for other in RECORD_KINDS[n + 1..].iter().filter(|other| other.module == kind.module) {
                let overlap = kind.prefix.starts_with(other.prefix) || other.prefix.starts_with(kind.prefix);
                assert!(!overlap, "{kind:?} and {other:?}");
            }
        }
        for (n, kind) in SETTING_KINDS.iter().enumerate() {
            assert!(!kind.prefix.is_empty());
            for other in &SETTING_KINDS[n + 1..] {
                assert!(!kind.prefix.starts_with(other.prefix) && !other.prefix.starts_with(kind.prefix));
            }
        }
        assert_eq!(record_kind("dm", "out/x").map(|kind| kind.prefix), Some("out/"));
        assert_eq!(record_kind("community", "out/x"), None);
        assert_eq!(record_kind("dm", "ou"), None);
        assert_eq!(setting_kind("privacy"), None);
    }

    #[test]
    fn nothing_is_left_of_a_recalled_message() {
        let said = MessageRecord {
            conversation: ConversationId::new("c"),
            id: MessageId::new("m"),
            sender: UserId::new("@a:s"),
            timestamp: Timestamp::from_millis(5),
            event_id: Some(EventId::new("$m")),
            content: json!({ "msgtype": "m.text", "body": "a secret" }),
        };
        assert_eq!(said.recalled_by(), None);
        for (by, name) in [
            (RecalledBy::Sender, "sender"),
            (RecalledBy::Admin, "admin"),
            (RecalledBy::Operator, "operator"),
        ] {
            let mut recalled = said.clone();
            recalled.recall(by);
            assert_eq!(recalled.content, json!({ "org.usir.recalled": name }));
            assert_eq!(recalled.recalled_by(), Some(by));
            // In a backup from before the account replaced its key.
            assert!(recalled.mark_from_old_backup());
            assert_eq!(recalled.recalled_by(), Some(by));
            recalled.content = said.content.clone();
            assert_eq!(recalled, said, "nothing else changes");
        }
        for content in [
            json!({ "msgtype": "m.text", "body": "a secret", "org.usir.recalled": "operator" }),
            json!({ "org.usir.recalled": "operator", "org.usir.unproven": "old_backup", "body": "" }),
            json!({ "org.usir.recalled": "operator", "org.usir.unproven": "" }),
            json!({ "org.usir.recalled": "somebody" }),
            json!({ "org.usir.recalled": true }),
            json!({ "org.usir.unproven": "old_backup" }),
            json!({}),
            json!("org.usir.recalled"),
        ] {
            let said = MessageRecord {
                content,
                ..said.clone()
            };
            assert_eq!(said.recalled_by(), None, "{}", said.content);
        }
    }

    #[test]
    fn a_line_between_the_messages_is_no_message() {
        let line = |content: Value| MessageRecord {
            conversation: ConversationId::new("c"),
            id: MessageId::new("started"),
            sender: UserId::new("@a:s"),
            timestamp: Timestamp::from_millis(5),
            event_id: None,
            content,
        };
        let members = |change| TimelineNote::Members {
            users: vec![UserId::new("@b:s"), UserId::new("@c:s")],
            change,
            by_operator: true,
        };
        let of_members =
            |change| json!({ "type": "members", "users": ["@b:s", "@c:s"], "change": change, "by_operator": true });
        let renamed = TimelineNote::Renamed { name: "闲聊".into() };
        for (note, written) in [
            (TimelineNote::ChatStarted, json!({ "type": "chat_started" })),
            (TimelineNote::PeerLeft, json!({ "type": "peer_left" })),
            (TimelineNote::ServerBlocked, json!({ "type": "server_blocked" })),
            (TimelineNote::PeerConfirmed, json!({ "type": "peer_confirmed" })),
            (members(MemberChange::Invited), of_members("invited")),
            (members(MemberChange::Removed), of_members("removed")),
            (members(MemberChange::Banned), of_members("banned")),
            (renamed, json!({ "type": "renamed", "name": "闲聊" })),
            (TimelineNote::Encrypted, json!({ "type": "encrypted" })),
        ] {
            let plain = line(json!({}));
            let said = note.clone();
            let mut noted = MessageRecord::of_note(plain.conversation, plain.id, plain.sender, plain.timestamp, said);
            assert_eq!(noted, line(json!({ "org.usir.note": written })));
            assert!(noted.is_note() && noted.recalled_by().is_none());
            assert_eq!(noted.note(), Some(note.clone()));
            let sent_at = Some(Timestamp::from_millis(4));
            assert!(noted.set_marks(&Marks {
                sent_at,
                ..Marks::default()
            }));
            assert_eq!((noted.note(), noted.marks().sent_at), (Some(note), sent_at));
            // Whoever had the old key could have written it into the backup.
            assert!(noted.mark_from_old_backup());
            assert!(noted.is_note());
            assert_eq!(noted.note(), None);
        }
        // A later version of the app wrote it.
        let later = line(json!({ "org.usir.note": { "type": "moved", "to": "c2" } }));
        assert!(later.is_note());
        assert_eq!(later.note(), None);
        for content in [
            json!({ "msgtype": "m.text", "body": "hello", "org.usir.note": { "type": "peer_left" } }),
            json!({ "org.usir.recalled": "sender" }),
            json!({}),
            json!("org.usir.note"),
        ] {
            let said = line(content);
            assert!(!said.is_note(), "{}", said.content);
            assert_eq!(said.note(), None);
        }
    }

    #[test]
    fn a_sender_cannot_set_the_marks_of_this_phone() {
        let came = |content: Value| {
            let mut record = MessageRecord {
                conversation: ConversationId::new("c"),
                id: MessageId::new("m"),
                sender: UserId::new("@a:s"),
                timestamp: Timestamp::from_millis(5),
                event_id: None,
                content,
            };
            record.remove_marks();
            assert_eq!((record.recalled_by(), record.is_from_old_backup()), (None, false));
            assert_eq!((record.marks(), record.is_note()), (Marks::default(), false));
            record.content
        };
        assert_eq!(came(json!({ "org.usir.recalled": "operator" })), json!({}));
        assert_eq!(came(json!({ "org.usir.note": { "type": "peer_left" } })), json!({}));
        let said = json!({ "msgtype": "m.text", "body": "hi", "org.usir.dm": { "org.usir.recalled": "sender" } });
        let mut marked = said.clone();
        marked["org.usir.recalled"] = json!("admin");
        marked["org.usir.unproven"] = json!("old_backup");
        marked["org.usir.note"] = json!({ "type": "server_blocked" });
        marked["org.usir.local"] = json!({ "gap": "g", "of_a_later_version": true });
        assert_eq!(came(marked), said, "nothing else changes");
        assert_eq!(came(json!("org.usir.recalled")), json!("org.usir.recalled"));
    }

    fn nested(levels: usize) -> Value {
        (0..levels).fold(json!(1.1), |inner, _| json!([inner]))
    }

    #[test]
    fn values_come_back_or_are_refused() {
        for value in [
            json!(null),
            json!({ "a": [0.1, -1, u64::MAX, "\u{1f600}"] }),
            nested(127),
        ] {
            assert!(comes_back(&value));
        }
        assert!(!comes_back(&nested(128)));
        // With the feature `raw_value` of serde_json, which another crate of
        // the app turns on, this is read as `[1]`.
        let marked = json!({ "$serde_json::private::RawValue": "[1]" });
        let read: Value = serde_json::from_str(&marked.to_string()).unwrap();
        assert_eq!(comes_back(&marked), read == marked);
    }
}
