// SPDX-License-Identifier: AGPL-3.0-only

//! Databases of earlier versions of the directory.

mod common;

use common::*;
use usir_directory::store::Store;

const BEFORE_LIMITS: [&str; 3] = [
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_reports.sql"),
    include_str!("../migrations/0003_admin.sql"),
];

/// A server that was refused with its port is refused on every port from now on, and
/// the reports in the queue get their sizes and reasons.
#[tokio::test]
async fn refused_servers_lose_their_ports() {
    let db = TestDb::new().await;
    let store = Store::connect(&db.url, 2).await.expect("connect");
    let run = async |sql: &'static str| {
        sqlx::raw_sql(sql)
            .execute(store.pool())
            .await
            .expect("statement");
    };
    run("CREATE TABLE schema_migrations (version integer PRIMARY KEY, applied_ts bigint NOT NULL)")
        .await;
    for migration in BEFORE_LIMITS {
        run(migration).await;
    }
    run("INSERT INTO schema_migrations VALUES (1, 0), (2, 0), (3, 0); \
         INSERT INTO rejected_servers VALUES ('a.example:8448', 2), ('a.example:443', 1), \
             ('b.example', 3), ('b.example:1', 1), ('[2001:db8::12]:80', 4), ('[2001:db8::13]', 5); \
         INSERT INTO entries (server_name, space_id, status, submitted_ts, status_ts, next_fetch_ts) \
             VALUES ('a.example', '!1', 'listed', 0, 0, 1), ('a.example:8448', '!2', 'rejected_server', 0, 0, NULL), \
             ('a.example:9000', '!3', 'pending', 0, 0, 1), ('b.example:2', '!4', 'removed', 0, 0, NULL), \
             ('c.example:8448', '!5', 'listed', 0, 0, 1); \
         INSERT INTO reports (id, from_server, source_report_id, server_name, space_id, report, \
             received_ts, state_ts) VALUES ('dr_1', 'a.example', 'r_1', 'a.example', '!1', \
             '{\"reason\": \"夜\"}', 0, 0)")
        .await;

    store.migrate(START_MS).await.expect("migrate");
    assert_eq!(
        store.rejected_servers().await.expect("list"),
        ["[2001:db8::12]", "[2001:db8::13]", "a.example", "b.example"]
    );
    let statuses: Vec<(String, String, Option<i64>)> =
        sqlx::query_as("SELECT space_id, status, next_fetch_ts FROM entries ORDER BY space_id")
            .fetch_all(store.pool())
            .await
            .expect("entries");
    let expected = [
        ("!1", "rejected_server", None),
        ("!2", "rejected_server", None),
        ("!3", "rejected_server", None),
        ("!4", "removed", None),
        ("!5", "listed", Some(1)),
    ];
    let expected: Vec<(String, String, Option<i64>)> = expected
        .into_iter()
        .map(|(id, status, next)| (id.to_owned(), status.to_owned(), next))
        .collect();
    assert_eq!(statuses, expected);
    let report: (i64, String) = sqlx::query_as("SELECT report_bytes, reason FROM reports")
        .fetch_one(store.pool())
        .await
        .expect("report");
    assert_eq!(report, (17, "夜".to_owned()));

    // Once is enough.
    store.migrate(START_MS).await.expect("migrate again");
    store.pool().close().await;
    db.drop_database().await;
}

/// Whoever goes back to an earlier version of the directory is told so, before it
/// writes into tables it does not know. Starting the same version again changes nothing.
#[tokio::test]
async fn a_database_of_a_later_version_is_refused() {
    let db = TestDb::new().await;
    let store = Store::connect(&db.url, 2).await.expect("connect");
    let applied = async || -> Vec<(i32, i64)> {
        sqlx::query_as("SELECT version, applied_ts FROM schema_migrations ORDER BY version")
            .fetch_all(store.pool())
            .await
            .expect("versions")
    };
    store.migrate(START_MS).await.expect("migrate");
    let mut versions = applied().await;
    store.migrate(START_MS + 1).await.expect("migrate again");
    assert_eq!(applied().await, versions);

    let later = (versions.len() as i32 + 1, START_MS + 2);
    sqlx::query("INSERT INTO schema_migrations (version, applied_ts) VALUES ($1, $2)")
        .bind(later.0)
        .bind(later.1)
        .execute(store.pool())
        .await
        .expect("a later version");
    versions.push(later);
    let refused = store.migrate(START_MS + 3).await.expect_err("refused");
    assert!(refused.to_string().contains("newer version"), "{refused}");
    assert_eq!(applied().await, versions);
    store.pool().close().await;
    db.drop_database().await;
}
