// SPDX-License-Identifier: AGPL-3.0-only

//! No caller shuts others out. Anyone can submit and announce, in any server's
//! name, with servers of its own that are slow on purpose or hand large reports
//! over. Each test has one caller do as much of it as the directory lets it, and
//! then has another server do what it needs to.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use common::*;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use usir_directory::clock::Clock;
use usir_directory::config::RecheckConfig;
use usir_directory::fetch::{ListingOutcome, ListingSource, ServerCheck};
use usir_directory::net::BoxFuture;
use usir_directory::reports::Taken;
use usir_directory::store::SubmitResult;
use usir_directory::worker::Worker;

const HS1: &str = "hs1.usir.test";
const HS2: &str = "hs2.usir.test";
/// Where hs1's module calls from.
const HOME: &str = "203.0.113.1";
/// Somebody else.
const STRANGER: &str = "198.51.100.66";

fn name(errcode: &Value) -> Option<&str> {
    errcode["errcode"].as_str()
}

fn plain_card(space: &Space, name: &str) -> Value {
    card(space, name, "", "other", &["x"], 1)
}

async fn start(homeservers: &[&FakeHomeserver], config: &str) -> TestDirectory {
    TestDirectory::with_homeservers(homeservers, &format!("{BEHIND_PROXY}{config}")).await
}

/// Submissions in another server's name use up the caller's own share. The whole of a
/// name is limited as well, so that nobody makes the directory flood that server.
#[tokio::test]
async fn submissions_in_its_name_do_not_shut_a_server_out() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(
        &[&hs1],
        "[limits]\nsubmit_per_caller_per_hour = 3\nsubmit_per_server_per_hour = 8\n",
    )
    .await;
    let a = space(HS1, 1);
    hs1.list(&a, plain_card(&a, "围棋社"));
    for n in 0..10 {
        let (status, body) = dir.submit_from(STRANGER, HS1, &a.id).await;
        assert_eq!(status, if n < 3 { 202 } else { 429 });
        if n >= 3 {
            assert_eq!(name(&body), Some("M_LIMIT_EXCEEDED"));
            assert_eq!(body["retry_after_ms"], json!(HOUR_MS / 3));
        }
    }
    // Its own three an hour, whatever name it uses.
    let (status, _) = dir.submit_from(STRANGER, HS2, &space(HS2, 1).id).await;
    assert_eq!(status, 429);

    // hs1's module is not in the way of it.
    let b = space(HS1, 2);
    hs1.list(&b, plain_card(&b, "象棋社"));
    assert_eq!(dir.submit_from(HOME, HS1, &b.id).await.0, 202);
    assert_eq!(dir.status(HS1, &b.id).await.as_deref(), Some("listed"));

    // Eight in all for the name; hs1 was asked no more often than that.
    let mut taken = 4;
    for host in 100..110 {
        let ip = format!("203.0.113.{host}");
        taken += u32::from(dir.submit_from(&ip, HS1, &a.id).await.0 == 202);
    }
    assert_eq!(taken, 8);
    assert_eq!(hs1.requests(), 8);
    let c = space(HS2, 2);
    assert_eq!(dir.submit_from("203.0.113.200", HS2, &c.id).await.0, 202);
    dir.finish().await;
}

/// An address of the official server has no limits of its own, only those of the name.
#[tokio::test]
async fn unlimited_callers_have_no_share() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(
        &[&hs1],
        "[limits]\nsubmit_per_caller_per_hour = 1\nrequests_per_caller_per_minute = 2\n\
         submit_per_server_per_hour = 5\nunlimited_callers = [\"203.0.113.1\"]\n\
         [reports]\nper_caller_per_day = 1\nwaiting_per_caller = 1\n",
    )
    .await;
    let a = space(HS1, 1);
    hs1.list(&a, plain_card(&a, "围棋社"));
    for _ in 0..5 {
        assert_eq!(dir.submit_from(HOME, HS1, &a.id).await.0, 202);
    }
    assert_eq!(dir.submit_from(HOME, HS1, &a.id).await.0, 429);
    for seed in 0..5 {
        assert_eq!(dir.announce_from(HOME, HS1, seed).await.0, 202);
    }
    dir.finish().await;
}

