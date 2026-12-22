// SPDX-License-Identifier: AGPL-3.0-only

//! Opening the archive's SQLCipher file: its key, the settings of every
//! connection, and what SQLite's errors mean to a caller.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags};
use usir_types::archive::codes;
use usir_types::{ErrorKind, Result, Rng, SecretBytes, UsirError};
use zeroize::Zeroizing;

/// How much of the file's start stays readable: SQLite's own header, with
/// the format, the page size and the number of pages, and nothing of the
/// contents. iOS lets an app in the background keep a database open in a
/// container shared with an extension only if it recognizes the file as
/// SQLite. The file has no room for its salt then, so the key brings it.
const PLAIN_HEADER_BYTES: i64 = 32;

/// How long a write waits for another process, the notification extension,
/// to finish its own.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// The WAL file shrinks back to this size after a large commit.
const WAL_BYTES: i64 = 8 * 1024 * 1024;

/// Memory for the pages that the writer changes: the latest page of some
/// hundred conversations, and the pages of the index. With SQLite's own
/// 2 MB, writing a long history takes a fifth longer, and deleting a large
/// conversation almost twice as long.
const WRITER_CACHE_KIB: i64 = 8 * 1024;

/// The key of one archive: 32 random bytes that SQLCipher uses as they are,
/// so opening derives nothing from a passphrase, and 16 random bytes of
/// salt.
#[derive(Clone, Debug)]
pub(crate) struct ArchiveKey(SecretBytes);

impl ArchiveKey {
    const LEN: usize = 32 + 16;

    pub(crate) fn generate(rng: &dyn Rng) -> Self {
        let mut bytes = vec![0; Self::LEN];
        rng.fill_bytes(&mut bytes);
        Self(SecretBytes::new(bytes))
    }

    /// The key as [`usir_types::SecretStore`] kept it.
    pub(crate) fn from_secret(secret: SecretBytes) -> Result<Self> {
        if secret.len() == Self::LEN {
            Ok(Self(secret))
        } else {
            Err(unreadable("the stored key has the wrong length"))
        }
    }

    pub(crate) fn secret(&self) -> SecretBytes {
        self.0.clone()
    }

    /// SQLCipher's notation for a raw key with its salt.
    fn literal(&self) -> Zeroizing<String> {
        let mut literal = Zeroizing::new(String::with_capacity(2 * Self::LEN + 3));
        literal.push_str("x'");
        for byte in self.0.expose() {
            let _ = write!(*literal, "{byte:02x}");
        }
        literal.push('\'');
        literal
    }
}

/// What a connection is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    /// Creates the file if there is none, and writes.
    Write,
    /// Only reads a file that is there.
    Read,
}

/// Opens the archive at `path`. Fails with [`codes::UNREADABLE`] when `key`
/// does not open it.
///
/// Every setting here holds for this connection or this file. SQLCipher's
/// `cipher_default_*` pragmas would hold for the whole process and break the
/// databases of matrix-sdk.
pub(crate) fn open(path: &Path, key: &ArchiveKey, access: Access) -> Result<Connection> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if access == Access::Write {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(path, flags).map_err(|e| error("open", &e))?;
    // The error would quote the statement, with the key in it.
    conn.pragma_update(None, "key", key.literal().as_str())
        .map_err(|_| UsirError::internal("archive: set the key"))?;
    configure(&conn, access).map_err(|e| error("open", &e))?;
    Ok(conn)
}

fn configure(conn: &Connection, access: Access) -> rusqlite::Result<()> {
    conn.set_prepared_statement_cache_capacity(64);
    conn.busy_timeout(BUSY_TIMEOUT)?;
    // The page size, the cipher and the authentication of SQLCipher 4,
    // whatever a later release takes by itself: old files stay readable.
    conn.pragma_update(None, "cipher_compatibility", 4)?;
    conn.pragma_update(None, "cipher_plaintext_header_size", PLAIN_HEADER_BYTES)?;
    // The first read shows whether the key is right.
    conn.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))?;
    // Sorting never leaves plaintext in a temporary file.
    conn.pragma_update(None, "temp_store", "MEMORY")?;
    if access == Access::Read {
        return conn.pragma_update(None, "query_only", true);
    }
    // Lets the file shrink after deletions; takes effect only before the
    // first table.
    conn.pragma_update(None, "auto_vacuum", "INCREMENTAL")?;
    // Readers do not wait for the writer.
    let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
    if mode != "wal" {
        let failure = rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN);
        let text = format!("the journal stays in the mode {mode}");
        return Err(rusqlite::Error::SqliteFailure(failure, Some(text)));
    }
    conn.pragma_update(None, "journal_size_limit", WAL_BYTES)?;
    conn.pragma_update(None, "cache_size", -WRITER_CACHE_KIB)?;
    // A commit that has returned survives a loss of power: the direct chats
    // confirm a message to its sender after that.
    conn.pragma_update(None, "synchronous", "FULL")?;
    // What is deleted is overwritten, for whoever gets the key later.
    conn.pragma_update(None, "secure_delete", "ON")?;
    conn.pragma_update(None, "foreign_keys", true)
}

