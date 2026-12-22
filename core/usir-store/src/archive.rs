// SPDX-License-Identifier: AGPL-3.0-only

//! [`SqlArchive`]: the archive in one SQLCipher file.
//!
//! One thread writes and a few read, each with its own connection. In WAL
//! mode the readers see the last commit and never wait for the writer, so
//! the UI scrolls while a long history comes in.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::stream::BoxStream;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, TransactionBehavior, params};
use serde_json::Value;
use usir_types::archive::{
    ArchiveChange, ConversationKind, ConversationRecord, MessageRecord, Mutation, Window, codes,
};
use usir_types::{
    Archive, ConversationId, ErrorKind, EventId, MessageId, Result, Rng, RoomId, SecretStore, Timestamp, UserId,
    UsirError,
};

use crate::connection::{self, Access, ArchiveKey, error};
use crate::migrate::{Module, migrate};
use crate::worker::Workers;

/// Every module with tables in the archive.
const MODULES: &[Module] = &[Module {
    name: "archive",
    scripts: &[include_str!("schema/archive_1.sql")],
}];

/// The archive's file in its directory. SQLite keeps `-wal` and `-shm`
/// files next to it.
const FILE_NAME: &str = "archive.db";

/// One for a window that the user waits for, one for whatever else reads.
const READERS: usize = 2;

/// Where an archive is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveConfig {
    /// The directory of the archive's files; created if there is none.
    pub dir: PathBuf,
    /// The name of the archive's key in the [`SecretStore`].
    pub key_name: String,
}

/// The [`Archive`] in a SQLCipher file. Dropping it waits for the writes
/// that were handed over and closes the file.
pub struct SqlArchive {
    /// Closed before the writer: the last connection to close moves the WAL
    /// into the file, which only the writer may do.
    readers: Workers,
    writer: Workers,
    subscribers: Subscribers,
}

type Subscribers = Arc<Mutex<Vec<UnboundedSender<Vec<ArchiveChange>>>>>;

impl SqlArchive {
    /// Opens the archive of `config`, and brings its tables up to date. If
    /// there is none, creates it with a new key from `rng`, which goes into
    /// `secrets` first.
    ///
    /// Fails, and leaves the files as they are:
    /// - with [`codes::KEY_MISSING`] when there is an archive but no key:
    ///   a new key would not open it;
    /// - with [`codes::UNREADABLE`] when the key does not open the file, or
    ///   the file is damaged;
    /// - with [`codes::TOO_NEW`] when a newer version of the app wrote it.
    pub async fn open(config: &ArchiveConfig, secrets: &dyn SecretStore, rng: &dyn Rng) -> Result<Self> {
        fs::create_dir_all(&config.dir).map_err(|e| file_error("create the directory", &e))?;
        let path = config.dir.join(FILE_NAME);
        let key = archive_key(&path, &config.key_name, secrets, rng).await?;
        let writer = {
            let (path, key) = (path.clone(), key.clone());
            Workers::start("archive-write", 1, move || {
                let mut conn = connection::open(&path, &key, Access::Write)?;
                migrate(&mut conn, MODULES)?;
                Ok(conn)
            })
            .await?
        };
        let readers = Workers::start("archive-read", READERS, move || {
            connection::open(&path, &key, Access::Read)
        })
        .await?;
        Ok(Self {
            readers,
            writer,
            subscribers: Subscribers::default(),
        })
    }

    /// Runs `read` in a transaction, so that all its queries see the same
    /// commit.
    async fn read<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Transaction<'_>) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T> {
        self.readers
            .run(move |conn| {
                conn.transaction()
                    .and_then(|tx| read(&tx))
                    .map_err(|e| error("read", &e))
            })
            .await
    }
}

