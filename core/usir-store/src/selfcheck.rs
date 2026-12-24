// SPDX-License-Identifier: AGPL-3.0-only

//! Self-check for the app builds (G0 item 6): open an SQLCipher database with
//! a raw key, write a row and read it back.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use rusqlite::Connection;
use usir_types::{Result, UsirError};

use crate::connection::set_key;

/// The header of every plaintext SQLite file.
const PLAIN_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// What the self-check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreReport {
    /// `PRAGMA cipher_version`, for example `4.19.0 community`.
    pub cipher_version: String,
    /// `PRAGMA cipher_provider`, for example `openssl` or `commoncrypto`.
    pub cipher_provider: String,
}

/// Creates `selfcheck.db` in `dir` encrypted with `key`, writes a row, reopens
/// it, reads the row back and checks that the file is not plaintext and
/// cannot be read without the key. Removes the file afterwards.
pub fn selfcheck(dir: &Path, key: &[u8; 32]) -> Result<StoreReport> {
    let path = dir.join("selfcheck.db");
    remove(&path)?;
    let report = run(&path, key);
    let removed = remove(&path);
    let report = report?;
    removed?;
    Ok(report)
}

fn run(path: &Path, key: &[u8; 32]) -> Result<StoreReport> {
    let conn = open(path, key)?;
    let cipher_version: String = conn
        .query_row("PRAGMA cipher_version", [], |row| row.get(0))
        .map_err(|e| sql("cipher_version", e))?;
    let cipher_provider: String = conn
        .query_row("PRAGMA cipher_provider", [], |row| row.get(0))
        .map_err(|e| sql("cipher_provider", e))?;
    conn.execute_batch("CREATE TABLE selfcheck(value TEXT NOT NULL); INSERT INTO selfcheck VALUES ('usir-selfcheck');")
        .map_err(|e| sql("write", e))?;
    drop(conn);

    let conn = open(path, key)?;
    let value: String = conn
        .query_row("SELECT value FROM selfcheck", [], |row| row.get(0))
        .map_err(|e| sql("read back", e))?;
    if value != "usir-selfcheck" {
        return Err(UsirError::internal("selfcheck: read back a different value"));
    }
    drop(conn);

    let bytes = fs::read(path).map_err(|e| io("read file", e))?;
    if bytes.starts_with(PLAIN_HEADER) || bytes.windows(14).any(|w| w == b"usir-selfcheck") {
        return Err(UsirError::internal("selfcheck: the database file is not encrypted"));
    }

    let unkeyed = Connection::open(path).map_err(|e| sql("open without key", e))?;
    if unkeyed
        .query_row("SELECT count(*) FROM selfcheck", [], |row| row.get::<_, i64>(0))
        .is_ok()
    {
        return Err(UsirError::internal("selfcheck: the database opens without its key"));
    }

    Ok(StoreReport {
        cipher_version,
        cipher_provider,
    })
}

/// Opens `path` with a raw 256-bit key, so SQLCipher skips key derivation.
fn open(path: &Path, key: &[u8; 32]) -> Result<Connection> {
    let conn = Connection::open(path).map_err(|e| sql("open", e))?;
    let mut pragma = String::with_capacity(70);
    pragma.push_str("x'");
    for byte in key {
        let _ = write!(pragma, "{byte:02x}");
    }
    pragma.push('\'');
    set_key(&conn, &pragma).map_err(|e| sql("key", e))?;
    Ok(conn)
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io("remove file", e)),
        _ => Ok(()),
    }
}

fn sql(step: &str, err: rusqlite::Error) -> UsirError {
    UsirError::internal(format!("selfcheck {step}: {err}"))
}

fn io(step: &str, err: std::io::Error) -> UsirError {
    UsirError::internal(format!("selfcheck {step}: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlcipher_encrypts_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let report = selfcheck(dir.path(), &[7; 32]).unwrap();
        assert!(!report.cipher_version.is_empty());
        assert!(!dir.path().join("selfcheck.db").exists());
    }
}
