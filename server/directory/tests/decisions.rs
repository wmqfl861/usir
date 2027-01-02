// SPDX-License-Identifier: AGPL-3.0-only

//! The pages of the governance backend stay open for hours, while communities change their
//! cards and other operators go on. What somebody decides there counts for what they have
//! read: where that is another by now, nothing is done, and they hear it.

mod common;

use common::*;
use serde_json::{Value, json};
use usir_directory::store::{ChangeError, Operator};

const HS1: &str = "hs1.example";
const KEYWORDS: &str = "/admin/v1/keywords";
const REFUSED: &str = "/admin/v1/rejected_servers";
const CATEGORIES: &str = "/admin/v1/categories";

/// A directory and a chess club on hs1 that it lists, and the club's path in the admin API.
async fn start() -> (FakeHomeserver, TestDirectory, Space, String) {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], &admin_config()).await;
    let club = space(HS1, 1);
    hs1.list(&club, chess_club(&club));
    assert_eq!(dir.submit(HS1, &club.id).await, result("taken"));
    let path = format!("/admin/v1/listings/{HS1}/{}", club.id);
    (hs1, dir, club, path)
}

fn chess_club(a: &Space) -> Value {
    card(a, "围棋社", "每周三下棋", "other", &["周末"], 3)
}

/// What an operator has on the page.
async fn read(dir: &TestDirectory, path: &str) -> Value {
    let (status, got) = dir.admin("GET", path, None).await;
    assert_eq!(status, 200, "{path}: {got}");
    got
}

/// How many entries the directory's own log has.
async fn logged(dir: &TestDirectory) -> usize {
    let log = dir.store.admin_actions(None, None, None, 1000).await;
    log.expect("log").len()
}

/// Sends `change` of what was `read`, as the console does. Whether it was made: if not,
/// nothing is another than before.
async fn changed(dir: &TestDirectory, path: &str, read: &Value, mut change: Value) -> bool {
    change["v"] = json!(1);
    for key in ["revision", "version"] {
        if let Some(read) = read.get(key) {
            change[key] = read.clone();
        }
    }
    let listing = path.contains("/listings/");
    let method = if listing { "PATCH" } else { "PUT" };
    let before = (self::read(dir, path).await, logged(dir).await);
    let (status, got) = dir.admin(method, path, Some(change)).await;
    let after = self::read(dir, path).await;
    if status == 200 {
        assert_eq!(got, after);
        return true;
    }
    assert_eq!(
        (status, got["errcode"].as_str()),
        (409, Some("USIR_DIRECTORY_CHANGED"))
    );
    assert_eq!((after, logged(dir).await), before);
    false
}

/// A change of somebody else, on a page that they have just opened.
async fn somebody_else(dir: &TestDirectory, path: &str, change: Value) {
    let now = read(dir, path).await;
    assert!(changed(dir, path, &now, change.clone()).await, "{change}");
}

#[tokio::test]
async fn what_is_approved_is_what_was_read() {
    let (hs1, dir, club, path) = start().await;
    somebody_else(&dir, KEYWORDS, json!({"items": ["棋"]})).await;
    let first = read(&dir, &path).await;
    assert_eq!(first["status"], "review");
    let (_, queue) = dir.admin("GET", "/admin/v1/review_queue", None).await;
    assert_eq!(queue["items"], json!([first]), "the same as in the queue");

    // Who joins and leaves, and the picture, make no difference.
    let mut more = chess_club(&club);
    more["member_count"] = json!(4);
    more["avatar"] = json!("mxc://hs1.example/abcdefghijklmnopqrstuvwx");
    hs1.list(&club, more.clone());
    assert_eq!(dir.submit(HS1, &club.id).await, result("taken"));
    let now = read(&dir, &path).await;
    assert_eq!(now["card"], more);
    assert_eq!(now["revision"], first["revision"]);

    // Everything else that is read does.
    let mut seen = first;
    for (key, value) in [
        ("name", json!("象棋社")),
        ("description", json!("每周三下棋，输的请客")),
        ("category", json!("games")),
        ("tags", json!(["周末", "棋牌"])),
        ("lang", json!("zh-Hant")),
    ] {
        more[key] = value;
        hs1.list(&club, more.clone());
        assert_eq!(dir.submit(HS1, &club.id).await, result("taken"));
        let approval = json!({"listed": true, "note": "看过了"});
        assert!(!changed(&dir, &path, &seen, approval).await, "{key}");
        let now = read(&dir, &path).await;
        assert_eq!(now["status"], "review", "{key}");
        assert_eq!(now["card"], more, "{key}");
        seen = now;
    }
    assert_eq!(dir.search(&[]).await, Vec::<String>::new());

    // What is there now has been read.
    assert!(changed(&dir, &path, &seen, json!({"listed": true})).await);
    let now = read(&dir, &path).await;
    assert_eq!(
        (&now["status"], &now["approved"]),
        (&json!("listed"), &json!(true))
    );
    assert_eq!(dir.search(&[]).await, [club.id.as_str()]);
    dir.finish().await;
}