/// The key of the archive at `path`: the one in `secrets`, or a new one if
/// there is neither a key nor an archive.
async fn archive_key(path: &Path, name: &str, secrets: &dyn SecretStore, rng: &dyn Rng) -> Result<ArchiveKey> {
    if let Some(secret) = secrets.get(name).await? {
        return ArchiveKey::from_secret(secret);
    }
    match fs::metadata(path) {
        Ok(file) if file.len() > 0 => {
            return Err(UsirError::new(
                ErrorKind::NotFound,
                codes::KEY_MISSING,
                "there is an archive, but no key for it",
            ));
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(file_error("look for the archive", &e)),
        _ => {}
    }
    let key = ArchiveKey::generate(rng);
    secrets.put(name, key.secret()).await?;
    Ok(key)
}

/// The path stays out: it can have the account's name in it.
fn file_error(step: &str, err: &io::Error) -> UsirError {
    UsirError::internal(format!("archive: {step}: {:?}", err.kind()))
}

#[async_trait]
impl Archive for SqlArchive {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        let subscribers = Arc::clone(&self.subscribers);
        self.writer
            .run(move |conn| {
                let tx = conn
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(|e| error("begin", &e))?;
                let mut changes = Vec::new();
                for mutation in mutations {
                    apply(&tx, mutation, &mut changes)?;
                }
                tx.commit().map_err(|e| error("commit", &e))?;
                // Here, so that subscribers get the commits in their order.
                if !changes.is_empty() {
                    subscribers
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .retain(|subscriber| subscriber.unbounded_send(changes.clone()).is_ok());
                }
                Ok(changes)
            })
            .await
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>> {
        let id = id.clone();
        self.read(move |tx| conversation(tx, &id)).await
    }

    async fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        self.read(|tx| {
            tx.prepare_cached(
                "SELECT id, kind, room_id, last_activity, data FROM archive_conversation
                 ORDER BY last_activity DESC, id",
            )?
            .query_map([], conversation_row)?
            .collect()
        })
        .await
    }

    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>> {
        let (conversation, id) = (conversation.clone(), id.clone());
        self.read(move |tx| match key_of(tx, &conversation)? {
            Some(key) => message(tx, key, &conversation, &id),
            None => Ok(None),
        })
        .await
    }

    async fn messages(&self, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>> {
        let id = conversation.clone();
        self.read(move |tx| {
            let Some(key) = key_of(tx, &id)? else {
                return Ok(Err(no_conversation(&id)));
            };
            Ok(messages(tx, key, &id, window)?.ok_or_else(|| UsirError::not_found("no anchor message")))
        })
        .await?
    }

    async fn unread(&self, conversation: &ConversationId) -> Result<u32> {
        let id = conversation.clone();
        self.read(move |tx| Ok(unread(tx, &id)?.unwrap_or(0))).await
    }

    async fn total_unread(&self) -> Result<u64> {
        self.read(|tx| {
            tx.prepare_cached("SELECT unread FROM archive_conversation WHERE unread > 0")?
                .query_map([], |row| row.get::<_, u32>(0))?
                .map(|count| count.map(u64::from))
                .sum()
        })
        .await
    }

    async fn setting(&self, key: &str) -> Result<Option<Value>> {
        let key = key.to_owned();
        self.read(move |tx| setting(tx, &key)).await
    }

    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>> {
        let (module, key) = (module.to_owned(), key.to_owned());
        self.read(move |tx| {
            tx.prepare_cached("SELECT value FROM archive_record WHERE module = ?1 AND key = ?2")?
                .query_row(params![module, key], |row| row.get(0))
                .optional()
        })
        .await
    }

    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let (module, prefix) = (module.to_owned(), prefix.to_owned());
        self.read(move |tx| {
            // The keys with the prefix stand together, from the prefix on.
            tx.prepare_cached("SELECT key, value FROM archive_record WHERE module = ?1 AND key >= ?2 ORDER BY key")?
                .query_map(params![module, prefix], |row| Ok((row.get(0)?, row.get(1)?)))?
                .take_while(|row: &rusqlite::Result<(String, _)>| {
                    row.as_ref().map_or(true, |(key, _)| key.starts_with(&prefix))
                })
                .collect()
        })
        .await
    }

    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        let (sender, receiver) = unbounded();
        self.subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(sender);
        receiver.boxed()
    }
}

