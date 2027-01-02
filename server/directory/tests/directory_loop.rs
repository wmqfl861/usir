// SPDX-License-Identifier: AGPL-3.0-only

//! The listing loop against fake homeservers and a real PostgreSQL. Each test
//! names the WP10 acceptance criterion it covers.

mod common;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use common::*;
use serde_json::json;
use usir_directory::store::SubmitResult;

const HS1: &str = "hs1.usir.test";
const HS2: &str = "hs2.usir.test";

/// Acceptance 1: listed communities are found by category, tag and Chinese
/// keywords; edits update the directory; delisting and dissolving remove it.
#[tokio::test]
async fn listing_loop() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "").await;

    let games = space(HS1, 1);
    hs1.list(
        &games,
        card(
            &games,
            "上海桌游俱乐部",
            "每周六下午在徐汇见面，欢迎新手。",
            "games",
            &["桌游", "狼人杀"],
            120,
        ),
    );
    let books = space(HS1, 2);
    let mut in_english = card(
        &books,
        "Reading Circle",
        "We read science fiction together.",
        "books",
        &["sci-fi"],
        30,
    );
    in_english["lang"] = json!("en-GB");
    hs1.list(&books, in_english);

    assert_eq!(dir.submit(HS1, &games.id).await, result("taken"));
    assert_eq!(dir.submit(HS1, &books.id).await, result("taken"));
    assert_eq!(dir.status(HS1, &games.id).await.as_deref(), Some("listed"));

    assert_eq!(
        dir.search(&[("category", "games")]).await,
        vec![games.id.clone()]
    );
    assert_eq!(dir.search(&[("tag", "桌游")]).await, vec![games.id.clone()]);
    assert_eq!(dir.search(&[("q", "桌游")]).await, vec![games.id.clone()]);
    assert_eq!(dir.search(&[("q", "俱乐部")]).await, vec![games.id.clone()]);
    assert_eq!(
        dir.search(&[("q", "徐汇 新手")]).await,
        vec![games.id.clone()]
    );
    assert_eq!(dir.search(&[("q", "狼人")]).await, vec![games.id.clone()]);
    assert_eq!(dir.search(&[("q", "scien")]).await, vec![books.id.clone()]);
    assert_eq!(
        dir.search(&[("q", "READING")]).await,
        vec![books.id.clone()]
    );
    assert!(
        dir.search(&[("q", "桌游"), ("category", "books")])
            .await
            .is_empty()
    );
    assert!(dir.search(&[("q", "北京")]).await.is_empty());
    // A language stands for all its variants, and a variant for itself.
    for (lang, found) in [
        ("zh", vec![games.id.clone()]),
        ("zh-hans", vec![games.id.clone()]),
        ("zh-Hant", vec![]),
        ("en", vec![books.id.clone()]),
    ] {
        assert_eq!(dir.search(&[("lang", lang)]).await, found, "{lang}");
    }
    // Without filters: everything, the larger community first.
    assert_eq!(
        dir.search(&[]).await,
        vec![games.id.clone(), books.id.clone()]
    );
    // A word in the name ranks above the same word in a description.
    let other = space(HS1, 3);
    hs1.list(
        &other,
        card(
            &other,
            "周末徒步",
            "偶尔也玩桌游",
            "outdoors",
            &["徒步"],
            500,
        ),
    );
    assert_eq!(dir.submit(HS1, &other.id).await.0, 202);
    assert_eq!(
        dir.search(&[("q", "桌游")]).await,
        vec![games.id.clone(), other.id.clone()]
    );

    // The owner edits the listing: the server submits again.
    hs1.list(
        &games,
        card(
            &games,
            "徐汇棋牌社",
            "每周六下午见面。",
            "games",
            &["棋牌"],
            121,
        ),
    );
    assert_eq!(dir.submit(HS1, &games.id).await.0, 202);
    assert!(dir.search(&[("q", "俱乐部")]).await.is_empty());
    assert!(dir.search(&[("tag", "桌游")]).await.is_empty());
    assert_eq!(dir.search(&[("q", "棋牌")]).await, vec![games.id.clone()]);

    // The owner delists, or dissolves the community: the server answers 404.
    hs1.unlist(&games.id);
    assert_eq!(dir.submit(HS1, &games.id).await, result("not_listed"));
    assert!(dir.search(&[("q", "棋牌")]).await.is_empty());
    assert_eq!(
        dir.status(HS1, &games.id).await.as_deref(),
        Some("delisted")
    );
    // Listing it again works.
    hs1.list(
        &games,
        card(
            &games,
            "徐汇棋牌社",
            "每周六下午见面。",
            "games",
            &["棋牌"],
            121,
        ),
    );
    assert_eq!(dir.submit(HS1, &games.id).await.0, 202);
    assert_eq!(dir.search(&[("q", "棋牌")]).await, vec![games.id.clone()]);

    // A submission for a community that was never listed is forgotten.
    let never = space(HS1, 4);
    assert_eq!(dir.submit(HS1, &never.id).await, result("not_listed"));
    assert_eq!(dir.status(HS1, &never.id).await, None);
    dir.finish().await;
}

