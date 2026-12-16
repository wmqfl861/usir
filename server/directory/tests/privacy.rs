// SPDX-License-Identifier: AGPL-3.0-only

//! Acceptance 5, the privacy half: after a full listing loop, neither the
//! database nor the log (with the production log filter) contains an account
//! ID or an address. One test per binary, because it installs the global log
//! subscriber.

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

    let mut dump = String::new();
    for table in [
        "entries",
        "rejected_servers",
        "keywords",
        "categories",
        "schema_migrations",
    ] {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT row_to_json(t)::text FROM {table} t"
        )))
        .fetch_all(dir.store.pool())
        .await
        .expect("dump");
        dump.push_str(&rows.join("\n"));
    }
    assert!(dump.contains("读书会"), "the dump has the cards");
    let log = String::from_utf8(log.0.lock().expect("lock").clone()).expect("utf-8");
    assert!(
        log.contains("listing status changed"),
        "the log has the pulls"
    );
    for (what, text) in [("database", &dump), ("log", &log)] {
        for needle in ["@usir-service", "@owner-", "127.0.0.1", "::1", "localhost"] {
            assert!(!text.contains(needle), "{what} contains {needle}");
        }
    }
    dir.finish().await;
}