/// Applies one mutation. What changes nothing adds no change.
fn apply(tx: &Transaction<'_>, mutation: Mutation, changes: &mut Vec<ArchiveChange>) -> Result<()> {
    let failed = |e| error("write", &e);
    let change = match mutation {
        Mutation::PutConversation(record) => put_conversation(tx, &record)
            .map_err(failed)?
            .then_some(ArchiveChange::ConversationPut { id: record.id }),
        Mutation::DeleteConversation(id) => tx
            .prepare_cached("DELETE FROM archive_conversation WHERE id = ?1")
            .and_then(|mut delete| delete.execute([id.as_str()]))
            .map_err(failed)?
            .gt(&0)
            .then_some(ArchiveChange::ConversationDeleted { id }),
        Mutation::InsertMessage(record) => {
            let key = require_conversation(tx, &record.conversation)?;
            insert_message(tx, key, &record).map_err(failed)?.then(|| added(record))
        }
        Mutation::PutMessage(record) => {
            let key = require_conversation(tx, &record.conversation)?;
            match message(tx, key, &record.conversation, &record.id).map_err(failed)? {
                Some(existing) if existing == record => None,
                Some(_) => {
                    replace_message(tx, key, &record).map_err(failed)?;
                    Some(ArchiveChange::MessageUpdated {
                        conversation: record.conversation,
                        id: record.id,
                    })
                }
                None => insert_message(tx, key, &record).map_err(failed)?.then(|| added(record)),
            }
        }
        Mutation::DeleteMessage { conversation, id } => {
            let key = require_conversation(tx, &conversation)?;
            tx.prepare_cached("DELETE FROM archive_message WHERE conversation = ?1 AND id = ?2")
                .and_then(|mut delete| delete.execute(params![key, id.as_str()]))
                .map_err(failed)?
                .gt(&0)
                .then_some(ArchiveChange::MessageDeleted { conversation, id })
        }
        Mutation::SetUnread { conversation, count } => {
            let before = unread(tx, &conversation).map_err(failed)?;
            if before.ok_or_else(|| no_conversation(&conversation))? == count {
                None
            } else {
                tx.prepare_cached("UPDATE archive_conversation SET unread = ?2 WHERE id = ?1")
                    .and_then(|mut update| update.execute(params![conversation.as_str(), count]))
                    .map_err(failed)?;
                Some(ArchiveChange::UnreadChanged { conversation, count })
            }
        }
        Mutation::SetSetting { key, value } => set_setting(tx, &key, value.as_ref())
            .map_err(failed)?
            .then_some(ArchiveChange::SettingChanged { key }),
        Mutation::SetRecord { module, key, value } => set_record(tx, &module, &key, value.as_deref())
            .map_err(failed)?
            .then_some(ArchiveChange::RecordChanged { module, key }),
    };
    changes.extend(change);
    Ok(())
}

fn added(record: MessageRecord) -> ArchiveChange {
    ArchiveChange::MessageAdded {
        conversation: record.conversation,
        id: record.id,
    }
}

fn no_conversation(id: &ConversationId) -> UsirError {
    UsirError::not_found(format!("no conversation {id}"))
}

// -- conversations ----------------------------------------------------------------

/// The key of a conversation's row, which its messages refer to.
fn key_of(tx: &Connection, id: &ConversationId) -> rusqlite::Result<Option<i64>> {
    tx.prepare_cached("SELECT key FROM archive_conversation WHERE id = ?1")?
        .query_row([id.as_str()], |row| row.get(0))
        .optional()
}

fn require_conversation(tx: &Connection, id: &ConversationId) -> Result<i64> {
    key_of(tx, id)
        .map_err(|e| error("find the conversation", &e))?
        .ok_or_else(|| no_conversation(id))
}