/// Whoever writes and whoever searches may each use traditional or simplified Chinese.
#[tokio::test]
async fn both_ways_of_writing_chinese() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "").await;
    let taipei = space(HS1, 5);
    let text = "週末在大安見面，歡迎新手。";
    let listing = card(&taipei, "台北桌遊社", text, "games", &["桌遊"], 40);
    hs1.list(&taipei, listing);
    let shanghai = space(HS1, 6);
    let text = "周末在徐汇见面，欢迎新手。";
    let listing = card(&shanghai, "上海桌游社", text, "games", &["桌游"], 30);
    hs1.list(&shanghai, listing);
    for community in [&taipei, &shanghai] {
        assert_eq!(dir.submit(HS1, &community.id).await, result("taken"));
    }

    let both = vec![taipei.id.clone(), shanghai.id.clone()];
    for (kind, words) in [
        ("q", ["桌遊", "桌游"]),
        ("q", ["歡迎新手", "欢迎新手"]),
        ("tag", ["桌遊", "桌游"]),
    ] {
        for word in words {
            assert_eq!(dir.search(&[(kind, word)]).await, both, "{kind} {word}");
        }
    }
    // They are shown as their owners wrote them.
    let (_, got) = dir.post("/v1/search", json!({"v": 1, "q": "桌游"})).await;
    assert_eq!(got["items"][0]["name"], "台北桌遊社");
    assert_eq!(got["items"][0]["tags"], json!(["桌遊"]));
    assert_eq!(got["items"][1]["name"], "上海桌游社");

    // A keyword in either of them holds both back.
    dir.store
        .set_keywords(&["見面".to_owned()], by_operator())
        .await
        .expect("keywords");
    for community in [&taipei, &shanghai] {
        let status = dir.status(HS1, &community.id).await;
        assert_eq!(status.as_deref(), Some("review"));
    }
    dir.finish().await;
}

/// Whoever submits hears at once what came of it, also while the worker looks for
/// submissions all the time: it does not take one that is being pulled for its caller.
#[tokio::test]
async fn the_worker_leaves_submissions_to_those_who_wait() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "[recheck]\ntick_ms = 1\n").await;
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let worker = tokio::spawn(dir.worker.clone().run(stopped));
    for seed in 1..=20 {
        let s = space(HS1, seed);
        hs1.list(&s, card(&s, "围棋社", "", "games", &["围棋"], 1));
        assert_eq!(dir.submit(HS1, &s.id).await, result("taken"), "no. {seed}");
    }
    stop.send(true).expect("stop");
    worker.await.expect("worker");
    assert_eq!(hs1.requests(), 20);
    dir.finish().await;
}

/// Acceptance 2: the directory only uses what it pulls from the community's
/// server, and a server cannot list a space created on another server.
#[tokio::test]
async fn foreign_servers_cannot_list_other_spaces() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = TestDirectory::with_homeservers(&[&hs1, &hs2], "").await;

    let real = space(HS1, 10);
    hs1.list(&real, card(&real, "真正的社群", "", "games", &["桌游"], 10));

    // hs2 has members in the community and serves its real create event.
    let stolen = json!({"v": 1, "card": card(&Space { server_name: HS2.into(), ..real.clone() }, "冒名的社群", "", "games", &["桌游"], 10), "create_event": real.create_event});
    hs2.answer(&real.id, Answer::Json(stolen));
    let (status, body) = dir.submit(HS2, &real.id).await;
    assert_eq!(status, 403);
    assert_eq!(body["errcode"], "USIR_DIRECTORY_REJECTED");
    assert_eq!(body["reason"], "creator_not_on_server");

    // hs2 makes up a create event of its own for the same space ID.
    let mut forged = real.create_event.clone();
    forged["sender"] = json!(format!("@usir-service:{HS2}"));
    forged["content"]["additional_creators"] = json!([]);
    let forged_listing = json!({"v": 1, "card": card(&Space { server_name: HS2.into(), ..real.clone() }, "冒名的社群", "", "games", &["桌游"], 10), "create_event": forged});
    hs2.answer(&real.id, Answer::Json(forged_listing));
    let (status, body) = dir.submit(HS2, &real.id).await;
    assert_eq!(status, 403);
    assert_eq!(body["reason"], "create_event_hash_mismatch");
    assert!(dir.search(&[("q", "冒名")]).await.is_empty());
    assert_eq!(dir.status(HS2, &real.id).await, None);

    // Anyone may tell the directory about hs1's community; what gets listed
    // is what hs1 serves, and extra fields of the submission are ignored.
    let (status, _) = dir
        .post("/v1/submit", json!({"v": 1, "server_name": HS1, "space_id": real.id, "card": {"name": "改过的名字"}}))
        .await;
    assert_eq!(status, 202);
    assert_eq!(dir.search(&[("q", "真正")]).await, vec![real.id.clone()]);
    assert!(dir.search(&[("q", "改过")]).await.is_empty());

    // A card that names another community, or an invite-only community, is refused.
    let wrong = space(HS1, 11);
    hs1.answer(&wrong.id, Answer::Json(json!({"v": 1, "card": card(&real, "x", "", "games", &["a"], 1), "create_event": wrong.create_event})));
    assert_eq!(
        dir.submit(HS1, &wrong.id).await.1["reason"],
        "card_for_other_community"
    );
    let invite = space(HS1, 12);
    let mut invite_card = card(&invite, "私密社群", "", "games", &["a"], 1);
    invite_card["join_mode"] = json!("invite");
    hs1.list(&invite, invite_card);
    assert_eq!(dir.submit(HS1, &invite.id).await.1["reason"], "invite_only");
    dir.finish().await;
}

