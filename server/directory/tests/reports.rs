// SPDX-License-Identifier: AGPL-3.0-only

//! The report queue (WP10 acceptance 7: reports of listed communities also
//! reach the directory's queue). hs1 is the reporting server, hs2 holds the
//! listed community; both are fake homeservers, the database is real.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use serde_json::{Value, json};
use tokio::sync::watch;
use usir_directory::reports::{Taken, purge_resolved};
use usir_directory::store::ReportRow;

const HS1: &str = "hs1.usir.test";
const HS2: &str = "hs2.usir.test";
const BOB: &str = "@bob:hs2.usir.test";

/// hs1 and hs2, and a directory that lists a community of hs2.
async fn setup(config: &str) -> (FakeHomeserver, FakeHomeserver, TestDirectory, Space) {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = TestDirectory::with_homeservers(&[&hs1, &hs2], config).await;
    let listed = space(HS2, 1);
    hs2.list(
        &listed,
        card(
            &listed,
            "夜跑团",
            "每周三晚上一起跑步",
            "sports",
            &["跑步"],
            40,
        ),
    );
    assert_eq!(dir.submit(HS2, &listed.id).await.0, 202);
    assert_eq!(dir.status(HS2, &listed.id).await.as_deref(), Some("listed"));
    (hs1, hs2, dir, listed)
}

async fn queue(dir: &TestDirectory) -> Vec<ReportRow> {
    let page = dir.store.list_reports(None, None, 50, i64::MAX, 0).await;
    page.expect("queue").0
}

fn details(row: &ReportRow) -> Value {
    serde_json::from_str(row.report.get()).expect("JSON")
}

fn kept(taken: &[Taken]) -> usize {
    taken.iter().filter(|t| matches!(t, Taken::Kept(_))).count()
}

/// Acceptance 7: a report of a listed community, handed over by the reporter's
/// server, is in the directory's queue with the reporting server and the
/// details as handed over.
#[tokio::test]
async fn reports_of_listed_communities_go_into_the_queue() {
    let (hs1, _hs2, dir, listed) = setup("").await;
    let copy = handed_over(&report_id(1), HS1, &listed, BOB);
    hs1.offer(&report_id(1), &token(1), Answer::Json(copy.clone()));

    let (status, body) = dir.announce(HS1, &report_id(1), &token(1)).await;
    assert_eq!((status, body), (202, json!({"v": 1, "known": false})));
    let taken = dir.pick_up().await;
    let [Taken::Kept(id)] = taken.as_slice() else {
        panic!("not kept: {taken:?}");
    };
    let [row] = queue(&dir).await.try_into().expect("one report");
    assert_eq!(row.id, *id);
    assert_eq!(row.from_server, HS1);
    assert_eq!(row.source_report_id, report_id(1));
    assert_eq!(
        (row.server_name.as_str(), row.space_id.as_str()),
        (HS2, listed.id.as_str())
    );
    assert_eq!(details(&row), copy["report"]);
    assert_eq!(
        (row.state.as_str(), row.received_ts, row.note),
        ("open", START_MS, None)
    );
    dir.finish().await;
}

/// Acceptance 7: an announcement in another server's name is dropped, because
/// that server hands nothing over for it; so is one of a server that cannot be
/// reached.
#[tokio::test]
async fn forged_announcements_are_dropped() {
    let (hs1, _hs2, dir, _listed) = setup("").await;
    assert_eq!(dir.announce(HS1, &report_id(2), &token(2)).await.0, 202);
    assert_eq!(
        dir.announce("hs9.usir.test", &report_id(3), &token(3))
            .await
            .0,
        202
    );
    let mut taken = dir.pick_up().await;
    taken.sort_by_key(|t| format!("{t:?}"));
    assert_eq!(
        taken,
        vec![Taken::Dropped("refused"), Taken::Dropped("unreachable")]
    );
    assert_eq!(hs1.pickups().len(), 1);
    assert!(queue(&dir).await.is_empty());
    dir.finish().await;
}