fn conversation(tx: &Connection, id: &ConversationId) -> rusqlite::Result<Option<ConversationRecord>> {
    tx.prepare_cached("SELECT id, kind, room_id, last_activity, data FROM archive_conversation WHERE id = ?1")?
        .query_row([id.as_str()], conversation_row)
        .optional()
}

fn conversation_row(row: &Row<'_>) -> rusqlite::Result<ConversationRecord> {
    Ok(ConversationRecord {
        id: ConversationId::new(row.get::<_, String>(0)?),
        kind: kind_from(row, 1)?,
        room_id: row.get::<_, Option<String>>(2)?.map(RoomId::new),
        last_activity: Timestamp::from_millis(row.get(3)?),
        data: json_from(row, 4)?,
    })
}

/// Adds or replaces a conversation, whose messages and unread count stay;
/// `false` if it was there like this.
fn put_conversation(tx: &Connection, record: &ConversationRecord) -> rusqlite::Result<bool> {
    if conversation(tx, &record.id)?.as_ref() == Some(record) {
        return Ok(false);
    }
    tx.prepare_cached(
        "INSERT INTO archive_conversation (id, kind, room_id, last_activity, data) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (id) DO UPDATE SET kind = excluded.kind, room_id = excluded.room_id,
             last_activity = excluded.last_activity, data = excluded.data",
    )?
    .execute(params![
        record.id.as_str(),
        kind_name(record.kind),
        record.room_id.as_ref().map(RoomId::as_str),
        record.last_activity.as_millis(),
        record.data.to_string(),
    ])?;
    Ok(true)
}

fn unread(tx: &Connection, id: &ConversationId) -> rusqlite::Result<Option<u32>> {
    tx.prepare_cached("SELECT unread FROM archive_conversation WHERE id = ?1")?
        .query_row([id.as_str()], |row| row.get(0))
        .optional()
}

fn kind_name(kind: ConversationKind) -> &'static str {
    match kind {
        ConversationKind::Channel => "channel",
        ConversationKind::Direct => "direct",
    }
}

fn kind_from(row: &Row<'_>, column: usize) -> rusqlite::Result<ConversationKind> {
    match row.get_ref(column)?.as_str()? {
        "channel" => Ok(ConversationKind::Channel),
        "direct" => Ok(ConversationKind::Direct),
        _ => Err(invalid(column, "an unknown kind of conversation")),
    }
}

// -- messages ---------------------------------------------------------------------

const MESSAGE_COLUMNS: &str = "timestamp, id, sender, event_id, content";

fn message_row(row: &Row<'_>, conversation: &ConversationId) -> rusqlite::Result<MessageRecord> {
    Ok(MessageRecord {
        conversation: conversation.clone(),
        timestamp: Timestamp::from_millis(row.get(0)?),
        id: MessageId::new(row.get::<_, String>(1)?),
        sender: UserId::new(row.get::<_, String>(2)?),
        event_id: row.get::<_, Option<String>>(3)?.map(EventId::new),
        content: json_from(row, 4)?,
    })
}

fn message(
    tx: &Connection,
    key: i64,
    conversation: &ConversationId,
    id: &MessageId,
) -> rusqlite::Result<Option<MessageRecord>> {
    tx.prepare_cached(&format!(
        "SELECT {MESSAGE_COLUMNS} FROM archive_message WHERE conversation = ?1 AND id = ?2"
    ))?
    .query_row(params![key, id.as_str()], |row| message_row(row, conversation))
    .optional()
}

/// Selects at most `?2` messages of the conversation `?1` in the order of
/// the timeline or against it, beyond the message with the time `?3` and
/// the ID `?4` if there is an `anchor`.
fn window_query(anchor: bool, newest_first: bool) -> String {
    let (beyond, order) = match newest_first {
        true => ("<", "timestamp DESC, id DESC"),
        false => (">", "timestamp, id"),
    };
    let beyond = match anchor {
        true => format!("AND (timestamp, id) {beyond} (?3, ?4)"),
        false => String::new(),
    };
    format!("SELECT {MESSAGE_COLUMNS} FROM archive_message WHERE conversation = ?1 {beyond} ORDER BY {order} LIMIT ?2")
}