/// Acceptance 2, with C6: before the first listing the directory asks
/// `/_usir/public/v1/version`, and refuses servers that do not show the U社
/// module with the feature listing. An answer that shows it is remembered for
/// a day, any other answer for an hour; an unreachable server is not.
#[tokio::test]
async fn only_usir_servers_are_listed() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = TestDirectory::with_homeservers(&[&hs1, &hs2], "").await;
    let a = space(HS1, 30);
    hs1.list(&a, card(&a, "围棋社", "", "games", &["围棋"], 3));

    // A Matrix server without the module does not know the path.
    hs1.set_version(Some(Answer::Status(404)));
    let (status, body) = dir.submit(HS1, &a.id).await;
    assert_eq!(status, 403);
    assert_eq!(body["errcode"], "USIR_DIRECTORY_REJECTED");
    assert_eq!(body["reason"], "not_usir_server");
    assert_eq!(dir.status(HS1, &a.id).await, None);
    assert_eq!(hs1.requests(), 0, "the listing itself was not fetched");

    // The module is installed now, but the answer is remembered for an hour.
    hs1.set_version(None);
    assert_eq!(dir.submit(HS1, &a.id).await.1["reason"], "not_usir_server");
    assert_eq!(hs1.version_requests(), 1);
    dir.advance(HOUR_MS).await;
    assert_eq!(dir.submit(HS1, &a.id).await.0, 202);
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("listed"));
    assert_eq!(hs1.version_requests(), 2);

    // A module without the feature listing.
    hs2.set_version(Some(Answer::Json(
        json!({"v": 1, "module_version": "0.1.0", "features": ["reports"]}),
    )));
    let b = space(HS2, 31);
    hs2.list(&b, card(&b, "象棋社", "", "games", &["象棋"], 3));
    assert_eq!(dir.submit(HS2, &b.id).await.1["reason"], "not_usir_server");

    // The answer that showed the module serves every community of the server
    // for a day, and listed communities are not asked about again.
    let c = space(HS1, 32);
    hs1.list(&c, card(&c, "围棋二社", "", "games", &["围棋"], 2));
    assert_eq!(dir.submit(HS1, &c.id).await.0, 202);
    assert_eq!(hs1.version_requests(), 2);
    dir.advance(DAY_MS).await;
    assert_eq!(dir.search(&[("tag", "围棋")]).await.len(), 2);
    assert_eq!(hs1.version_requests(), 2);

    // An unreachable server is not remembered: the pending pull is retried.
    hs2.set_version(None);
    hs2.set_down(true);
    let d = space(HS2, 33);
    hs2.list(&d, card(&d, "象棋二社", "", "games", &["象棋"], 2));
    assert_eq!(dir.submit(HS2, &d.id).await, result("unreachable"));
    let entry = dir
        .store
        .entry(HS2, &d.id)
        .await
        .expect("entry")
        .expect("pending");
    assert_eq!(entry.status.as_str(), "pending");
    assert_eq!(entry.last_error.as_deref(), Some("status_503"));
    // Nor is one that is asked too often: that says nothing about what it runs.
    hs2.set_down(false);
    hs2.set_version(Some(Answer::Status(429)));
    dir.advance(10 * 60 * 1000).await;
    let entry = dir.store.entry(HS2, &d.id).await.expect("entry");
    let entry = entry.expect("still pending");
    assert_eq!(entry.last_error.as_deref(), Some("status_429"));
    hs2.set_version(None);
    dir.advance(10 * 60 * 1000).await;
    assert_eq!(dir.status(HS2, &d.id).await.as_deref(), Some("listed"));
    dir.finish().await;
}

