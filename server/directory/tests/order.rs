// SPDX-License-Identifier: AGPL-3.0-only

//! Pulls of one community that overtake each other, and operators who decide while one is
//! under way: whatever was found out first never undoes what came later.

mod common;

use serde_json::{Value, json};
use usir_directory::store::Status;

use common::*;

const HS1: &str = "hs1.example";

/// Listed on hs1 as `name`.
fn named(space: &Space, name: &str) -> Value {
    card(space, name, "", "other", &["周末"], 3)
}

async fn start(hs1: &FakeHomeserver) -> TestDirectory {
    TestDirectory::with_homeservers(&[hs1], &admin_config()).await
}

/// A submission whose pull has got its answer from hs1 already, as it was then, and brings
/// it only once the gate opens.
struct Late {
    gate: Gate,
    pull: tokio::task::JoinHandle<u16>,
}

impl Late {
    async fn start(dir: &TestDirectory, hs1: &FakeHomeserver, a: &Space, then: Answer) -> Late {
        let gate = Gate::closed();
        let before = hs1.requests();
        hs1.answer(&a.id, gate.hold(then));
        let pull = dir.submitting("192.0.2.1", HS1, &a.id);
        eventually("it is being pulled", async || hs1.requests() > before).await;
        Late { gate, pull }
    }

    async fn arrives(self) {
        self.gate.open();
        assert_eq!(self.pull.await.expect("answer"), 202);
    }
}

#[tokio::test]
async fn what_was_listed_earlier_does_not_come_back() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(&hs1).await;
    let a = space(HS1, 1);
    let shown = listed(&a, named(&a, "围棋社"));
    hs1.answer(&a.id, shown.clone());
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));

    let late = Late::start(&dir, &hs1, &a, shown).await;
    hs1.unlist(&a.id);
    assert_eq!(dir.submit(HS1, &a.id).await, result("not_listed"));
    assert_eq!(dir.search(&[]).await, Vec::<String>::new());
    late.arrives().await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("delisted"));
    assert_eq!(dir.search(&[]).await, Vec::<String>::new());

    // Nor when the directory forgot it in between and starts anew.
    let b = space(HS1, 2);
    let late = Late::start(&dir, &hs1, &b, listed(&b, named(&b, "象棋社"))).await;
    hs1.unlist(&b.id);
    assert_eq!(dir.submit(HS1, &b.id).await, result("not_listed"));
    assert_eq!(dir.status(HS1, &b.id).await, None);
    hs1.answer(&b.id, Answer::Status(500));
    assert_eq!(dir.submit(HS1, &b.id).await, result("unreachable"));
    late.arrives().await;
    assert_eq!(dir.status(HS1, &b.id).await.as_deref(), Some("pending"));
    dir.finish().await;
}

#[tokio::test]
async fn what_was_not_listed_earlier_stays_once_it_is() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(&hs1).await;
    let a = space(HS1, 1);
    hs1.list(&a, named(&a, "围棋社"));
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));

    let late = Late::start(&dir, &hs1, &a, Answer::Status(404)).await;
    hs1.list(&a, named(&a, "象棋社"));
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));
    late.arrives().await;
    assert_eq!(dir.search(&[("q", "象棋")]).await, [a.id.as_str()]);

    // Nor does an older card replace a newer one.
    let late = Late::start(&dir, &hs1, &a, listed(&a, named(&a, "象棋社"))).await;
    hs1.list(&a, named(&a, "桥牌社"));
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));
    late.arrives().await;
    assert_eq!(dir.search(&[("q", "桥牌")]).await, [a.id.as_str()]);
    dir.finish().await;
}

#[tokio::test]
async fn an_operator_decides_while_it_is_pulled() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(&hs1).await;
    let a = space(HS1, 1);
    let held = listed(&a, named(&a, "赌石交流"));
    dir.store
        .set_keywords(&["赌".into()], by_operator())
        .await
        .expect("keywords");
    hs1.answer(&a.id, held.clone());
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("review"));

    // Approved: the same content again does not put it back into the queue.
    let late = Late::start(&dir, &hs1, &a, held.clone()).await;
    let entry = dir
        .store
        .set_listed(HS1, &a.id, true, None, None, by_operator())
        .await
        .expect("approve");
    assert_eq!(entry.expect("entry").status, Status::Listed);
    late.arrives().await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("listed"));
    assert_eq!(dir.search(&[]).await, [a.id.as_str()]);

    // Removed and restored: it is pulled again at once, whatever that pull brings.
    let late = Late::start(&dir, &hs1, &a, held.clone()).await;
    for listed in [false, true] {
        let done = dir
            .store
            .set_listed(HS1, &a.id, listed, None, None, by_operator());
        assert!(done.await.expect("decision").is_some());
    }
    hs1.unlist(&a.id);
    late.arrives().await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("listed"));
    dir.advance(0).await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("delisted"));

    // The same with its server, which is refused and let in again.
    hs1.answer(&a.id, held.clone());
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));
    let late = Late::start(&dir, &hs1, &a, held).await;
    for refused in [vec![HS1.to_owned()], Vec::new()] {
        let done = dir.store.set_rejected_servers(&refused, by_operator());
        done.await.expect("refused servers");
    }
    hs1.unlist(&a.id);
    late.arrives().await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("listed"));
    dir.advance(0).await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("delisted"));
    dir.finish().await;
}