/// A window of the timeline, oldest first; `None` if its anchor is missing.
fn messages(
    tx: &Connection,
    key: i64,
    conversation: &ConversationId,
    window: Window,
) -> rusqlite::Result<Option<Vec<MessageRecord>>> {
    // The place in the timeline that the window starts from, and which way.
    let (anchor, limit, newest_first) = match window {
        Window::Latest { limit } => (None, limit, true),
        Window::Before { anchor, limit } => (Some(anchor), limit, true),
        Window::After { anchor, limit } => (Some(anchor), limit, false),
    };
    let mut select = tx.prepare_cached(&window_query(anchor.is_some(), newest_first))?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let row = |row: &Row<'_>| message_row(row, conversation);
    let mut found: Vec<MessageRecord> = match anchor {
        None => select
            .query_map(params![key, limit], row)?
            .collect::<rusqlite::Result<_>>()?,
        Some(anchor) => {
            let time: Option<i64> = tx
                .prepare_cached("SELECT timestamp FROM archive_message WHERE conversation = ?1 AND id = ?2")?
                .query_row(params![key, anchor.as_str()], |row| row.get(0))
                .optional()?;
            let Some(time) = time else {
                return Ok(None);
            };
            select
                .query_map(params![key, limit, time, anchor.as_str()], row)?
                .collect::<rusqlite::Result<_>>()?
        }
    };
    if newest_first {
        found.reverse();
    }
    Ok(Some(found))
}

/// Adds a message; `false` if the conversation has one with this ID.
fn insert_message(tx: &Connection, key: i64, record: &MessageRecord) -> rusqlite::Result<bool> {
    let added = tx
        .prepare_cached(
            "INSERT INTO archive_message (conversation, timestamp, id, sender, event_id, content)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO NOTHING",
        )?
        .execute(message_params(key, record))?;
    Ok(added > 0)
}

fn replace_message(tx: &Connection, key: i64, record: &MessageRecord) -> rusqlite::Result<usize> {
    tx.prepare_cached(
        "UPDATE archive_message SET timestamp = ?2, sender = ?4, event_id = ?5, content = ?6
         WHERE conversation = ?1 AND id = ?3",
    )?
    .execute(message_params(key, record))
}

fn message_params(key: i64, record: &MessageRecord) -> impl rusqlite::Params {
    (
        key,
        record.timestamp.as_millis(),
        record.id.as_str(),
        record.sender.as_str(),
        record.event_id.as_ref().map(EventId::as_str),
        record.content.to_string(),
    )
}

// -- settings and records ---------------------------------------------------------

fn setting(tx: &Connection, key: &str) -> rusqlite::Result<Option<Value>> {
    tx.prepare_cached("SELECT value FROM archive_setting WHERE key = ?1")?
        .query_row([key], |row| json_from(row, 0))
        .optional()
}