/// Acceptance 3: a 404 delists at once; seven days unreachable delists
/// automatically, and the community is listed again when its server is back.
/// Time is compressed with the manual clock.
#[tokio::test]
async fn daily_recheck_404_and_seven_days_unreachable() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "").await;
    let a = space(HS1, 20);
    let b = space(HS1, 21);
    hs1.list(&a, card(&a, "社群甲", "", "music", &["民谣"], 5));
    hs1.list(&b, card(&b, "社群乙", "", "music", &["民谣"], 4));
    assert_eq!(dir.submit(HS1, &a.id).await.0, 202);
    assert_eq!(dir.submit(HS1, &b.id).await.0, 202);
    assert_eq!(dir.search(&[("tag", "民谣")]).await.len(), 2);

    // The daily recheck notices a 404 without any submission.
    hs1.unlist(&b.id);
    let before = hs1.requests();
    dir.advance(DAY_MS).await;
    assert!(
        hs1.requests() >= before + 2,
        "both communities were pulled again"
    );
    assert_eq!(dir.search(&[("tag", "民谣")]).await, vec![a.id.clone()]);
    assert_eq!(dir.status(HS1, &b.id).await.as_deref(), Some("delisted"));

    // The server goes away. Still listed for just under seven days.
    hs1.set_down(true);
    dir.advance(DAY_MS).await;
    for _ in 0..(7 * 24 - 2) {
        dir.advance(HOUR_MS).await;
    }
    assert_eq!(dir.search(&[("tag", "民谣")]).await, vec![a.id.clone()]);
    // Seven days after the first failed pull: delisted.
    dir.advance(HOUR_MS).await;
    dir.advance(HOUR_MS).await;
    assert!(dir.search(&[("tag", "民谣")]).await.is_empty());
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("unreachable"));

    // Back after ten days, asked once on each of them: listed again at the next check.
    for _ in 0..3 {
        let before = hs1.requests();
        for _ in 0..24 {
            dir.advance(HOUR_MS).await;
        }
        assert_eq!(hs1.requests(), before + 1);
    }
    hs1.set_down(false);
    dir.advance(DAY_MS).await;
    assert_eq!(dir.search(&[("tag", "民谣")]).await, vec![a.id.clone()]);
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("listed"));

    // A short outage does not count towards the next one.
    hs1.set_down(true);
    dir.advance(DAY_MS).await;
    dir.advance(HOUR_MS).await;
    hs1.set_down(false);
    dir.advance(HOUR_MS).await;
    let entry = dir
        .store
        .entry(HS1, &a.id)
        .await
        .expect("entry")
        .expect("exists");
    assert_eq!(entry.unreachable_since_ts, None);
    assert_eq!(entry.status.as_str(), "listed");
    dir.finish().await;
}

/// After a day without the directory, all communities of a server are due at once. A
/// large server has more than it answers in one go, and they all get through anyway:
/// what it turns away is not asked for again and again.
#[tokio::test]
async fn a_server_that_is_asked_too_often_is_asked_more_slowly() {
    const PLACES: usize = 3;
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let config = format!("[recheck]\nconcurrency = {PLACES}\n");
    let dir = TestDirectory::with_homeservers(&[&hs1, &hs2], &config).await;
    let many: Vec<Space> = (0..20).map(|n| space(HS1, 300 + n)).collect();
    let other = space(HS2, 340);
    hs2.list(&other, card(&other, "别处", "", "music", &["别处"], 1));
    assert_eq!(dir.submit(HS2, &other.id).await.0, 202);
    for s in &many {
        hs1.list(s, card(s, "社群", "", "music", &["民谣"], 1));
        assert_eq!(dir.submit(HS1, &s.id).await.0, 202);
    }

    let pulled = async || {
        let mut pulled = 0;
        for s in &many {
            let entry = dir.store.entry(HS1, &s.id).await.expect("entry");
            let entry = entry.expect("exists");
            assert_eq!(entry.status.as_str(), "listed");
            pulled += usize::from(entry.last_ok_ts >= Some(START_MS + DAY_MS));
        }
        pulled
    };
    hs1.allow(5);
    dir.advance(DAY_MS).await;
    assert_eq!(pulled().await, 5);
    let turned_away = hs1.turned_away();
    assert!((1..=PLACES).contains(&turned_away), "{turned_away}");
    // It holds up no other server.
    let entry = dir.store.entry(HS2, &other.id).await.expect("entry");
    let entry = entry.expect("exists");
    assert_eq!(entry.last_ok_ts, Some(START_MS + DAY_MS));

    // From then on one every two seconds, half of what the server takes.
    for n in 6..=many.len() - turned_away {
        hs1.allow(1);
        dir.advance(2_000).await;
        assert_eq!(pulled().await, n);
    }
    assert_eq!(hs1.turned_away(), turned_away, "none was turned away again");

    // Those that were are tried again after an hour, like after any failure.
    hs1.allow(turned_away);
    dir.advance(HOUR_MS).await;
    assert_eq!(pulled().await, many.len());
    assert_eq!(hs1.turned_away(), turned_away);
    for s in &many {
        let entry = dir.store.entry(HS1, &s.id).await.expect("entry");
        assert_eq!(entry.expect("exists").unreachable_since_ts, None);
    }
    dir.finish().await;
}

