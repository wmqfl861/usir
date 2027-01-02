// SPDX-License-Identifier: AGPL-3.0-only

//! That the reading of pages without SQLite reads what SQLite reads, and that
//! the new file is one that SQLite has no complaints about. What becomes of an
//! archive as a whole: `tests/repair.rs`.

use std::cell::Cell;
use std::os::unix::fs::FileExt;

use proptest::prelude::*;
use rusqlite::Connection;
use usir_testkit::platform::SeededRng;
use usir_types::Rng as _;

use super::*;
use crate::migrate::is_current;

fn some_key() -> ArchiveKey {
    ArchiveKey::generate(&SeededRng::new(1))
}

/// All rows in the pages of the archive in `dir`. Where a table has its row IDs
/// as a column, that is empty in the page.
fn rows_of(dir: &Path, key: &ArchiveKey) -> Vec<Vec<Value>> {
    let log = dir.join("archive.db-wal");
    let pages = Pages::open(&dir.join(FILE_NAME), &log, key).unwrap();
    let mut all = Vec::new();
    for number in 1..=pages.count() {
        for mut row in rows::rows(&pages, number).unwrap().expect("a page") {
            if let (Some(id), Some(key @ Value::Null)) = (row.id, row.columns.first_mut()) {
                *key = Value::Integer(id);
            }
            all.push(row.columns);
        }
    }
    all
}

fn selected(conn: &Connection, statement: &str) -> Vec<Vec<Value>> {
    let mut statement = conn.prepare(statement).unwrap();
    let count = statement.column_count();
    let rows = statement.query_map([], |row| (0..count).map(|n| row.get(n)).collect());
    rows.unwrap().collect::<rusqlite::Result<_>>().unwrap()
}

/// In an order of their own: `Value` has none.
fn in_order(mut rows: Vec<Vec<Value>>) -> Vec<String> {
    let mut rows: Vec<_> = rows.drain(..).map(|row| format!("{row:?}")).collect();
    rows.sort();
    rows
}

/// Everything that SQLite can keep in a column. The lengths are around those at
/// which a row goes on in one page more.
fn any_value() -> impl Strategy<Value = Value> {
    let number = prop_oneof![
        any::<i64>(),
        any::<i8>().prop_map(i64::from),
        (0..63_u32, -1..=1_i64, any::<bool>()).prop_map(|(bits, more, is_negative)| {
            let number = (1_i64 << bits) + more;
            if is_negative { -number } else { number }
        }),
    ];
    let length = prop_oneof![0..60_usize, 900..1100_usize, 3900..4100_usize, 7900..8200_usize];
    prop_oneof![
        1 => Just(Value::Null),
        4 => number.prop_map(Value::Integer),
        1 => (-1e300..1e300).prop_map(Value::Real),
        3 => (length.clone(), "[aé水🐟]").prop_map(|(length, with)| Value::Text(with.repeat(length / with.len()))),
        2 => (length, any::<u8>()).prop_map(|(length, byte)| Value::Blob(vec![byte; length])),
    ]
}

/// 64 cases in CI; `PROPTEST_CASES` asks for more.
fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok());
    ProptestConfig {
        cases: cases.unwrap_or(64),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    /// Tables of both kinds and an index, after changes and deletions, partly
    /// still in the log.
    #[test]
    fn the_pages_have_the_rows_that_sqlite_finds(
        rows in prop::collection::vec((any::<i64>(), any_value(), any_value(), any_value()), 1..60),
        settled in 0..60_usize,
        gone in 1..6_i64,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let key = some_key();
        let conn = connection::open(&dir.path().join(FILE_NAME), &key, Access::Write).unwrap();
        conn.execute_batch(
            "CREATE TABLE t (key INTEGER PRIMARY KEY, a, b, c);
             CREATE INDEX i ON t (b, a);
             CREATE TABLE w (n INTEGER, a, b, c, d INTEGER, PRIMARY KEY (n, a)) WITHOUT ROWID;",
        )
        .unwrap();
        for (nth, (id, a, b, c)) in rows.iter().enumerate() {
            conn.execute("INSERT OR IGNORE INTO t VALUES (?1, ?2, ?3, ?4)", params![id, a, b, c]).unwrap();
            // A key has no empty place.
            let a = if *a == Value::Null { &Value::Integer(0) } else { a };
            conn.execute("INSERT OR IGNORE INTO w VALUES (?1, ?2, ?3, ?4, 1)", params![id, a, b, c]).unwrap();
            if nth == settled {
                empty_log(&conn).unwrap();
            }
        }
        conn.execute("DELETE FROM t WHERE key % 5 = ?1", [gone]).unwrap();
        conn.execute("DELETE FROM w WHERE n % 5 = -?1", [gone]).unwrap();
        conn.execute("UPDATE t SET c = a WHERE key % 3 = 1", []).unwrap();
        let mut expected = selected(&conn, "SELECT * FROM t");
        expected.extend(selected(&conn, "SELECT b, a, key FROM t"));
        expected.extend(selected(&conn, "SELECT * FROM w"));
        // As long as it is open, the log is there.
        let copy = tempfile::tempdir().unwrap();
        for name in [FILE_NAME, "archive.db-wal"] {
            std::fs::copy(dir.path().join(name), copy.path().join(name)).unwrap();
        }
        let found = |dir: &Path| {
            let mut rows = rows_of(dir, &key);
            // SQLite's own list of these three.
            rows.retain(|row| !matches!(&row[1], Value::Text(name) if ["t", "i", "w"].contains(&&name[..])) || row.len() != 5);
            in_order(rows)
        };
        let expected = in_order(expected);
        prop_assert!(found(copy.path()) == expected);
        drop(conn);
        prop_assert!(!dir.path().join("archive.db-wal").exists());
        prop_assert!(found(dir.path()) == expected);
    }
}

