// SPDX-License-Identifier: AGPL-3.0-only

//! Acceptance 5, the privacy half: after a full listing loop, neither the
//! database nor the log (with the production log filter) contains an account
//! ID or an address. A report in the queue names the senders of the reported
//! messages and nobody else: never the reporter, and neither the session keys
//! nor the pickup token are kept or logged. One test per binary, because it
//! installs the global log subscriber.

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use common::*;
use tracing_subscriber::EnvFilter;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("lock").extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn no_accounts_or_addresses_in_database_or_log() {
    let log = Captured::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::new(usir_directory::DEFAULT_LOG_FILTER))
        .with_writer(move || writer.clone())
        .with_ansi(false)
        .init();

    let hs1 = FakeHomeserver::start("hs1.usir.test").await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "").await;
    let mut spaces = Vec::new();
    for seed in 0..4 {
        let s = space("hs1.usir.test", 300 + seed);
        hs1.list(
            &s,
            card(
                &s,
                &format!("读书会 {seed}"),
                "每月读一本书",
                "books",
                &["读书"],
                10,
            ),
        );
        assert_eq!(dir.submit("hs1.usir.test", &s.id).await.0, 202);
        spaces.push(s);
    }
    // A refused submission, a delisting, an outage and a recovery.
    let foreign = space("hs1.usir.test", 399);
    hs1.list(&foreign, card(&foreign, "x", "", "books", &["x"], 1));
    assert_eq!(dir.submit("hs2.usir.test", &foreign.id).await.0, 202);
    hs1.unlist(&spaces[0].id);
    hs1.set_down(true);
    dir.advance(DAY_MS).await;
    hs1.set_down(false);
    dir.advance(HOUR_MS).await;
    dir.store
        .set_keywords(&["读一本".to_owned()], START_MS)
        .await
        .expect("keywords");
    assert_eq!(dir.search(&[("q", "读书")]).await.len(), 0);

    // A report of a listed community, whose copy carries what it never should.
    let mut copy = handed_over(
        &report_id(1),
        "hs1.usir.test",
        &spaces[1],
        "@spammer:hs1.usir.test",
    );
    copy["report"]["evidence"][0]["session_key"] = serde_json::json!("c2Vzc2lvbi1rZXk");
    copy["report"]["reporter"] = serde_json::json!("@reporter-1:hs1.usir.test");
    hs1.offer(&report_id(1), &token(1), Answer::Json(copy));
    assert_eq!(
        dir.announce("hs1.usir.test", &report_id(1), &token(1))
            .await
            .0,
        202
    );
    assert_eq!(dir.pick_up().await.len(), 1);

    let mut dump = String::new();
    let mut reports = String::new();
    for table in [
        "entries",
        "rejected_servers",
        "keywords",
        "categories",
        "schema_migrations",
        "reports",
    ] {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT row_to_json(t)::text FROM {table} t"
        )))
        .fetch_all(dir.store.pool())
        .await
        .expect("dump");
        if table == "reports" {
            reports.push_str(&rows.join("\n"));
        } else {
            dump.push_str(&rows.join("\n"));
        }
    }
    assert!(dump.contains("读书会"), "the dump has the cards");
    assert!(
        reports.contains("@spammer:hs1.usir.test") && reports.contains("滚出去"),
        "the queue has the report"
    );
    let log = String::from_utf8(log.0.lock().expect("lock").clone()).expect("utf-8");
    assert!(
        log.contains("listing status changed"),
        "the log has the pulls"
    );
    assert!(log.contains("report received"), "the log has the report");
    for (what, text) in [("database", &dump), ("log", &log)] {
        for needle in [
            "@usir-service",
            "@owner-",
            "@spammer",
            "127.0.0.1",
            "::1",
            "localhost",
        ] {
            assert!(!text.contains(needle), "{what} contains {needle}");
        }
    }
    let secret = token(1);
    for (what, text) in [("report queue", &reports), ("log", &log)] {
        for needle in [
            "@reporter-",
            "c2Vzc2lvbi1rZXk",
            secret.as_str(),
            "127.0.0.1",
            "::1",
            "localhost",
        ] {
            assert!(!text.contains(needle), "{what} contains {needle}");
        }
    }
    for needle in ["滚出去", "群主在频道里骂人"] {
        assert!(!log.contains(needle), "the log contains {needle}");
    }
    dir.finish().await;
}