/// To write a note says that the community is listed. An older page would bring one back
/// that is off by now, or approve one that is held.
#[tokio::test]
async fn a_note_changes_nothing_else() {
    let (_hs1, dir, _club, path) = start().await;
    let note = json!({"listed": true, "note": "群主回过信"});
    let listed = read(&dir, &path).await;
    somebody_else(&dir, &path, json!({"listed": false, "note": "冒用名义"})).await;
    assert!(!changed(&dir, &path, &listed, note.clone()).await);
    assert_eq!(dir.search(&[]).await, Vec::<String>::new());

    // Nor is the note replaced that somebody else has written, or what the owner is told.
    let removed = read(&dir, &path).await;
    for theirs in [
        json!({"note": "冒用名义，核实过"}),
        json!({"told": {"reason": "spam"}}),
    ] {
        let mut theirs = theirs;
        theirs["listed"] = json!(false);
        somebody_else(&dir, &path, theirs).await;
        let mine = json!({"listed": false, "note": "", "told": {}});
        assert!(!changed(&dir, &path, &removed, mine).await);
    }
    // Nor does one page restore it for a reason that is not the one any more.
    assert!(!changed(&dir, &path, &removed, json!({"listed": true})).await);

    somebody_else(&dir, &path, json!({"listed": true})).await;
    dir.advance(1).await;
    assert_eq!(dir.search(&[]).await.len(), 1);
    somebody_else(&dir, KEYWORDS, json!({"items": ["棋"]})).await;
    assert!(!changed(&dir, &path, &listed, note).await);
    assert_eq!(read(&dir, &path).await["status"], "review");
    dir.finish().await;
}

/// Taking a community off does not depend on what it says by now: it could put that off for
/// ever by changing its card all the time.
#[tokio::test]
async fn a_removal_counts_whatever_the_card_says_by_now() {
    let (hs1, dir, club, path) = start().await;
    hs1.list(&club, card(&club, "象棋社", "", "other", &["周末"], 3));
    assert_eq!(dir.submit(HS1, &club.id).await, result("taken"));
    let removal = json!({"v": 1, "listed": false});
    let (status, entry) = dir.admin("PATCH", &path, Some(removal)).await;
    assert_eq!((status, &entry["status"]), (200, &json!("removed")));
    assert_eq!(entry, read(&dir, &path).await);
    dir.finish().await;
}

/// To write a note says that the report is open, or that it is resolved.
#[tokio::test]
async fn a_report_stays_as_somebody_else_left_it() {
    let (hs1, dir, club, _) = start().await;
    let copy = handed_over(&report_id(1), HS1, &club, "@bob:hs1.example");
    hs1.offer(&report_id(1), &token(1), Answer::Json(copy));
    let announced = dir.announce(HS1, &report_id(1), &token(1)).await;
    assert_eq!(announced.0, 202);
    dir.pick_up().await;
    let queue = read(&dir, "/admin/v1/reports").await;
    let open = &queue["items"][0];
    let path = format!("/admin/v1/reports/{}", open["id"].as_str().expect("id"));
    assert_eq!(&read(&dir, &path).await, open, "the same as in the queue");

    somebody_else(&dir, &path, json!({"state": "resolved"})).await;
    let note = json!({"state": "open", "note": "等群主回信"});
    assert!(!changed(&dir, &path, open, note).await);
    let resolved = read(&dir, &path).await;
    assert_eq!(resolved["state"], "resolved");

    let note = |text: &str| json!({"state": "resolved", "note": text});
    somebody_else(&dir, &path, note("已下架")).await;
    assert!(!changed(&dir, &path, &resolved, note("没有问题")).await);
    assert_eq!(read(&dir, &path).await["note"], "已下架");
    dir.finish().await;
}