/// `Copy::take` tells the tables by their columns. Whoever changes a table, or
/// adds one, has to look at that, too, and at what becomes of the archive when
/// a page of it is lost (`Copy::finish`).
#[test]
fn every_table_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = connection::open(&dir.path().join(FILE_NAME), &some_key(), Access::Write).unwrap();
    migrate(&mut conn, MODULES).unwrap();
    let columns = "SELECT t.name || ': ' || group_concat(c.name, ', ')
         FROM pragma_table_list AS t, pragma_table_info(t.name) AS c
         WHERE t.schema = 'main' AND t.name NOT LIKE 'sqlite%' GROUP BY t.name ORDER BY t.name";
    let columns = selected(&conn, columns).into_iter().flatten();
    let expected = [
        "archive_conversation: key, id, kind, room_id, last_activity, data, unread",
        "archive_file: key, id, secret, size, conversation, message, role, copy",
        "archive_file_note: module, file, value",
        "archive_message: conversation, timestamp, id, sender, event_id, content",
        "archive_record: module, key, value",
        "archive_setting: key, value",
        "schema_version: module, version",
    ];
    assert_eq!(
        columns.collect::<Vec<_>>(),
        expected.map(|table| Value::Text(table.to_owned()))
    );
}

/// An archive with `messages` messages in 300 conversations, and all else that
/// goes with them.
fn fill(dir: &Path, key: &ArchiveKey, messages: i64) {
    let mut conn = connection::open(&dir.join(FILE_NAME), key, Access::Write).unwrap();
    migrate(&mut conn, MODULES).unwrap();
    let tx = conn.transaction().unwrap();
    let numbers = |table: &str, columns: &str, most: i64| {
        let statement = format!(
            "WITH RECURSIVE number (n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM number WHERE n < ?1)
             INSERT INTO {table} SELECT {columns} FROM number"
        );
        tx.execute(&statement, [most]).unwrap();
    };
    numbers(
        "archive_conversation",
        "n, iif(n % 2, 'dm/!', 'channel/!') || n, iif(n % 2, 'direct', 'channel'), '!' || n, 1767225600000 + n,
         '{\"name\":\"' || hex(randomblob(100)) || '\"}', n % 4",
        300,
    );
    numbers(
        "archive_message",
        "1 + n * n % 300, 1767225600000 + n, 'message' || n, '@someone:a.usir.test', iif(n % 3, '$' || hex(zeroblob(20)) || n, NULL),
         '{\"body\":\"' || hex(randomblob(iif(n % 100, abs(random()) % 200, 9000))) || '\"}'",
        messages,
    );
    numbers("archive_setting", "'device.' || n, n", 20);
    numbers("archive_record", "'channel', 'here/!' || n, randomblob(300)", 300);
    numbers(
        "archive_file",
        "n, 'file' || n, randomblob(32), 100, 1 + n * n % 300, 'message' || n, 'picture', NULL",
        messages / 20,
    );
    numbers("archive_file_note", "'media', n, '{}'", messages / 40);
    tx.commit().unwrap();
}

/// Where the pages say that one of them belongs is where SQLite has it, in a
/// file with more than one page that says so.
#[test]
fn every_page_has_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let key = some_key();
    fill(dir.path(), &key, 8000);
    let path = dir.path().join(FILE_NAME);
    let conn = connection::open(&path, &key, Access::Write).unwrap();
    conn.execute("DELETE FROM archive_message WHERE conversation % 3 = 1", [])
        .unwrap();
    empty_log(&conn).unwrap();
    let numbers = |statement: &str| {
        let rows = selected(&conn, statement).into_iter().map(|row| match &row[..] {
            [Value::Integer(number), Value::Text(name)] => (u32::try_from(*number).unwrap(), name.clone()),
            _ => panic!("{row:?}"),
        });
        rows.collect::<BTreeMap<_, _>>()
    };
    let expected = numbers("SELECT pageno, name FROM dbstat WHERE name <> 'sqlite_schema'");
    let roots = numbers("SELECT rootpage, name FROM sqlite_schema");
    drop(conn);
    let pages = Pages::open(&path, &dir.path().join("archive.db-wal"), &key).unwrap();
    // The second one is the page 806.
    let count = pages.count();
    assert!(
        count > 1000 && expected.len() + 100 < count as usize,
        "{} of {count}",
        expected.len()
    );
    for number in 1..=count {
        let place = match rows::place(&pages, number).unwrap() {
            Place::Tree(root) => Some(&roots[&root]),
            Place::Free => None,
            Place::Unknown => panic!("nobody knows about the page {number}"),
        };
        assert_eq!(place, expected.get(&number), "page {number}");
    }
}