/// PostgreSQL has no U+0000. A card with one is refused, like anything that is not a
/// card: written, it would fail, and the community would be pulled again without end.
#[tokio::test]
async fn cards_the_database_cannot_keep_are_refused() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "").await;
    let of = |s: &Space| card(s, "桌游俱乐部", "每周六", "games", &["桌游"], 3);
    let odd = [
        ("name", json!("桌游\0俱乐部")),
        ("description", json!("每周六\0")),
        ("tags", json!(["桌\0游"])),
        ("avatar", json!("mxc://hs1\0.usir.test/abc")),
    ];

    for (seed, (field, value)) in (1..).zip(&odd) {
        let s = space(HS1, seed);
        let mut offered = of(&s);
        offered[*field] = value.clone();
        hs1.list(&s, offered);
        let (status, body) = dir.submit(HS1, &s.id).await;
        assert_eq!(
            (status, body["reason"].as_str()),
            (403, Some("card_invalid")),
            "{field}"
        );
        assert_eq!(dir.status(HS1, &s.id).await, None, "{field}");
    }

    // A listed community that takes such a name leaves the index.
    let listed = space(HS1, 9);
    hs1.list(&listed, of(&listed));
    assert_eq!(dir.submit(HS1, &listed.id).await.0, 202);
    assert_eq!(
        dir.search(&[("tag", "桌游")]).await,
        vec![listed.id.clone()]
    );
    let mut renamed = of(&listed);
    renamed["name"] = json!("\0");
    hs1.list(&listed, renamed);
    dir.advance(DAY_MS).await;
    assert_eq!(
        dir.status(HS1, &listed.id).await.as_deref(),
        Some("delisted")
    );
    assert!(dir.search(&[("tag", "桌游")]).await.is_empty());

    let pulls = hs1.requests();
    dir.advance(DAY_MS).await;
    assert_eq!(hs1.requests(), pulls, "nothing is pulled again");
    dir.finish().await;
}

/// Acceptance 4: listings that match a filter keyword go to manual review and
/// stay out of the index until an operator approves them.
#[tokio::test]
async fn keyword_hits_go_to_review() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "").await;
    dir.store
        .set_keywords(&["赌博".to_owned(), "casino".to_owned()], by_operator())
        .await
        .expect("keywords");

    let bad = space(HS1, 30);
    hs1.list(
        &bad,
        card(&bad, "好运来", "线上 赌 博 交流", "games", &["棋牌"], 9),
    );
    // The submitter is not told that the listing is held: the answer is the same as for
    // one that the search finds.
    assert_eq!(dir.submit(HS1, &bad.id).await, result("taken"));
    assert_eq!(dir.status(HS1, &bad.id).await.as_deref(), Some("review"));
    assert!(dir.search(&[("q", "好运")]).await.is_empty());
    assert!(dir.search(&[("tag", "棋牌")]).await.is_empty());
    let queue = dir
        .store
        .list_entries(&[usir_directory::store::Status::Review], None, 10, 0)
        .await
        .expect("queue");
    assert_eq!(queue.len(), 1);
    assert_eq!(queue[0].review_reason.as_deref(), Some("赌博"));

    // An operator approves it: listed, and it stays listed on recheck.
    assert!(
        dir.store
            .set_listed(HS1, &bad.id, true, None, None, by_operator())
            .await
            .expect("approve")
            .is_some()
    );
    assert_eq!(dir.search(&[("q", "好运")]).await, vec![bad.id.clone()]);
    dir.advance(DAY_MS).await;
    assert_eq!(dir.search(&[("q", "好运")]).await, vec![bad.id.clone()]);
    // Changed content needs a new approval.
    hs1.list(
        &bad,
        card(
            &bad,
            "好运来 casino",
            "线上 赌 博 交流",
            "games",
            &["棋牌"],
            9,
        ),
    );
    assert_eq!(dir.submit(HS1, &bad.id).await.0, 202);
    assert!(dir.search(&[("q", "好运")]).await.is_empty());

    // A new keyword moves listed communities that match it to review.
    let fine = space(HS1, 31);
    hs1.list(
        &fine,
        card(&fine, "钓鱼爱好者", "周末去水库", "outdoors", &["钓鱼"], 3),
    );
    assert_eq!(dir.submit(HS1, &fine.id).await.0, 202);
    assert_eq!(dir.search(&[("q", "钓鱼")]).await, vec![fine.id.clone()]);
    dir.store
        .set_keywords(&["水库".to_owned()], by_operator())
        .await
        .expect("keywords");
    assert!(dir.search(&[("q", "钓鱼")]).await.is_empty());
    assert_eq!(dir.status(HS1, &fine.id).await.as_deref(), Some("review"));
    dir.finish().await;
}

