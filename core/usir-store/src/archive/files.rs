// SPDX-License-Identifier: AGPL-3.0-only

//! The tables of the files: what each of them belongs to, and what is left to
//! do with it. What is in them is up to [`super::contents`].

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, Params, Row, params};
use serde_json::Value;
use usir_types::archive::{ArchiveChange, FileOwner, FileRecord, FileRole, FileSpace};
use usir_types::{ConversationId, FileId, MessageId, Result, SecretBytes, UsirError};

use super::contents::{Contents, Loose, no_file};
use super::{at_most_one, invalid, json_from, key_of, message, readable, require_conversation};
use crate::chunks::FileKey;
use crate::connection::error;

/// What a transaction does with files besides their rows. It comes true once
/// the transaction is committed ([`Self::come_true`]).
pub(super) struct Moves<'a> {
    contents: &'a Contents,
    /// They belonged to nothing, and have a row now.
    owned: Vec<FileId>,
    /// Nobody needs what is in them any more.
    gone: HashSet<FileId>,
}

impl<'a> Moves<'a> {
    pub(super) fn new(contents: &'a Contents) -> Self {
        Self {
            contents,
            owned: Vec::new(),
            gone: HashSet::new(),
        }
    }

    pub(super) fn come_true(self) {
        self.contents.moved(self.owned, self.gone);
    }

    /// A file that belongs to nothing, as this transaction sees it.
    fn loose(&self, id: &FileId) -> Option<Loose> {
        match self.gone.contains(id) {
            true => None,
            false => self.contents.loose(id),
        }
    }

    /// Deletes the rows that `condition` selects. Answers the messages that
    /// they belonged to.
    fn delete(&mut self, tx: &Connection, condition: &str, params: impl Params) -> rusqlite::Result<Vec<MessageId>> {
        let mut messages = Vec::new();
        let mut delete = tx.prepare_cached(&delete_query(condition))?;
        let mut rows = delete.query(params)?;
        while let Some(row) = rows.next()? {
            self.gone.insert(FileId::new(row.get::<_, String>(0)?));
            messages.extend(row.get::<_, Option<String>>(1)?.map(MessageId::new));
        }
        Ok(messages)
    }
}

fn delete_query(condition: &str) -> String {
    format!("DELETE FROM archive_file WHERE {condition} RETURNING id, message")
}

fn failed(err: rusqlite::Error) -> UsirError {
    error("write", &err)
}

// -- what a commit does -----------------------------------------------------------

/// Another one in the place of the file `?4`: that of the message `?2` in the
/// conversation `?1`, a small one or not (`?3`).
const OTHER_OF_MESSAGE: &str = "conversation = ?1 AND message = ?2 AND (role = 'small') = ?3 AND id <> ?4";
const OTHER_COPY: &str = "copy = ?1 AND id <> ?2";
const OF_MESSAGE: &str = "conversation = ?1 AND message = ?2";
const OF_CONVERSATION: &str = "conversation = ?1 AND message IS NOT NULL";
const TO_CLEAR: &str = "conversation = ?1 AND message IS NOT NULL AND role = ?2
    AND NOT EXISTS (SELECT 1 FROM archive_file_note WHERE file = archive_file.key)";