/// Whoever submits waits for the pull only so long. It goes on without them.
#[tokio::test]
async fn a_slow_pull_goes_on_after_the_answer() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(&[&hs1], "submit_wait_ms = 100\n").await;
    let gate = Gate::closed();
    let a = space(HS1, 1);
    hs1.answer(&a.id, gate.hold(listed(&a, plain_card(&a, "慢吞吞"))));
    assert_eq!(dir.submit_from(HOME, HS1, &a.id).await.0, 202);
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("pending"));
    gate.open();
    eventually("it is listed", async || {
        dir.status(HS1, &a.id).await.as_deref() == Some("listed")
    })
    .await;
    assert_eq!(hs1.requests(), 1);
    dir.finish().await;
}

/// A caller whose submissions take long has a few places where they are pulled right
/// away. What goes beyond them is taken and waits for the worker, and others still hear
/// at once what became of theirs.
#[tokio::test]
async fn slow_servers_hold_only_their_callers_places() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = start(
        &[&hs1, &hs2],
        "[limits]\nimmediate_pulls = 3\nimmediate_pulls_per_caller = 2\n",
    )
    .await;
    let gate = Gate::closed();
    let slow: Vec<Space> = (1..=3).map(|seed| space(HS2, seed)).collect();
    for s in &slow {
        hs2.answer(&s.id, gate.hold(listed(s, plain_card(s, "慢吞吞"))));
    }
    let held: Vec<_> = slow[..2]
        .iter()
        .map(|s| dir.submitting(STRANGER, HS2, &s.id))
        .collect();
    eventually("two are being pulled", async || hs2.requests() == 2).await;
    // No result: nothing has been pulled yet.
    assert_eq!(
        dir.submit_from(STRANGER, HS2, &slow[2].id).await,
        (202, json!({"v": 1}))
    );
    assert_eq!(
        dir.status(HS2, &slow[2].id).await.as_deref(),
        Some("pending"),
        "the third waits for the worker"
    );

    // The third place is there for everybody else, with the reason of a refusal.
    let a = space(HS1, 11);
    hs1.list(&a, plain_card(&a, "围棋社"));
    assert_eq!(dir.submit_from(HOME, HS1, &a.id).await, result("taken"));
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("listed"));
    let b = space(HS1, 12);
    hs1.answer(&b.id, Answer::Json(json!({"v": 1})));
    let (status, body) = dir.submit_from(HOME, HS1, &b.id).await;
    assert_eq!(
        (status, body["reason"].as_str()),
        (403, Some("listing_invalid"))
    );

    // Places come back when a pull is done.
    gate.open();
    for answer in held {
        assert_eq!(answer.await.expect("answer"), 202);
    }
    for s in &slow[..2] {
        assert_eq!(dir.status(HS2, &s.id).await.as_deref(), Some("listed"));
    }
    let c = space(HS2, 13);
    hs2.list(&c, plain_card(&c, "快一点"));
    assert_eq!(dir.submit_from(STRANGER, HS2, &c.id).await.0, 202);
    assert_eq!(dir.status(HS2, &c.id).await.as_deref(), Some("listed"));
    dir.worker.run_once().await.expect("worker");
    assert_eq!(
        dir.status(HS2, &slow[2].id).await.as_deref(),
        Some("listed")
    );
    dir.finish().await;
}

