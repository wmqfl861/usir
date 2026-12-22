// SPDX-License-Identifier: AGPL-3.0-only

//! The local archive: the authoritative record of conversations and
//! messages on the phone. The UI only reads the archive.
//!
//! Defined by WP3. The real implementation is the SQLCipher archive in
//! `usir-store`; the fake is `usir_testkit::archive::MemoryArchive`. Both run
//! the conformance suite in `usir_testkit::archive::conformance`.
//!
//! This minimal version by 0B has conversations, messages kept once per
//! message ID, windows of a timeline, unread counts, settings and
//! module-private records. Writes are grouped into one transaction with
//! [`Archive::commit`]; after a commit every subscriber gets its changes.
//!
//! Still to add by WP3: attachments and their keys, drafts, caches of
//! communities and members, tables per module with their own upgrade
//! scripts run by the migrator, export and import for backups, opening an
//! archive read-only, and the size statistics.

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ConversationId, EventId, MessageId, Result, RoomId, Timestamp, UserId};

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

    /// Every code of this module.
    pub const ALL: &[&str] = &[KEY_MISSING, UNREADABLE, TOO_NEW, STORAGE_FULL, BUSY];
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
}

/// One write in a transaction.
#[derive(Clone, Debug, PartialEq)]
pub enum Mutation {
    /// Adds a conversation or replaces it.
    PutConversation(ConversationRecord),
    /// Deletes a conversation with its messages and unread count.
    DeleteConversation(ConversationId),
    /// Adds a message unless its conversation already has one with this ID;
    /// a message that arrives on two paths is kept once.
    InsertMessage(MessageRecord),
    /// Adds a message or replaces the one with this ID.
    PutMessage(MessageRecord),
    /// Deletes a message; does nothing if there is none.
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
    /// A message was replaced.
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

/// The local archive.
#[async_trait]
pub trait Archive: Send + Sync {
    /// Applies all `mutations` in order as one transaction: all of them or
    /// none. Fails with `NotFound` when a message, a deletion of a message
    /// or an unread count refers to a conversation that does not exist at
    /// that point. Returns the changes, in order, without no-ops; every
    /// subscriber then gets the same list.
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>>;

    /// One conversation.
    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>>;

    /// All conversations, newest activity first, then by ID.
    async fn conversations(&self) -> Result<Vec<ConversationRecord>>;

    /// One message.
    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>>;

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
}