/// These lists come and go as a whole. What somebody else has added or taken off in the
/// meantime would be undone.
#[tokio::test]
async fn a_list_that_has_changed_meanwhile_is_not_replaced() {
    let (_hs1, dir, _club, _) = start().await;
    for (path, [a, b, c]) in [
        (KEYWORDS, ["赌", "博", "彩"]),
        (REFUSED, ["a.example", "*.b.example", "c.example"]),
    ] {
        let empty = read(&dir, path).await;
        assert_eq!(empty["items"], json!([]));
        somebody_else(&dir, path, json!({"items": [a]})).await;
        assert!(!changed(&dir, path, &empty, json!({"items": [b]})).await);
        let now = read(&dir, path).await;
        assert!(changed(&dir, path, &now, json!({"items": [b, a]})).await);
        assert!(!changed(&dir, path, &now, json!({"items": [c]})).await);

        // One of as many is another list all the same, and the order is none.
        let two = read(&dir, path).await;
        somebody_else(&dir, path, json!({"items": [a, c]})).await;
        assert!(!changed(&dir, path, &two, json!({"items": []})).await);
        somebody_else(&dir, path, json!({"items": [a, b, a]})).await;
        assert_eq!(read(&dir, path).await, two);
        assert!(changed(&dir, path, &two, json!({"items": []})).await);
        assert_eq!(read(&dir, path).await, empty);
    }

    let list = |keys: &[&str]| {
        let names = json!({"zh-Hans": "棋", "en": "Chess"});
        let list: Vec<Value> = keys
            .iter()
            .map(|key| json!({"key": key, "names": names}))
            .collect();
        json!({"categories": list})
    };
    let first = read(&dir, CATEGORIES).await;
    somebody_else(&dir, CATEGORIES, list(&["chess"])).await;
    assert!(!changed(&dir, CATEGORIES, &first, list(&["go"])).await);
    let now = read(&dir, CATEGORIES).await;
    assert!(changed(&dir, CATEGORIES, &now, list(&["chess", "go"])).await);
    dir.finish().await;
}

/// Somebody else's change is being written while the operator's request comes in.
#[tokio::test]
async fn a_decision_waits_for_one_that_is_being_written() {
    let (_hs1, dir, club, path) = start().await;
    let seen = read(&dir, &path).await;
    let mut other = dir.store.pool().begin().await.expect("transaction");
    sqlx::query("UPDATE entries SET status = 'removed' WHERE space_id = $1")
        .bind(&club.id)
        .execute(&mut *other)
        .await
        .expect("another decision");
    let (store, id) = (dir.store.clone(), club.id.clone());
    let revision = seen["revision"].as_str().expect("revision").to_owned();
    let decision = tokio::spawn(async move {
        let by = Operator {
            read: Some(&revision),
            ..by_operator()
        };
        store.set_listed(HS1, &id, true, None, None, by).await
    });
    eventually("the decision waits", async || waiting(&dir).await == 1).await;
    other.commit().await.expect("commit");
    let decided = decision.await.expect("task");
    assert!(matches!(decided, Err(ChangeError::Stale)), "{decided:?}");
    assert_eq!(dir.status(HS1, &club.id).await.as_deref(), Some("removed"));
    dir.finish().await;
}

#[tokio::test]
async fn one_community_by_itself() {
    let (_hs1, dir, club, path) = start().await;
    let (_, page) = dir.admin("GET", "/admin/v1/listings", None).await;
    assert_eq!(page["items"], json!([read(&dir, &path).await]));
    for (server, id) in [
        (HS1, space(HS1, 2).id.as_str()),
        ("hs2.example", &club.id),
        (HS1, "not-a-space"),
        ("not_a_server", &club.id),
        // PostgreSQL takes no U+0000, so that it must not be asked.
        (HS1, "%00"),
        ("%00", &club.id),
    ] {
        let path = format!("/admin/v1/listings/{server}/{id}");
        let (status, got) = dir.admin("GET", &path, None).await;
        assert_eq!(status, 404, "{path}");
        assert_eq!(got["errcode"], "USIR_DIRECTORY_NOT_LISTED", "{path}");
    }
    dir.finish().await;
}
