// SPDX-License-Identifier: AGPL-3.0-only

//! Acceptance 5, the fetching half: pulls never reach internal addresses,
//! and slow or oversized answers are cut off.

mod common;

use common::*;
use usir_directory::net::{SrvRecord, StaticDns};

#[tokio::test]
async fn internal_addresses_are_never_fetched() {
    let internal = FakeHomeserver::start("internal.usir.test").await;
    let port = internal.addr.port();
    let mut dns = StaticDns::default();
    dns.hosts
        .insert("internal.usir.test".into(), vec![ip("127.0.0.1")]);
    dns.hosts.insert(
        "metadata.usir.test".into(),
        vec![ip("169.254.169.254"), ip("10.0.0.7")],
    );
    dns.srv.insert(
        "_matrix-fed._tcp.internal.usir.test".into(),
        vec![SrvRecord {
            priority: 0,
            weight: 0,
            port,
            target: "internal.usir.test".into(),
        }],
    );
    let dir = TestDirectory::start(Options {
        allow_private: false,
        dns,
        ..Options::default()
    })
    .await;

    let names = [
        "internal.usir.test".to_owned(),
        "metadata.usir.test".to_owned(),
        format!("127.0.0.1:{port}"),
        format!("[::1]:{port}"),
        "10.1.2.3".to_owned(),
    ];
    for (seed, server_name) in names.iter().enumerate() {
        let s = space(server_name, 100 + seed as i64);
        internal.list(&s, card(&s, "内网", "", "other", &["x"], 1));
        assert_eq!(dir.submit(server_name, &s.id).await.0, 202, "{server_name}");
        let entry = dir
            .store
            .entry(server_name, &s.id)
            .await
            .expect("entry")
            .expect("pending");
        assert_eq!(entry.status.as_str(), "pending");
        assert_eq!(
            entry.last_error.as_deref(),
            Some("address_not_public"),
            "{server_name}"
        );
    }
    assert_eq!(
        internal.requests(),
        0,
        "no request reached the internal server"
    );
    // Retried a few times, then forgotten.
    for _ in 0..3 {
        dir.advance(HOUR_MS).await;
    }
    for (seed, server_name) in names.iter().enumerate() {
        let s = space(server_name, 100 + seed as i64);
        assert_eq!(dir.status(server_name, &s.id).await, None, "{server_name}");
    }
    assert_eq!(internal.requests(), 0);
    assert_eq!(internal.version_requests(), 0);
    dir.finish().await;
}

#[tokio::test]
async fn slow_answers_are_cut_off() {
    let hs1 = FakeHomeserver::start("hs1.usir.test").await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "[fetch]\ntimeout_ms = 300\n").await;
    let slow = space("hs1.usir.test", 200);
    let body = serde_json::json!({"v": 1, "card": card(&slow, "慢", "", "other", &["x"], 1), "create_event": slow.create_event});
    // Never answered: without the time limit there would be no error yet.
    let gate = Gate::closed();
    hs1.answer(&slow.id, gate.hold(Answer::Json(body)));
    assert_eq!(dir.submit("hs1.usir.test", &slow.id).await.0, 202);
    let entry = dir
        .store
        .entry("hs1.usir.test", &slow.id)
        .await
        .expect("entry")
        .expect("pending");
    assert_eq!(entry.last_error.as_deref(), Some("timeout"));
    dir.finish().await;
}

#[tokio::test]
async fn large_and_redirected_answers_are_refused() {
    let hs1 = FakeHomeserver::start("hs1.usir.test").await;
    let dir =
        TestDirectory::with_homeservers(&[&hs1], "[fetch]\nmax_response_bytes = 4096\n").await;

    let large = space("hs1.usir.test", 201);
    hs1.answer(&large.id, Answer::Bytes(64 * 1024));
    assert_eq!(dir.submit("hs1.usir.test", &large.id).await.0, 202);
    let entry = dir
        .store
        .entry("hs1.usir.test", &large.id)
        .await
        .expect("entry")
        .expect("pending");
    assert_eq!(entry.last_error.as_deref(), Some("response_too_large"));

    let moved = space("hs1.usir.test", 202);
    hs1.answer(&moved.id, Answer::Status(302));
    assert_eq!(dir.submit("hs1.usir.test", &moved.id).await.0, 202);
    let entry = dir
        .store
        .entry("hs1.usir.test", &moved.id)
        .await
        .expect("entry")
        .expect("pending");
    assert_eq!(entry.last_error.as_deref(), Some("redirect"));
    dir.finish().await;
}