/// Says what a file belongs to.
pub(super) fn put(
    tx: &Connection,
    id: FileId,
    owner: FileOwner,
    moves: &mut Moves<'_>,
    changes: &mut Vec<ArchiveChange>,
) -> Result<()> {
    let conversation = match &owner {
        FileOwner::Message { conversation, id, .. } => Some(require_message(tx, conversation, id)?),
        FileOwner::Copy { .. } => None,
    };
    let before = file(tx, &id).map_err(failed)?.map(|record| record.owner);
    let loose = match &before {
        Some(before) if *before == owner => return Ok(()),
        Some(_) => None,
        None => Some(moves.loose(&id).ok_or_else(no_file)?),
    };
    let (message, role, copy) = match &owner {
        FileOwner::Message { id, role, .. } => (Some(id.as_str()), Some(*role), None),
        FileOwner::Copy { name } => (None, None, Some(name.as_str())),
    };
    let others = match (message, role) {
        (Some(message), Some(role)) => {
            let place = params![conversation, message, role == FileRole::Small, id.as_str()];
            moves.delete(tx, OTHER_OF_MESSAGE, place)
        }
        _ => moves.delete(tx, OTHER_COPY, params![copy, id.as_str()]),
    };
    others.map_err(failed)?;
    let written = match loose {
        Some(Loose { key, size }) => {
            moves.owned.push(id.clone());
            tx.prepare_cached(
                "INSERT INTO archive_file (id, conversation, message, role, copy, secret, size)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )
            .and_then(|mut insert| {
                let role = role.map(role_name);
                insert.execute(params![
                    id.as_str(),
                    conversation,
                    message,
                    role,
                    copy,
                    key.expose(),
                    size
                ])
            })
        }
        None => tx
            .prepare_cached(
                "UPDATE archive_file SET conversation = ?2, message = ?3, role = ?4, copy = ?5 WHERE id = ?1",
            )
            .and_then(|mut update| {
                update.execute(params![id.as_str(), conversation, message, role.map(role_name), copy])
            }),
    };
    written.map_err(failed)?;
    for owner in before.into_iter().chain([owner]) {
        changed(owner, changes);
    }
    Ok(())
}

/// The key of the conversation. Fails when the message is not there or was
/// taken back.
fn require_message(tx: &Connection, conversation: &ConversationId, id: &MessageId) -> Result<i64> {
    let key = require_conversation(tx, conversation)?;
    match message(tx, key, conversation, id).map_err(failed)? {
        Some(message) if message.recalled_by().is_none() => Ok(key),
        _ => Err(UsirError::not_found("no message for a file")),
    }
}

/// The files of `owner` are not what they were.
fn changed(owner: FileOwner, changes: &mut Vec<ArchiveChange>) {
    if let FileOwner::Message { conversation, id, .. } = owner {
        ArchiveChange::files_changed(changes, conversation, id);
    }
}

/// Notes with a file what a module still has to do with it.
pub(super) fn note(tx: &Connection, id: &FileId, module: &str, value: Option<&Value>, moves: &Moves<'_>) -> Result<()> {
    let key: Option<i64> = tx
        .prepare_cached("SELECT key FROM archive_file WHERE id = ?1")
        .and_then(|mut select| select.query_row([id.as_str()], |row| row.get(0)).optional())
        .map_err(failed)?;
    let Some(key) = key else {
        return match moves.loose(id) {
            Some(_) => Err(UsirError::invalid_input("a note with a file that belongs to nothing")),
            None => Ok(()),
        };
    };
    let written = match value {
        Some(value) => tx
            .prepare_cached(
                "INSERT INTO archive_file_note (module, file, value) VALUES (?1, ?2, ?3)
                 ON CONFLICT (module, file) DO UPDATE SET value = excluded.value",
            )
            .and_then(|mut insert| insert.execute(params![module, key, value.to_string()])),
        None => tx
            .prepare_cached("DELETE FROM archive_file_note WHERE module = ?1 AND file = ?2")
            .and_then(|mut delete| delete.execute(params![module, key])),
    };
    written.map(drop).map_err(failed)
}

/// Deletes a file, whether or not it belongs to something.
pub(super) fn delete(
    tx: &Connection,
    id: FileId,
    moves: &mut Moves<'_>,
    changes: &mut Vec<ArchiveChange>,
) -> Result<()> {
    if let Some(record) = file(tx, &id).map_err(failed)? {
        moves.delete(tx, "id = ?1", [id.as_str()]).map_err(failed)?;
        changed(record.owner, changes);
    } else if moves.loose(&id).is_some() {
        moves.gone.insert(id);
    }
    Ok(())
}

/// Deletes the files of a message, with which they go.
pub(super) fn delete_of_message(
    tx: &Connection,
    conversation: i64,
    id: &MessageId,
    moves: &mut Moves<'_>,
) -> Result<()> {
    let deleted = moves.delete(tx, OF_MESSAGE, params![conversation, id.as_str()]);
    deleted.map(drop).map_err(failed)
}

/// Deletes the files of a conversation, with which they go.
pub(super) fn delete_of_conversation(tx: &Connection, id: &ConversationId, moves: &mut Moves<'_>) -> Result<()> {
    let deleted = key_of(tx, id).and_then(|key| match key {
        Some(key) => moves.delete(tx, OF_CONVERSATION, [key]).map(drop),
        None => Ok(()),
    });
    deleted.map_err(failed)
}

/// Deletes the files of this role in a conversation that no module needs.
pub(super) fn clear(
    tx: &Connection,
    conversation: &ConversationId,
    role: FileRole,
    moves: &mut Moves<'_>,
    changes: &mut Vec<ArchiveChange>,
) -> Result<()> {
    let Some(key) = key_of(tx, conversation).map_err(failed)? else {
        return Ok(());
    };
    let cleared = moves.delete(tx, TO_CLEAR, params![key, role_name(role)]);
    let mut messages = cleared.map_err(failed)?;
    messages.sort();
    for message in messages {
        ArchiveChange::files_changed(changes, conversation.clone(), message);
    }
    Ok(())
}

/// Deletes copies, the oldest first, until those that are left have at most
/// `bytes` together.
pub(super) fn trim(tx: &Connection, bytes: u64, moves: &mut Moves<'_>) -> Result<()> {
    let copies = tx
        .prepare_cached("SELECT id, coalesce(size, 0) FROM archive_file WHERE copy IS NOT NULL ORDER BY key")
        .and_then(|mut select| {
            select
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<Vec<(String, u64)>>>()
        })
        .map_err(failed)?;
    let mut left: u64 = copies.iter().map(|(_, size)| size).sum();
    for (id, size) in copies {
        if left <= bytes {
            break;
        }
        left -= size;
        moves.delete(tx, "id = ?1", [id]).map_err(failed)?;
    }
    Ok(())
}

/// All bytes of a file are there now. Fails when it is gone.
pub(super) fn complete(
    tx: &Connection,
    id: &FileId,
    size: u64,
    moves: &Moves<'_>,
    changes: &mut Vec<ArchiveChange>,
) -> Result<()> {
    if moves.contents.complete(id, size) {
        return Ok(());
    }
    let record = file(tx, id).map_err(failed)?.ok_or_else(no_file)?;
    tx.prepare_cached("UPDATE archive_file SET size = ?2 WHERE id = ?1")
        .and_then(|mut update| update.execute(params![id.as_str(), size]))
        .map_err(failed)?;
    changed(record.owner, changes);
    Ok(())
}

// -- what there is ----------------------------------------------------------------

/// Selects files, with `FROM` and what comes after it in `rest`.
fn select(rest: &str) -> String {
    format!(
        "SELECT file.key, file.id, file.size, conversation.id, file.message, file.role, file.copy
         FROM {rest}"
    )
}

/// The files that `condition` selects, in this order.
fn files_where(condition: &str) -> String {
    select(&format!(
        "archive_file AS file LEFT JOIN archive_conversation AS conversation ON conversation.key = file.conversation
         WHERE {condition}"
    ))
}

/// The files that have a note of the module `?1`, the first one to come first.
fn noted_query() -> String {
    select(
        "archive_file_note AS note JOIN archive_file AS file ON file.key = note.file
         LEFT JOIN archive_conversation AS conversation ON conversation.key = file.conversation
         WHERE note.module = ?1 ORDER BY note.file",
    )
}

const AFTER: &str = "file.id > ?1 AND file.message IS NOT NULL AND file.size IS NOT NULL ORDER BY file.id";
const NOTES: &str = "SELECT module, value FROM archive_file_note WHERE file = ?1";

/// A file and the key of its row.
fn file_row(row: &Row<'_>) -> rusqlite::Result<(i64, FileRecord)> {
    let owner = match row.get::<_, Option<String>>(6)? {
        Some(name) => FileOwner::Copy { name },
        None => FileOwner::Message {
            conversation: ConversationId::new(row.get::<_, String>(3)?),
            id: MessageId::new(row.get::<_, String>(4)?),
            role: role_from(row, 5)?,
        },
    };
    let record = FileRecord {
        id: FileId::new(row.get::<_, String>(1)?),
        owner,
        size: row.get(2)?,
        notes: Default::default(),
    };
    Ok((row.get(0)?, record))
}

/// Runs a query for files and adds their notes; the first `limit` of them.
fn found(tx: &Connection, sql: &str, params: impl Params, limit: usize) -> rusqlite::Result<Vec<FileRecord>> {
    let mut select = tx.prepare_cached(sql)?;
    let mut notes = tx.prepare_cached(NOTES)?;
    let rows = select.query_map(params, file_row)?.filter_map(readable).take(limit);
    rows.map(|row| {
        let (key, mut record) = row?;
        record.notes = notes
            .query_map([key], |row| Ok((row.get(0)?, json_from(row, 1)?)))?
            .filter_map(readable)
            .collect::<rusqlite::Result<_>>()?;
        Ok(record)
    })
    .collect()
}

/// A file that belongs to something.
fn file(tx: &Connection, id: &FileId) -> rusqlite::Result<Option<FileRecord>> {
    Ok(found(tx, &files_where("file.id = ?1"), [id.as_str()], 1)?.pop())
}

pub(super) fn of_messages(
    tx: &Connection,
    conversation: &ConversationId,
    messages: &[MessageId],
) -> rusqlite::Result<Vec<FileRecord>> {
    let Some(key) = key_of(tx, conversation)? else {
        return Ok(Vec::new());
    };
    let sql = files_where("file.conversation = ?1 AND file.message = ?2");
    let mut files = Vec::new();
    for message in messages.iter().collect::<HashSet<_>>() {
        files.extend(found(tx, &sql, params![key, message.as_str()], usize::MAX)?);
    }
    Ok(files)
}

pub(super) fn copy(tx: &Connection, name: &str) -> rusqlite::Result<Option<FileRecord>> {
    Ok(found(tx, &files_where("file.copy = ?1"), [name], 1)?.pop())
}

pub(super) fn noted(tx: &Connection, module: &str) -> rusqlite::Result<Vec<FileRecord>> {
    found(tx, &noted_query(), [module], usize::MAX)
}

pub(super) fn after(tx: &Connection, id: &str, limit: usize) -> rusqlite::Result<Vec<FileRecord>> {
    found(tx, &files_where(AFTER), [id], limit)
}

/// `begun` says how many bytes there are of a file that is not complete.
pub(super) fn space(tx: &Connection, begun: impl Fn(&FileId) -> u64) -> rusqlite::Result<Vec<FileSpace>> {
    let mut select = tx.prepare_cached(
        "SELECT conversation.id, file.role, count(file.size), coalesce(sum(file.size), 0),
             CASE WHEN file.size IS NULL THEN file.id END
         FROM archive_file AS file JOIN archive_conversation AS conversation ON conversation.key = file.conversation
         GROUP BY 1, 2, 5 ORDER BY 1, 2",
    )?;
    let rows = select.query_map([], |row| {
        let space = FileSpace {
            conversation: ConversationId::new(row.get::<_, String>(0)?),
            role: role_from(row, 1)?,
            files: row.get(2)?,
            bytes: row.get(3)?,
            begun_bytes: 0,
        };
        Ok((space, row.get::<_, Option<String>>(4)?.map(FileId::new)))
    })?;
    let mut spaces: Vec<FileSpace> = Vec::new();
    for row in rows.filter_map(readable) {
        let (mut space, incomplete) = row?;
        space.begun_bytes = incomplete.as_ref().map_or(0, &begun);
        // Those of the same role stand together.
        match spaces.last_mut() {
            Some(last) if (&last.conversation, last.role) == (&space.conversation, space.role) => {
                last.files += space.files;
                last.bytes += space.bytes;
                last.begun_bytes += space.begun_bytes;
            }
            _ => spaces.push(space),
        }
    }
    Ok(spaces)
}

pub(super) fn copied_bytes(tx: &Connection) -> rusqlite::Result<u64> {
    tx.prepare_cached("SELECT coalesce(sum(size), 0) FROM archive_file WHERE copy IS NOT NULL")?
        .query_row([], |row| row.get(0))
}

/// What it takes to read a file: its key, and how long it is.
pub(super) fn secret(tx: &Connection, id: &FileId) -> rusqlite::Result<Option<Loose>> {
    at_most_one(
        tx.prepare_cached("SELECT secret, size FROM archive_file WHERE id = ?1")?
            .query_row([id.as_str()], |row| {
                let key = FileKey::from_secret(SecretBytes::new(row.get(0)?));
                Ok(Loose {
                    key: key.ok_or_else(|| invalid(0, "not the key of a file"))?,
                    size: row.get(1)?,
                })
            }),
    )
}

/// Those of `names` that no row has. Fails unless all rows can be read.
pub(super) fn without_row(conn: &Connection, mut names: HashSet<String>) -> rusqlite::Result<HashSet<String>> {
    let mut select = conn.prepare("SELECT id FROM archive_file")?;
    let mut rows = select.query([])?;
    while let Some(row) = rows.next()? {
        names.remove(row.get_ref(0)?.as_str()?);
    }
    Ok(names)
}

fn role_name(role: FileRole) -> &'static str {
    match role {
        FileRole::Picture => "picture",
        FileRole::Document => "document",
        FileRole::Voice => "voice",
        FileRole::Small => "small",
    }
}