/// Operator decisions: removed communities and refused servers stay out.
#[tokio::test]
async fn removed_communities_and_refused_servers() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = TestDirectory::with_homeservers(&[&hs1, &hs2], "").await;
    let a = space(HS1, 40);
    hs1.list(&a, card(&a, "摄影小组", "", "photography", &["胶片"], 7));
    assert_eq!(dir.submit(HS1, &a.id).await.0, 202);
    assert!(
        dir.store
            .set_listed(HS1, &a.id, false, Some("举报核实"), None, by_operator())
            .await
            .expect("remove")
            .is_some()
    );
    assert!(dir.search(&[("q", "摄影")]).await.is_empty());
    let (status, body) = dir.submit(HS1, &a.id).await;
    assert_eq!((status, body["reason"].as_str()), (403, Some("removed")));
    // The daily recheck does not bring it back.
    dir.advance(2 * DAY_MS).await;
    assert!(dir.search(&[("q", "摄影")]).await.is_empty());
    // Restored by an operator: pulled again and listed.
    assert!(
        dir.store
            .set_listed(HS1, &a.id, true, None, None, by_operator())
            .await
            .expect("restore")
            .is_some()
    );
    dir.advance(1).await;
    assert_eq!(dir.search(&[("q", "摄影")]).await, vec![a.id.clone()]);

    let b = space(HS2, 41);
    hs2.list(&b, card(&b, "摄影交流", "", "photography", &["数码"], 70));
    assert_eq!(dir.submit(HS2, &b.id).await.0, 202);
    dir.store
        .set_rejected_servers(&[HS2.to_owned()], by_operator())
        .await
        .expect("refuse");
    assert_eq!(dir.search(&[("q", "摄影")]).await, vec![a.id.clone()]);
    let (status, body) = dir.submit(HS2, &b.id).await;
    assert_eq!(
        (status, body["reason"].as_str()),
        (403, Some("server_rejected"))
    );
    let c = space(HS2, 42);
    hs2.list(&c, card(&c, "摄影新群", "", "photography", &["数码"], 70));
    assert_eq!(dir.submit(HS2, &c.id).await.1["reason"], "server_rejected");
    // Taken off the list: its communities are pulled again.
    dir.store
        .set_rejected_servers(&[], by_operator())
        .await
        .expect("unrefuse");
    dir.advance(1).await;
    assert_eq!(
        dir.search(&[("q", "摄影")]).await,
        vec![b.id.clone(), a.id.clone()]
    );
    dir.finish().await;
}

