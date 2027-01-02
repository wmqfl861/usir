// SPDX-License-Identifier: AGPL-3.0-only

//! Copies what can still be read of a damaged archive into a new file, which
//! then takes its place.
//!
//! The pages of the damaged file are read one by one (`pages`), so a damaged
//! one loses what stands on it, and not what it leads to as well. What a row
//! is, its columns say (`rows`, [`Copy::take`]).
//!
//! The app can end at any moment. Until the new file is complete, the damaged
//! one stays as it is. From then on whoever opens the archive next puts the
//! new one in its place first ([`put_in_place`]).

mod pages;
mod rows;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;
use std::thread;

use futures::channel::oneshot;
use rusqlite::types::Value;
use rusqlite::{OptionalExtension, Transaction, params, params_from_iter};
use serde_json::Value as Json;
use usir_types::archive::{ConversationKind, codes};
use usir_types::{ConversationId, ErrorKind, MessageId, Result, SecretStore, Timestamp, UsirError};

use self::pages::Pages;
use self::rows::{Place, Row};
use super::contents::{LEFT_FREE, free_space, sync_directory};
use super::{
    ArchiveConfig, BESIDE, FILE_NAME, MODULES, SqlArchive, empty_log, file_error, kept_key, kind_name, set_setting,
};
use crate::claim::Claim;
use crate::connection::{self, Access, ArchiveKey, error};
use crate::migrate::{migrate, too_new, version};

/// The new file as long as it is being written, and once it is complete.
const NEW: &str = "archive.db.new";
const COMPLETE: &str = "archive.db.repaired";

/// How many pages are copied in one transaction.
const AT_ONCE: usize = 512;

/// How many pages say what is lost before it is told how far that is. It takes
/// longer to look for what such a page names than to copy another one.
const LOOK_AT_ONCE: usize = 32;

/// What became of a damaged archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Repaired {
    /// How many messages it has now.
    pub messages: u64,
    /// The messages that are lost, as far as the rest of the file says that
    /// there were any.
    pub lost: Vec<LostMessage>,
    /// Records of the modules can be lost, or what they keep of a
    /// conversation. They cannot go on as if nothing had happened: a module
    /// that has lost count of what it sent starts to count anew.
    pub is_state_lost: bool,
    /// Settings can be lost.
    pub are_settings_lost: bool,
    /// How many pages of the file were damaged or missing.
    pub damaged_pages: u64,
}

/// A message that an archive has lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LostMessage {
    /// Its conversation, unless that is lost, too.
    pub conversation: Option<ConversationId>,
    /// The message.
    pub id: MessageId,
    /// Its place there.
    pub timestamp: Timestamp,
}

impl SqlArchive {
    /// Copies all that can still be read of the archive of `config` into a new
    /// file, which takes the place of the damaged one; that one is gone then.
    /// `progress` hears how much is done, and how much there is to do, and
    /// stops it with an error. `settings` gives those that the new archive
    /// gets in any case, such as one that says what has happened: the app can
    /// end before it has the answer.
    ///
    /// Nothing changes until the end: when this fails, and when it is dropped
    /// or the app ends before that, the archive stays as it is. Nobody has it
    /// open while this goes on, but for a moment to look something up.
    ///
    /// Fails
    /// - with [`codes::UNREADABLE`] when nothing of it can be read;
    /// - with [`codes::KEY_MISSING`] when there is no key for it;
    /// - with [`codes::TOO_NEW`] when a newer version of the app wrote it;
    /// - with [`codes::BUSY`] while it is open;
    /// - with [`codes::STORAGE_FULL`] when there is no room for the new file;
    /// - with `NotFound` when there is no archive at all;
    /// - with the error of `progress`.
    pub async fn repair(
        config: &ArchiveConfig,
        secrets: &dyn SecretStore,
        progress: impl Fn(u64, u64) -> Result<()> + Send + 'static,
        settings: impl FnOnce(&Repaired) -> Vec<(String, Json)> + Send + 'static,
    ) -> Result<Repaired> {
        let dir = config.dir.canonicalize().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => UsirError::not_found("archive: there is none"),
            _ => file_error("look for the archive", &e),
        })?;
        let look = || put_in_place(&dir).map_err(|e| file_error("put the repaired file in its place", &e));
        let claim = Claim::take(dir.clone(), Access::Write, look)?;
        let Some(key) = kept_key(&config.key_name, secrets).await? else {
            let text = "there is an archive, but no key for it";
            return Err(UsirError::new(ErrorKind::NotFound, codes::KEY_MISSING, text));
        };
        let (answer, repaired) = oneshot::channel();
        let work = move || {
            let answer: oneshot::Sender<Result<Repaired>> = answer;
            let progress = |done, all| match answer.is_canceled() {
                true => Err(UsirError::internal("archive: nobody waits for the repair any more")),
                false => progress(done, all),
            };
            let repaired = repair(&dir, &key, &progress, settings);
            if repaired.is_err() {
                let _ = remove(&dir, NEW);
            }
            // Whoever has the answer may open the archive.
            drop(claim);
            let _ = answer.send(repaired);
        };
        let thread = thread::Builder::new().name("archive-repair".to_owned()).spawn(work);
        thread.map_err(|e| file_error("start the repair", &e))?;
        repaired
            .await
            .map_err(|_| UsirError::internal("archive: the repair stopped"))?
    }
}