/// SQLite finds nothing wrong with what a repair has made, whatever is lost.
#[test]
fn the_new_file_is_in_order() {
    let whole = tempfile::tempdir().unwrap();
    let key = some_key();
    fill(whole.path(), &key, 3000);
    let pages = std::fs::metadata(whole.path().join(FILE_NAME)).unwrap().len() / 4096;
    for seed in 0..12 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::copy(whole.path().join(FILE_NAME), &path).unwrap();
        let rng = SeededRng::new(seed);
        // Pages next to each other, as a storage loses them.
        let file = fs::File::options().write(true).open(&path).unwrap();
        for _ in 0..seed {
            let (first, count) = (rng.next_u64() % pages, 1 + rng.next_u64() % 8);
            file.write_all_at(&vec![0; 4096 * count as usize], 4096 * first)
                .unwrap();
        }
        let repaired = repair(dir.path(), &key, &|_, _| Ok(()), |_| Vec::new()).unwrap();
        assert_eq!(repaired.damaged_pages > 0, seed > 0);
        let conn = connection::open(&path, &key, Access::Write).unwrap();
        let ok = vec![vec![Value::Text("ok".to_owned())]];
        assert_eq!(selected(&conn, "PRAGMA integrity_check"), ok, "seed {seed}");
        assert!(
            selected(&conn, "PRAGMA cipher_integrity_check").is_empty(),
            "seed {seed}"
        );
        assert!(selected(&conn, "PRAGMA foreign_key_check").is_empty(), "seed {seed}");
        assert!(is_current(&conn, MODULES).unwrap());
        let count = selected(&conn, "SELECT count(*) FROM archive_message");
        assert_eq!(count, [[Value::Integer(repaired.messages.cast_signed())]]);
        let told = repaired.messages + repaired.lost.len() as u64;
        assert!(told <= 3000 && (seed > 0 || told == 3000), "seed {seed}: {told}");
    }
}

/// A newer version of the app can have written what this one does not know.
#[test]
fn a_newer_archive_stays_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let key = some_key();
    fill(dir.path(), &key, 10);
    let path = dir.path().join(FILE_NAME);
    let conn = connection::open(&path, &key, Access::Write).unwrap();
    conn.execute("UPDATE schema_version SET version = version + 1", [])
        .unwrap();
    drop(conn);
    let before = fs::read(&path).unwrap();
    let refused = repair(dir.path(), &key, &|_, _| Ok(()), |_| Vec::new()).unwrap_err();
    assert_eq!(refused.code, codes::TOO_NEW);
    assert!(fs::read(&path).unwrap() == before);
}

/// Whoever stops it finds the archive as it was, also when only the last step
/// was missing.
#[test]
fn what_is_stopped_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let key = some_key();
    fill(dir.path(), &key, 50);
    let path = dir.path().join(FILE_NAME);
    // One of the pages with messages is damaged.
    let number = {
        let pages = Pages::open(&path, &dir.path().join("archive.db-wal"), &key).unwrap();
        let is_message = |row: &Row| row.id.is_none() && row.columns.len() == 6;
        let has_messages = |number: &u32| rows::rows(&pages, *number).unwrap().unwrap().iter().any(is_message);
        (1..=pages.count()).rfind(has_messages).unwrap()
    };
    let file = fs::File::options().write(true).open(&path).unwrap();
    let place = u64::from(number - 1) * pages::PAGE as u64;
    file.write_all_at(&[1; 100], place + 100).unwrap();
    let before = fs::read(&path).unwrap();
    for steps in 0.. {
        let told = Cell::new(0);
        let progress = |done, all| {
            assert!(told.get() > 0 || done == 0);
            told.set(told.get() + 1);
            match told.get() > steps {
                true if done == all => Err(UsirError::internal("not in the end")),
                true => Err(UsirError::internal("no more")),
                false => Ok(()),
            }
        };
        let stopped = match repair(dir.path(), &key, &progress, |_| Vec::new()) {
            Err(stopped) => stopped,
            Ok(repaired) => {
                assert!(!repaired.lost.is_empty() && fs::read(&path).unwrap() != before);
                // While it copies, while it looks for what is lost, and before
                // the new file counts.
                assert_eq!(steps, 3);
                break;
            }
        };
        assert_eq!(stopped.message, if steps == 2 { "not in the end" } else { "no more" });
        assert!(fs::read(&path).unwrap() == before);
    }
}