/// New submissions and communities listed before have places of their own in the
/// worker, so that no flood of submissions holds up the daily pulls.
#[tokio::test]
async fn slow_submissions_do_not_hold_up_the_daily_pulls() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = start(
        &[&hs1, &hs2],
        "[limits]\nimmediate_pulls_per_caller = 1\n\
         [recheck]\nconcurrency = 1\npending_concurrency = 1\n",
    )
    .await;
    let a = space(HS1, 1);
    hs1.list(&a, plain_card(&a, "围棋社"));
    assert_eq!(dir.submit_from(HOME, HS1, &a.id).await.0, 202);
    dir.clock.advance(DAY_MS - 1);
    let gate = Gate::closed();
    let slow: Vec<Space> = (1..=4).map(|seed| space(HS2, seed)).collect();
    for s in &slow {
        hs2.answer(&s.id, gate.hold(listed(s, plain_card(s, "慢吞吞"))));
    }
    let held = dir.submitting(STRANGER, HS2, &slow[0].id);
    eventually("one is being pulled right away", async || {
        hs2.requests() == 1
    })
    .await;
    for s in &slow[1..] {
        assert_eq!(dir.submit_from(STRANGER, HS2, &s.id).await.0, 202);
    }

    // The worker finds the three others due longer than hs1's community.
    dir.clock.advance(1);
    hs1.unlist(&a.id);
    let worker = dir.worker.clone();
    let round = tokio::spawn(async move { worker.run_once().await.expect("worker round") });
    eventually("the daily pull ran", async || {
        dir.status(HS1, &a.id).await.as_deref() == Some("delisted")
    })
    .await;
    eventually("one submission at a time", async || hs2.requests() == 2).await;
    gate.open();
    assert_eq!(round.await.expect("round"), 4);
    assert_eq!(held.await.expect("answer"), 202);
    dir.finish().await;
}

/// A pull that takes long holds up its own place only: the next one starts as soon as
/// another is done, or when something becomes due while there is room. When the service
/// stops, it does not start any more, and those that run are finished.
#[tokio::test]
async fn a_slow_pull_holds_up_only_its_own_place() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(
        &[&hs1],
        "[recheck]\npending_concurrency = 2\ntick_ms = 20\n",
    )
    .await;
    let submit = async |seed: i64| {
        let s = space(HS1, seed);
        let result = dir
            .store
            .submit(HS1, &s.id, dir.clock.now_ms(), 100, None)
            .await;
        assert_eq!(result.expect("submit"), SubmitResult::Queued);
        dir.clock.advance(1);
        s
    };
    let gate = Gate::closed();
    let hold = |s: &Space| {
        hs1.answer(&s.id, gate.hold(listed(s, plain_card(s, "慢吞吞"))));
    };
    hold(&submit(1).await);
    let mut quick = Vec::new();
    for seed in 2..=6 {
        let s = submit(seed).await;
        hs1.list(&s, plain_card(&s, "围棋社"));
        quick.push(s);
    }
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let worker = tokio::spawn(dir.worker.clone().run(stopped));
    eventually("the quick ones are listed", async || {
        dir.search(&[("q", "围棋")]).await.len() == quick.len()
    })
    .await;

    // Now both places are taken, and a third waits.
    hold(&submit(7).await);
    eventually("the second is slow too", async || hs1.requests() == 7).await;
    let waiting = submit(8).await;
    hold(&waiting);
    stop.send(true).expect("stop");
    gate.open();
    worker.await.expect("worker");
    assert_eq!(dir.search(&[("q", "慢吞吞")]).await.len(), 2);
    assert_eq!(hs1.requests(), 7);
    assert_eq!(
        dir.status(HS1, &waiting.id).await.as_deref(),
        Some("pending")
    );
    dir.finish().await;
}

/// Pulls that take a moment each, and how many there were at the same time.
#[derive(Default)]
struct Crowd {
    now: AtomicUsize,
    most: AtomicUsize,
}

impl ListingSource for Crowd {
    fn check_server<'a>(&'a self, _: &'a str) -> BoxFuture<'a, ServerCheck> {
        Box::pin(async { ServerCheck::ServesListings })
    }

    fn fetch_listing<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, ListingOutcome> {
        Box::pin(async {
            let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(20)).await;
            self.now.fetch_sub(1, Ordering::SeqCst);
            ListingOutcome::NotListed
        })
    }
}