/// Puts a new file that is complete in the place of the damaged one, and
/// removes what is there of one that is not. Before anybody opens the archive.
pub(super) fn put_in_place(dir: &Path) -> io::Result<()> {
    remove(dir, NEW)?;
    let complete = dir.join(COMPLETE);
    if !complete.try_exists()? {
        return Ok(());
    }
    // SQLite would take the log of the damaged file for one of the new file.
    // That goes once the storage has the name of the new one.
    sync_directory(dir);
    remove_beside(dir, FILE_NAME)?;
    sync_directory(dir);
    fs::rename(complete, dir.join(FILE_NAME))?;
    sync_directory(dir);
    Ok(())
}

/// Removes the file `name` and those that SQLite keeps next to it.
fn remove(dir: &Path, name: &str) -> io::Result<()> {
    remove_beside(dir, name)?;
    remove_file(&dir.join(name))
}

fn remove_beside(dir: &Path, name: &str) -> io::Result<()> {
    let mut beside = BESIDE.iter().chain(&["-journal"]);
    beside.try_for_each(|end| remove_file(&dir.join(format!("{name}{end}"))))
}

fn remove_file(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn repair(
    dir: &Path,
    key: &ArchiveKey,
    progress: &dyn Fn(u64, u64) -> Result<()>,
    settings: impl FnOnce(&Repaired) -> Vec<(String, Json)>,
) -> Result<Repaired> {
    let failed = |e: &io::Error| file_error("read the damaged file", e);
    let log = dir.join(format!("{FILE_NAME}{}", BESIDE[0]));
    let pages = Pages::open(&dir.join(FILE_NAME), &log, key).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => UsirError::not_found("archive: there is none"),
        _ => failed(&e),
    })?;
    let free = free_space(dir).map_err(|e| file_error("look for free space", &e))?;
    if free < pages.bytes().saturating_add(LEFT_FREE) {
        let text = "archive: no room for a repaired one";
        return Err(UsirError::new(ErrorKind::Conflict, codes::STORAGE_FULL, text));
    }
    let new = dir.join(NEW);
    let mut conn = connection::open(&new, key, Access::Write)?;
    migrate(&mut conn, MODULES)?;
    // The rows come in the order of the pages, and not of what they refer to.
    let refer = |on: bool| conn.pragma_update(None, "foreign_keys", on);
    refer(false).map_err(|e| error("repair", &e))?;
    let mut copy = Copy::default();
    let numbers: Vec<u32> = (1..=pages.count()).collect();
    // To find out what is lost takes up to half as long as the copying.
    let count = u64::from(pages.count());
    let all = count + count / 2;
    for numbers in numbers.chunks(AT_ONCE) {
        progress(numbers.first().map_or(0, |first| u64::from(first - 1)), all)?;
        let tx = conn.transaction().map_err(|e| error("repair", &e))?;
        for &number in numbers {
            copy.page(&tx, number, rows::rows(&pages, number).map_err(|e| failed(&e))?)?;
        }
        tx.commit().map_err(|e| error("repair", &e))?;
    }
    // With another key than the one it was written with, every page looks
    // damaged.
    if copy.damaged.len() == numbers.len() {
        return Err(connection::unreadable("no page of the file can be read"));
    }
    let tx = conn.transaction().map_err(|e| error("repair", &e))?;
    let looks = |done, parts| progress(count + (all - count) * done / parts, all);
    let repaired = copy.finish(&tx, &pages, &looks)?;
    for (key, value) in settings(&repaired) {
        set_setting(&tx, &key, Some(&value)).map_err(|e| error("repair", &e))?;
    }
    tx.commit().map_err(|e| error("repair", &e))?;
    empty_log(&conn).map_err(|e| error("repair", &e))?;
    conn.close().map_err(|(_, e)| error("repair", &e))?;
    progress(all, all)?;
    fs::rename(new, dir.join(COMPLETE)).map_err(|e| file_error("keep the repaired file", &e))?;
    // From here on it counts, also when the rest is left to the next one.
    put_in_place(dir).map_err(|e| file_error("put the repaired file in its place", &e))?;
    Ok(repaired)
}

