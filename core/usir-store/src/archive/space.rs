// SPDX-License-Identifier: AGPL-3.0-only

//! Gives back to the phone what the database does not need any more. SQLite
//! keeps the pages that a deletion leaves for whatever it writes next, and the
//! file does not get any smaller by itself.

use rusqlite::Connection;

use crate::connection::error;
use crate::worker::Handle;

/// Fewer pages than this, 4 MB, stay for the next messages.
const WORTH_IT: u32 = 1024;

/// How many pages go at once, 2 MB: what waits to be written comes in between.
const AT_ONCE: u32 = 512;

/// Lets `writer` give back the pages that are free, if there are many, after
/// what it has to do already. Nobody waits for that, and nobody notices when
/// it does not work: it is tried again when the archive is opened the next
/// time.
pub(super) fn give_back(writer: &Handle<Connection>) {
    go_on(writer, WORTH_IT);
}

/// Does it as long as at least so many are free.
fn go_on(writer: &Handle<Connection>, least: u32) {
    let after_the_others = writer.clone();
    writer.begin(move |conn| {
        let gone = shrink(conn, least).map_err(|e| error("give back space", &e))?;
        if gone > 0 {
            go_on(&after_the_others, 1);
        }
        Ok(())
    });
}

/// Gives back up to [`AT_ONCE`] pages, if at least so many are free. Answers
/// how many it were.
fn shrink(conn: &Connection, least: u32) -> rusqlite::Result<usize> {
    let free: u32 = conn.query_row("PRAGMA freelist_count", [], |row| row.get(0))?;
    if free < least {
        return Ok(0);
    }
    // One row for each page, which goes when that is read.
    let mut pages = conn.prepare_cached(&format!("PRAGMA incremental_vacuum({AT_ONCE})"))?;
    let mut rows = pages.query([])?;
    let mut gone = 0;
    while rows.next()?.is_some() {
        gone += 1;
    }
    Ok(gone)
}

#[cfg(test)]
mod tests {
    use usir_testkit::platform::SeededRng;

    use super::*;
    use crate::connection::{Access, ArchiveKey, open};

    /// Free pages are of use for what comes next, unless there are many. And
    /// nobody waits until all of those are gone.
    #[test]
    fn only_many_free_pages_go_and_only_some_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let key = ArchiveKey::generate(&SeededRng::new(1));
        let conn = open(&dir.path().join("archive.db"), &key, Access::Write).unwrap();
        conn.execute_batch(
            "CREATE TABLE t (n INTEGER PRIMARY KEY, page BLOB) STRICT;
             WITH RECURSIVE number (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM number WHERE n < 2000)
             INSERT INTO t SELECT n, zeroblob(4000) FROM number;",
        )
        .unwrap();
        let free = || -> u32 { conn.query_row("PRAGMA freelist_count", [], |row| row.get(0)).unwrap() };
        assert_eq!((free(), shrink(&conn, 1).unwrap()), (0, 0));

        conn.execute("DELETE FROM t WHERE n % 2 = 0", []).unwrap();
        let few = free();
        assert!((990..WORTH_IT).contains(&few), "{few}");
        assert_eq!((shrink(&conn, WORTH_IT).unwrap(), free()), (0, few));

        conn.execute("DELETE FROM t WHERE n < 100", []).unwrap();
        let many = free();
        assert!(many >= WORTH_IT, "{many}");
        let mut left = many;
        let mut least = WORTH_IT;
        while left > 0 {
            let gone = shrink(&conn, least).unwrap() as u32;
            assert_eq!(gone, left.min(AT_ONCE));
            left -= gone;
            assert_eq!(free(), left);
            least = 1;
        }
        let stays: u32 = conn
            .query_row("SELECT count(*) FROM t WHERE length(page) = 4000", [], |row| row.get(0))
            .unwrap();
        assert_eq!(stays, 950);
    }
}
