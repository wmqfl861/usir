// SPDX-License-Identifier: AGPL-3.0-only

//! Brings the tables of an archive up to date when it is opened.
//!
//! The tables belong to modules, whose names are the prefixes of their
//! tables. Each module numbers its own versions and brings a script for each
//! step, so two modules can change their tables without knowing of each
//! other. All pending scripts run in one transaction: after a crash or an
//! error the archive is as it was.

use std::collections::HashMap;

use rusqlite::{Connection, Transaction, TransactionBehavior, params};
use usir_types::archive::codes;
use usir_types::{ErrorKind, Result, UsirError};

use crate::connection::error;

/// One module's tables.
pub(crate) struct Module {
    /// The prefix of its tables.
    pub(crate) name: &'static str,
    /// The script at position `n` brings the tables from version `n` to
    /// `n + 1`; the first one creates them. A released script never changes.
    pub(crate) scripts: &'static [&'static str],
}

/// Runs every script that `conn` has not seen yet. Fails with
/// [`codes::TOO_NEW`], and changes nothing, when the file holds a version or
/// a module that is not in `modules`.
pub(crate) fn migrate(conn: &mut Connection, modules: &[Module]) -> Result<()> {
    // A script may rebuild a table that others refer to. This has no effect
    // inside a transaction, hence here.
    set_foreign_keys(conn, false)?;
    let result = run(conn, modules);
    set_foreign_keys(conn, true)?;
    result
}

fn set_foreign_keys(conn: &Connection, on: bool) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", on)
        .map_err(|e| error("foreign keys", &e))
}

fn run(conn: &mut Connection, modules: &[Module]) -> Result<()> {
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| error("begin the upgrade", &e))?;
    let installed = installed(&tx).map_err(|e| error("read the versions", &e))?;
    if installed.keys().any(|name| modules.iter().all(|m| m.name != name)) {
        return Err(too_new());
    }
    let mut changed = false;
    for module in modules {
        let from = installed.get(module.name).copied().unwrap_or(0);
        let pending = usize::try_from(from)
            .ok()
            .and_then(|from| module.scripts.get(from..))
            .ok_or_else(too_new)?;
        for script in pending {
            tx.execute_batch(script).map_err(|e| error("upgrade", &e))?;
        }
        if !pending.is_empty() {
            changed = true;
            tx.execute(
                "INSERT INTO schema_version (module, version) VALUES (?1, ?2)
                 ON CONFLICT (module) DO UPDATE SET version = excluded.version",
                params![module.name, version(module)],
            )
            .map_err(|e| error("write the versions", &e))?;
        }
    }
    if changed && broken_reference(&tx).map_err(|e| error("check the upgrade", &e))? {
        return Err(UsirError::internal("archive: an upgrade left a row without its parent"));
    }
    tx.commit().map_err(|e| error("finish the upgrade", &e))
}

/// Whether the file of `conn` has the tables of `modules` that [`migrate`]
/// leads to, and no others. Changes nothing in it.
pub(crate) fn is_current(conn: &Connection, modules: &[Module]) -> Result<bool> {
    let current = modules.iter().map(|module| (module.name.to_owned(), version(module)));
    let installed = versions(conn).map_err(|e| error("read the versions", &e))?;
    Ok(installed == current.collect())
}

/// The version that the scripts of `module` lead to.
pub(crate) fn version(module: &Module) -> i64 {
    i64::try_from(module.scripts.len()).unwrap_or(i64::MAX)
}

/// The version of every module in the file.
fn installed(tx: &Transaction<'_>) -> rusqlite::Result<HashMap<String, i64>> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (
             module TEXT PRIMARY KEY,
             version INTEGER NOT NULL
         ) STRICT, WITHOUT ROWID",
    )?;
    versions(tx)
}

/// The same, without making the table for them; none where that is missing.
fn versions(conn: &Connection) -> rusqlite::Result<HashMap<String, i64>> {
    if !conn.table_exists(None, "schema_version")? {
        return Ok(HashMap::new());
    }
    let mut statement = conn.prepare("SELECT module, version FROM schema_version")?;
    let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    rows.collect()
}

fn broken_reference(tx: &Transaction<'_>) -> rusqlite::Result<bool> {
    tx.prepare("PRAGMA foreign_key_check")?.exists([])
}

