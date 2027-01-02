// SPDX-License-Identifier: AGPL-3.0-only

//! What to do when a part of the SDK's stores cannot be read any more,
//! because the phone's storage has gone bad there
//! ([`usir_types::matrix::Devices::mend`]).
//!
//! Only the crypto store has what nobody else has: the keys that make this
//! device the one it is, and where the syncs of the app were
//! ([`crate::syncs`]). The state store has what the syncs have brought, and
//! the app does not use the one for media. Without them a device starts its
//! syncs from the beginning, like a new one, and goes on.

use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use matrix_sdk::{EVENT_CACHE_STORE_DATABASE_NAME, MEDIA_STORE_DATABASE_NAME, STATE_STORE_DATABASE_NAME};
use rusqlite::{Connection, OpenFlags};
use usir_types::matrix::codes::STORES_DAMAGED;
use usir_types::{ErrorKind, Result, UsirError};

use crate::error::stores_error;
use crate::store_version;

/// The file of the crypto store. The SDK does not tell its name.
const CRYPTO: &str = "matrix-sdk-crypto.sqlite3";

/// The files of those that a device can do without.
const OTHERS: [&str; 2] = [STATE_STORE_DATABASE_NAME, MEDIA_STORE_DATABASE_NAME];

/// What SQLite puts beside the file of a database. It takes nothing from there
/// for one that is gone, so that goes first: whoever is interrupted has lost
/// nothing that is not lost anyway.
const BESIDE: [&str; 3] = ["", "-wal", "-shm"];

/// Opens a database that is there, and makes none.
const AS_IT_IS: OpenFlags = OpenFlags::SQLITE_OPEN_READ_WRITE.union(OpenFlags::SQLITE_OPEN_NO_MUTEX);

/// How long whoever still has a store open may take to close it.
const CLOSES: Duration = Duration::from_secs(5);

/// Has the device whose stores are in `dir` go on, if it can: see
/// [`usir_types::matrix::Devices::mend`].
pub fn mend(dir: &Path) -> Result<()> {
    check(&dir.join(CRYPTO))?;
    store_version::forget(dir);
    for store in OTHERS {
        wait_until_closed(&dir.join(store));
        let removed = remove(dir, store);
        removed.map_err(|e| UsirError::internal(format!("remove a damaged store: {}", e.kind())))?;
    }
    Ok(())
}

/// Removes the copy of the messages that the SDK kept for earlier versions of
/// the app. What cannot be removed now goes another time.
pub(crate) fn remove_copies(dir: &Path) {
    let _ = remove(dir, EVENT_CACHE_STORE_DATABASE_NAME);
}

/// Removes the database `store`, if it is there.
fn remove(dir: &Path, store: &str) -> io::Result<()> {
    for end in BESIDE {
        match fs::remove_file(dir.join(format!("{store}{end}"))) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

/// Waits until nobody has the database in `file` open any more. The SDK closes
/// its connections in the background, once its client is gone. The last one to
/// close removes the files beside the database by their names, and by then
/// they may be those of the new one.
fn wait_until_closed(file: &Path) {
    let Ok(store) = Connection::open_with_flags(file, AS_IT_IS) else {
        return;
    };
    // This lock is for a connection that is alone with the database, and
    // SQLite waits for it. Whatever else it says is no news of a damaged one.
    let _ = store.busy_timeout(CLOSES);
    let _ = store.execute_batch("PRAGMA locking_mode = EXCLUSIVE; PRAGMA schema_version");
}

/// Fails unless every page of the database in `file` is in order.
fn check(file: &Path) -> Result<()> {
    let says = Connection::open_with_flags(file, AS_IT_IS)
        .and_then(|store| store.query_row("PRAGMA quick_check(1)", [], |row| row.get::<_, String>(0)));
    match says.map_err(|e| stores_error("check the crypto store", &e))?.as_str() {
        "ok" => Ok(()),
        // What else it says names tables and pages.
        _ => Err(UsirError::new(
            ErrorKind::Internal,
            STORES_DAMAGED,
            "the crypto store is damaged",
        )),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;

    use super::*;

    #[test]
    fn a_store_goes_when_nobody_has_it_open_any_more() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let opens = |store: &str| {
            let store = Connection::open(dir.path().join(store)).expect("open");
            let begins = "PRAGMA journal_mode = WAL; CREATE TABLE IF NOT EXISTS seen (id)";
            store.execute_batch(begins).expect("write");
            store
        };
        drop(opens(CRYPTO));
        for store in OTHERS {
            store_version::note(dir.path());
            let had = opens(store);
            let closes = AtomicBool::new(false);
            thread::scope(|scope| {
                let closes = &closes;
                scope.spawn(move || {
                    thread::sleep(Duration::from_millis(100));
                    closes.store(true, Ordering::SeqCst);
                    drop(had);
                });
                mend(dir.path()).expect("nothing is wrong with the keys");
                assert!(closes.load(Ordering::SeqCst), "{store}");
            });
            assert!(!dir.path().join(store).exists());
            // Whoever reads a pushed message leaves it to the app to open them.
            assert!(!store_version::is_ours(dir.path()));
        }
    }
}