/// Acceptance 7: a pickup token works once. Repeated announcements are picked
/// up once, and an announcement of a report in the queue is not picked up again:
/// the answer says that it is there, so that the other server stops announcing it.
#[tokio::test]
async fn a_report_is_picked_up_once() {
    let (hs1, hs2, dir, listed) = setup("").await;
    hs1.offer(
        &report_id(4),
        &token(4),
        Answer::Json(handed_over(&report_id(4), HS1, &listed, BOB)),
    );
    for _ in 0..3 {
        let (status, answer) = dir.announce(HS1, &report_id(4), &token(4)).await;
        assert_eq!((status, &answer["known"]), (202, &json!(false)));
    }
    assert_eq!(kept(&dir.pick_up().await), 1);
    let (status, answer) = dir.announce(HS1, &report_id(4), &token(4)).await;
    assert_eq!((status, &answer["known"]), (202, &json!(true)));
    assert!(dir.pick_up().await.is_empty());
    assert_eq!(hs1.pickups().len(), 1);
    assert_eq!(queue(&dir).await.len(), 1);
    // The same report ID from another server is another report.
    let hs2_copy = handed_over(&report_id(4), HS2, &listed, BOB);
    hs2.offer(&report_id(4), &token(5), Answer::Json(hs2_copy));
    let (status, answer) = dir.announce(HS2, &report_id(4), &token(5)).await;
    assert_eq!((status, &answer["known"]), (202, &json!(false)));
    assert_eq!(kept(&dir.pick_up().await), 1);
    assert_eq!(queue(&dir).await.len(), 2);
    dir.finish().await;
}

/// A newer announcement of a waiting one brings the token that works.
#[tokio::test]
async fn a_newer_announcement_brings_the_token_that_works() {
    let (hs1, _hs2, dir, listed) = setup("").await;
    hs1.offer(
        &report_id(6),
        &token(7),
        Answer::Json(handed_over(&report_id(6), HS1, &listed, BOB)),
    );
    assert_eq!(dir.announce(HS1, &report_id(6), &token(6)).await.0, 202);
    assert_eq!(dir.announce(HS1, &report_id(6), &token(7)).await.0, 202);
    assert_eq!(kept(&dir.pick_up().await), 1);
    let pickups = hs1.pickups();
    assert_eq!(pickups.len(), 1);
    assert_eq!(pickups[0].1["pickup_token"], json!(token(7)));
    dir.finish().await;
}

/// The token goes in the body of the pickup, never in a URL.
#[tokio::test]
async fn the_token_is_never_in_a_url() {
    let (hs1, _hs2, dir, listed) = setup("").await;
    hs1.offer(
        &report_id(8),
        &token(8),
        Answer::Json(handed_over(&report_id(8), HS1, &listed, BOB)),
    );
    dir.announce(HS1, &report_id(8), &token(8)).await;
    dir.pick_up().await;
    let [(uri, body)] = hs1.pickups().try_into().expect("one pickup");
    assert_eq!(
        uri,
        format!("/_usir/public/v1/reports/{}/pickup", report_id(8))
    );
    assert_eq!(body, json!({"v": 1, "pickup_token": token(8)}));
    dir.finish().await;
}

/// The queue keeps the details as the contract has them: a copy that carries
/// message keys or names the reporter, which it never should, loses them.
#[tokio::test]
async fn the_queue_keeps_no_message_key_and_no_reporter() {
    let (hs1, _hs2, dir, listed) = setup("").await;
    let mut copy = handed_over(&report_id(9), HS1, &listed, BOB);
    copy["report"]["evidence"][0]["message_key"] = json!(MESSAGE_KEY);
    copy["report"]["reporter"] = json!("@alice:hs1.usir.test");
    hs1.offer(&report_id(9), &token(9), Answer::Json(copy));
    dir.announce(HS1, &report_id(9), &token(9)).await;
    assert_eq!(kept(&dir.pick_up().await), 1);
    let [row] = queue(&dir).await.try_into().expect("one report");
    assert_eq!(
        details(&row),
        handed_over(&report_id(9), HS1, &listed, BOB)["report"]
    );
    let stored = row.report.get();
    assert!(!stored.contains(MESSAGE_KEY) && !stored.contains("@alice"));
    dir.finish().await;
}