#[tokio::test]
async fn a_submission_that_waits_for_the_worker_is_not_forgotten() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let config = format!("[limits]\nimmediate_pulls = 1\n{}", admin_config());
    let dir = TestDirectory::with_homeservers(&[&hs1], &config).await;
    let a = space(HS1, 1);
    let shown = listed(&a, named(&a, "围棋社"));
    hs1.answer(&a.id, shown.clone());
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));

    // The pull that runs began before it was hidden.
    let late = Late::start(&dir, &hs1, &a, shown).await;
    hs1.unlist(&a.id);
    assert_eq!(dir.submit(HS1, &a.id).await, (202, json!({"v": 1})));
    late.arrives().await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("listed"));
    dir.advance(0).await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("delisted"));

    // Nor is one of a community that the directory did not know, which was hidden when the
    // first pull asked.
    let b = space(HS1, 2);
    let late = Late::start(&dir, &hs1, &b, Answer::Status(404)).await;
    hs1.list(&b, named(&b, "象棋社"));
    assert_eq!(dir.submit(HS1, &b.id).await, (202, json!({"v": 1})));
    late.arrives().await;
    assert_eq!(dir.status(HS1, &b.id).await.as_deref(), Some("pending"));
    dir.advance(0).await;
    assert_eq!(dir.search(&[]).await, [b.id.as_str()]);
    dir.finish().await;
}

#[tokio::test]
async fn a_pull_without_an_answer_brings_nothing_back() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(&hs1).await;
    let a = space(HS1, 1);
    hs1.list(&a, named(&a, "围棋社"));
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));

    let hidden = Late::start(&dir, &hs1, &a, Answer::Status(404)).await;
    let failed = Late::start(&dir, &hs1, &a, Answer::Status(500)).await;
    hs1.list(&a, named(&a, "围棋社"));
    hidden.arrives().await;
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("delisted"));
    failed.arrives().await;
    assert_eq!(dir.search(&[]).await, Vec::<String>::new());
    // It was submitted again, so it is tried again, as any submission.
    dir.advance(10 * 60 * 1000).await;
    assert_eq!(dir.search(&[]).await, [a.id.as_str()]);
    dir.finish().await;
}

/// How many of the directory's queries wait for another one.
async fn waiting(dir: &TestDirectory) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity \
         WHERE datname = current_database() AND wait_event_type = 'Lock'",
    )
    .fetch_one(dir.store.pool())
    .await
    .expect("activity")
}

#[tokio::test]
async fn a_new_keyword_counts_for_what_comes_in_at_the_same_time() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = start(&hs1).await;
    let (a, b) = (space(HS1, 1), space(HS1, 2));
    hs1.list(&a, named(&a, "围棋社"));
    assert_eq!(dir.submit(HS1, &a.id).await, result("taken"));
    let late = Late::start(&dir, &hs1, &b, listed(&b, named(&b, "赌石交流"))).await;

    // The change is held up while it goes through the communities that are listed.
    let mut hold = dir.store.pool().begin().await.expect("transaction");
    sqlx::query("SELECT 1 FROM entries WHERE space_id = $1 FOR UPDATE")
        .bind(&a.id)
        .execute(&mut *hold)
        .await
        .expect("lock");
    let store = dir.store.clone();
    let change =
        tokio::spawn(async move { store.set_keywords(&["赌".into()], by_operator()).await });
    eventually("the change is held up", async || waiting(&dir).await == 1).await;
    late.gate.open();
    eventually("the pull has come in", async || {
        waiting(&dir).await == 2 || dir.status(HS1, &b.id).await.as_deref() != Some("pending")
    })
    .await;
    hold.rollback().await.expect("rollback");
    change.await.expect("task").expect("keywords");
    assert_eq!(late.pull.await.expect("answer"), 202);
    assert_eq!(dir.status(HS1, &b.id).await.as_deref(), Some("review"));
    dir.finish().await;
}