/// However many communities are due, no more of them are pulled at once than there are
/// places. Those of servers that answer and of servers that do not count together.
#[tokio::test]
async fn no_more_pulls_at_once_than_there_are_places() {
    const PLACES: usize = 3;
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = start(&[&hs1, &hs2], "").await;
    for (hs, name) in [(&hs1, HS1), (&hs2, HS2)] {
        for seed in 1..=5 {
            let s = space(name, seed);
            hs.list(&s, plain_card(&s, "围棋社"));
            assert_eq!(dir.submit_from(HOME, name, &s.id).await.0, 202);
        }
    }
    hs2.set_down(true);
    dir.advance(DAY_MS).await;
    dir.clock.advance(DAY_MS);

    let crowd = Arc::new(Crowd::default());
    let worker = Worker::new(
        dir.store.clone(),
        crowd.clone(),
        Arc::new(dir.clock.clone()),
        RecheckConfig {
            concurrency: PLACES,
            ..RecheckConfig::default()
        },
    );
    assert_eq!(worker.run_once().await.expect("round"), 10);
    let most = crowd.most.load(Ordering::SeqCst);
    assert!((1..=PLACES).contains(&most), "{most} at once");
    dir.finish().await;
}

/// Within each kind, those go first that have not failed yet: a crowd of servers that
/// stopped answering, or never did, does not push the others back.
#[tokio::test]
async fn servers_that_do_not_answer_go_last() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = start(
        &[&hs1, &hs2],
        "[limits]\nimmediate_pulls = 1\n\
         [recheck]\nconcurrency = 1\npending_concurrency = 1\noutage_retry_ms = 1000\n\
         pending_retry_ms = 1000\n",
    )
    .await;
    let failing = space(HS2, 1);
    hs2.list(&failing, plain_card(&failing, "时好时坏"));
    assert_eq!(dir.submit_from(STRANGER, HS2, &failing.id).await.0, 202);
    let healthy = space(HS1, 1);
    hs1.list(&healthy, plain_card(&healthy, "围棋社"));
    assert_eq!(dir.submit_from(HOME, HS1, &healthy.id).await.0, 202);
    hs2.set_down(true);
    dir.advance(DAY_MS).await;
    let new_failing = space(HS2, 2);
    assert_eq!(dir.submit_from(STRANGER, HS2, &new_failing.id).await.0, 202);

    // From now on hs2 answers nothing at all, and both of hers are due before hs1's.
    hs2.set_down(false);
    let gate = Gate::closed();
    for s in [&failing, &new_failing] {
        hs2.answer(&s.id, gate.hold(listed(s, plain_card(s, "慢吞吞"))));
    }
    let asked = hs2.requests();
    dir.clock.advance(DAY_MS);
    let blocker = space(HS2, 3);
    hs2.answer(
        &blocker.id,
        gate.hold(listed(&blocker, plain_card(&blocker, "占位"))),
    );
    // Holds the only place for pulls right away, so that the next one waits.
    let held = dir.submitting(STRANGER, HS2, &blocker.id);
    eventually("the only place is taken", async || {
        hs2.requests() == asked + 1
    })
    .await;
    let new_healthy = space(HS1, 2);
    hs1.list(&new_healthy, plain_card(&new_healthy, "象棋社"));
    assert_eq!(dir.submit_from(HOME, HS1, &new_healthy.id).await.0, 202);
    let before = hs1.requests();

    let worker = dir.worker.clone();
    let round = tokio::spawn(async move { worker.run_once().await.expect("worker round") });
    eventually("hs1's two were pulled", async || {
        hs1.requests() == before + 2
            && dir.status(HS1, &new_healthy.id).await.as_deref() == Some("listed")
    })
    .await;
    eventually("then hs2's", async || hs2.requests() == asked + 3).await;
    gate.open();
    round.await.expect("round");
    assert_eq!(held.await.expect("answer"), 202);
    for s in [&failing, &new_failing] {
        assert_eq!(dir.status(HS2, &s.id).await.as_deref(), Some("listed"));
    }
    dir.finish().await;
}