/// What a sender puts into a message keeps no report out of the queue: twenty
/// of the longest messages, text whose every byte Synapse writes as six, and
/// U+0000, which PostgreSQL keeps none of in JSON.
#[tokio::test]
async fn long_and_odd_messages_reach_the_queue() {
    let (hs1, _hs2, dir, listed) = setup("").await;
    let texts = [
        ("长".repeat(21_000), "长".repeat(21_000)),
        ("\u{fffd}".repeat(48_000), "\u{fffd}".repeat(48_000)),
        ("a\0b".to_owned(), "a\u{fffd}b".to_owned()),
    ];
    for (seed, (text, kept_text)) in (30..).zip(texts) {
        let mut copy = handed_over(&report_id(seed), HS1, &listed, BOB);
        let mut item = copy["report"]["evidence"][0].clone();
        item["content"]["body"] = json!(text);
        copy["report"]["evidence"] = json!(vec![item; 20]);
        hs1.offer(&report_id(seed), &token(seed), Answer::Escaped(copy));
        dir.announce(HS1, &report_id(seed), &token(seed)).await;
        let taken = dir.pick_up().await;
        assert_eq!(kept(&taken), 1, "{seed}: {taken:?}");
        let rows = queue(&dir).await;
        let row = rows
            .iter()
            .find(|r| r.source_report_id == report_id(seed))
            .expect("in the queue");
        let details = details(row);
        let evidence = details["evidence"].as_array().expect("evidence");
        assert_eq!(evidence.len(), 20);
        for item in evidence {
            assert_eq!(item["content"]["body"], json!(kept_text), "{seed}");
        }
    }
    dir.finish().await;
}

/// Only reports of communities the directory knows are kept; reports of
/// private chats never come to the directory.
#[tokio::test]
async fn reports_the_directory_has_no_business_with_are_dropped() {
    let (hs1, _hs2, dir, listed) = setup("").await;
    let unknown = space(HS2, 2);
    hs1.offer(
        &report_id(10),
        &token(10),
        Answer::Json(handed_over(&report_id(10), HS1, &unknown, BOB)),
    );
    let mut dm = handed_over(&report_id(11), HS1, &listed, BOB);
    dm["report"]["target"] = json!({"kind": "dm", "room_id": "!dm:hs1.usir.test", "user_id": BOB});
    hs1.offer(&report_id(11), &token(11), Answer::Json(dm));
    let mut other = handed_over(&report_id(12), HS1, &listed, BOB);
    other["report"]["report_id"] = json!(report_id(13));
    hs1.offer(&report_id(12), &token(12), Answer::Json(other));
    hs1.offer(&report_id(14), &token(14), Answer::Bytes(10));
    for seed in [10, 11, 12, 14] {
        dir.announce(HS1, &report_id(seed), &token(seed)).await;
    }
    let mut taken = dir.pick_up().await;
    taken.sort_by_key(|t| format!("{t:?}"));
    assert_eq!(
        taken,
        vec![
            Taken::Dropped("copy_invalid"),
            Taken::Dropped("copy_other_report"),
            Taken::Dropped("not_a_community"),
            Taken::Dropped("unknown_community"),
        ]
    );
    assert!(queue(&dir).await.is_empty());
    dir.finish().await;
}

/// Servers that answer badly or too much are out of reach for this report.
#[tokio::test]
async fn pickups_that_fail_are_dropped() {
    let (hs1, _hs2, dir, listed) = setup("[reports]\nmax_copy_bytes = 4096\n").await;
    hs1.offer(&report_id(15), &token(15), Answer::Bytes(8192));
    hs1.offer(&report_id(16), &token(16), Answer::Status(500));
    hs1.offer(
        &report_id(17),
        &token(17),
        Answer::Json(handed_over(&report_id(17), HS1, &listed, BOB)),
    );
    for seed in [15, 16] {
        dir.announce(HS1, &report_id(seed), &token(seed)).await;
    }
    assert_eq!(dir.pick_up().await, vec![Taken::Dropped("unreachable"); 2]);
    hs1.set_down(true);
    dir.announce(HS1, &report_id(17), &token(17)).await;
    assert_eq!(dir.pick_up().await, vec![Taken::Dropped("unreachable")]);
    assert!(queue(&dir).await.is_empty());
    dir.finish().await;
}

