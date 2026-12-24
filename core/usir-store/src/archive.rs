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
    ArchiveChange, ArchiveRow, ConversationKind, ConversationRecord, Imported, MessageRecord, Mutation, Window, codes,
    draft_record,
};
use usir_types::secret_store::codes::LOST;
use usir_types::{
    Archive, ConversationId, ErrorKind, EventId, MessageId, Result, Rng, RoomId, SecretStore, Timestamp, UserId,
    UsirError,
};

use crate::claim::Claim;
use crate::connection::{self, Access, ArchiveKey, error};
use crate::migrate::{Module, is_current, migrate};
use crate::worker::{Occupied, Workers};

/// Every module with tables in the archive.
const MODULES: &[Module] = &[Module {
    name: "archive",
    scripts: &[
        include_str!("schema/archive_1.sql"),
        include_str!("schema/archive_2.sql"),
    ],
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
    /// `None` when it is open only to be read ([`Self::open_to_read`]).
    writer: Option<Workers>,
    subscribers: Subscribers,
    /// Given up once both are closed.
    claim: Claim,
}

type Subscribers = Arc<Mutex<Vec<UnboundedSender<Vec<ArchiveChange>>>>>;

/// Nothing is written into the archive as long as this is here, which keeps
/// it open.
pub struct Paused {
    /// Dropped first: the archive waits for its writer.
    _writer: Occupied,
    _archive: Arc<SqlArchive>,
}

impl SqlArchive {
    /// Opens the archive of `config`, and brings its tables up to date. If
    /// there is none, creates it with a new key from `rng`, which goes into
    /// `secrets` first.
    ///
    /// Fails, and leaves the files as they are:
    /// - with [`codes::KEY_MISSING`] when there is an archive but no key, or
    ///   one that nobody will ever read again ([`LOST`]): a new key would not
    ///   open it;
    /// - with [`codes::UNREADABLE`] when the key does not open the file, or
    ///   the file is damaged;
    /// - with [`codes::TOO_NEW`] when a newer version of the app wrote it;
    /// - with [`codes::BUSY`] while it is open, in this process at once and in
    ///   another one after some seconds;
    /// - with the error of `secrets` when the key cannot be read right now.
    pub async fn open(config: &ArchiveConfig, secrets: &dyn SecretStore, rng: &dyn Rng) -> Result<Self> {
        let dir = fs::create_dir_all(&config.dir).and_then(|()| config.dir.canonicalize());
        let dir = dir.map_err(|e| file_error("create the directory", &e))?;
        let path = config.dir.join(FILE_NAME);
        let claim = Claim::take(dir, Access::Write, || connection::check_header(&path))?;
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
            writer: Some(writer),
            subscribers: Subscribers::default(),
            claim,
        })
    }

    /// Opens the archive of `config` to look something up beside whoever has
    /// it open, in this process or in another one. It shows each commit as
    /// soon as that is done. What would change the archive fails with
    /// `Unsupported`, and [`Archive::changes`] tells nothing.
    ///
    /// `None` while there is nothing to look at: no archive, no key that
    /// opens it, or tables that another version of the app made. Only opening
    /// the app changes that; this leaves everything as it is.
    ///
    /// For a moment, such as for a notification: as long as it is open, the
    /// log of the commits may grow, and iOS may end a process that it suspends
    /// meanwhile.
    ///
    /// Fails with [`codes::UNREADABLE`] as [`Self::open`] does, and with
    /// [`codes::BUSY`] while the archive is being made or brought up to date
    /// for more than some seconds.
    pub async fn open_to_read(config: &ArchiveConfig, secrets: &dyn SecretStore) -> Result<Option<Self>> {
        let path = config.dir.join(FILE_NAME);
        // SQLite makes an empty file first.
        match fs::metadata(&path) {
            Ok(file) if file.len() > 0 => {}
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(file_error("look for the archive", &e)),
            _ => return Ok(None),
        }
        let Some(key) = kept_key(&config.key_name, secrets).await? else {
            return Ok(None);
        };
        let dir = config
            .dir
            .canonicalize()
            .map_err(|e| file_error("find the archive", &e))?;
        let claim = Claim::take(dir, Access::Read, || connection::check_header(&path))?;
        let readers = Workers::start("archive-look", 1, move || connection::open(&path, &key, Access::Read)).await?;
        if !readers.run(|conn| is_current(conn, MODULES)).await? {
            return Ok(None);
        }
        Ok(Some(Self {
            readers,
            writer: None,
            subscribers: Subscribers::default(),
            claim,
        }))
    }

    /// Where it is. For small files beside it that go with it, and that others
    /// write than whoever has it open to write.
    pub fn dir(&self) -> &Path {
        self.claim.dir()
    }

    fn writer(&self) -> Result<&Workers> {
        let writer = self.writer.as_ref();
        writer.ok_or_else(|| UsirError::unsupported("archive: it is open only to be read"))
    }

    /// Moves the log of the last commits into the archive's file and empties
    /// it. For when the app goes to the background: a damaged log loses
    /// commits, and what was deleted stands in the file until then.
    pub async fn settle(&self) -> Result<()> {
        self.writer()?
            .run(|conn| empty_log(conn).map_err(|e| error("empty the log", &e)))
            .await
    }

    /// Does what [`Self::settle`] does, and then writes nothing until the
    /// answer is dropped; what is handed over waits for that. For a system
    /// that freezes the app and ends it when that happens in the middle of a
    /// write, as iOS does.
    pub async fn pause(self: &Arc<Self>) -> Result<Paused> {
        // A log that stays as it is does no harm.
        let writer = self.writer()?.occupy(|conn| drop(empty_log(conn)));
        Ok(Paused {
            _writer: writer.await?,
            _archive: Arc::clone(self),
        })
    }

    /// Hands `changes` to every subscriber. On the writer's thread, so that
    /// they get the commits in their order.
    fn publish(subscribers: &Subscribers, changes: &[ArchiveChange]) {
        if changes.is_empty() {
            return;
        }
        subscribers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|subscriber| subscriber.unbounded_send(changes.to_vec()).is_ok());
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