pub(crate) fn too_new() -> UsirError {
    UsirError::new(
        ErrorKind::Unsupported,
        codes::TOO_NEW,
        "a newer version of the app wrote the archive",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTES: &str = "CREATE TABLE notes_book (key INTEGER PRIMARY KEY, title TEXT NOT NULL) STRICT;
        CREATE TABLE notes_page (
            book INTEGER NOT NULL REFERENCES notes_book (key) ON DELETE CASCADE,
            text TEXT NOT NULL
        ) STRICT;";
    const NOTES_2: &str = "ALTER TABLE notes_book ADD COLUMN color TEXT NOT NULL DEFAULT 'red'";
    const TASKS: &str = "CREATE TABLE tasks_task (text TEXT NOT NULL) STRICT";

    fn notes(scripts: &'static [&'static str]) -> Module {
        Module { name: "notes", scripts }
    }

    fn tasks(scripts: &'static [&'static str]) -> Module {
        Module { name: "tasks", scripts }
    }

    fn database() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        set_foreign_keys(&conn, true).unwrap();
        conn
    }

    /// The versions in the file, and the names of the tables.
    fn state(conn: &Connection) -> (Vec<(String, i64)>, Vec<String>) {
        let mut versions = conn
            .prepare("SELECT module, version FROM schema_version ORDER BY module")
            .unwrap();
        let mut tables = conn
            .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name <> 'schema_version' ORDER BY name")
            .unwrap();
        (
            versions
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap(),
            tables
                .query_map([], |row| row.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap(),
        )
    }

    fn foreign_keys(conn: &Connection) -> bool {
        conn.pragma_query_value(None, "foreign_keys", |row| row.get(0)).unwrap()
    }

    fn add_book(conn: &Connection, title: &str) {
        conn.execute("INSERT INTO notes_book (title) VALUES (?1)", [title])
            .unwrap();
        conn.execute("INSERT INTO notes_page VALUES (last_insert_rowid(), 'a page')", [])
            .unwrap();
    }

    fn count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn every_script_runs_once_and_in_order() {
        let mut conn = database();
        // NOTES_2 fails without NOTES, and each of them when it runs twice.
        migrate(&mut conn, &[notes(&[NOTES, NOTES_2]), tasks(&[TASKS])]).unwrap();
        migrate(&mut conn, &[notes(&[NOTES, NOTES_2]), tasks(&[TASKS])]).unwrap();
        let versions = vec![("notes".to_owned(), 2), ("tasks".to_owned(), 1)];
        let tables = ["notes_book", "notes_page", "tasks_task"].map(str::to_owned);
        assert_eq!(state(&conn), (versions, tables.to_vec()));
        assert!(foreign_keys(&conn));
    }

    /// Each module goes its own way: one that is new to the file, one with a
    /// later version, and what was there stays.
    #[test]
    fn upgrades_keep_what_is_there() {
        let mut conn = database();
        migrate(&mut conn, &[notes(&[NOTES])]).unwrap();
        add_book(&conn, "from before");
        migrate(&mut conn, &[tasks(&[TASKS]), notes(&[NOTES, NOTES_2])]).unwrap();
        let versions = vec![("notes".to_owned(), 2), ("tasks".to_owned(), 1)];
        assert_eq!(state(&conn).0, versions);
        let book: (String, String) = conn
            .query_row("SELECT title, color FROM notes_book", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(book, ("from before".to_owned(), "red".to_owned()));
        assert_eq!(count(&conn, "notes_page"), 1);
    }

    /// The way SQLite tells to change a column: a new table takes the place
    /// of the old one. The rows that refer to it stay.
    #[test]
    fn a_script_may_replace_a_table_that_others_refer_to() {
        const REBUILD: &str = "CREATE TABLE new_book (key INTEGER PRIMARY KEY, title TEXT NOT NULL UNIQUE) STRICT;
            INSERT INTO new_book SELECT key, title FROM notes_book;
            DROP TABLE notes_book;
            ALTER TABLE new_book RENAME TO notes_book;";
        let mut conn = database();
        migrate(&mut conn, &[notes(&[NOTES])]).unwrap();
        add_book(&conn, "from before");
        migrate(&mut conn, &[notes(&[NOTES, REBUILD])]).unwrap();
        assert_eq!((count(&conn, "notes_book"), count(&conn, "notes_page")), (1, 1));
        // The reference still works.
        conn.execute("DELETE FROM notes_book", []).unwrap();
        assert_eq!(count(&conn, "notes_page"), 0);
    }

    /// Nothing of an upgrade stays when any part of it fails, and the next
    /// attempt starts from the same place.
    #[test]
    fn a_failed_upgrade_changes_nothing() {
        const FAILS_HALF_WAY: &str = "CREATE TABLE tasks_task (text TEXT); INSERT INTO nowhere VALUES (1)";
        const LOSES_A_PARENT: &str = "DELETE FROM notes_book";
        let mut conn = database();
        migrate(&mut conn, &[notes(&[NOTES])]).unwrap();
        add_book(&conn, "from before");
        let before = state(&conn);
        for broken in [tasks(&[FAILS_HALF_WAY]), tasks(&[LOSES_A_PARENT])] {
            let err = migrate(&mut conn, &[notes(&[NOTES, NOTES_2]), broken]).unwrap_err();
            assert_eq!(err.kind, ErrorKind::Internal);
            assert_eq!(state(&conn), before);
            assert_eq!((count(&conn, "notes_book"), count(&conn, "notes_page")), (1, 1));
            assert!(foreign_keys(&conn));
        }
        migrate(&mut conn, &[notes(&[NOTES, NOTES_2]), tasks(&[TASKS])]).unwrap();
        assert_eq!(state(&conn).0.len(), 2);
    }

    /// An older app leaves the file of a newer one alone, also when the new
    /// part is a module it has never heard of.
    #[test]
    fn newer_files_are_refused() {
        let mut conn = database();
        migrate(&mut conn, &[notes(&[NOTES, NOTES_2]), tasks(&[TASKS])]).unwrap();
        let before = state(&conn);
        for older in [&[notes(&[NOTES]), tasks(&[TASKS])][..], &[notes(&[NOTES, NOTES_2])]] {
            let err = migrate(&mut conn, older).unwrap_err();
            assert_eq!((err.kind, err.code.as_str()), (ErrorKind::Unsupported, codes::TOO_NEW));
            assert_eq!(state(&conn), before);
            assert!(foreign_keys(&conn));
        }
    }
}