/// Announcements are checked; the errors do not repeat what was sent.
#[tokio::test]
async fn announcements_are_checked() {
    let (_hs1, _hs2, dir, _listed) = setup("").await;
    let good =
        json!({"v": 1, "from_server": HS1, "report_id": report_id(18), "pickup_token": token(18)});
    let cases = [
        ("v", json!(0), "M_INVALID_PARAM"),
        ("from_server", json!("hs1 usir test"), "M_INVALID_PARAM"),
        ("from_server", json!("HS1.usir.test"), "M_INVALID_PARAM"),
        ("from_server", json!(7), "M_INVALID_PARAM"),
        ("report_id", json!("r_short"), "M_INVALID_PARAM"),
        ("report_id", json!("../../admin"), "M_INVALID_PARAM"),
        ("pickup_token", json!("too-short"), "M_INVALID_PARAM"),
        (
            "pickup_token",
            json!(format!("{}/", "a".repeat(42))),
            "M_INVALID_PARAM",
        ),
    ];
    for (field, value, errcode) in cases {
        let mut body = good.clone();
        body[field] = value.clone();
        let (status, answer) = dir.post("/v1/reports", body).await;
        assert_eq!(
            (status, answer["errcode"].as_str()),
            (400, Some(errcode)),
            "{field}"
        );
        let text = answer.to_string();
        if let Some(sent) = value.as_str() {
            assert!(!text.contains(sent), "{field} is repeated");
        }
    }
    for field in ["from_server", "report_id", "pickup_token"] {
        let mut body = good.clone();
        body.as_object_mut().expect("object").remove(field);
        let (status, answer) = dir.post("/v1/reports", body).await;
        assert_eq!(
            (status, answer["errcode"].as_str()),
            (400, Some("M_MISSING_PARAM"))
        );
    }
    assert_eq!(dir.inbox.waiting_count(), 0);
    dir.finish().await;
}

/// The queue of waiting pickups is bounded, and each server has its own hourly
/// limit. What one caller has of them is in `limits.rs`.
#[tokio::test]
async fn announcements_are_limited() {
    let (_hs1, _hs2, dir, _listed) =
        setup("[reports]\nwaiting_max = 2\nper_server_per_hour = 3\n").await;
    for seed in [20, 21] {
        assert_eq!(
            dir.announce(HS1, &report_id(seed), &token(seed)).await.0,
            202
        );
    }
    let (status, answer) = dir.announce(HS2, &report_id(22), &token(22)).await;
    assert_eq!(
        (status, answer["errcode"].as_str()),
        (429, Some("M_LIMIT_EXCEEDED"))
    );
    assert!(answer["retry_after_ms"].as_u64().is_some_and(|ms| ms > 0));
    dir.pick_up().await;
    // hs1 may make three announcements an hour, hs2 too.
    assert_eq!(dir.announce(HS1, &report_id(23), &token(23)).await.0, 202);
    assert_eq!(dir.announce(HS1, &report_id(24), &token(24)).await.0, 429);
    assert_eq!(dir.announce(HS2, &report_id(25), &token(25)).await.0, 202);
    dir.pick_up().await;
    dir.clock.advance(HOUR_MS);
    assert_eq!(dir.announce(HS1, &report_id(24), &token(24)).await.0, 202);
    dir.finish().await;
}