/// What the pages of a damaged file have shown so far.
#[derive(Default)]
struct Copy {
    damaged: Vec<u32>,
    /// The tables, by the page at the root of each; an index has no name here.
    tables: BTreeMap<u32, Option<String>>,
    /// The names of conversations, by their short keys, from the index of
    /// these names.
    names: BTreeMap<i64, String>,
    /// The pages of the index that says which messages there are.
    index: Vec<u32>,
}

impl Copy {
    /// Takes over what stands in the page `number`.
    fn page(&mut self, tx: &Transaction<'_>, number: u32, rows: Option<Vec<Row>>) -> Result<()> {
        let Some(rows) = rows else {
            self.damaged.push(number);
            return Ok(());
        };
        for row in rows {
            self.take(tx, number, row)?;
        }
        Ok(())
    }

    /// Takes over one row. No two tables have the same columns, and none has
    /// those of an index. Who changes the tables looks at this, too
    /// (`every_table_is_known`).
    fn take(&mut self, tx: &Transaction<'_>, number: u32, mut row: Row) -> Result<()> {
        use Value::{Blob, Integer, Null, Text};
        let (table, count) = match (row.id, &row.columns[..]) {
            // key, id, kind, room_id, last_activity, data, unread
            (Some(_), [Null, Text(_), Text(_), Text(_) | Null, Integer(_), Text(_), Integer(_)]) => {
                ("archive_conversation", 7)
            }
            // key, id, secret, size, conversation, message, role, copy
            (Some(_), [Null, Text(_), Blob(_), _, _, _, _, _]) => ("archive_file", 8),
            // module, key, value
            (Some(_), [Text(_), Text(_), Blob(_)]) => ("archive_record", 3),
            // conversation, timestamp, id, sender, event_id, content
            (None, [Integer(_), Integer(_), Text(_), Text(_), Text(_) | Null, Text(_)]) => ("archive_message", 6),
            // key, value
            (None, [Text(_), Text(_)]) => ("archive_setting", 2),
            // module, file, value
            (None, [Text(_), Integer(_), Text(_)]) => ("archive_file_note", 3),
            // The index of the names of conversations, and others of this
            // kind; or a module and the version of its tables.
            (None, [Text(name), Integer(key)]) => {
                if MODULES.iter().any(|m| m.name == name && version(m) < *key) {
                    return Err(too_new());
                }
                if of_name(name).is_some() {
                    self.names.insert(*key, name.clone());
                }
                return Ok(());
            }
            // The index of the IDs of messages.
            (None, [Integer(_), Text(_), Integer(_)]) => {
                if self.index.last() != Some(&number) {
                    self.index.push(number);
                }
                return Ok(());
            }
            // SQLite's own list: kind, name, table, root, statement
            (Some(_), [Text(kind), Text(name), Text(_), Integer(root), _]) => {
                let name = (kind == "table").then(|| name.clone());
                self.tables.extend(u32::try_from(*root).map(|root| (root, name)));
                return Ok(());
            }
            _ => return Ok(()),
        };
        if let (Some(id), Some(key @ Null)) = (row.id, row.columns.first_mut()) {
            *key = Integer(id);
        }
        insert(tx, table, count, row.columns)
    }

    /// Puts in order what the lost pages have left.
    fn put_in_order(&self, tx: &Transaction<'_>) -> rusqlite::Result<()> {
        for (key, name) in &self.names {
            let is_here = "SELECT 1 FROM archive_conversation WHERE key = ?1";
            if tx.prepare_cached(is_here)?.exists([key])? {
                continue;
            }
            // A conversation of which there is only the name: its module puts
            // the rest there again.
            let Some((kind, room)) = of_name(name) else { continue };
            tx.prepare_cached(
                "INSERT OR IGNORE INTO archive_conversation (key, id, kind, room_id, last_activity, data)
                 SELECT ?1, ?2, ?3, ?4, coalesce(max(timestamp), 0), '{}' FROM archive_message WHERE conversation = ?1",
            )?
            .execute(params![key, name, kind_name(kind), room])?;
        }
        // Nothing else needs those: neither the user nor a module finds them.
        tx.execute_batch(
            "DELETE FROM archive_message WHERE conversation NOT IN (SELECT key FROM archive_conversation);
             DELETE FROM archive_file WHERE message IS NOT NULL AND NOT EXISTS (
                 SELECT 1 FROM archive_message AS message
                 WHERE message.conversation = archive_file.conversation AND message.id = archive_file.message);
             DELETE FROM archive_file_note WHERE file NOT IN (SELECT key FROM archive_file);",
        )
    }