fn role_from(row: &Row<'_>, column: usize) -> rusqlite::Result<FileRole> {
    let name = row.get_ref(column)?.as_str()?;
    let role = FileRole::ALL.into_iter().find(|role| role_name(*role) == name);
    role.ok_or_else(|| invalid(column, "an unknown role of a file"))
}

/// The queries that have to go straight to their rows, and how many values
/// lead there: that a message is not `NULL` is one as well.
#[cfg(test)]
pub(super) fn queries() -> Vec<(String, usize)> {
    let delete = |(condition, leading)| (delete_query(condition), leading);
    let find = |(condition, leading)| (files_where(condition), leading);
    let deletions = [
        (OTHER_OF_MESSAGE, 3),
        (OTHER_COPY, 1),
        (OF_MESSAGE, 2),
        (OF_CONVERSATION, 2),
        (TO_CLEAR, 2),
        ("id = ?1", 1),
    ];
    let files = [
        ("file.id = ?1", 1),
        ("file.conversation = ?1 AND file.message = ?2", 2),
        ("file.copy = ?1", 1),
        (AFTER, 1),
    ];
    let others = [(noted_query(), 1), (NOTES.to_owned(), 1)];
    let queries = deletions.map(delete).into_iter().chain(files.map(find));
    queries.chain(others).collect()
}