/// An operator's change counts at once, also for a submission that is on its way: one
/// that was let in under the old list of refused servers is not listed after the new
/// one, and one whose pull began before a keyword was added is held by it.
#[tokio::test]
async fn changes_reach_submissions_that_are_on_their_way() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], "").await;
    let a = space(HS1, 45);
    let waiting = async |locks: i64| {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(dir.store.pool())
        .await
        .expect("activity");
        waiting == locks
    };

    // The submission has passed the check of the list and cannot write yet.
    let mut tx = dir.store.pool().begin().await.expect("transaction");
    sqlx::raw_sql("LOCK TABLE entries IN SHARE MODE")
        .execute(&mut *tx)
        .await
        .expect("lock");
    let (store, id) = (dir.store.clone(), a.id.clone());
    let submission = tokio::spawn(async move { store.submit(HS1, &id, START_MS, 10, None).await });
    eventually("the submission waits", async || waiting(1).await).await;
    let store = dir.store.clone();
    let refusal = tokio::spawn(async move {
        store
            .set_rejected_servers(&[HS1.to_owned()], by_operator())
            .await
    });
    eventually("the refusal waits too", async || waiting(2).await).await;
    tx.rollback().await.expect("rollback");
    let submitted = submission.await.expect("joined").expect("submitted");
    assert_eq!(submitted, SubmitResult::Queued);
    refusal.await.expect("joined").expect("refused");
    assert_eq!(
        dir.status(HS1, &a.id).await.as_deref(),
        Some("rejected_server")
    );

    dir.store
        .set_rejected_servers(&[], by_operator())
        .await
        .expect("let in");
    let gate = Gate::closed();
    hs1.answer(
        &a.id,
        gate.hold(listed(&a, card(&a, "赌石交流", "", "other", &["玉"], 3))),
    );
    let worker = dir.worker.clone();
    let round = tokio::spawn(async move { worker.run_once().await });
    eventually("the pull has begun", async || hs1.requests() == 1).await;
    dir.store
        .set_keywords(&["赌石".to_owned()], by_operator())
        .await
        .expect("keywords");
    gate.open();
    round.await.expect("joined").expect("round");
    assert_eq!(dir.status(HS1, &a.id).await.as_deref(), Some("review"));
    dir.finish().await;
}

/// Request validation, the categories list, paging and rate limits.
#[tokio::test]
async fn api_details() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(
        &[&hs1],
        "[limits]\npage_size = 2\nsubmit_per_server_per_hour = 8\nrequests_per_caller_per_minute = 1000\n",
    )
    .await;

    let (status, body, headers) = dir.get("/v1/categories").await;
    assert_eq!(status, 200);
    assert_eq!(body["v"], 1);
    assert_eq!(body["version"], 1);
    let keys: Vec<&str> = body["categories"]
        .as_array()
        .expect("list")
        .iter()
        .filter_map(|c| c["key"].as_str())
        .collect();
    assert!(keys.contains(&"games") && keys.contains(&"other"));
    assert!(body["categories"][0]["names"]["zh-Hans"].is_string());
    assert!(headers.get("cache-control").is_some());

    for (body, errcode) in [
        (
            json!({"server_name": HS1, "space_id": space(HS1, 1).id}),
            "M_MISSING_PARAM",
        ),
        (
            json!({"v": 0, "server_name": HS1, "space_id": space(HS1, 1).id}),
            "M_INVALID_PARAM",
        ),
        (
            json!({"v": 1, "server_name": "not a name", "space_id": space(HS1, 1).id}),
            "M_INVALID_PARAM",
        ),
        (
            json!({"v": 1, "server_name": "HS1.usir.test", "space_id": space(HS1, 1).id}),
            "M_INVALID_PARAM",
        ),
        (
            json!({"v": 1, "server_name": HS1, "space_id": "!short:hs1.usir.test"}),
            "M_INVALID_PARAM",
        ),
        (json!([1, 2]), "M_BAD_JSON"),
    ] {
        let (status, got) = dir.post("/v1/submit", body).await;
        assert_eq!((status, got["errcode"].as_str()), (400, Some(errcode)));
    }
    let (status, got, _) = dir.get("/v1/nothing").await;
    assert_eq!(
        (status, got["errcode"].as_str()),
        (404, Some("M_UNRECOGNIZED"))
    );
    for (body, errcode) in [
        (json!({"v": 1, "category": "Not A Key"}), "M_INVALID_PARAM"),
        (json!({"v": 1, "q": "长".repeat(101)}), "M_INVALID_PARAM"),
        (json!({"v": 1, "tag": 7}), "M_INVALID_PARAM"),
        (json!({"v": 1, "tag": "长".repeat(33)}), "M_INVALID_PARAM"),
        (json!({"v": 1, "tag": "跑\0步"}), "M_INVALID_PARAM"),
        (json!({"v": 1, "lang": "chinese!"}), "M_INVALID_PARAM"),
        (json!({"q": "跑步"}), "M_MISSING_PARAM"),
        (json!("跑步"), "M_BAD_JSON"),
    ] {
        let (status, got) = dir.post("/v1/search", body).await;
        assert_eq!((status, got["errcode"].as_str()), (400, Some(errcode)));
    }
    // 32 characters as sent; normalised for the search, these are 128.
    assert!(dir.search(&[("tag", &"㍿".repeat(32))]).await.is_empty());
    // Bodies are at most 16 KiB.
    let padding = "x".repeat(16 * 1024);
    for path in ["/v1/submit", "/v1/search", "/v1/reports"] {
        let (status, got) = dir.post(path, json!({"v": 1, "padding": padding})).await;
        assert_eq!(
            (status, got["errcode"].as_str()),
            (413, Some("M_TOO_LARGE")),
            "{path}"
        );
    }
    // Search text never goes into a URL.
    let (status, got, _) = dir.get("/v1/search?q=%E8%B7%91%E6%AD%A5").await;
    assert_eq!(
        (status, got["errcode"].as_str()),
        (405, Some("M_UNRECOGNIZED"))
    );

    // Paging.
    let mut ids = Vec::new();
    for seed in 50..55 {
        let s = space(HS1, seed);
        hs1.list(
            &s,
            card(
                &s,
                &format!("跑步团 {seed}"),
                "",
                "sports",
                &["跑步"],
                100 - seed,
            ),
        );
        assert_eq!(dir.submit(HS1, &s.id).await.0, 202);
        ids.push(s.id);
    }
    let page = |cursor: Option<&str>| {
        let mut body = json!({"v": 1, "tag": "跑步"});
        if let Some(c) = cursor {
            body["cursor"] = json!(c);
        }
        dir.post("/v1/search", body)
    };
    let (_, page1) = page(None).await;
    assert_eq!(page1["items"].as_array().expect("items").len(), 2);
    let cursor = page1["next_cursor"].as_str().expect("cursor").to_owned();
    let (_, page2) = page(Some(&cursor)).await;
    let cursor = page2["next_cursor"].as_str().expect("cursor").to_owned();
    let (_, page3) = page(Some(&cursor)).await;
    assert!(page3.get("next_cursor").is_none());
    let found: Vec<String> = [&page1, &page2, &page3]
        .iter()
        .flat_map(|p| {
            p["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|c| c["space_id"].as_str().expect("id").to_owned())
        })
        .collect();
    assert_eq!(found, ids);

    // Submissions per server are limited.
    let s = space(HS1, 60);
    hs1.list(&s, card(&s, "限速", "", "other", &["x"], 1));
    let mut limited = None;
    for _ in 0..5 {
        let (status, body) = dir.submit(HS1, &s.id).await;
        if status == 429 {
            limited = Some(body);
            break;
        }
    }
    let body = limited.expect("rate limited");
    assert_eq!(body["errcode"], "M_LIMIT_EXCEEDED");
    assert!(body["retry_after_ms"].as_u64().is_some_and(|ms| ms > 0));
    dir.finish().await;
}

