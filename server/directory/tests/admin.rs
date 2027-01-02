// SPDX-License-Identifier: AGPL-3.0-only

//! The admin API (`/admin/v1`): only with an assertion that the official
//! server signed, readable from the governance backend's origin only; the
//! operators' decisions on communities, the lists of refused servers,
//! keywords and categories, and the report queue. The database is real; hs1
//! and hs2 are fake homeservers.

mod common;

use common::*;
use serde_json::{Value, json};
use usir_directory::clock::Clock;
use usir_directory::reports::{Taken, purge_resolved_once};
use usir_directory::store::{AdminAction, Operator};

const HS1: &str = "hs1.usir.test";
const HS2: &str = "hs2.usir.test";
const BOB: &str = "@bob:hs2.usir.test";
const INVALID: &str = "USIR_DIRECTORY_ASSERTION_INVALID";

/// Every admin route, with a body where it takes one.
fn routes(space_id: &str) -> Vec<(&'static str, String, Option<Value>)> {
    vec![
        ("GET", "/admin/v1/session".into(), None),
        ("GET", "/admin/v1/listings".into(), None),
        ("GET", format!("/admin/v1/listings/{HS2}/{space_id}"), None),
        (
            "PATCH",
            format!("/admin/v1/listings/{HS2}/{space_id}"),
            Some(json!({"v": 1, "listed": false})),
        ),
        ("GET", "/admin/v1/rejected_servers".into(), None),
        (
            "PUT",
            "/admin/v1/rejected_servers".into(),
            Some(json!({"v": 1, "items": [HS2]})),
        ),
        ("GET", "/admin/v1/reports".into(), None),
        (
            "GET",
            "/admin/v1/reports/dr_AAAAAAAAAAAAAAAAAAAAAA".into(),
            None,
        ),
        (
            "PUT",
            "/admin/v1/reports/dr_AAAAAAAAAAAAAAAAAAAAAA".into(),
            Some(json!({"v": 1, "state": "resolved"})),
        ),
        ("GET", "/admin/v1/review_queue".into(), None),
        ("GET", "/admin/v1/waiting".into(), None),
        ("GET", "/admin/v1/keywords".into(), None),
        (
            "PUT",
            "/admin/v1/keywords".into(),
            Some(json!({"v": 1, "items": ["x"]})),
        ),
        ("GET", "/admin/v1/categories".into(), None),
        (
            "PUT",
            "/admin/v1/categories".into(),
            Some(json!({"v": 1, "version": 1, "categories": []})),
        ),
        ("GET", "/admin/v1/actions".into(), None),
    ]
}

/// hs1 and hs2, a directory with the `[admin]` section, and a listed
/// community of hs2.
async fn setup() -> (FakeHomeserver, FakeHomeserver, TestDirectory, Space) {
    let hs1 = FakeHomeserver::start(HS1).await;
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = TestDirectory::with_homeservers(&[&hs1, &hs2], &admin_config()).await;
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

async fn actions(dir: &TestDirectory) -> Vec<(String, String)> {
    let mut log: Vec<AdminAction> = dir
        .store
        .admin_actions(None, None, None, 100)
        .await
        .expect("log");
    log.reverse();
    log.into_iter()
        .map(|a| {
            assert_eq!(a.session_id, ADMIN_SESSION);
            (a.action, a.target)
        })
        .collect()
}

fn pair(action: &str, target: &str) -> (String, String) {
    (action.to_owned(), target.to_owned())
}

#[tokio::test]
async fn only_assertions_of_the_official_server_open_the_admin_api() {
    let (_hs1, _hs2, dir, listed) = setup().await;
    let now = dir.clock.now_ms();
    let other_key = ed25519_dalek::SigningKey::from_bytes(&[8; 32]);
    let expired = assertion_object(ADMIN_SESSION, now - 10 * 60 * 1000);
    let mut wrong_audience = assertion_object(ADMIN_SESSION, now);
    wrong_audience["audience"] = json!("other.usir.test");
    let mut wrong_issuer = assertion_object(ADMIN_SESSION, now);
    wrong_issuer["issuer"] = json!(HS1);
    let mut too_long = assertion_object(ADMIN_SESSION, now);
    too_long["expires_ts"] = json!(now + 11 * 60 * 1000);
    let refused = [
        String::new(),
        "Bearer".to_owned(),
        "Bearer not-an-assertion".to_owned(),
        format!("Basic {}", assertion(ADMIN_SESSION, now)),
        format!(
            "Bearer {}",
            bearer_token(&signed(assertion_object(ADMIN_SESSION, now), &other_key))
        ),
        format!("Bearer {}", bearer_token(&signed(expired, &admin_key()))),
        format!(
            "Bearer {}",
            bearer_token(&signed(wrong_audience, &admin_key()))
        ),
        format!(
            "Bearer {}",
            bearer_token(&signed(wrong_issuer, &admin_key()))
        ),
        format!("Bearer {}", bearer_token(&signed(too_long, &admin_key()))),
    ];
    for (method, path, body) in routes(&listed.id) {
        for auth in &refused {
            let headers: Vec<(&str, &str)> = if auth.is_empty() {
                vec![]
            } else {
                vec![("authorization", auth.as_str())]
            };
            let (status, got, _) = dir.request(method, &path, &headers, body.clone()).await;
            assert_eq!(
                (status, got["errcode"].as_str()),
                (401, Some(INVALID)),
                "{method} {path} {auth}"
            );
        }
    }
    // Nothing happened.
    assert_eq!(dir.status(HS2, &listed.id).await.as_deref(), Some("listed"));
    assert!(dir.store.rejected_servers().await.expect("list").is_empty());
    assert!(actions(&dir).await.is_empty());

    // A valid one, also with another lower-case scheme name.
    let (status, got) = dir.admin("GET", "/admin/v1/session", None).await;
    assert_eq!(status, 200);
    assert_eq!(got["assertion"]["session_id"], json!(ADMIN_SESSION));
    assert_eq!(got["assertion"]["issuer"], json!(OFFICIAL));
    assert_eq!(got["assertion"]["sig"].as_str().map(str::len), Some(86));
    let auth = format!("bearer {}", assertion(ADMIN_SESSION, now));
    let (status, _, _) = dir
        .request(
            "GET",
            "/admin/v1/session",
            &[("authorization", &auth)],
            None,
        )
        .await;
    assert_eq!(status, 200);
    // Issued up to a minute ahead (clock skew), and valid until it expires.
    let ahead = format!("Bearer {}", assertion(ADMIN_SESSION, now + 59_000));
    let (status, _, _) = dir
        .request(
            "GET",
            "/admin/v1/session",
            &[("authorization", &ahead)],
            None,
        )
        .await;
    assert_eq!(status, 200);
    let token = format!("Bearer {}", assertion(ADMIN_SESSION, now));
    dir.clock.advance(5 * 60 * 1000);
    let (status, _, _) = dir
        .request(
            "GET",
            "/admin/v1/session",
            &[("authorization", &token)],
            None,
        )
        .await;
    assert_eq!(status, 401);
    dir.finish().await;
}

#[tokio::test]
async fn without_an_admin_section_everything_is_refused() {
    let hs2 = FakeHomeserver::start(HS2).await;
    let dir = TestDirectory::with_homeservers(&[&hs2], "").await;
    for (method, path, body) in routes(&space(HS2, 1).id) {
        let (status, got) = dir.admin(method, &path, body).await;
        assert_eq!(
            (status, got["errcode"].as_str()),
            (401, Some(INVALID)),
            "{method} {path}"
        );
    }
    dir.finish().await;
}

#[tokio::test]
async fn only_the_backend_origin_reads_the_answers() {
    let (_hs1, _hs2, dir, _listed) = setup().await;
    let preflight = |origin: &'static str| {
        let dir = &dir;
        async move {
            dir.request(
                "OPTIONS",
                "/admin/v1/keywords",
                &[
                    ("origin", origin),
                    ("access-control-request-method", "PUT"),
                    (
                        "access-control-request-headers",
                        "authorization, content-type",
                    ),
                ],
                None,
            )
            .await
        }
    };
    let (status, _, headers) = preflight(BACKEND_ORIGIN).await;
    assert_eq!(status, 204);
    let header = |h: &reqwest::header::HeaderMap, name: &str| {
        h.get(name).and_then(|v| v.to_str().ok()).map(str::to_owned)
    };
    assert_eq!(
        header(&headers, "access-control-allow-origin").as_deref(),
        Some(BACKEND_ORIGIN)
    );
    assert_eq!(
        header(&headers, "access-control-allow-methods").as_deref(),
        Some("GET, PUT, PATCH")
    );
    assert_eq!(
        header(&headers, "access-control-allow-headers").as_deref(),
        Some("Authorization, Content-Type")
    );
    assert_eq!(header(&headers, "access-control-allow-credentials"), None);
    assert_eq!(header(&headers, "vary").as_deref(), Some("Origin"));

    for origin in [
        "https://evil.example",
        "https://usir.test.evil.example",
        "null",
    ] {
        let (status, _, headers) = preflight(origin).await;
        assert_eq!(status, 204);
        assert_eq!(
            header(&headers, "access-control-allow-origin"),
            None,
            "{origin}"
        );
        assert_eq!(header(&headers, "access-control-allow-methods"), None);
    }

    // Answers, refusals included, are readable from the backend's origin only.
    let auth = format!("Bearer {}", assertion(ADMIN_SESSION, dir.clock.now_ms()));
    for (auth, expected) in [(auth.as_str(), 200), ("Bearer x", 401)] {
        let (status, _, headers) = dir
            .request(
                "GET",
                "/admin/v1/keywords",
                &[("origin", BACKEND_ORIGIN), ("authorization", auth)],
                None,
            )
            .await;
        assert_eq!(status, expected);
        assert_eq!(
            header(&headers, "access-control-allow-origin").as_deref(),
            Some(BACKEND_ORIGIN)
        );
        let (_, _, headers) = dir
            .request(
                "GET",
                "/admin/v1/keywords",
                &[("origin", "https://evil.example"), ("authorization", auth)],
                None,
            )
            .await;
        assert_eq!(header(&headers, "access-control-allow-origin"), None);
    }
    // The public API has no CORS at all.
    let (_, _, headers) = dir
        .request("GET", "/v1/categories", &[("origin", BACKEND_ORIGIN)], None)
        .await;
    assert_eq!(header(&headers, "access-control-allow-origin"), None);
    dir.finish().await;
}