/// The key of an archive in `secrets`; `None` also for one that nobody will
/// ever read again, which is gone just the same.
async fn kept_key(name: &str, secrets: &dyn SecretStore) -> Result<Option<ArchiveKey>> {
    match secrets.get(name).await {
        Ok(secret) => secret.map(ArchiveKey::from_secret).transpose(),
        Err(e) if e.code == LOST => Ok(None),
        Err(e) => Err(e),
    }
}

/// The key of the archive at `path`: the one in `secrets`, or a new one if
/// there is neither a key nor an archive.
async fn archive_key(path: &Path, name: &str, secrets: &dyn SecretStore, rng: &dyn Rng) -> Result<ArchiveKey> {
    if let Some(key) = kept_key(name, secrets).await? {
        return Ok(key);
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

/// Moves the log into the file.
fn empty_log(conn: &Connection) -> rusqlite::Result<()> {
    conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
}

/// The path stays out: it can have the account's name in it.
fn file_error(step: &str, err: &io::Error) -> UsirError {
    UsirError::internal(format!("archive: {step}: {:?}", err.kind()))
}

#[async_trait]
impl Archive for SqlArchive {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        let subscribers = Arc::clone(&self.subscribers);
        self.writer()?
            .run(move |conn| {
                for mutation in &mutations {
                    mutation.check()?;
                }
                let tx = conn
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(|e| error("begin", &e))?;
                let mut changes = Vec::new();
                for mutation in mutations {
                    apply(&tx, mutation, &mut changes)?;
                }
                tx.commit().map_err(|e| error("commit", &e))?;
                Self::publish(&subscribers, &changes);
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
            .filter_map(readable)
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

    async fn message_of_event(&self, conversation: &ConversationId, event: &EventId) -> Result<Option<MessageRecord>> {
        let (conversation, event) = (conversation.clone(), event.clone());
        self.read(move |tx| match key_of(tx, &conversation)? {
            Some(key) => message_of_event(tx, key, &conversation, &event),
            None => Ok(None),
        })
        .await
    }

    async fn messages_stamped(&self, conversation: &ConversationId, stamp: &str) -> Result<Vec<MessageRecord>> {
        let (conversation, stamp) = (conversation.clone(), stamp.to_owned());
        self.read(move |tx| {
            let Some(key) = key_of(tx, &conversation)? else {
                return Ok(Vec::new());
            };
            tx.prepare_cached(&stamped_query())?
                .query_map(params![key, stamp], |row| message_row(row, &conversation))?
                .filter_map(readable)
                .collect()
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

    async fn export(&self, after: Option<&ArchiveRow>, limit: usize) -> Result<Vec<ArchiveRow>> {
        let after = after.cloned();
        self.read(move |tx| export(tx, after.as_ref(), limit)).await
    }

    async fn import(&self, rows: Vec<ArchiveRow>) -> Result<Imported> {
        let subscribers = Arc::clone(&self.subscribers);
        self.writer()?
            .run(move |conn| {
                let tx = conn
                    .transaction_with_behavior(TransactionBehavior::Immediate)
                    .map_err(|e| error("begin", &e))?;
                let mut changes = Vec::new();
                let mut skipped = 0;
                for row in rows {
                    if !row.is_carried() || !add(&tx, row, &mut changes).map_err(|e| error("import", &e))? {
                        skipped += 1;
                    }
                }
                tx.commit().map_err(|e| error("commit", &e))?;
                Self::publish(&subscribers, &changes);
                Ok(Imported {
                    added: changes.len() as u64,
                    skipped,
                })
            })
            .await
    }
}

/// Applies one mutation. What changes nothing adds no change.
fn apply(tx: &Transaction<'_>, mutation: Mutation, changes: &mut Vec<ArchiveChange>) -> Result<()> {
    let failed = |e| error("write", &e);
    let change = match mutation {
        Mutation::PutConversation(record) => put_conversation(tx, &record)
            .map_err(failed)?
            .then_some(ArchiveChange::ConversationPut { id: record.id }),
        Mutation::DeleteConversation(id) => {
            let (module, key) = draft_record(&id);
            if set_record(tx, module, &key, None).map_err(failed)? {
                let module = module.to_owned();
                changes.push(ArchiveChange::RecordChanged { module, key });
            }
            tx.prepare_cached("DELETE FROM archive_conversation WHERE id = ?1")
                .and_then(|mut delete| delete.execute([id.as_str()]))
                .map_err(failed)?
                .gt(&0)
                .then_some(ArchiveChange::ConversationDeleted { id })
        }
        Mutation::InsertMessage(record) => {
            let key = require_conversation(tx, &record.conversation)?;
            insert_message(tx, key, &record).map_err(failed)?.then(|| added(record))
        }
        Mutation::PutMessage(record) => {
            let key = require_conversation(tx, &record.conversation)?;
            if message(tx, key, &record.conversation, &record.id)
                .map_err(failed)?
                .as_ref()
                == Some(&record)
            {
                None
            } else if insert_message(tx, key, &record).map_err(failed)? {
                Some(added(record))
            } else {
                replace_message(tx, key, &record).map_err(failed)?;
                Some(ArchiveChange::MessageUpdated {
                    conversation: record.conversation,
                    id: record.id,
                })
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
        Mutation::PutFile { .. }
        | Mutation::SetFileNote { .. }
        | Mutation::DeleteFile { .. }
        | Mutation::ClearFiles { .. }
        | Mutation::TrimCopies { .. } => return Err(UsirError::unsupported("files")),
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

/// Whether the conversation with this key is a channel.
fn is_channel(tx: &Connection, key: i64) -> rusqlite::Result<bool> {
    let kind: String = tx
        .prepare_cached("SELECT kind FROM archive_conversation WHERE key = ?1")?
        .query_row([key], |row| row.get(0))?;
    Ok(kind == kind_name(ConversationKind::Channel))
}

fn require_conversation(tx: &Connection, id: &ConversationId) -> Result<i64> {
    key_of(tx, id)
        .map_err(|e| error("find the conversation", &e))?
        .ok_or_else(|| no_conversation(id))
}

fn conversation(tx: &Connection, id: &ConversationId) -> rusqlite::Result<Option<ConversationRecord>> {
    at_most_one(
        tx.prepare_cached("SELECT id, kind, room_id, last_activity, data FROM archive_conversation WHERE id = ?1")?
            .query_row([id.as_str()], conversation_row),
    )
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
    let sql = format!("SELECT {MESSAGE_COLUMNS} FROM archive_message WHERE conversation = ?1 AND id = ?2");
    at_most_one(
        tx.prepare_cached(&sql)?
            .query_row(params![key, id.as_str()], |row| message_row(row, conversation)),
    )
}

/// Selects the message of the conversation `?1` that is the event `?2` but
/// has another ID.
///
/// This query and [`stamped_query`] name their index: on its own SQLite takes
/// every conversation for one of a few messages, and reads all of it.
fn event_query() -> String {
    format!(
        "SELECT {MESSAGE_COLUMNS} FROM archive_message INDEXED BY archive_message_event
         WHERE conversation = ?1 AND event_id = ?2 AND event_id <> id"
    )
}

fn message_of_event(
    tx: &Connection,
    key: i64,
    conversation: &ConversationId,
    event: &EventId,
) -> rusqlite::Result<Option<MessageRecord>> {
    let found = message(tx, key, conversation, &MessageId::of_event(event))?;
    if let Some(found) = found.filter(|found| found.event_id.as_ref() == Some(event)) {
        return Ok(Some(found));
    }
    let mut select = tx.prepare_cached(&event_query())?;
    at_most_one(select.query_row(params![key, event.as_str()], |row| message_row(row, conversation)))
}

/// Selects the messages of the conversation `?1` with the stamp `?2`.
fn stamped_query() -> String {
    let stamp = "json_extract(content, '$.\"org.usir.local\".stamp')";
    format!(
        "SELECT {MESSAGE_COLUMNS} FROM archive_message INDEXED BY archive_message_stamp
         WHERE conversation = ?1 AND {stamp} = ?2 AND {stamp} IS NOT NULL ORDER BY timestamp, id"
    )
}

/// Selects the messages of the conversation `?1` in the order of the
/// timeline or against it, beyond the message with the time `?2` and the ID
/// `?3` if there is an `anchor`. A reader stops when it has enough.
fn window_query(anchor: bool, newest_first: bool) -> String {
    let (beyond, order) = match newest_first {
        true => ("<", "timestamp DESC, id DESC"),
        false => (">", "timestamp, id"),
    };
    let beyond = match anchor {
        true => format!("AND (timestamp, id) {beyond} (?2, ?3)"),
        false => String::new(),
    };
    format!("SELECT {MESSAGE_COLUMNS} FROM archive_message WHERE conversation = ?1 {beyond} ORDER BY {order}")
}

/// A window of the timeline, oldest first; `None` if its anchor is missing.
fn messages(
    tx: &Connection,
    key: i64,
    conversation: &ConversationId,
    window: Window,
) -> rusqlite::Result<Option<Vec<MessageRecord>>> {
    let place_of = |anchor: MessageId| -> rusqlite::Result<Option<(i64, MessageId)>> {
        let time = tx
            .prepare_cached("SELECT timestamp FROM archive_message WHERE conversation = ?1 AND id = ?2")?
            .query_row(params![key, anchor.as_str()], |row| row.get(0))
            .optional()?;
        Ok(time.map(|time| (time, anchor)))
    };
    // The place in the timeline that the window starts from, and which way.
    let (place, limit, newest_first) = match window {
        Window::Latest { limit } => (None, limit, true),
        Window::Before { anchor, limit } => match place_of(anchor)? {
            None => return Ok(None),
            place => (place, limit, true),
        },
        Window::After { anchor, limit } => match place_of(anchor)? {
            None => return Ok(None),
            place => (place, limit, false),
        },
        Window::Since { position, limit } => match position.as_millis().checked_add(1) {
            None => return Ok(Some(Vec::new())),
            // Every ID comes after the empty one.
            Some(next) => (Some((next, MessageId::new(""))), limit, false),
        },
    };
    let mut select = tx.prepare_cached(&window_query(place.is_some(), newest_first))?;
    let row = |row: &Row<'_>| message_row(row, conversation);
    let mut found: Vec<MessageRecord> = match place {
        None => select
            .query_map([key], row)?
            .filter_map(readable)
            .take(limit)
            .collect::<rusqlite::Result<_>>()?,
        Some((time, id)) => select
            .query_map(params![key, time, id.as_str()], row)?
            .filter_map(readable)
            .take(limit)
            .collect::<rusqlite::Result<_>>()?,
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
    at_most_one(
        tx.prepare_cached("SELECT value FROM archive_setting WHERE key = ?1")?
            .query_row([key], |row| json_from(row, 0)),
    )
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

// -- backup files -----------------------------------------------------------------

const SETTINGS_AFTER: &str = "SELECT key, value FROM archive_setting WHERE key > ?1 ORDER BY key";
const RECORDS_AFTER: &str = "SELECT module, key, value FROM archive_record
    WHERE (module, key) > (?1, ?2) ORDER BY module, key";
const CONVERSATION_AFTER: &str = "SELECT id, kind, room_id, last_activity, data FROM archive_conversation
    WHERE id > ?1 ORDER BY id";

/// The rows of a backup file after `after`, at most `limit`. No ID and no
/// key is empty, so the empty text stands for the start.
fn export(tx: &Connection, after: Option<&ArchiveRow>, limit: usize) -> rusqlite::Result<Vec<ArchiveRow>> {
    let mut rows = Vec::new();
    let (mut setting, mut record) = (Some(""), Some(("", "")));
    // The last conversation that is begun, and the last of its messages.
    let (mut begun, mut message, mut unread_next) = (None, None, false);
    match after {
        None => {}
        Some(ArchiveRow::Setting { key, .. }) => setting = Some(key.as_str()),
        Some(ArchiveRow::Record { module, key, .. }) => {
            (setting, record) = (None, Some((module.as_str(), key.as_str())));
        }
        Some(ArchiveRow::Conversation(last)) => {
            (setting, record, begun, unread_next) = (None, None, Some(last.id.clone()), true);
        }
        Some(ArchiveRow::Unread { conversation, .. }) => {
            (setting, record, begun) = (None, None, Some(conversation.clone()));
        }
        Some(ArchiveRow::Message(last)) => {
            (setting, record, begun) = (None, None, Some(last.conversation.clone()));
            message = Some((last.timestamp.as_millis(), last.id.clone()));
        }
    }
    if let Some(after) = setting {
        let mut select = tx.prepare_cached(SETTINGS_AFTER)?;
        let found = select.query_map([after], |row| {
            Ok(ArchiveRow::Setting {
                key: row.get(0)?,
                value: json_from(row, 1)?,
            })
        })?;
        take_carried(found, limit, &mut rows)?;
    }
    if let Some((module, key)) = record {
        let mut select = tx.prepare_cached(RECORDS_AFTER)?;
        let found = select.query_map([module, key], |row| {
            Ok(ArchiveRow::Record {
                module: row.get(0)?,
                key: row.get(1)?,
                value: row.get(2)?,
            })
        })?;
        take_carried(found, limit, &mut rows)?;
    }
    while rows.len() < limit {
        if let Some(conversation) = &begun
            && let Some(key) = key_of(tx, conversation)?
        {
            if unread_next && let Some(count @ 1..) = unread(tx, conversation)? {
                rows.push(ArchiveRow::Unread {
                    conversation: conversation.clone(),
                    count,
                });
            }
            let mut select = tx.prepare_cached(&window_query(message.is_some(), false))?;
            let row = |row: &Row<'_>| message_row(row, conversation).map(ArchiveRow::Message);
            let found = match &message {
                None => select.query_map([key], row)?,
                Some((time, id)) => select.query_map(params![key, time, id.as_str()], row)?,
            };
            let left = limit - rows.len();
            for found in found.filter_map(readable).take(left) {
                rows.push(found?);
            }
        }
        if rows.len() == limit {
            break;
        }
        let after = begun.as_ref().map_or("", ConversationId::as_str);
        let next = tx
            .prepare_cached(CONVERSATION_AFTER)?
            .query_map([after], conversation_row)?
            .find_map(readable)
            .transpose()?;
        let Some(next) = next else {
            break;
        };
        (begun, message, unread_next) = (Some(next.id.clone()), None, true);
        rows.push(ArchiveRow::Conversation(next));
    }
    Ok(rows)
}

/// Adds to `rows` what a backup file takes along of `found`, until there
/// are `limit`.
fn take_carried(
    found: impl Iterator<Item = rusqlite::Result<ArchiveRow>>,
    limit: usize,
    rows: &mut Vec<ArchiveRow>,
) -> rusqlite::Result<()> {
    let carried = found
        .filter_map(readable)
        .filter(|row| row.as_ref().map_or(true, ArchiveRow::is_carried));
    let left = limit - rows.len();
    for row in carried.take(left) {
        rows.push(row?);
    }
    Ok(())
}

/// Adds `row` unless there is something in its place; `false` when it is of
/// a conversation that is not there.
fn add(tx: &Connection, row: ArchiveRow, changes: &mut Vec<ArchiveChange>) -> rusqlite::Result<bool> {
    let change = match row {
        ArchiveRow::Setting { key, value } => tx
            .prepare_cached("INSERT INTO archive_setting (key, value) VALUES (?1, ?2) ON CONFLICT DO NOTHING")?
            .execute([&key, &value.to_string()])?
            .gt(&0)
            .then_some(ArchiveChange::SettingChanged { key }),
        ArchiveRow::Record { module, key, value } => tx
            .prepare_cached(
                "INSERT INTO archive_record (module, key, value) VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            )?
            .execute(params![module, key, value])?
            .gt(&0)
            .then_some(ArchiveChange::RecordChanged { module, key }),
        ArchiveRow::Conversation(record) => match key_of(tx, &record.id)? {
            Some(_) => None,
            None => put_conversation(tx, &record)?.then_some(ArchiveChange::ConversationPut { id: record.id }),
        },
        ArchiveRow::Unread { conversation, count } => {
            let Some(key) = key_of(tx, &conversation)? else {
                return Ok(false);
            };
            tx.prepare_cached(
                "UPDATE archive_conversation SET unread = ?2 WHERE key = ?1 AND unread = 0 AND ?2 > 0
                 AND NOT EXISTS (SELECT 1 FROM archive_message WHERE conversation = ?1)",
            )?
            .execute(params![key, count])?
            .gt(&0)
            .then_some(ArchiveChange::UnreadChanged { conversation, count })
        }
        ArchiveRow::Message(record) => {
            let Some(key) = key_of(tx, &record.conversation)? else {
                return Ok(false);
            };
            let is_there = match &record.event_id {
                Some(event) if is_channel(tx, key)? => {
                    message_of_event(tx, key, &record.conversation, event)?.is_some()
                }
                _ => false,
            };
            (!is_there && insert_message(tx, key, &record)?).then(|| added(record))
        }
    };
    changes.extend(change);
    Ok(true)
}

// -- columns ----------------------------------------------------------------------

fn json_from(row: &Row<'_>, column: usize) -> rusqlite::Result<Value> {
    serde_json::from_str(row.get_ref(column)?.as_str()?).map_err(|_| invalid(column, "not JSON"))
}

/// Leaves out a row with a value that this version never writes, so that it
/// takes nothing else with it.
fn readable<T>(row: rusqlite::Result<T>) -> Option<rusqlite::Result<T>> {
    match row {
        Err(rusqlite::Error::FromSqlConversionFailure(..)) => None,
        row => Some(row),
    }
}

/// The row of a query for one; `None` as well when it is not [`readable`].
fn at_most_one<T>(row: rusqlite::Result<T>) -> rusqlite::Result<Option<T>> {
    readable(row).map_or(Ok(None), OptionalExtension::optional)
}

/// A value that this version never writes.
fn invalid(column: usize, why: &'static str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, why.into())
}

#[cfg(test)]
mod tests {
    use usir_testkit::platform::{MemorySecretStore, SeededRng};
    use usir_types::SecretBytes;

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

    async fn look(config: &ArchiveConfig, secrets: &MemorySecretStore) -> Option<SqlArchive> {
        SqlArchive::open_to_read(config, secrets).await.unwrap()
    }

    /// An app that went back to an earlier version says so and leaves the
    /// archive alone; the newer version still opens it. Only that version
    /// reads it, also where nobody opens the app.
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
            assert!(look(&config, &secrets).await.is_none());
            set_version(version - 1);
            assert!(look(&config, &secrets).await.is_none());
            set_version(version);
            assert!(look(&config, &secrets).await.is_some());
            assert!(SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await.is_ok());
        });
    }

    /// Whether this process holds the lock on the archive's file that
    /// everybody holds who has it open.
    #[cfg(target_os = "linux")]
    fn is_locked(config: &ArchiveConfig) -> bool {
        use std::os::unix::fs::MetadataExt;
        // Without opening the file, and so without taking the lock away.
        let inode = fs::metadata(config.dir.join(FILE_NAME)).unwrap().ino();
        let (owner, range) = (format!(" {} ", std::process::id()), format!(":{inode} 1073741826 "));
        // The kernel gives the list piece by piece: while other tests take
        // and leave their locks, one that is there can be missing.
        (0..20).any(|_| {
            let locks = fs::read_to_string("/proc/locks").unwrap();
            locks.lines().any(|lock| lock.contains(&owner) && lock.contains(&range))
        })
    }

    /// Without its lock, another process could take the log of the commits
    /// from the app. SQLite looks twice since its version 3.51, but asks
    /// everybody all the same to leave its locks alone.
    #[cfg(target_os = "linux")]
    #[test]
    fn whoever_comes_second_leaves_the_first_its_lock() {
        usir_testkit::block_on(async {
            let (_dir, config, secrets) = archive().await;
            assert!(!is_locked(&config));
            let app = SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await.unwrap();
            assert!(is_locked(&config));
            for _ in 0..2 {
                look(&config, &secrets).await.unwrap();
                assert!(is_locked(&config));
            }
            drop(app);
            assert!(!is_locked(&config));

            let look = look(&config, &secrets).await.unwrap();
            assert!(is_locked(&config));
            for _ in 0..2 {
                let app = SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await.unwrap();
                assert!(is_locked(&config));
                drop(app);
                assert!(is_locked(&config));
            }
            drop(look);
            assert!(!is_locked(&config));
        });
    }

    /// Set for a process that opens the archive in this directory to write,
    /// with this key in hexadecimal, and says what comes of it.
    const OTHERS_DIR: &str = "USIR_TEST_ARCHIVE_DIR";
    const OTHERS_KEY: &str = "USIR_TEST_ARCHIVE_KEY";

    /// The app was opened while somebody looked something up, and is in the
    /// middle of a commit: another process waits for its end, and gives up
    /// after some seconds.
    #[test]
    fn nobody_else_writes_into_a_commit() {
        if let (Some(dir), Ok(key)) = (std::env::var_os(OTHERS_DIR), std::env::var(OTHERS_KEY)) {
            let config = ArchiveConfig {
                dir: dir.into(),
                key_name: KEY.to_owned(),
            };
            let digits = |n| u8::from_str_radix(&key[2 * n..2 * n + 2], 16).unwrap();
            let key = SecretBytes::new((0..key.len() / 2).map(digits).collect());
            return usir_testkit::block_on(async {
                let secrets = MemorySecretStore::default();
                secrets.put(KEY, key).await.unwrap();
                let opened = SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await;
                println!("it says {}", opened.err().map_or("yes".to_owned(), |err| err.code));
            });
        }
        usir_testkit::block_on(async {
            let (_dir, config, secrets) = archive().await;
            let key = secrets.get(KEY).await.unwrap().unwrap();
            let key: String = key.expose().iter().map(|byte| format!("{byte:02x}")).collect();
            let others = || {
                let test = "archive::tests::nobody_else_writes_into_a_commit";
                let run = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", test, "--nocapture"])
                    .env(OTHERS_DIR, &config.dir)
                    .env(OTHERS_KEY, &key)
                    .output()
                    .unwrap();
                String::from_utf8(run.stdout).unwrap()
            };
            let look = look(&config, &secrets).await.unwrap();
            let app = SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await.unwrap();
            let writer = app.writer().unwrap();
            let commit = writer.occupy(|conn| conn.execute_batch("BEGIN IMMEDIATE").unwrap());
            let commit = commit.await.unwrap();
            assert!(others().contains(&format!("it says {}", codes::BUSY)));
            drop(commit);
            let end = writer.run(|conn| conn.execute_batch("COMMIT").map_err(|e| error("commit", &e)));
            end.await.unwrap();
            assert!(others().contains("it says yes"));
            assert!(look.conversations().await.unwrap().is_empty());
        });
    }

    /// A value that an earlier version let in and nobody can read takes
    /// nothing else with it, neither in a window nor in a backup file.
    #[test]
    fn a_value_that_cannot_be_read_takes_nothing_with_it() {
        usir_testkit::block_on(async {
            let (_dir, config, secrets) = archive().await;
            let open = async || SqlArchive::open(&config, &secrets, &SeededRng::new(1)).await.unwrap();
            let conversation = |id: &str| ConversationRecord {
                id: ConversationId::new(id),
                kind: ConversationKind::Channel,
                room_id: None,
                last_activity: Timestamp::from_millis(1),
                data: Value::Null,
            };
            let message = |id: &str, at: i64| MessageRecord {
                conversation: ConversationId::new("a"),
                id: MessageId::new(id),
                sender: UserId::new("@alice:hs1.usir.test"),
                timestamp: Timestamp::from_millis(at),
                event_id: None,
                content: Value::Null,
            };
            let setting = |key: &str| Mutation::SetSetting {
                key: key.to_owned(),
                value: Some(Value::Null),
            };
            let kept = open().await;
            kept.commit(vec![
                setting("privacy.a"),
                setting("privacy.b"),
                Mutation::PutConversation(conversation("a")),
                Mutation::PutConversation(conversation("b")),
                Mutation::InsertMessage(message("m1", 1)),
                Mutation::InsertMessage(message("m2", 2)),
                Mutation::InsertMessage(message("m3", 3)),
            ])
            .await
            .unwrap();
            drop(kept);
            let conn = file(&config, &secrets).await;
            let deep = "[".repeat(200) + &"]".repeat(200);
            conn.execute("UPDATE archive_message SET content = ?1 WHERE id = 'm2'", [&deep])
                .unwrap();
            conn.execute("UPDATE archive_conversation SET data = ?1 WHERE id = 'b'", [&deep])
                .unwrap();
            conn.execute("UPDATE archive_setting SET value = ?1 WHERE key = 'privacy.a'", [&deep])
                .unwrap();
            drop(conn);

            let kept = open().await;
            let a = ConversationId::new("a");
            let latest = kept.messages(&a, Window::Latest { limit: 2 }).await.unwrap();
            assert_eq!(
                latest,
                [message("m1", 1), message("m3", 3)],
                "as many as there are to show"
            );
            let anchor = MessageId::new("m2");
            let after = Window::After {
                anchor: anchor.clone(),
                limit: 5,
            };
            assert_eq!(kept.messages(&a, after).await.unwrap(), [message("m3", 3)]);
            assert_eq!(kept.message(&a, &anchor).await.unwrap(), None);
            assert_eq!(kept.conversations().await.unwrap(), [conversation("a")]);
            assert_eq!(kept.setting("privacy.a").await.unwrap(), None);
            assert_eq!(
                kept.export(None, 100).await.unwrap(),
                [
                    ArchiveRow::Setting {
                        key: "privacy.b".to_owned(),
                        value: Value::Null
                    },
                    ArchiveRow::Conversation(conversation("a")),
                    ArchiveRow::Message(message("m1", 1)),
                    ArchiveRow::Message(message("m3", 3)),
                ]
            );
            // Something else can take its place.
            let changes = kept.commit(vec![Mutation::PutMessage(message("m2", 2))]).await.unwrap();
            assert_eq!(changes.len(), 1);
            assert_eq!(kept.message(&a, &anchor).await.unwrap(), Some(message("m2", 2)));
        });
    }

    /// Every query that a screen waits for goes straight to its rows: it
    /// looks at no others and sorts nothing. So does each step of an export.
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
                event_query(),
                stamped_query(),
                "SELECT key FROM archive_conversation WHERE id = ?1".to_owned(),
                "SELECT kind FROM archive_conversation WHERE key = ?1".to_owned(),
                "SELECT key, value FROM archive_record WHERE module = ?1 AND key >= ?2 ORDER BY key".to_owned(),
                SETTINGS_AFTER.to_owned(),
                RECORDS_AFTER.to_owned(),
                CONVERSATION_AFTER.to_owned(),
            ] {
                let mut explain = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
                let nulls = vec![rusqlite::types::Null; explain.parameter_count()];
                let plan: Vec<String> = explain
                    .query_map(rusqlite::params_from_iter(nulls), |row| row.get("detail"))
                    .unwrap()
                    .collect::<rusqlite::Result<_>>()
                    .unwrap();
                assert!(plan.iter().all(|step| step.starts_with("SEARCH ")), "{sql}: {plan:?}");
                // A parameter that does not lead to the rows only picks from
                // those that are read anyway.
                let leading = plan[0].matches('?').count();
                assert_eq!(leading, explain.parameter_count(), "{sql}: {plan:?}");
            }
        });
    }
}