/// Nobody gets deeper than the pages go, with a cursor of their own making either.
#[tokio::test]
async fn pages_end_at_the_limit() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let limits = "[limits]\npage_size = 1\nmax_offset = 1\n";
    let dir = TestDirectory::with_homeservers(&[&hs1], limits).await;
    for (seed, tag) in [(1, "跑步"), (2, "跑步"), (3, "跑步"), (4, "爬山")] {
        let s = space(HS1, seed);
        hs1.list(&s, card(&s, "户外团", "", "sports", &[tag], 9 - seed));
        assert_eq!(dir.submit(HS1, &s.id).await.0, 202);
    }
    let page = async |tag: &str, cursor: &str| {
        let body = json!({"v": 1, "tag": tag, "cursor": cursor});
        let (status, body) = dir.post("/v1/search", body).await;
        assert_eq!(status, 200);
        let items = body["items"].as_array().expect("items").len();
        (items, body["next_cursor"].as_str().map(str::to_owned))
    };
    // A page that is just full is the last one all the same.
    assert_eq!(page("爬山", "").await, (1, None));
    let (items, next) = page("跑步", "").await;
    assert_eq!(items, 1);
    // The third community is there, but on no page.
    assert_eq!(page("跑步", &next.expect("cursor")).await, (1, None));
    let past = URL_SAFE_NO_PAD.encode("o2");
    assert_eq!(page("跑步", &past).await, (0, None));
    dir.finish().await;
}

#[tokio::test]
async fn callers_are_rate_limited() {
    let dir = TestDirectory::start(Options {
        config: "[limits]\nrequests_per_caller_per_minute = 3\n".into(),
        ..Options::default()
    })
    .await;
    for _ in 0..3 {
        assert_eq!(dir.get("/v1/categories").await.0, 200);
    }
    let (status, body, headers) = dir.get("/v1/categories").await;
    assert_eq!(status, 429);
    assert_eq!(body["errcode"], "M_LIMIT_EXCEEDED");
    assert!(headers.get("retry-after").is_some());
    // The health check is not limited.
    assert_eq!(dir.get("/health").await.0, 200);
    dir.clock.advance(60_000);
    assert_eq!(dir.get("/v1/categories").await.0, 200);
    dir.finish().await;
}