/// The directory takes nothing from a server that it refuses, reports included. That
/// also stops one that floods the queue.
#[tokio::test]
async fn refused_servers_cannot_announce() {
    let (hs1, _hs2, dir, listed) = setup("").await;
    for seed in [1, 2] {
        let copy = handed_over(&report_id(seed), HS1, &listed, BOB);
        hs1.offer(&report_id(seed), &token(seed), Answer::Json(copy));
    }
    // One waits already when its server is refused.
    assert_eq!(dir.announce(HS1, &report_id(1), &token(1)).await.0, 202);
    dir.store
        .set_rejected_servers(&["*.usir.test".to_owned()], by_operator())
        .await
        .expect("refuse");
    let (status, answer) = dir.announce(HS1, &report_id(2), &token(2)).await;
    assert_eq!(
        (
            status,
            answer["errcode"].as_str(),
            answer["reason"].as_str()
        ),
        (
            403,
            Some("USIR_DIRECTORY_REJECTED"),
            Some("server_rejected")
        )
    );
    assert_eq!(dir.pick_up().await, [Taken::Dropped("server_rejected")]);
    assert!(queue(&dir).await.is_empty());
    dir.store
        .set_rejected_servers(&[], by_operator())
        .await
        .expect("let in");
    assert_eq!(dir.announce(HS1, &report_id(2), &token(2)).await.0, 202);
    assert_eq!(kept(&dir.pick_up().await), 1);
    dir.finish().await;
}

/// The running directory picks announcements up by itself.
#[tokio::test]
async fn the_inbox_picks_up_by_itself() {
    let (hs1, _hs2, dir, listed) = setup("").await;
    let (stop, stopped) = watch::channel(false);
    let running = tokio::spawn(dir.inbox.clone().run(stopped));
    for seed in [26, 27, 28] {
        hs1.offer(
            &report_id(seed),
            &token(seed),
            Answer::Json(handed_over(&report_id(seed), HS1, &listed, BOB)),
        );
        dir.announce(HS1, &report_id(seed), &token(seed)).await;
    }
    let mut rows: Vec<ReportRow> = Vec::new();
    for _ in 0..100 {
        rows = queue(&dir).await;
        if rows.len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(rows.len(), 3);
    stop.send(true).expect("stop");
    tokio::time::timeout(Duration::from_secs(5), running)
        .await
        .expect("stops")
        .expect("joined");
    let sources: Vec<Value> = rows.iter().map(|r| json!(r.source_report_id)).collect();
    for seed in [26, 27, 28] {
        assert!(sources.contains(&json!(report_id(seed))));
    }
    dir.finish().await;
}

/// Resolved reports leave the queue by themselves after resolved_keep_days: the
/// directory looks when it starts, and every hour.
#[tokio::test]
async fn resolved_reports_leave_the_queue_by_themselves() {
    const DAY_MS: i64 = 24 * 60 * 60 * 1000;
    let (hs1, _hs2, dir, listed) = setup(&admin_config()).await;
    for seed in [40, 41, 42] {
        let copy = handed_over(&report_id(seed), HS1, &listed, BOB);
        hs1.offer(&report_id(seed), &token(seed), Answer::Json(copy));
        dir.announce(HS1, &report_id(seed), &token(seed)).await;
    }
    assert_eq!(kept(&dir.pick_up().await), 3);
    let reports: Vec<String> = queue(&dir).await.into_iter().map(|r| r.id).collect();
    let resolve = async |id: &str| {
        let change = json!({"v": 1, "state": "resolved"});
        let path = format!("/admin/v1/reports/{id}");
        assert_eq!(dir.admin("PUT", &path, Some(change)).await.0, 200);
    };

    resolve(&reports[0]).await;
    dir.clock.advance(91 * DAY_MS);
    let (stop, stopped) = watch::channel(false);
    let purging = tokio::spawn(purge_resolved(
        dir.store.clone(),
        Arc::new(dir.clock.clone()),
        90,
        stopped,
    ));
    eventually("the first one leaves", async || {
        queue(&dir).await.len() == 2
    })
    .await;

    resolve(&reports[1]).await;
    dir.clock.advance(91 * DAY_MS);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(60 * 60)).await;
    tokio::time::resume();
    eventually("the second one leaves", async || {
        queue(&dir).await.len() == 1
    })
    .await;
    assert_eq!(queue(&dir).await[0].id, reports[2], "the open one stays");

    stop.send(true).expect("stop");
    tokio::time::timeout(Duration::from_secs(5), purging)
        .await
        .expect("stops")
        .expect("joined");
    dir.finish().await;
}