#[tokio::test]
async fn operators_remove_restore_and_approve_communities() {
    let (_hs1, hs2, dir, listed) = setup().await;
    let path = format!("/admin/v1/listings/{HS2}/{}", listed.id);

    // Removed: out of the index, and its server cannot list it again.
    let (status, entry) = dir
        .admin(
            "PATCH",
            &path,
            Some(json!({"v": 1, "listed": false, "note": "冒用他人名义"})),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(entry["status"], json!("removed"));
    assert_eq!(entry["note"], json!("冒用他人名义"));
    assert_eq!(entry["card"]["name"], json!("夜跑团"));
    assert!(dir.search(&[("q", "夜跑")]).await.is_empty());
    let (status, refused) = dir.submit(HS2, &listed.id).await;
    assert_eq!((status, refused["reason"].as_str()), (403, Some("removed")));
    let (_, page) = dir
        .admin("GET", "/admin/v1/listings?status=removed", None)
        .await;
    assert_eq!(page["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(page["items"][0]["space_id"], json!(listed.id));
    // Removed again with another note: the time of the removal stays.
    dir.clock.advance(1000);
    let (status, again) = dir
        .admin(
            "PATCH",
            &path,
            Some(json!({"v": 1, "listed": false, "note": "冒用他人名义，已核实"})),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(again["note"], json!("冒用他人名义，已核实"));
    assert_eq!(again["status_ts"], entry["status_ts"]);

    // Restored: pulled again and listed.
    let (status, entry) = dir
        .admin("PATCH", &path, Some(json!({"v": 1, "listed": true})))
        .await;
    assert_eq!((status, entry["status"].as_str()), (200, Some("pending")));
    assert_eq!(
        entry["note"],
        json!("冒用他人名义，已核实"),
        "the note stays"
    );
    dir.advance(1).await;
    assert_eq!(dir.search(&[("q", "夜跑")]).await, vec![listed.id.clone()]);
    // A note on a listed community changes nothing else.
    let (_, before) = dir.admin("GET", "/admin/v1/listings", None).await;
    dir.clock.advance(1000);
    let (status, entry) = dir
        .admin(
            "PATCH",
            &path,
            Some(json!({"v": 1, "listed": true, "note": "恢复，群主已改名"})),
        )
        .await;
    assert_eq!((status, entry["status"].as_str()), (200, Some("listed")));
    assert_eq!(entry["note"], json!("恢复，群主已改名"));
    assert_eq!(entry["status_ts"], before["items"][0]["status_ts"]);
    assert_eq!(dir.search(&[("q", "夜跑")]).await, vec![listed.id.clone()]);

    // Held by a keyword, then approved for exactly this content.
    let (status, list) = dir
        .admin(
            "PUT",
            "/admin/v1/keywords",
            Some(json!({"v": 1, "items": ["跑步", " 跑步 "]})),
        )
        .await;
    assert_eq!((status, list["items"].clone()), (200, json!(["跑步"])));
    assert_eq!(dir.status(HS2, &listed.id).await.as_deref(), Some("review"));
    let (_, queue) = dir.admin("GET", "/admin/v1/review_queue", None).await;
    assert_eq!(queue["items"][0]["review_reason"], json!("跑步"));
    assert_eq!(queue["items"][0]["approved"], json!(false));
    let (status, entry) = dir
        .admin("PATCH", &path, Some(json!({"v": 1, "listed": true})))
        .await;
    assert_eq!((status, entry["status"].as_str()), (200, Some("listed")));
    assert_eq!(entry["approved"], json!(true));
    assert_eq!(dir.search(&[("q", "夜跑")]).await, vec![listed.id.clone()]);
    // Changed content is held again.
    hs2.list(
        &listed,
        card(
            &listed,
            "夜跑团",
            "每周三晚上一起跑步，新人欢迎",
            "sports",
            &["跑步"],
            41,
        ),
    );
    assert_eq!(dir.submit(HS2, &listed.id).await.0, 202);
    assert_eq!(dir.status(HS2, &listed.id).await.as_deref(), Some("review"));
    let (_, queue) = dir.admin("GET", "/admin/v1/review_queue", None).await;
    assert_eq!(queue["items"][0]["approved"], json!(false));

    // Unknown communities and malformed requests.
    let unknown = format!("/admin/v1/listings/{HS2}/{}", space(HS2, 9).id);
    let (status, got) = dir
        .admin("PATCH", &unknown, Some(json!({"v": 1, "listed": false})))
        .await;
    assert_eq!(
        (status, got["errcode"].as_str()),
        (404, Some("USIR_DIRECTORY_NOT_LISTED"))
    );
    let (status, _) = dir
        .admin(
            "PATCH",
            &format!("/admin/v1/listings/{HS2}/not-a-space"),
            Some(json!({"v": 1, "listed": false})),
        )
        .await;
    assert_eq!(status, 404);
    for bad in [
        json!({"listed": false}),
        json!({"v": 1}),
        json!({"v": 1, "listed": "no"}),
        json!({"v": 1, "listed": false, "note": "长".repeat(1001)}),
        json!({"v": 1, "listed": false, "note": "冒用\0"}),
        json!({"v": 1, "listed": false, "revision": 1}),
    ] {
        let (status, _) = dir.admin("PATCH", &path, Some(bad.clone())).await;
        assert_eq!(status, 400, "{bad}");
    }
    assert_eq!(
        actions(&dir).await,
        vec![
            pair("listing.remove", &format!("{HS2} {}", listed.id)),
            pair("listing.note", &format!("{HS2} {}", listed.id)),
            pair("listing.restore", &format!("{HS2} {}", listed.id)),
            pair("listing.note", &format!("{HS2} {}", listed.id)),
            pair("keywords.set", "1"),
            pair("listing.approve", &format!("{HS2} {}", listed.id)),
        ]
    );
    dir.finish().await;
}

/// What an operator approved stays listed whatever keywords come later, as long as it says
/// the same. The other communities are looked through again.
#[tokio::test]
async fn an_approved_community_is_not_held_for_another_keyword() {
    let (_hs1, hs2, dir, approved) = setup().await;
    let other = space(HS2, 2);
    hs2.list(&other, card(&other, "晨跑团", "", "sports", &["跑步"], 5));
    assert_eq!(dir.submit(HS2, &other.id).await.0, 202);
    let keywords = async |items: Value| {
        let body = json!({"v": 1, "items": items});
        let (status, _) = dir.admin("PUT", "/admin/v1/keywords", Some(body)).await;
        assert_eq!(status, 200);
        let status = async |id| dir.status(HS2, id).await.expect("an entry");
        (status(&approved.id).await, status(&other.id).await)
    };
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(keywords(json!(["夜跑"])).await, pair("review", "listed"));
    let path = format!("/admin/v1/listings/{HS2}/{}", approved.id);
    let (status, entry) = dir
        .admin("PATCH", &path, Some(json!({"v": 1, "listed": true})))
        .await;
    assert_eq!((status, entry["status"].as_str()), (200, Some("listed")));
    assert_eq!(
        keywords(json!(["夜跑", "跑步"])).await,
        pair("listed", "review")
    );
    assert_eq!(dir.search(&[("q", "夜跑")]).await, [approved.id.as_str()]);

    // Nobody has looked at what it says since.
    hs2.list(
        &approved,
        card(&approved, "晨练团", "", "sports", &["太极"], 41),
    );
    assert_eq!(dir.submit(HS2, &approved.id).await.0, 202);
    assert_eq!(dir.search(&[("q", "晨练")]).await, [approved.id.as_str()]);
    assert_eq!(keywords(json!(["太极"])).await, pair("review", "review"));
    dir.finish().await;
}

/// The words for the owner of a removed community go to the community's own server alone,
/// with whatever it submits next. Everybody else hears that the community is removed.
#[tokio::test]
async fn the_owner_of_a_removed_community_is_told_why() {
    let (_hs1, hs2, dir, _) = setup().await;
    let community = space(HS2, 2);
    let (secret, hash) = ask(1);
    let shown = card(&community, "读书会", "每月读一本书", "books", &["读书"], 9);
    hs2.list_asking(&community, shown, &hash);
    assert_eq!(
        dir.submit_asking(HS2, &community.id, &secret).await,
        result("taken")
    );
    let path = format!("/admin/v1/listings/{HS2}/{}", community.id);
    let decide = async |body: Value| {
        let (status, entry) = dir.admin("PATCH", &path, Some(body)).await;
        assert_eq!(status, 200, "{entry}");
        entry
    };
    let hears = async |ask: Option<&str>| {
        let (status, refused) = match ask {
            Some(ask) => dir.submit_asking(HS2, &community.id, ask).await,
            None => dir.submit(HS2, &community.id).await,
        };
        let reason = refused["reason"].as_str();
        assert_eq!((status, reason), (403, Some("removed")));
        refused.get("removal").cloned()
    };

    let told =
        json!({"reason": "impersonation", "message": "冒用了别人的名字。\n改了名字再写信给我们。"});
    let entry = decide(json!({"v": 1, "listed": false, "note": "查过了", "told": told})).await;
    assert_eq!((&entry["told"], entry.get("heard_ts")), (&told, None));
    let removed_ts = entry["status_ts"].clone();
    // Anyone may submit a community, and the hash is in its public listing.
    for stranger in [None, Some(ask(2).0.as_str()), Some(hash.as_str())] {
        assert_eq!(hears(stranger).await, None);
    }
    dir.clock.advance(1000);
    let heard_ts = json!(dir.clock.now_ms());
    let mut removal = told.clone();
    removal["removed_ts"] = removed_ts.clone();
    assert_eq!(hears(Some(&secret)).await, Some(removal.clone()));
    dir.clock.advance(1000);
    assert_eq!(hears(Some(&secret)).await, Some(removal));

    // The operator sees since when the owner can know. Neither a note nor the same words
    // once more change that, other words do, and never the time of the removal.
    for body in [
        json!({"v": 1, "listed": false, "note": "又看了一遍"}),
        json!({"v": 1, "listed": false, "note": "又看了一遍", "told": told}),
    ] {
        let entry = decide(body).await;
        assert_eq!((&entry["told"], &entry["heard_ts"]), (&told, &heard_ts));
    }
    let entry = decide(json!({"v": 1, "listed": false, "told": {"message": "请改名"}})).await;
    assert_eq!(entry["told"], json!({"message": "请改名"}));
    assert_eq!(
        (&entry["status_ts"], entry.get("heard_ts")),
        (&removed_ts, None)
    );
    assert_eq!(
        hears(Some(&secret)).await,
        Some(json!({"removed_ts": removed_ts, "message": "请改名"}))
    );
    // Taken back: the owner still hears since when.
    let entry = decide(json!({"v": 1, "listed": false, "told": {}})).await;
    assert_eq!((entry.get("told"), entry.get("heard_ts")), (None, None));
    assert_eq!(
        hears(Some(&secret)).await,
        Some(json!({"removed_ts": removed_ts}))
    );

    // Restored, and removed again: the old words are gone with the old removal.
    decide(json!({"v": 1, "listed": false, "told": {"reason": "spam"}})).await;
    let entry = decide(json!({"v": 1, "listed": true, "told": {"reason": "scam"}})).await;
    assert_eq!(entry["status"], json!("pending"));
    assert_eq!((entry.get("told"), entry.get("heard_ts")), (None, None));
    let entry = decide(json!({"v": 1, "listed": false})).await;
    assert_eq!(entry.get("told"), None);
    assert_ne!(entry["status_ts"], removed_ts);
    assert_eq!(
        hears(Some(&secret)).await,
        Some(json!({"removed_ts": entry["status_ts"]}))
    );

    for bad in [
        json!("spam"),
        json!({"reason": "Spam!"}),
        json!({"reason": 1}),
        json!({"message": ""}),
        json!({"message": " \n"}),
        json!({"message": "长".repeat(1001)}),
        json!({"message": "冒用\0"}),
        json!({"message": ["改名"]}),
    ] {
        let body = json!({"v": 1, "listed": false, "told": bad});
        let (status, _) = dir.admin("PATCH", &path, Some(body.clone())).await;
        assert_eq!(status, 400, "{body}");
    }
    for bad in [
        json!(1),
        json!(""),
        json!(format!("{secret}=")),
        json!("短"),
    ] {
        let body = json!({"v": 1, "server_name": HS2, "space_id": community.id, "ask": bad});
        let (status, _) = dir.post("/v1/submit", body.clone()).await;
        assert_eq!(status, 400, "{body}");
    }
    let target = format!("{HS2} {}", community.id);
    assert_eq!(
        actions(&dir).await,
        [
            "listing.remove",
            "listing.tell",
            "listing.note",
            "listing.tell",
            "listing.tell",
            "listing.tell",
            "listing.restore",
            "listing.remove",
        ]
        .map(|action| pair(action, &target))
    );
    dir.finish().await;
}

/// The directory asks the community's server whether a submission is its own. One of an older
/// version has nothing to show, and hears why as soon as it has: the community need not come
/// back for that.
#[tokio::test]
async fn only_a_server_that_shows_that_it_asks_hears_why() {
    let (_hs1, hs2, dir, listed) = setup().await;
    let shown = card(&listed, "夜跑团", "", "sports", &["跑步"], 40);
    let (secret, hash) = ask(1);
    let path = format!("/admin/v1/listings/{HS2}/{}", listed.id);
    let remove = json!({"v": 1, "listed": false, "told": {"reason": "spam"}});
    assert_eq!(dir.admin("PATCH", &path, Some(remove)).await.0, 200);
    let hears = async || {
        let (_, refused) = dir.submit_asking(HS2, &listed.id, &secret).await;
        assert_eq!(refused["reason"], json!("removed"));
        refused.get("removal").is_some()
    };

    assert!(!hears().await, "an older version");
    hs2.list_asking(&listed, shown.clone(), "no hash");
    assert!(!hears().await);
    hs2.list_asking(&listed, shown.clone(), &ask(2).1);
    assert!(!hears().await, "another secret");
    hs2.list_asking(&listed, shown, &hash);
    hs2.set_down(true);
    assert!(!hears().await, "nobody answers");
    hs2.set_down(false);
    let entry = dir.store.entry(HS2, &listed.id).await.expect("entry");
    assert_eq!(entry.and_then(|entry| entry.heard_ts), None);

    assert!(hears().await);
    let entry = dir.store.entry(HS2, &listed.id).await.expect("entry");
    let entry = entry.expect("still there");
    assert_eq!(entry.heard_ts, Some(dir.clock.now_ms()));
    // The pull was for the question alone.
    assert_eq!(entry.status.as_str(), "removed");
    assert_eq!(entry.next_fetch_ts, None);
    hs2.unlist(&listed.id);
    assert!(!hears().await, "its owner does not list it any more");
    dir.finish().await;
}

#[tokio::test]
async fn refused_servers_keywords_and_categories() {
    let (hs1, _hs2, dir, listed) = setup().await;
    let other = space(HS1, 2);
    hs1.list(
        &other,
        card(&other, "摄影角", "周末扫街", "photography", &["摄影"], 5),
    );
    assert_eq!(dir.submit(HS1, &other.id).await.0, 202);

    // Refusing hs2 takes its community out at once; hs1's stays.
    let (status, list) = dir
        .admin(
            "PUT",
            "/admin/v1/rejected_servers",
            Some(json!({"v": 1, "items": [HS2]})),
        )
        .await;
    assert_eq!((status, &list["items"]), (200, &json!([HS2])));
    assert_eq!(
        dir.status(HS2, &listed.id).await.as_deref(),
        Some("rejected_server")
    );
    assert!(dir.search(&[("q", "夜跑")]).await.is_empty());
    assert_eq!(dir.search(&[("q", "摄影")]).await, vec![other.id.clone()]);
    let read = dir.admin("GET", "/admin/v1/rejected_servers", None).await;
    assert_eq!(read, (200, list));
    // Taken off the list, it is pulled again.
    let (status, _) = dir
        .admin(
            "PUT",
            "/admin/v1/rejected_servers",
            Some(json!({"v": 1, "items": []})),
        )
        .await;
    assert_eq!(status, 200);
    dir.advance(1).await;
    assert_eq!(dir.search(&[("q", "夜跑")]).await, vec![listed.id.clone()]);
    for bad in [
        json!({"v": 1, "items": ["not a server"]}),
        json!({"v": 1, "items": ["Spam.example"]}),
        json!({"v": 1, "items": ["spam.example:8448"]}),
        json!({"v": 1, "items": ["spam.example", "*."]}),
        json!({"v": 1, "items": [1]}),
        json!({"v": 1, "items": HS2}),
        json!({"v": 1}),
        json!({"v": 1, "items": [], "revision": 1}),
    ] {
        let (status, _) = dir
            .admin("PUT", "/admin/v1/rejected_servers", Some(bad.clone()))
            .await;
        assert_eq!(status, 400, "{bad}");
    }

    // Keywords: listed communities that match move to review.
    let (_, list) = dir.admin("GET", "/admin/v1/keywords", None).await;
    assert_eq!(list["items"], json!([]));
    for bad in [
        json!({"v": 1, "items": [""]}),
        json!({"v": 1, "items": ["长".repeat(256)]}),
        json!({"v": 1, "items": ["扫\0街"]}),
        json!({"v": 1, "items": ["扫街"], "revision": null}),
    ] {
        let (status, _) = dir
            .admin("PUT", "/admin/v1/keywords", Some(bad.clone()))
            .await;
        assert_eq!(status, 400, "{bad}");
    }
    // Long lists fit (the admin API takes bodies up to 1 MiB).
    let many: Vec<String> = (0..3000).map(|i| format!("关键词{i}")).collect();
    let (status, list) = dir
        .admin(
            "PUT",
            "/admin/v1/keywords",
            Some(json!({"v": 1, "items": many})),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(list["items"].as_array().map(Vec::len), Some(3000));
    // Longer ones do not.
    let huge: Vec<String> = (0..5000).map(|i| format!("{i:0>250}")).collect();
    let (status, got) = dir
        .admin(
            "PUT",
            "/admin/v1/keywords",
            Some(json!({"v": 1, "items": huge})),
        )
        .await;
    assert_eq!(
        (status, got["errcode"].as_str()),
        (413, Some("M_TOO_LARGE"))
    );
    let (status, list) = dir
        .admin(
            "PUT",
            "/admin/v1/keywords",
            Some(json!({"v": 1, "items": ["扫街"]})),
        )
        .await;
    assert_eq!((status, list["items"].clone()), (200, json!(["扫街"])));
    assert_eq!(dir.status(HS1, &other.id).await.as_deref(), Some("review"));

    // Categories: replaced, the version goes up, the public list follows. The
    // backend reads them through the admin API, which is not cached.
    let (_, before, _) = dir.get("/v1/categories").await;
    let token = format!("Bearer {}", assertion(ADMIN_SESSION, dir.clock.now_ms()));
    let (status, read, headers) = dir
        .request(
            "GET",
            "/admin/v1/categories",
            &[("authorization", &token)],
            None,
        )
        .await;
    assert_eq!((status, &read), (200, &before));
    assert!(headers.get("cache-control").is_none());
    let categories = json!([
        {"key": "games", "names": {"zh-Hans": "游戏", "en": "Games"}},
        {"key": "boardgames", "names": {"zh-Hans": "桌游", "en": "Board games", "ja": "ボードゲーム"}},
    ]);
    let (status, set) = dir
        .admin(
            "PUT",
            "/admin/v1/categories",
            Some(json!({"v": 1, "version": before["version"], "categories": categories})),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(
        set["version"],
        json!(before["version"].as_i64().expect("version") + 1)
    );
    assert_eq!(set["categories"], categories);
    let (_, after, _) = dir.get("/v1/categories").await;
    assert_eq!(after["categories"], categories);
    assert_eq!(after["version"], set["version"]);
    assert_eq!(
        dir.admin("GET", "/admin/v1/categories", None).await,
        (200, set.clone())
    );
    for (version, bad) in [
        (json!(1), json!([{"key": "x"}])),
        (
            json!(1),
            json!([{"key": "x", "names": {"zh-Hans": "游\0戏", "en": "Games"}}]),
        ),
        (json!("1"), categories),
    ] {
        let body = json!({"v": 1, "version": version, "categories": bad});
        let (status, got) = dir
            .admin("PUT", "/admin/v1/categories", Some(body.clone()))
            .await;
        assert_eq!(
            (status, got["errcode"].as_str()),
            (400, Some("M_INVALID_PARAM")),
            "{body}"
        );
    }

    assert_eq!(
        actions(&dir).await,
        vec![
            pair("rejected_server.add", HS2),
            pair("rejected_server.remove", HS2),
            pair("keywords.set", "3000"),
            pair("keywords.set", "1"),
            pair("categories.set", &set["version"].to_string()),
        ]
    );
    dir.finish().await;
}

/// An entry of the refused servers works as one of a server's own block list: on every
/// port, or for every name below a domain. Otherwise whoever was refused would be back
/// under another port or subdomain in a minute.
#[tokio::test]
async fn a_refused_server_does_not_come_back_under_another_name() {
    let hs2 = FakeHomeserver::start(HS2).await;
    let port = FakeHomeserver::start("hs2.usir.test:8448").await;
    let below = FakeHomeserver::start("a.hs2.usir.test").await;
    let other = FakeHomeserver::start("noths2.usir.test").await;
    let dir =
        TestDirectory::with_homeservers(&[&hs2, &port, &below, &other], &admin_config()).await;
    let mut spaces = Vec::new();
    for (seed, hs) in [&hs2, &port, &below, &other].into_iter().enumerate() {
        let s = space(&hs.server_name, 10 + seed as i64);
        hs.list(&s, card(&s, "夜跑团", "", "sports", &["跑步"], 4));
        assert_eq!(dir.submit(&hs.server_name, &s.id).await.0, 202);
        spaces.push(s);
    }
    let refuse = async |items: &[&str]| {
        let body = json!({"v": 1, "items": items});
        let (status, list) = dir
            .admin("PUT", "/admin/v1/rejected_servers", Some(body))
            .await;
        assert_eq!(status, 200);
        list["items"].clone()
    };
    let statuses = async || {
        let mut found = Vec::new();
        for s in &spaces {
            found.push(dir.status(&s.server_name, &s.id).await.expect("entry"));
        }
        found
    };
    let (out, listed) = ("rejected_server", "listed");
    assert_eq!(statuses().await, [listed; 4]);
    for (items, expected) in [
        (["hs2.usir.test"], [out, out, listed, listed]),
        (["*.hs2.usir.test"], [listed, listed, out, listed]),
        (["*.usir.test"], [out, out, out, out]),
        (["usir.test"], [listed; 4]),
    ] {
        assert_eq!(refuse(&items).await, json!(items));
        dir.advance(1).await;
        assert_eq!(statuses().await, expected, "{items:?}");
        for (s, expected) in spaces.iter().zip(expected) {
            let (status, answer) = dir.submit(&s.server_name, &s.id).await;
            if expected == out {
                assert_eq!(
                    (status, answer["reason"].as_str()),
                    (403, Some("server_rejected"))
                );
            } else {
                assert_eq!(status, 202);
            }
        }
    }
    // An IPv6 address has many spellings and one entry.
    assert_eq!(
        refuse(&["[2001:db8:0:0::1]", "[2001:db8::1]"]).await,
        json!(["[2001:db8::1]"])
    );
    let (status, answer) = dir
        .submit("[2001:db8:0::1]:8448", &space("x.test", 1).id)
        .await;
    assert_eq!(
        (status, answer["reason"].as_str()),
        (403, Some("server_rejected"))
    );
    dir.finish().await;
}

/// What an operator removed stays removed when its server is refused and let in again.
#[tokio::test]
async fn a_removed_community_stays_removed_when_its_server_is_let_in_again() {
    let (_hs1, _hs2, dir, listed) = setup().await;
    let path = format!("/admin/v1/listings/{HS2}/{}", listed.id);
    let change = |listed: bool, note: &str| json!({"v": 1, "listed": listed, "note": note});
    let refuse = async |items: Value| {
        let body = json!({"v": 1, "items": items});
        dir.admin("PUT", "/admin/v1/rejected_servers", Some(body))
            .await
    };
    // While its server is refused, a community takes notes like any other.
    assert_eq!(refuse(json!([HS2])).await.0, 200);
    let (status, entry) = dir
        .admin("PATCH", &path, Some(change(true, "先记一笔")))
        .await;
    assert_eq!(status, 200);
    assert_eq!(
        (entry["status"].as_str(), entry["note"].as_str()),
        (Some("rejected_server"), Some("先记一笔"))
    );
    // Removed before or while the server is refused.
    for refused_first in [true, false] {
        if refused_first {
            assert_eq!(refuse(json!([HS2])).await.0, 200);
        }
        let removed = dir.admin("PATCH", &path, Some(change(false, "冒用"))).await;
        assert_eq!(removed.1["status"], json!("removed"));
        assert_eq!(refuse(json!([HS2])).await.0, 200);
        let (status, answer) = dir.submit(HS2, &listed.id).await;
        assert_eq!(
            (status, answer["reason"].as_str()),
            (403, Some("server_rejected"))
        );
        assert_eq!(refuse(json!([])).await.0, 200);
        dir.advance(1).await;
        let (status, answer) = dir.submit(HS2, &listed.id).await;
        assert_eq!((status, answer["reason"].as_str()), (403, Some("removed")));
        assert!(dir.search(&[("q", "夜跑")]).await.is_empty());
        let restored = dir.admin("PATCH", &path, Some(change(true, "恢复"))).await;
        assert_eq!(restored.0, 200);
        dir.advance(1).await;
        assert_eq!(dir.search(&[("q", "夜跑")]).await, vec![listed.id.clone()]);
    }
    // Restored while its server is refused, it comes back with the server.
    assert_eq!(
        dir.admin("PATCH", &path, Some(change(false, "冒用")))
            .await
            .0,
        200
    );
    assert_eq!(refuse(json!([HS2])).await.0, 200);
    let restored = dir.admin("PATCH", &path, Some(change(true, "恢复"))).await;
    assert_eq!(restored.1["status"], json!("rejected_server"));
    dir.advance(1).await;
    assert!(dir.search(&[("q", "夜跑")]).await.is_empty());
    assert_eq!(refuse(json!([])).await.0, 200);
    dir.advance(1).await;
    assert_eq!(dir.search(&[("q", "夜跑")]).await, vec![listed.id.clone()]);
    dir.finish().await;
}

/// An operator who hears of a community has its name, its server or its ID.
#[tokio::test]
async fn a_community_is_found_by_its_name_its_server_and_its_id() {
    let (hs1, hs2, dir, runners) = setup().await;
    let photos = space(HS1, 2);
    let c = card(
        &photos,
        "Street_Photos 100%",
        "",
        "photography",
        &["摄影"],
        5,
    );
    hs1.list(&photos, c);
    let removed = space(HS2, 3);
    let c = card(&removed, "夜跑俱乐部", "", "sports", &["跑步"], 9);
    hs2.list(&removed, c);
    for (server, s) in [(HS1, &photos), (HS2, &removed)] {
        assert_eq!(dir.submit(server, &s.id).await.0, 202);
    }
    let path = format!("/admin/v1/listings/{HS2}/{}", removed.id);
    let body = json!({"v": 1, "listed": false});
    assert_eq!(dir.admin("PATCH", &path, Some(body)).await.0, 200);

    let find = async |params: &[(&str, &str)]| {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(params)
            .finish();
        let (status, page) = dir
            .admin("GET", &format!("/admin/v1/listings?{query}"), None)
            .await;
        assert_eq!(status, 200, "{params:?}");
        let mut found: Vec<String> = page["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|e| e["space_id"].as_str().expect("space_id").to_owned())
            .collect();
        found.sort();
        found
    };
    let ids = |spaces: &[&Space]| {
        let mut ids: Vec<String> = spaces.iter().map(|s| s.id.clone()).collect();
        ids.sort();
        ids
    };
    // Whatever became of it, though the public search has only what is listed.
    assert_eq!(find(&[("find", "夜跑")]).await, ids(&[&runners, &removed]));
    assert_eq!(dir.search(&[("q", "夜跑")]).await, ids(&[&runners]));
    assert_eq!(
        find(&[("find", "夜跑"), ("status", "removed")]).await,
        ids(&[&removed])
    );
    assert_eq!(find(&[("find", HS2)]).await, ids(&[&runners, &removed]));
    assert_eq!(find(&[("find", "HS1.USIR.TEST")]).await, ids(&[&photos]));
    assert_eq!(find(&[("find", &photos.id)]).await, ids(&[&photos]));
    // Part of a name in upper or lower case; of a server or an ID, only all of it.
    assert_eq!(find(&[("find", "street_photos")]).await, ids(&[&photos]));
    assert_eq!(find(&[("find", "usir.test")]).await, ids(&[]));
    assert_eq!(find(&[("find", &photos.id[..20])]).await, ids(&[]));
    // Nothing in it stands for something else.
    assert_eq!(find(&[("find", "100%")]).await, ids(&[&photos]));
    for wild in ["%", "s%t", "stree__photos", "\\", "' OR 1=1"] {
        let expected = if wild == "%" {
            ids(&[&photos])
        } else {
            ids(&[])
        };
        assert_eq!(find(&[("find", wild)]).await, expected, "{wild}");
    }
    // Empty like the empty status: all of them.
    let all = ids(&[&runners, &photos, &removed]);
    assert_eq!(find(&[("find", ""), ("status", "")]).await, all);

    for bad in ["find=%00".to_owned(), format!("find={}", "x".repeat(256))] {
        let (status, got) = dir
            .admin("GET", &format!("/admin/v1/listings?{bad}"), None)
            .await;
        assert_eq!(
            (status, got["errcode"].as_str()),
            (400, Some("M_INVALID_PARAM")),
            "{bad}"
        );
    }
    dir.finish().await;
}

/// The backend session of another operator, with both of the characters that base64url has
/// besides letters and digits.
const OTHER_SESSION: &str = "T3RoZXIt_2Vzc2lvbi1f-A";

/// What a session did, and what was done to a community and to a report before.
#[tokio::test]
async fn the_log_tells_what_a_session_did_and_what_was_done_to_something() {
    let (hs1, _hs2, dir, listed) = setup().await;
    let copy = handed_over(&report_id(1), HS1, &listed, BOB);
    hs1.offer(&report_id(1), &token(1), Answer::Json(copy));
    assert_eq!(dir.announce(HS1, &report_id(1), &token(1)).await.0, 202);
    dir.pick_up().await;
    let (_, page) = dir.admin("GET", "/admin/v1/reports", None).await;
    let report = page["items"][0]["id"].as_str().expect("id").to_owned();
    let community = format!("{HS2} {}", listed.id);
    let listing = format!("/admin/v1/listings/{HS2}/{}", listed.id);
    let resolve = format!("/admin/v1/reports/{report}");

    let mut expected = Vec::new();
    for (session, method, path, body, action, target) in [
        (
            ADMIN_SESSION,
            "PATCH",
            listing.as_str(),
            json!({"v": 1, "listed": false, "note": "冒用"}),
            "listing.remove",
            community.as_str(),
        ),
        (
            ADMIN_SESSION,
            "PUT",
            resolve.as_str(),
            json!({"v": 1, "state": "resolved"}),
            "report.resolve",
            report.as_str(),
        ),
        (
            OTHER_SESSION,
            "PATCH",
            listing.as_str(),
            json!({"v": 1, "listed": true}),
            "listing.restore",
            community.as_str(),
        ),
        (
            OTHER_SESSION,
            "PUT",
            "/admin/v1/rejected_servers",
            json!({"v": 1, "items": ["*.spam.example"]}),
            "rejected_server.add",
            "*.spam.example",
        ),
    ] {
        dir.clock.advance(1000);
        let now = dir.clock.now_ms();
        let auth = format!("Bearer {}", assertion(session, now));
        let headers = [("authorization", auth.as_str())];
        let (status, _, _) = dir.request(method, path, &headers, Some(body)).await;
        assert_eq!(status, 200, "{path}");
        expected.insert(
            0,
            json!({"ts": now, "session_id": session, "action": action, "target": target}),
        );
    }
    let read = async |query: &str| {
        let (status, mut page) = dir
            .admin("GET", &format!("/admin/v1/actions{query}"), None)
            .await;
        assert_eq!(status, 200, "{query}");
        assert!(page.get("next_cursor").is_none());
        for item in page["items"].as_array_mut().expect("items") {
            let id = item.as_object_mut().expect("object").remove("action_id");
            assert!(id.is_some_and(|id| id.as_str().is_some_and(|id| !id.is_empty())));
        }
        page["items"].take()
    };
    // Newest first, with neither the note nor the name of an account.
    assert_eq!(read("").await, json!(expected));
    assert_eq!(
        read(&format!("?session_id={ADMIN_SESSION}")).await,
        json!(expected[2..])
    );
    assert_eq!(
        read(&format!("?target={HS2}%20{}", listed.id)).await,
        json!([expected[1], expected[3]])
    );
    assert_eq!(
        read(&format!("?target={report}&session_id={ADMIN_SESSION}")).await,
        json!([expected[2]])
    );
    // All of the target, and nothing else like it.
    for none in [
        format!("?target={HS2}"),
        format!("?target={report}&session_id={OTHER_SESSION}"),
        "?target=%25".to_owned(),
        "?session_id=AAAAAAAAAAAAAAAAAAAAAA".to_owned(),
    ] {
        assert_eq!(read(&none).await, json!([]), "{none}");
    }
    for bad in [
        "session_id=".to_owned(),
        "session_id=%25".to_owned(),
        "target=%00".to_owned(),
        format!("target={}", "x".repeat(601)),
        "cursor=1".to_owned(),
    ] {
        let (status, got) = dir
            .admin("GET", &format!("/admin/v1/actions?{bad}"), None)
            .await;
        assert_eq!(
            (status, got["errcode"].as_str()),
            (400, Some("M_INVALID_PARAM")),
            "{bad}"
        );
    }
    dir.finish().await;
}

/// Its pages neither repeat nor leave out an action, while others go on working.
#[tokio::test]
async fn pages_of_the_log_stay_where_they_are() {
    let dir = TestDirectory::with_homeservers(&[], &admin_config()).await;
    let set = async |count: usize| {
        let words: Vec<String> = (0..count).map(|i| format!("w{i}")).collect();
        let by = Operator {
            now: dir.clock.now_ms(),
            ..by_operator()
        };
        dir.store.set_keywords(&words, by).await.expect("keywords");
    };
    for count in 1..=101 {
        set(count).await;
    }
    let mut seen = Vec::new();
    let mut cursor = String::new();
    for size in [50, 50, 1] {
        let (status, page) = dir
            .admin("GET", &format!("/admin/v1/actions{cursor}"), None)
            .await;
        assert_eq!(status, 200);
        let items = page["items"].as_array().expect("items");
        assert_eq!(items.len(), size);
        seen.extend(items.iter().map(|a| a["target"].clone()));
        cursor = match page["next_cursor"].as_str() {
            Some(next) => format!("?cursor={next}"),
            None => String::new(),
        };
        assert_eq!(cursor.is_empty(), size == 1);
        // All at the same time, by the clock.
        set(500).await;
    }
    let expected: Vec<Value> = (1..=101)
        .rev()
        .map(|count: usize| json!(count.to_string()))
        .collect();
    assert_eq!(seen, expected);
    dir.finish().await;
}

/// No change without its record: the directory's log is how the project finds out what
/// a session did.
#[tokio::test]
async fn a_change_that_cannot_be_recorded_is_not_made() {
    let (hs1, _hs2, dir, listed) = setup().await;
    let copy = handed_over(&report_id(1), HS1, &listed, BOB);
    hs1.offer(&report_id(1), &token(1), Answer::Json(copy));
    assert_eq!(dir.announce(HS1, &report_id(1), &token(1)).await.0, 202);
    dir.pick_up().await;
    let (_, page) = dir.admin("GET", "/admin/v1/reports", None).await;
    let report = page["items"][0]["id"].as_str().expect("id").to_owned();
    let lists = [
        "/admin/v1/listings",
        "/admin/v1/rejected_servers",
        "/admin/v1/keywords",
        "/admin/v1/categories",
        "/admin/v1/reports",
    ];
    let state = async || {
        let mut all = Vec::new();
        for path in lists {
            all.push(dir.admin("GET", path, None).await);
        }
        all
    };
    let before = state().await;

    sqlx::raw_sql("ALTER TABLE admin_actions ADD CONSTRAINT full_disk CHECK (false) NOT VALID")
        .execute(dir.store.pool())
        .await
        .expect("constraint");
    let categories = json!([{"key": "games", "names": {"zh-Hans": "游戏", "en": "Games"}}]);
    let changes = [
        (
            "PATCH",
            format!("/admin/v1/listings/{HS2}/{}", listed.id),
            json!({"v": 1, "listed": false}),
        ),
        (
            "PUT",
            "/admin/v1/rejected_servers".into(),
            json!({"v": 1, "items": [HS2]}),
        ),
        (
            "PUT",
            "/admin/v1/keywords".into(),
            json!({"v": 1, "items": ["夜跑"]}),
        ),
        (
            "PUT",
            "/admin/v1/categories".into(),
            json!({"v": 1, "version": 1, "categories": categories}),
        ),
        (
            "PUT",
            format!("/admin/v1/reports/{report}"),
            json!({"v": 1, "state": "resolved"}),
        ),
    ];
    for (method, path, body) in &changes {
        let (status, got) = dir.admin(method, path, Some(body.clone())).await;
        assert_eq!(
            (status, got["errcode"].as_str()),
            (503, Some("USIR_DIRECTORY_UNAVAILABLE")),
            "{path}"
        );
    }
    assert_eq!(state().await, before);
    assert_eq!(dir.search(&[("q", "夜跑")]).await, vec![listed.id.clone()]);

    sqlx::raw_sql("ALTER TABLE admin_actions DROP CONSTRAINT full_disk")
        .execute(dir.store.pool())
        .await
        .expect("constraint");
    for (method, path, body) in &changes {
        let (status, _) = dir.admin(method, path, Some(body.clone())).await;
        assert_eq!(status, 200, "{path}");
    }
    assert_eq!(actions(&dir).await.len(), changes.len());
    dir.finish().await;
}

/// Reports can have megabytes. A page of the queue ends before it gets too large to
/// open, and the next one goes on from there.
#[tokio::test]
async fn a_page_of_large_reports_has_fewer_of_them() {
    let (hs1, _hs2, dir, listed) = setup().await;
    // 900 KB each, but the third with 3.6 MB.
    for seed in 1..=6 {
        let mut copy = handed_over(&report_id(seed), HS1, &listed, BOB);
        let long = json!({"msgtype": "m.text", "body": "x".repeat(180_000)});
        let mut entry = copy["report"]["evidence"][0].clone();
        entry["content"] = long;
        let entries = if seed == 3 { 20 } else { 5 };
        copy["report"]["evidence"] = json!(vec![entry; entries]);
        hs1.offer(&report_id(seed), &token(seed), Answer::Json(copy));
        assert_eq!(
            dir.announce(HS1, &report_id(seed), &token(seed)).await.0,
            202
        );
        dir.pick_up().await;
        dir.clock.advance(1000);
    }
    let mut seen = Vec::new();
    let mut path = "/admin/v1/reports?state=open".to_owned();
    loop {
        let (status, page) = dir.admin("GET", &path, None).await;
        assert_eq!(status, 200);
        let items = page["items"].as_array().expect("items");
        let of_page: Vec<String> = items
            .iter()
            .map(|r| r["report"]["report_id"].as_str().expect("id").to_owned())
            .collect();
        seen.push(of_page);
        let Some(cursor) = page["next_cursor"].as_str() else {
            break;
        };
        path = format!("/admin/v1/reports?state=open&cursor={cursor}");
    }
    let page = |seeds: &[u8]| seeds.iter().map(|s| report_id(*s)).collect::<Vec<_>>();
    assert_eq!(seen, [page(&[6, 5]), page(&[4]), page(&[3]), page(&[2, 1])]);
    dir.finish().await;
}

#[tokio::test]
async fn operators_work_through_the_report_queue() {
    let (hs1, _hs2, dir, listed) = setup().await;
    for seed in 1..=3 {
        let copy = handed_over(&report_id(seed), HS1, &listed, BOB);
        hs1.offer(&report_id(seed), &token(seed), Answer::Json(copy));
        assert_eq!(
            dir.announce(HS1, &report_id(seed), &token(seed)).await.0,
            202
        );
        dir.clock.advance(1000);
    }
    let taken = dir.pick_up().await;
    assert_eq!(
        taken.iter().filter(|t| matches!(t, Taken::Kept(_))).count(),
        3
    );

    let (status, page) = dir.admin("GET", "/admin/v1/reports", None).await;
    assert_eq!(status, 200);
    let items = page["items"].as_array().expect("items");
    assert_eq!(items.len(), 3);
    assert!(page.get("next_cursor").is_none());
    let first = &items[0];
    assert_eq!(first["from_server"], json!(HS1));
    assert_eq!(first["state"], json!("open"));
    assert_eq!(first["report"]["comment"], json!("群主在频道里骂人"));
    assert_eq!(first["listing"]["space_id"], json!(listed.id));
    assert_eq!(first["listing"]["status"], json!("listed"));
    assert!(!first["report"].to_string().contains("message_key"));
    let id = first["id"].as_str().expect("id").to_owned();

    // One by its ID, as in the list.
    let path = format!("/admin/v1/reports/{id}");
    assert_eq!(dir.admin("GET", &path, None).await, (200, first.clone()));
    for unknown in ["dr_AAAAAAAAAAAAAAAAAAAAAA", "r_whatever"] {
        let (status, got) = dir
            .admin("GET", &format!("/admin/v1/reports/{unknown}"), None)
            .await;
        assert_eq!(
            (status, got["errcode"].as_str()),
            (404, Some("M_NOT_FOUND")),
            "{unknown}"
        );
    }

    // Resolved with a note, reopened, resolved again.
    let (status, report) = dir
        .admin(
            "PUT",
            &path,
            Some(json!({"v": 1, "state": "resolved", "note": "已下架"})),
        )
        .await;
    assert_eq!(
        (status, report["state"].as_str(), report["note"].as_str()),
        (200, Some("resolved"), Some("已下架"))
    );
    let (_, open) = dir.admin("GET", "/admin/v1/reports?state=open", None).await;
    assert_eq!(open["items"].as_array().map(Vec::len), Some(2));
    let (_, resolved) = dir
        .admin("GET", "/admin/v1/reports?state=resolved", None)
        .await;
    assert_eq!(resolved["items"][0]["id"], json!(id));
    let (_, report) = dir
        .admin("PUT", &path, Some(json!({"v": 1, "state": "open"})))
        .await;
    assert_eq!(
        (report["state"].as_str(), report["note"].as_str()),
        (Some("open"), Some("已下架"))
    );
    let (_, _) = dir
        .admin("PUT", &path, Some(json!({"v": 1, "state": "resolved"})))
        .await;
    let (_, _) = dir
        .admin(
            "PUT",
            &path,
            Some(json!({"v": 1, "state": "resolved", "note": "再看一遍"})),
        )
        .await;

    // Unknown reports and malformed requests.
    let (status, got) = dir
        .admin(
            "PUT",
            "/admin/v1/reports/dr_AAAAAAAAAAAAAAAAAAAAAA",
            Some(json!({"v": 1, "state": "resolved"})),
        )
        .await;
    assert_eq!(
        (status, got["errcode"].as_str()),
        (404, Some("M_NOT_FOUND"))
    );
    let (status, _) = dir
        .admin(
            "PUT",
            "/admin/v1/reports/r_whatever",
            Some(json!({"v": 1, "state": "resolved"})),
        )
        .await;
    assert_eq!(status, 404);
    for bad in [
        json!({"v": 1}),
        json!({"v": 1, "state": "closed"}),
        json!({"state": "open"}),
        json!({"v": 1, "state": "open", "revision": {}}),
    ] {
        let (status, _) = dir.admin("PUT", &path, Some(bad.clone())).await;
        assert_eq!(status, 400, "{bad}");
    }
    let (status, _) = dir
        .admin("GET", "/admin/v1/reports?state=closed", None)
        .await;
    assert_eq!(status, 400);

    // One resolved and reopened is open again.
    let second = items[1]["id"].as_str().expect("id").to_owned();
    let path2 = format!("/admin/v1/reports/{second}");
    for state in ["resolved", "open"] {
        let change = json!({"v": 1, "state": state});
        assert_eq!(dir.admin("PUT", &path2, Some(change)).await.0, 200);
    }

    // Resolved reports leave the queue after resolved_keep_days (90 by default).
    dir.clock.advance(89 * DAY_MS);
    assert_eq!(
        purge_resolved_once(&dir.store, dir.clock.now_ms(), 90)
            .await
            .expect("purge"),
        0
    );
    dir.clock.advance(2 * DAY_MS);
    assert_eq!(
        purge_resolved_once(&dir.store, dir.clock.now_ms(), 90)
            .await
            .expect("purge"),
        1
    );
    let (_, page) = dir.admin("GET", "/admin/v1/reports", None).await;
    let left: Vec<&str> = page["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    assert_eq!(left.len(), 2, "open ones stay");
    assert!(left.contains(&second.as_str()), "the reopened one stays");
    assert_eq!(dir.admin("GET", &path, None).await.0, 404);

    assert_eq!(
        actions(&dir).await,
        vec![
            pair("report.resolve", &id),
            pair("report.reopen", &id),
            pair("report.resolve", &id),
            pair("report.note", &id),
            pair("report.resolve", &second),
            pair("report.reopen", &second),
        ]
    );
    dir.finish().await;
}

/// Those about harm to minors are found and counted by themselves: they come first.
#[tokio::test]
async fn the_queue_of_one_reason() {
    let (hs1, _hs2, dir, listed) = setup().await;
    let reasons = ["minors", "spam", "a_word_of_tomorrow", "minors"];
    let mut taken_ts = Vec::new();
    for (seed, reason) in (1..).zip(reasons) {
        dir.clock.advance(1000);
        let mut copy = handed_over(&report_id(seed), HS1, &listed, BOB);
        copy["report"]["reason"] = json!(reason);
        hs1.offer(&report_id(seed), &token(seed), Answer::Json(copy));
        dir.announce(HS1, &report_id(seed), &token(seed)).await;
        dir.pick_up().await;
        taken_ts.push(dir.clock.now_ms());
    }
    let listed = async |query: &str| -> Vec<String> {
        let path = format!("/admin/v1/reports?{query}");
        let (status, page) = dir.admin("GET", &path, None).await;
        assert_eq!(status, 200, "{query}");
        let items = page["items"].as_array().expect("items");
        let id = |r: &Value| r["report"]["report_id"].as_str().expect("id").to_owned();
        items.iter().map(id).collect()
    };
    let ids = |seeds: &[u8]| seeds.iter().map(|s| report_id(*s)).collect::<Vec<_>>();
    assert_eq!(listed("reason=minors").await, ids(&[4, 1]));
    assert_eq!(listed("reason=a_word_of_tomorrow").await, ids(&[3]));
    assert_eq!(listed("reason=hate").await, ids(&[]));
    assert_eq!(listed("reason=").await, ids(&[4, 3, 2, 1]));
    for bad in ["Minors", "minors%20", &"x".repeat(33)] {
        let path = format!("/admin/v1/reports?reason={bad}");
        let (status, got) = dir.admin("GET", &path, None).await;
        assert_eq!(
            (status, got["errcode"].as_str()),
            (400, Some("M_INVALID_PARAM")),
            "{bad}"
        );
    }

    let (_, waiting) = dir.admin("GET", "/admin/v1/waiting", None).await;
    assert_eq!(
        (&waiting["reports"], &waiting["reports_minors"]),
        (
            &json!({"count": 4, "newest_ts": taken_ts[3]}),
            &json!({"count": 2, "newest_ts": taken_ts[3]})
        )
    );
    let (_, page) = dir
        .admin("GET", "/admin/v1/reports?reason=minors", None)
        .await;
    for (at, left) in [(0, Some(taken_ts[0])), (1, None)] {
        let id = page["items"][at]["id"].as_str().expect("id");
        let resolved = json!({"v": 1, "state": "resolved"});
        dir.admin("PUT", &format!("/admin/v1/reports/{id}"), Some(resolved))
            .await;
        let (_, waiting) = dir.admin("GET", "/admin/v1/waiting", None).await;
        assert_eq!(waiting["reports_minors"]["newest_ts"].as_i64(), left);
    }
    assert_eq!(listed("reason=minors&state=open").await, ids(&[]));
    assert_eq!(listed("reason=minors&state=resolved").await, ids(&[4, 1]));
    dir.finish().await;
}

#[tokio::test]
async fn what_waits_for_an_operator_is_counted() {
    let (hs1, _hs2, dir, listed) = setup().await;
    let waiting = async || {
        let (status, got) = dir.admin("GET", "/admin/v1/waiting", None).await;
        assert_eq!((status, got["v"].as_i64()), (200, Some(1)));
        assert_eq!(got["reports_minors"], json!({"count": 0}));
        (got["review"].clone(), got["reports"].clone())
    };
    let nothing = json!({"count": 0});
    assert_eq!(waiting().await, (nothing.clone(), nothing.clone()));

    // A listed community that a new keyword holds back.
    dir.clock.advance(1000);
    let held_ts = dir.clock.now_ms();
    let keyword = json!({"v": 1, "items": ["跑步"]});
    dir.admin("PUT", "/admin/v1/keywords", Some(keyword)).await;
    let held = json!({"count": 1, "newest_ts": held_ts});
    assert_eq!(waiting().await, (held.clone(), nothing.clone()));

    // Two reports, the second a minute after the first; then they are resolved, that one first.
    let mut taken_ts = Vec::new();
    for seed in 1..=2 {
        dir.clock.advance(60_000);
        let copy = handed_over(&report_id(seed), HS1, &listed, BOB);
        hs1.offer(&report_id(seed), &token(seed), Answer::Json(copy));
        dir.announce(HS1, &report_id(seed), &token(seed)).await;
        dir.pick_up().await;
        taken_ts.push(dir.clock.now_ms());
    }
    let (_, page) = dir.admin("GET", "/admin/v1/reports", None).await;
    for (left, newest) in [(2, Some(taken_ts[1])), (1, Some(taken_ts[0])), (0, None)] {
        let (review, reports) = waiting().await;
        assert_eq!(review, held);
        assert_eq!(
            (reports["count"].as_i64(), reports["newest_ts"].as_i64()),
            (Some(left), newest)
        );
        if left > 0 {
            let at = usize::try_from(2 - left).expect("index");
            let id = page["items"][at]["id"].as_str().expect("id");
            let path = format!("/admin/v1/reports/{id}");
            let resolved = json!({"v": 1, "state": "resolved"});
            assert_eq!(dir.admin("PUT", &path, Some(resolved)).await.0, 200);
        }
    }

    // Approved, it no longer waits.
    let path = format!("/admin/v1/listings/{HS2}/{}", listed.id);
    let approved = json!({"v": 1, "listed": true});
    assert_eq!(dir.admin("PATCH", &path, Some(approved)).await.0, 200);
    assert_eq!(waiting().await, (nothing.clone(), nothing));
    dir.finish().await;
}

#[tokio::test]
async fn lists_come_in_pages() {
    let hs1 = FakeHomeserver::start(HS1).await;
    let dir = TestDirectory::with_homeservers(&[&hs1], &admin_config()).await;
    for seed in 0..55 {
        let s = space(HS1, 100 + seed);
        hs1.list(
            &s,
            card(&s, &format!("社群{seed}"), "简介", "games", &["桌游"], 3),
        );
        assert_eq!(dir.submit(HS1, &s.id).await.0, 202);
        dir.clock.advance(1);
    }
    let (status, first) = dir
        .admin("GET", "/admin/v1/listings?status=listed,pending", None)
        .await;
    assert_eq!(status, 200);
    assert_eq!(first["items"].as_array().map(Vec::len), Some(50));
    let cursor = first["next_cursor"].as_str().expect("more").to_owned();
    let (_, second) = dir
        .admin(
            "GET",
            &format!("/admin/v1/listings?status=listed&cursor={cursor}"),
            None,
        )
        .await;
    assert_eq!(second["items"].as_array().map(Vec::len), Some(5));
    assert!(second.get("next_cursor").is_none());
    let mut seen: Vec<Value> = first["items"].as_array().expect("items").clone();
    seen.extend(second["items"].as_array().expect("items").iter().cloned());
    seen.sort_by_key(|e| e["space_id"].as_str().map(str::to_owned));
    seen.dedup();
    assert_eq!(seen.len(), 55);

    // So does the queue, once a keyword holds all of them.
    let keywords = json!({"v": 1, "items": ["桌游"]});
    let (status, _) = dir.admin("PUT", "/admin/v1/keywords", Some(keywords)).await;
    assert_eq!(status, 200);
    let (_, first) = dir.admin("GET", "/admin/v1/review_queue", None).await;
    assert_eq!(first["items"].as_array().map(Vec::len), Some(50));
    let cursor = first["next_cursor"].as_str().expect("more").to_owned();
    let (_, second) = dir
        .admin(
            "GET",
            &format!("/admin/v1/review_queue?cursor={cursor}"),
            None,
        )
        .await;
    assert_eq!(second["items"].as_array().map(Vec::len), Some(5));
    assert!(second.get("next_cursor").is_none());
    for bad in [
        "/admin/v1/listings?status=bogus",
        "/admin/v1/listings?cursor=nope",
        "/admin/v1/review_queue?cursor=nope",
    ] {
        let (status, _) = dir.admin("GET", bad, None).await;
        assert_eq!(status, 400, "{bad}");
    }
    dir.finish().await;
}

#[tokio::test]
async fn paths_and_queries_that_cannot_be_read_get_a_matrix_error() {
    let (_hs1, _hs2, dir, listed) = setup().await;
    let open = json!({"v": 1, "state": "open"});
    let down = json!({"v": 1, "listed": false});
    for (method, path, body) in [
        ("GET", "/admin/v1/listings?cursor=a&cursor=b".into(), None),
        (
            "GET",
            "/admin/v1/reports?state=open&state=open".into(),
            None,
        ),
        ("GET", "/admin/v1/review_queue?cursor=%FF".into(), None),
        ("GET", "/admin/v1/reports/%FF".into(), None),
        ("PUT", "/admin/v1/reports/%FF".into(), Some(open)),
        ("GET", "/admin/v1/actions?target=a&target=b".into(), None),
    ] {
        let path: String = path;
        let (status, answer) = dir.admin(method, &path, body).await;
        assert_eq!(status, 400, "{path}");
        assert_eq!(answer["errcode"], "M_INVALID_PARAM", "{path}");
        assert!(answer["error"].is_string(), "{path}");
    }
    // Of a community, what the contract says of a malformed server name or space ID.
    for (method, path, body) in [
        ("GET", format!("%ED%A0%BC/{}", listed.id), None),
        ("GET", format!("{HS1}/%ED%A0%BC"), None),
        ("PATCH", format!("%ED%A0%BC/{}", listed.id), Some(down)),
    ] {
        let path = format!("/admin/v1/listings/{path}");
        let (status, answer) = dir.admin(method, &path, body).await;
        assert_eq!(status, 404, "{path}");
        assert_eq!(answer["errcode"], "USIR_DIRECTORY_NOT_LISTED", "{path}");
        assert!(answer["error"].is_string(), "{path}");
    }
    dir.finish().await;
}
