// SPDX-License-Identifier: AGPL-3.0-only

//! Opening the archive's SQLCipher file: its key, the settings of every
//! connection, and what SQLite's errors mean to a caller.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::Path;
use std::thread;
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::ffi::{SQLITE_IOERR_CORRUPTFS, SQLITE_IOERR_READ, SQLITE_IOERR_SHMSIZE};
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use rustix::io::Errno;
use usir_types::archive::codes;
use usir_types::{ErrorKind, Result, Rng, SecretBytes, UsirError};
use zeroize::Zeroizing;

/// How much of the file's start stays readable: SQLite's own header, with
/// the format, the page size and the number of pages, and nothing of the
/// contents. iOS lets an app in the background keep a database open in a
/// container shared with an extension only if it recognizes the file as
/// SQLite. The file has no room for its salt then, so the key brings it.
pub(crate) const PLAIN_HEADER_BYTES: usize = 32;

/// How every archive file starts: SQLite's mark, pages of 4096 bytes, WAL,
/// the 80 bytes that SQLCipher keeps for itself at the end of a page, and
/// three numbers that never change.
const HEADER: [u8; 24] = *b"SQLite format 3\0\x10\x00\x02\x02\x50\x40\x20\x20";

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

    /// The key and the salt.
    pub(crate) fn parts(&self) -> (Zeroizing<[u8; 32]>, [u8; 16]) {
        let (mut key, mut salt) = (Zeroizing::new([0; 32]), [0; 16]);
        let (first, second) = self.0.expose().split_at(key.len());
        key.copy_from_slice(first);
        salt.copy_from_slice(second);
        (key, salt)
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

/// Fails with [`codes::UNREADABLE`] when the file at `path` is there and does
/// not start as an archive does. SQLCipher neither encrypts nor checks these
/// bytes: with another number in the place of the 80, everything can still
/// be read, and the next writes go into the middle of older messages.
///
/// Only before the first connection: when a process closes a file, it loses
/// the locks that its other handles have on it.
pub(crate) fn check_header(path: &Path) -> Result<()> {
    let mut start = Vec::with_capacity(HEADER.len());
    let read = File::open(path).and_then(|file| file.take(HEADER.len() as u64).read_to_end(&mut start));
    match read {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) if is_bad_storage(&e) => return Err(unreadable("the storage has lost the start of the file")),
        // The path stays out: it can have the account's name in it.
        Err(e) => return Err(UsirError::internal(format!("archive: read the start: {:?}", e.kind()))),
        Ok(_) => {}
    }
    // Its creation was cut off: SQLite takes back what there is by the
    // journal, or starts anew.
    let begun = start.is_empty() || path.with_extension("db-journal").exists();
    if begun || start == HEADER {
        Ok(())
    } else {
        Err(unreadable("the file does not start as an archive does"))
    }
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
    // The error would name the path, with the account's name in it.
    let conn = Connection::open_with_flags(path, flags)
        .map_err(|e| UsirError::internal(format!("archive: open: {:?}", e.sqlite_error_code())))?;
    // A plain SQLite takes the key without a word and writes plaintext.
    let cipher: Option<String> = conn
        .query_row("PRAGMA cipher_version", [], |row| row.get(0))
        .optional()
        .map_err(|e| error("open", &e))?;
    if cipher.is_none() {
        return Err(UsirError::internal("archive: this SQLite is not SQLCipher"));
    }
    // The error would quote the statement, with the key in it.
    set_key(&conn, &key.literal())
        .map_err(|e| UsirError::internal(format!("archive: set the key: {:?}", e.sqlite_error())))?;
    configure(&conn, access).map_err(|e| error("open", &e))?;
    Ok(conn)
}

/// Gives `conn` its key, in SQLCipher's notation.
///
/// The first thread of a process that uses SQLite also starts SQLCipher, and
/// SQLite lets the others in a moment before that is done
/// (`SQLITE_EXTRA_INIT`). A key that comes in between is refused, and taken a
/// moment later. That the archives wait for each other would not be enough:
/// the first user can be matrix-sdk with a database of its own.
pub(crate) fn set_key(conn: &Connection, key: &str) -> rusqlite::Result<()> {
    const ATTEMPTS: u32 = 1000;
    for _ in 1..ATTEMPTS {
        if conn.pragma_update(None, "key", key).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(1));
    }
    conn.pragma_update(None, "key", key)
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
        // The last one to close the file would move the log into it and remove
        // the log.
        conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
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
    // confirm a message to its sender after that. On Apple's systems that
    // takes a call of its own, which is off in SQLite.
    conn.pragma_update(None, "synchronous", "FULL")?;
    conn.pragma_update(None, "fullfsync", true)?;
    // What is deleted is overwritten, for whoever gets the key later.
    conn.pragma_update(None, "secure_delete", "ON")?;
    conn.pragma_update(None, "foreign_keys", true)
}