/// What an error of SQLite means to the caller. Its text names tables and
/// columns but no values.
pub(crate) fn error(step: &str, err: &rusqlite::Error) -> UsirError {
    let (kind, code) = match err.sqlite_error_code() {
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => (ErrorKind::Internal, codes::UNREADABLE),
        Some(ErrorCode::DiskFull) => (ErrorKind::Conflict, codes::STORAGE_FULL),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => (ErrorKind::Unavailable, codes::BUSY),
        _ => return UsirError::internal(format!("archive: {step}: {err}")),
    };
    UsirError::new(kind, code, format!("archive: {step}: {err}"))
}

fn unreadable(why: &str) -> UsirError {
    UsirError::new(ErrorKind::Internal, codes::UNREADABLE, format!("archive: {why}"))
}

#[cfg(test)]
mod tests {
    use usir_testkit::platform::SeededRng;

    use super::*;

    fn pragma<T: rusqlite::types::FromSql>(conn: &Connection, name: &str) -> T {
        conn.pragma_query_value(None, name, |row| row.get(0)).unwrap()
    }

    /// SQLite takes most settings without an answer, and some it silently
    /// leaves as they are.
    #[test]
    fn the_settings_took_effect() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archive.db");
        let key = ArchiveKey::generate(&SeededRng::new(1));
        let writer = open(&path, &key, Access::Write).unwrap();
        writer.execute_batch("CREATE TABLE t (x) STRICT").unwrap_err();
        writer.execute_batch("CREATE TABLE t (x INTEGER) STRICT").unwrap();
        assert_eq!(pragma::<String>(&writer, "journal_mode"), "wal");
        assert_eq!(pragma::<i64>(&writer, "synchronous"), 2, "FULL");
        assert_eq!(pragma::<i64>(&writer, "secure_delete"), 1);
        assert_eq!(pragma::<i64>(&writer, "foreign_keys"), 1);
        assert_eq!(pragma::<i64>(&writer, "auto_vacuum"), 2, "INCREMENTAL");
        assert_eq!(pragma::<i64>(&writer, "temp_store"), 2, "MEMORY");
        assert_eq!(pragma::<i64>(&writer, "journal_size_limit"), WAL_BYTES);
        assert_eq!(pragma::<i64>(&writer, "cache_size"), -WRITER_CACHE_KIB);
        assert_eq!(pragma::<String>(&writer, "cipher_page_size"), "4096");
        assert_eq!(pragma::<String>(&writer, "cipher_hmac_algorithm"), "HMAC_SHA512");

        let reader = open(&path, &key, Access::Read).unwrap();
        assert_eq!(pragma::<i64>(&reader, "temp_store"), 2, "MEMORY");
        reader.execute_batch("INSERT INTO t VALUES (1)").unwrap_err();
        drop((reader, writer));
        let file = std::fs::read(&path).unwrap();
        assert_eq!(&file[..16], b"SQLite format 3\0", "iOS knows the file by this");
    }

    /// Another account on the same phone has another key, also when the
    /// files change places.
    #[test]
    fn keys_do_not_open_other_archives() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("archive.db");
        let rng = SeededRng::new(1);
        let (key, other) = (ArchiveKey::generate(&rng), ArchiveKey::generate(&rng));
        assert_ne!(key.secret().expose(), other.secret().expose());
        let conn = open(&path, &key, Access::Write).unwrap();
        conn.execute_batch("CREATE TABLE t (x INTEGER) STRICT").unwrap();
        drop(conn);
        for access in [Access::Read, Access::Write] {
            let err = open(&path, &other, access).unwrap_err();
            assert_eq!((err.kind, err.code.as_str()), (ErrorKind::Internal, codes::UNREADABLE));
        }
        assert!(open(&path, &key, Access::Read).is_ok());
    }

    /// The key never ends up in an error or a log.
    #[test]
    fn errors_and_debug_output_hold_no_key() {
        let key = ArchiveKey::generate(&SeededRng::new(1));
        let literal = key.literal();
        let hex = literal.trim_start_matches("x'").trim_end_matches('\'');
        assert_eq!(hex.len(), 2 * ArchiveKey::LEN);
        let dir = tempfile::tempdir().unwrap();
        let err = open(dir.path(), &key, Access::Write).unwrap_err();
        for text in [format!("{key:?}"), format!("{err:?}"), err.to_string()] {
            assert!(!text.contains(hex), "{text}");
        }
    }
}
