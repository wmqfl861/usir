// SPDX-License-Identifier: AGPL-3.0-only

//! Acceptance 5, the privacy half: after a full listing loop, neither the
//! database nor the log (with the production log filter) contains an account
//! ID or an address. A report in the queue names the senders of the reported
//! messages and nobody else: never the reporter, and neither the message keys
//! nor the pickup token are kept or logged. The operators' decisions are kept
//! with their backend session, but the log has neither the assertions nor the
//! operators' notes and what they tell an owner. The secret with which a server
//! asks is neither kept nor logged. The service can tell whether the database's own log takes
//! values. One test per binary, because it installs the global log subscriber.

mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use common::*;
use ed25519_dalek::SigningKey;
use serde_json::json;
use tracing_subscriber::EnvFilter;
use usir_directory::clock::Clock;
use usir_directory::store::Store;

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
    let dir = TestDirectory::with_homeservers(&[&hs1], &admin_config()).await;
    let mut spaces = Vec::new();
    for seed in 0..4 {
        let s = space("hs1.usir.test", 300 + seed);
        hs1.list_asking(
            &s,
            card(
                &s,
                &format!("读书会 {seed}"),
                "每月读一本书",
                "books",
                &["读书"],
                10,
            ),
            &ask(7).1,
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
        .set_keywords(&["读一本".to_owned()], by_operator())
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
    copy["report"]["evidence"][0]["message_key"] = json!(MESSAGE_KEY);
    copy["report"]["reporter"] = serde_json::json!("@reporter-1:hs1.usir.test");
    hs1.offer(&report_id(1), &token(1), Answer::Json(copy));
    assert_eq!(
        dir.announce("hs1.usir.test", &report_id(1), &token(1))
            .await
            .0,
        202
    );
    assert_eq!(dir.pick_up().await.len(), 1);

    // The operators resolve the report and take the community down, each with
    // a note; one request comes with an assertion of a key nobody trusts.
    let now = dir.clock.now_ms();
    let valid = signed(assertion_object(ADMIN_SESSION, now), &admin_key());
    let forged = bearer_token(&signed(
        assertion_object(ADMIN_SESSION, now),
        &SigningKey::from_bytes(&[9; 32]),
    ));
    let (status, queue) = dir.admin("GET", "/admin/v1/reports", None).await;
    assert_eq!(status, 200);
    let id = queue["items"][0]["id"].as_str().expect("id").to_owned();
    let resolve = json!({"v": 1, "state": "resolved", "note": "备注一：已核实"});
    let path = format!("/admin/v1/reports/{id}");
    assert_eq!(dir.admin("PUT", &path, Some(resolve)).await.0, 200);
    let remove = json!({"v": 1, "listed": false, "note": "备注二：群主骂人",
        "told": {"reason": "harassment", "message": "写给群主的话"}});
    let path = format!("/admin/v1/listings/hs1.usir.test/{}", spaces[1].id);
    assert_eq!(dir.admin("PATCH", &path, Some(remove)).await.0, 200);
    let (secret_ask, _) = ask(7);
    let (_, refused) = dir
        .submit_asking("hs1.usir.test", &spaces[1].id, &secret_ask)
        .await;
    assert_eq!(refused["removal"]["message"], json!("写给群主的话"));
    let auth = format!("Bearer {forged}");
    let headers = [("authorization", auth.as_str())];
    let refused = dir
        .request("GET", "/admin/v1/session", &headers, None)
        .await;
    assert_eq!(refused.0, 401);

    let mut dump = String::new();
    let mut reports = String::new();
    for table in [
        "entries",
        "rejected_servers",
        "keywords",
        "categories",
        "schema_migrations",
        "reports",
        "admin_actions",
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
    assert!(
        log.contains("admin action") && log.contains("admin request refused"),
        "the log has the operators' requests"
    );
    assert!(
        dump.contains("report.resolve") && dump.contains("listing.remove"),
        "the database has the operators' decisions"
    );
    for (what, text) in [("database", &dump), ("log", &log)] {
        for needle in [
            secret_ask.as_str(),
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
            MESSAGE_KEY,
            secret.as_str(),
            "127.0.0.1",
            "::1",
            "localhost",
        ] {
            assert!(!text.contains(needle), "{what} contains {needle}");
        }
    }
    let token = bearer_token(&valid);
    let sig = valid["sig"].as_str().expect("sig");
    for needle in [
        "滚出去",
        "群主在频道里骂人",
        "备注一",
        "备注二",
        "写给群主的话",
        token.as_str(),
        forged.as_str(),
        sig,
        ADMIN_SESSION,
    ] {
        assert!(!log.contains(needle), "the log contains {needle}");
    }

    // What the database writes into its own log is up to whoever runs it, so the
    // service looks at the setting when it starts, and warns.
    let url = dir.db.as_ref().expect("database").url.clone();
    for (setting, takes_values) in [("default", true), ("verbose", true), ("terse", false)] {
        let url = format!("{url}?options[log_error_verbosity]={setting}");
        let store = Store::connect(&url, 1).await.expect("connect");
        let answer = store.logs_values().await.expect("setting");
        assert_eq!(answer, takes_values, "{setting}");
        store.pool().close().await;
    }
    dir.finish().await;
}
