// SPDX-License-Identifier: AGPL-3.0-only

//! What to do when a part of the SDK's stores cannot be read any more,
//! because the phone's storage has gone bad there
//! ([`usir_types::matrix::Devices::mend`]).
//!
//! Only the crypto store has what nobody else has: the keys that make this
//! device the one it is, and where the syncs of the app were
//! ([`crate::syncs`]). The state store has what the syncs have brought, and
//! the app uses neither of the other two. Without them a device starts its
//! syncs from the beginning, like a new one, and goes on.

use std::fs;
use std::io;
use std::path::Path;

use matrix_sdk::{EVENT_CACHE_STORE_DATABASE_NAME, MEDIA_STORE_DATABASE_NAME, STATE_STORE_DATABASE_NAME};
use rusqlite::{Connection, OpenFlags};
use usir_types::matrix::codes::STORES_DAMAGED;
use usir_types::{ErrorKind, Result, UsirError};

use crate::error::stores_error;

/// The file of the crypto store. The SDK does not tell its name.
const CRYPTO: &str = "matrix-sdk-crypto.sqlite3";

/// The files of those that a device can do without.
const OTHERS: [&str; 3] = [
    STATE_STORE_DATABASE_NAME,
    EVENT_CACHE_STORE_DATABASE_NAME,
    MEDIA_STORE_DATABASE_NAME,
];

/// What SQLite puts beside the file of a database. It takes nothing from there
/// for one that is gone, so that goes first: whoever is interrupted has lost
/// nothing that is not lost anyway.
const BESIDE: [&str; 3] = ["", "-wal", "-shm"];

/// Has the device whose stores are in `dir` go on, if it can: see
/// [`usir_types::matrix::Devices::mend`].
pub fn mend(dir: &Path) -> Result<()> {
    check(&dir.join(CRYPTO))?;
    for store in OTHERS {
        for end in BESIDE {
            match fs::remove_file(dir.join(format!("{store}{end}"))) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => {
                    return Err(UsirError::internal(format!("remove a damaged store: {}", e.kind())));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// Fails unless every page of the database in `file` is in order.
fn check(file: &Path) -> Result<()> {
    // Not one that is made here.
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let says = Connection::open_with_flags(file, flags)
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