/// One pull has a time limit over all its steps.
#[tokio::test]
async fn a_pull_has_one_time_limit_over_all_its_steps() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(&[&hs1], "[recheck]\npull_timeout_ms = 300\n").await;
    // Neither step takes that long.
    let slowly = |answer: Value| Answer::Slow(Duration::from_millis(200), answer);
    hs1.set_version(Some(slowly(
        json!({"v": 1, "module_version": "0.1.0", "features": ["listing"]}),
    )));
    let a = space(HS1, 1);
    let body = json!({"v": 1, "card": plain_card(&a, "围棋社"), "create_event": a.create_event});
    hs1.answer(&a.id, slowly(body));
    assert_eq!(dir.submit_from(HOME, HS1, &a.id).await.0, 202);
    let entry = dir.store.entry(HS1, &a.id).await.expect("entry");
    let entry = entry.expect("still pending");
    assert_eq!(entry.status.as_str(), "pending");
    assert_eq!(entry.last_error.as_deref(), Some("timeout"));
    dir.finish().await;
}

/// hs1 with reports to hand over, and a directory that lists a community of hs2.
async fn with_reports(config: &str) -> (FakeHomeserver, FakeHomeserver, TestDirectory, Space) {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = start(&[&hs1, &hs2], config).await;
    let community = space(HS2, 1);
    hs2.list(&community, plain_card(&community, "夜跑团"));
    assert_eq!(dir.submit_from(HOME, HS2, &community.id).await.0, 202);
    (hs1, hs2, dir, community)
}

fn offer(hs: &FakeHomeserver, seed: u8, community: &Space) {
    let copy = handed_over(
        &report_id(seed),
        &hs.server_name,
        community,
        "@bob:hs2.usir.test",
    );
    hs.offer(&report_id(seed), &token(seed), Answer::Json(copy));
}

fn kept(taken: &[Taken]) -> usize {
    taken.iter().filter(|t| matches!(t, Taken::Kept(_))).count()
}

/// Announcements in another server's name take the caller's own places and share.
#[tokio::test]
async fn announcements_in_its_name_do_not_shut_a_server_out() {
    let (hs1, _hs2, dir, community) = with_reports(
        "[reports]\nwaiting_per_caller = 2\nwaiting_max = 4\nper_caller_per_day = 3\n",
    )
    .await;
    for (seed, expected) in [(0, 202), (1, 202), (2, 429), (3, 429)] {
        let (status, body) = dir.announce_from(STRANGER, HS1, seed).await;
        assert_eq!(status, expected, "{seed}");
        if expected == 429 {
            assert_eq!(body["retry_after_ms"], json!(60_000));
        }
    }
    for seed in [10, 11] {
        offer(&hs1, seed, &community);
        assert_eq!(dir.announce_from(HOME, HS1, seed).await.0, 202);
    }
    // Four in all.
    assert_eq!(dir.announce_from("203.0.113.9", HS1, 12).await.0, 429);
    // One that waits already needs no other place.
    assert_eq!(dir.announce_from(HOME, HS1, 11).await.0, 202);
    let taken = dir.pick_up().await;
    assert_eq!((taken.len(), kept(&taken)), (4, 2));

    // Neither a refusal for want of a place nor asking again cost anything: one is left
    // for today, then none until a third of a day has passed.
    assert_eq!(dir.announce_from(HOME, HS1, 10).await.0, 202);
    offer(&hs1, 12, &community);
    assert_eq!(dir.announce_from(HOME, HS1, 12).await.0, 202);
    assert_eq!(kept(&dir.pick_up().await), 1);
    let (status, body) = dir.announce_from(HOME, HS1, 13).await;
    assert_eq!((status, name(&body)), (429, Some("M_LIMIT_EXCEEDED")));
    let wait = body["retry_after_ms"].as_i64().expect("wait");
    assert!((DAY_MS / 3..=DAY_MS / 3 + 1).contains(&wait), "{wait}");
    dir.clock.advance(wait);
    assert_eq!(dir.announce_from(HOME, HS1, 13).await.0, 202);
    dir.finish().await;
}