    /// Says what is lost, and puts the rest in order. `progress` hears how much
    /// of that is done, and how much there is to do.
    fn finish(
        self,
        tx: &Transaction<'_>,
        pages: &Pages,
        progress: &dyn Fn(u64, u64) -> Result<()>,
    ) -> Result<Repaired> {
        let failed = |e| error("repair", &e);
        let unread = |e: io::Error| file_error("read the damaged file", &e);
        let missing = pages.missing().map_err(unread)?;
        // Nobody knows what stood on a page that is not there.
        let is_cut_off = match missing {
            Some(missing) => missing > 0,
            None => !rows::has_its_end(pages).map_err(unread)?,
        };
        let is_whole = self.damaged.is_empty() && !is_cut_off;
        if !is_whole {
            self.put_in_order(tx).map_err(failed)?;
        }
        let mut repaired = Repaired {
            messages: tx
                .query_row("SELECT count(*) FROM archive_message", [], |row| row.get(0))
                .map_err(failed)?,
            damaged_pages: self.damaged.len() as u64 + missing.unwrap_or_default(),
            is_state_lost: is_cut_off,
            are_settings_lost: is_cut_off,
            ..Repaired::default()
        };
        if is_whole {
            return Ok(repaired);
        }
        for &number in &self.damaged {
            let table = match rows::place(pages, number).map_err(unread)? {
                Place::Free => continue,
                Place::Tree(root) => self.tables.get(&root),
                Place::Unknown => None,
            };
            let (is_state, are_settings) = match table.map(Option::as_deref) {
                Some(Some("archive_record" | "archive_conversation")) => {
                    (!rows::leads_on(pages, number).map_err(unread)?, false)
                }
                Some(Some("archive_setting")) => (false, true),
                // The rest of the file says as much as an index.
                Some(_) => (false, false),
                None => (true, true),
            };
            repaired.is_state_lost |= is_state;
            repaired.are_settings_lost |= are_settings;
        }
        for (at, numbers) in self.index.chunks(LOOK_AT_ONCE).enumerate() {
            progress((at * LOOK_AT_ONCE) as u64, self.index.len() as u64)?;
            for &number in numbers {
                for row in rows::rows(pages, number).map_err(unread)?.unwrap_or_default() {
                    repaired.lost.extend(look_for(tx, &row).map_err(failed)?);
                }
            }
        }
        repaired
            .lost
            .sort_by(|a, b| (a.timestamp, &a.id).cmp(&(b.timestamp, &b.id)));
        Ok(repaired)
    }
}

/// Puts `columns` into the first `count` columns of `table`. What does not go
/// in is lost: it does not go together with something that is there already.
fn insert(tx: &Transaction<'_>, table: &str, count: usize, columns: Vec<Value>) -> Result<()> {
    let places: Vec<String> = (1..=count).map(|n| format!("?{n}")).collect();
    let names = match table {
        "archive_record" => " (module, key, value)",
        _ => "",
    };
    tx.prepare_cached(&format!(
        "INSERT OR IGNORE INTO {table}{names} VALUES ({})",
        places.join(", ")
    ))
    .and_then(|mut insert| insert.execute(params_from_iter(columns)))
    .map(drop)
    .map_err(|e| error("repair", &e))
}

/// The message that `row` of the index says to have been there, if it is not.
fn look_for(tx: &Transaction<'_>, row: &Row) -> rusqlite::Result<Option<LostMessage>> {
    let [Value::Integer(conversation), Value::Text(id), Value::Integer(timestamp)] = &row.columns[..] else {
        return Ok(None);
    };
    let is_here = tx
        .prepare_cached("SELECT 1 FROM archive_message WHERE conversation = ?1 AND id = ?2")?
        .exists(params![conversation, id])?;
    if is_here {
        return Ok(None);
    }
    let name: Option<String> = tx
        .prepare_cached("SELECT id FROM archive_conversation WHERE key = ?1")?
        .query_row([conversation], |row| row.get(0))
        .optional()?;
    Ok(Some(LostMessage {
        conversation: name.map(ConversationId::new),
        id: MessageId::new(id.clone()),
        timestamp: Timestamp::from_millis(*timestamp),
    }))
}

/// The kind and the room of the conversation that has this name, if one can
/// have it.
fn of_name(name: &str) -> Option<(ConversationKind, &str)> {
    let direct = name.strip_prefix("dm/").map(|room| (ConversationKind::Direct, room));
    direct.or_else(|| {
        name.strip_prefix("channel/")
            .map(|room| (ConversationKind::Channel, room))
    })
}