/// Sets or removes a setting; `false` if it was so.
fn set_setting(tx: &Connection, key: &str, value: Option<&Value>) -> rusqlite::Result<bool> {
    let Some(value) = value else {
        return Ok(tx
            .prepare_cached("DELETE FROM archive_setting WHERE key = ?1")?
            .execute([key])?
            > 0);
    };
    if setting(tx, key)?.as_ref() == Some(value) {
        return Ok(false);
    }
    tx.prepare_cached(
        "INSERT INTO archive_setting (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )?
    .execute([key, &value.to_string()])?;
    Ok(true)
}

/// Sets or removes a record; `false` if it was so.
fn set_record(tx: &Connection, module: &str, key: &str, value: Option<&[u8]>) -> rusqlite::Result<bool> {
    let changed = match value {
        Some(value) => tx
            .prepare_cached(
                "INSERT INTO archive_record (module, key, value) VALUES (?1, ?2, ?3)
                 ON CONFLICT (module, key) DO UPDATE SET value = excluded.value WHERE value <> excluded.value",
            )?
            .execute(params![module, key, value])?,
        None => tx
            .prepare_cached("DELETE FROM archive_record WHERE module = ?1 AND key = ?2")?
            .execute([module, key])?,
    };
    Ok(changed > 0)
}

// -- columns ----------------------------------------------------------------------

fn json_from(row: &Row<'_>, column: usize) -> rusqlite::Result<Value> {
    serde_json::from_str(row.get_ref(column)?.as_str()?).map_err(|_| invalid(column, "not JSON"))
}

/// A value that this version never writes.
fn invalid(column: usize, why: &'static str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, why.into())
}

#[cfg(test)]
mod tests {
    use usir_testkit::platform::{MemorySecretStore, SeededRng};

    use super::*;

    const KEY: &str = "key";

    /// A new archive in a directory of its own.
    async fn archive() -> (tempfile::TempDir, ArchiveConfig, MemorySecretStore) {
        let dir = tempfile::tempdir().unwrap();
        let config = ArchiveConfig {
            dir: dir.path().to_owned(),
            key_name: KEY.to_owned(),
        };
        let secrets = MemorySecretStore::default();
        SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await.unwrap();
        (dir, config, secrets)
    }

    /// The archive's file without the archive.
    async fn file(config: &ArchiveConfig, secrets: &MemorySecretStore) -> Connection {
        let key = ArchiveKey::from_secret(secrets.get(KEY).await.unwrap().unwrap()).unwrap();
        connection::open(&config.dir.join(FILE_NAME), &key, Access::Write).unwrap()
    }

    /// An app that went back to an earlier version says so and leaves the
    /// archive alone; the newer version still opens it.
    #[test]
    fn an_older_app_leaves_the_archive_alone() {
        usir_testkit::block_on(async {
            let (_dir, config, secrets) = archive().await;
            let conn = file(&config, &secrets).await;
            let version: i64 = conn
                .query_row(
                    "SELECT version FROM schema_version WHERE module = 'archive'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            let set_version = |version: i64| {
                conn.execute("UPDATE schema_version SET version = ?1", [version])
                    .unwrap()
            };
            set_version(version + 1);
            let refused = SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await;
            let err = refused.err().expect("a newer archive");
            assert_eq!((err.kind, err.code.as_str()), (ErrorKind::Unsupported, codes::TOO_NEW));
            set_version(version);
            assert!(SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await.is_ok());
        });
    }

    /// Every query that a screen waits for goes straight to its rows: it
    /// looks at no others and sorts nothing.
    #[test]
    fn windows_are_read_in_place() {
        usir_testkit::block_on(async {
            let (_dir, config, secrets) = archive().await;
            let conn = file(&config, &secrets).await;
            for sql in [
                window_query(false, true),
                window_query(true, true),
                window_query(true, false),
                "SELECT timestamp FROM archive_message WHERE conversation = ?1 AND id = ?2".to_owned(),
                "DELETE FROM archive_message WHERE conversation = ?1 AND id = ?2".to_owned(),
                "SELECT key FROM archive_conversation WHERE id = ?1".to_owned(),
                "SELECT key, value FROM archive_record WHERE module = ?1 AND key >= ?2 ORDER BY key".to_owned(),
            ] {
                let mut explain = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
                let nulls = vec![rusqlite::types::Null; explain.parameter_count()];
                let plan: Vec<String> = explain
                    .query_map(rusqlite::params_from_iter(nulls), |row| row.get("detail"))
                    .unwrap()
                    .collect::<rusqlite::Result<_>>()
                    .unwrap();
                assert!(!plan.is_empty(), "{sql}");
                for step in plan {
                    assert!(step.starts_with("SEARCH "), "{sql}: {step}");
                }
            }
        });
    }
}