/// The name of a server has a limit too, whoever calls, so that nobody makes the
/// directory flood that server with pickups.
#[tokio::test]
async fn pickups_from_one_server_are_limited() {
    let (hs1, _hs2, dir, _community) = with_reports("[reports]\nper_server_per_hour = 5\n").await;
    let mut taken = 0;
    for seed in 0..10 {
        let ip = format!("203.0.113.{}", 100 + seed);
        taken += u32::from(dir.announce_from(&ip, HS1, seed).await.0 == 202);
    }
    assert_eq!(taken, 5);
    dir.pick_up().await;
    assert_eq!(hs1.pickups().len(), 5);
    assert_eq!(dir.announce_from(HOME, HS2, 20).await.0, 202);
    dir.finish().await;
}

/// What one caller's reports may take up in the queue is limited by size, not only by
/// number.
#[tokio::test]
async fn one_caller_cannot_fill_the_database_with_reports() {
    let (hs1, _hs2, dir, community) =
        with_reports("[reports]\nbytes_per_caller_per_day = 500\n").await;
    for seed in [0, 1, 2] {
        offer(&hs1, seed, &community);
    }
    // The first one goes beyond it, which only shows once it is there.
    assert_eq!(dir.announce_from(STRANGER, HS1, 0).await.0, 202);
    assert_eq!(kept(&dir.pick_up().await), 1);
    let (status, body) = dir.announce_from(STRANGER, HS1, 1).await;
    assert_eq!((status, name(&body)), (429, Some("M_LIMIT_EXCEEDED")));
    let wait = body["retry_after_ms"].as_i64().expect("wait");
    assert!(wait > 60_000 && wait < DAY_MS, "{wait}");
    // Another caller has its own.
    assert_eq!(dir.announce_from(HOME, HS1, 2).await.0, 202);
    assert_eq!(kept(&dir.pick_up().await), 1);
    dir.clock.advance(wait);
    assert_eq!(dir.announce_from(STRANGER, HS1, 1).await.0, 202);
    assert_eq!(kept(&dir.pick_up().await), 1);
    dir.finish().await;
}

/// A server that keeps the directory waiting for a report does so only for a while.
#[tokio::test]
async fn a_pickup_has_a_time_limit() {
    let (hs1, _hs2, dir, community) = with_reports("[reports]\npickup_timeout_ms = 200\n").await;
    let gate = Gate::closed();
    let copy = handed_over(&report_id(0), HS1, &community, "@bob:hs2.usir.test");
    hs1.offer(&report_id(0), &token(0), gate.hold(Answer::Json(copy)));
    assert_eq!(dir.announce_from(HOME, HS1, 0).await.0, 202);
    let started = Instant::now();
    assert_eq!(dir.pick_up().await, [Taken::Dropped("unreachable")]);
    assert!(started.elapsed() < Duration::from_secs(5));
    dir.finish().await;
}

/// A body that does not come ends the request.
#[tokio::test]
async fn a_request_body_has_a_time_limit() {
    let dir = TestDirectory::with_homeservers(&[], "[server]\nbody_timeout_ms = 200\n").await;
    let address = dir.base.strip_prefix("http://").expect("address");
    let mut stream = tokio::net::TcpStream::connect(address)
        .await
        .expect("connect");
    stream
        .write_all(
            b"POST /v1/submit HTTP/1.1\r\nHost: directory\r\nContent-Type: application/json\r\n\
              Content-Length: 100\r\nConnection: close\r\n\r\n{\"v\":",
        )
        .await
        .expect("write");
    let mut answer = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut answer))
        .await
        .expect("an answer in time")
        .expect("read");
    let answer = String::from_utf8_lossy(&answer);
    assert!(answer.starts_with("HTTP/1.1 400 "), "{answer}");
    dir.finish().await;
}

/// `/health` has no limit, but asks the database once a second at most.
#[tokio::test]
async fn health_checks_do_not_reach_the_database_each_time() {
    let dir = TestDirectory::with_homeservers(&[], "").await;
    assert_eq!(dir.get("/health").await.0, 200);
    dir.store.pool().close().await;
    let asked = Instant::now();
    let (status, body, _) = dir.get("/health").await;
    if asked.elapsed() < Duration::from_millis(500) {
        assert_eq!(status, 200, "the answer from just before");
    }
    drop(body);
    eventually("the database is asked again", async || {
        dir.get("/health").await.0 == 503
    })
    .await;
    dir.finish().await;
}