/// What an error of SQLite means to the caller. Its text names tables and
/// columns but no values.
pub(crate) fn error(step: &str, err: &rusqlite::Error) -> UsirError {
    let (kind, code) = match err.sqlite_error().map(|err| (err.code, err.extended_code)) {
        // The last two are what the storage itself says of a part of the file
        // that it has lost.
        Some(
            (ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt, _) | (_, SQLITE_IOERR_READ | SQLITE_IOERR_CORRUPTFS),
        ) => (ErrorKind::Internal, codes::UNREADABLE),
        // The second is for the file that the connections share, which is made
        // anew with the first one.
        Some((ErrorCode::DiskFull, _) | (_, SQLITE_IOERR_SHMSIZE)) => (ErrorKind::Conflict, codes::STORAGE_FULL),
        Some((ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked, _)) => (ErrorKind::Unavailable, codes::BUSY),
        _ => return UsirError::internal(format!("archive: {step}: {err}")),
    };
    UsirError::new(kind, code, format!("archive: {step}: {err}"))
}

pub(crate) fn unreadable(why: &str) -> UsirError {
    UsirError::new(ErrorKind::Internal, codes::UNREADABLE, format!("archive: {why}"))
}

/// Whether the storage says with `error` that it has lost something.
pub(crate) fn is_bad_storage(error: &io::Error) -> bool {
    error.raw_os_error() == Some(Errno::IO.raw_os_error())
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::process::Command;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use rusqlite::ffi::SQLITE_FULL;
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
        assert_eq!(pragma::<i64>(&writer, "fullfsync"), 1);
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
        assert_eq!(file[..HEADER.len()], HEADER, "and iOS knows the file by it");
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

    /// Nothing is wrong with the archive then. An app that ended in order takes
    /// the file with it that the connections share, and there is no space for
    /// another one.
    #[test]
    fn a_full_phone_is_no_damage() {
        for code in [SQLITE_FULL, SQLITE_IOERR_SHMSIZE] {
            let said = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None);
            let err = error("open", &said);
            assert_eq!(
                (err.kind, err.code.as_str()),
                (ErrorKind::Conflict, codes::STORAGE_FULL)
            );
        }
    }

    /// Storage that wears out does not hand out something wrong, it says that it
    /// cannot read. The archive is damaged then like with any other loss.
    #[test]
    fn storage_that_has_lost_something_is_damage() {
        for code in [SQLITE_IOERR_READ, SQLITE_IOERR_CORRUPTFS] {
            let said = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None);
            assert_eq!(error("read", &said).code, codes::UNREADABLE);
        }
        let said = io::Error::from(Errno::IO);
        assert!(is_bad_storage(&said));
        assert!(!is_bad_storage(&io::ErrorKind::UnexpectedEof.into()));
    }

    /// Every process has only one first time, and a thread rarely comes at the
    /// wrong moment, hence so many of both.
    #[test]
    fn a_key_is_taken_while_another_thread_starts_sqlcipher() {
        const NAME: &str = "connection::tests::a_key_is_taken_while_another_thread_starts_sqlcipher";
        const IS_CHILD: &str = "USIR_STORE_FIRST_USE";
        const THREADS: usize = 16;
        if env::var_os(IS_CHILD).is_none() {
            let app = env::current_exe().unwrap();
            for _ in 0..100 {
                let mut child = Command::new(&app);
                let ended = child.args(["--exact", NAME]).env(IS_CHILD, "1").output().unwrap();
                assert!(ended.status.success(), "{}", String::from_utf8_lossy(&ended.stdout));
            }
            return;
        }
        let key = ArchiveKey::generate(&SeededRng::new(1)).literal();
        let ready = AtomicUsize::new(0);
        thread::scope(|threads| {
            for _ in 0..THREADS {
                threads.spawn(|| {
                    ready.fetch_add(1, Ordering::SeqCst);
                    while ready.load(Ordering::SeqCst) < THREADS {
                        thread::yield_now();
                    }
                    let conn = Connection::open_in_memory().unwrap();
                    set_key(&conn, &key).unwrap();
                });
            }
        });
    }

    /// The key never ends up in an error or a log.
    #[test]
    fn errors_and_debug_output_hold_no_key() {
        let key = ArchiveKey::generate(&SeededRng::new(1));
        let literal = key.literal();
        let hex = literal.trim_start_matches("x'").trim_end_matches('\'');
        assert_eq!(hex.len(), 2 * ArchiveKey::LEN);
        // SQLite cannot open a directory.
        let dir = tempfile::Builder::new()
            .prefix("@alice:hs1.usir.test")
            .tempdir()
            .unwrap();
        let err = open(dir.path(), &key, Access::Write).unwrap_err();
        for text in [format!("{key:?}"), format!("{err:?}"), err.to_string()] {
            assert!(!text.contains(hex) && !text.contains("alice"), "{text}");
        }
    }
}
