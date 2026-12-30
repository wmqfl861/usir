// SPDX-License-Identifier: AGPL-3.0-only

//! What a server says about communities, its directory and other servers.

use usir_types::media::{InCommunity, MediaClaim, MediaDeclaration, MediaUse};
use usir_types::server_api::standing::MAX_OPERATOR_MESSAGE;
use usir_types::server_api::{
    CommunityPreview, DirectoryQuery, ListingRefusal, ListingState, ListingStatus, NewCommunity, Reachability, Removal,
    Usage,
};
use usir_types::{CommunityRef, EventId, JoinMode, MediaUri, ReportReason, RoomId};

use super::*;

fn community(server_name: &str, space_id: &str) -> CommunityRef {
    CommunityRef {
        server_name: server_name.to_owned(),
        space_id: RoomId::new(space_id),
    }
}

fn book_club() -> CommunityRef {
    community("example.org", "!books:example.org")
}

/// A server that answers everything with `body`, to somebody who is logged
/// in.
async fn answering(body: Value) -> (TestServer, Arc<dyn ServerApi>) {
    let server = TestServer::always(reply(200, body)).await;
    let api = server.api(Some("s3cret"));
    (server, api)
}

/// Every path here is below that of the app's interfaces.
fn paths(server: &TestServer) -> Vec<String> {
    let lines = server.lines().into_iter();
    lines.map(|line| line.replace("/_usir/client/v1/", "")).collect()
}

fn preview() -> Value {
    json!({
        "v": 1, "name": "Book club", "avatar": "mxc://example.org/abc", "member_count": 12,
        "max_members": 5000, "join_mode": "approval", "join_question": "Why?\nReally?",
    })
}

#[tokio::test]
async fn a_community_is_described_by_others() {
    let (_server, api) = answering(preview()).await;
    let expected = CommunityPreview {
        name: "Book club".to_owned(),
        avatar: Some("mxc://example.org/abc".to_owned()),
        member_count: 12,
        max_members: Some(5000),
        join_mode: JoinMode::Approval,
        join_question: Some("Why?\nReally?".to_owned()),
        dissolves: None,
    };
    assert_eq!(api.preview_community(&book_club()).await.unwrap(), expected);

    for (said, dissolves) in [
        (1_798_070_400_000, Timestamp::from_millis(1_798_070_400_000)),
        (i64::MAX, Timestamp::LAST_DATE),
    ] {
        let mut closing = preview();
        closing["dissolves_ts"] = json!(said);
        let (_server, api) = answering(closing).await;
        let shown = api.preview_community(&book_club()).await.unwrap();
        assert_eq!(shown.dissolves, Some(dissolves));
    }

    let mut odd = preview();
    odd["name"] = json!(format!("\u{1b}[1mBooks\n{}", "\u{4e66}".repeat(100)));
    odd["avatar"] = json!("https://example.org/tracking.png");
    odd["member_count"] = json!(u64::MAX);
    odd["max_members"] = Value::Null;
    odd["join_question"] = json!("?".repeat(501));
    let (_server, api) = answering(odd).await;
    let shown = api.preview_community(&book_club()).await.unwrap();
    assert!(shown.name.starts_with("[1mBooks\u{4e66}"), "{}", shown.name);
    assert_eq!((shown.name.chars().count(), shown.avatar), (64, None));
    assert_eq!((shown.member_count, shown.max_members), (u32::MAX, None));
    assert_eq!(shown.join_question.unwrap().len(), 500);

    // Only those who ask to join are asked something.
    for (mode, question) in [("open", "Why?"), ("invite", "Why?"), ("approval", " \n")] {
        let mut unasked = preview();
        unasked["join_mode"] = json!(mode);
        unasked["join_question"] = json!(question);
        let (_server, api) = answering(unasked).await;
        let shown = api.preview_community(&book_club()).await.unwrap();
        assert_eq!((shown.join_mode.as_str(), shown.join_question), (mode, None));
    }

    for (field, value) in [
        ("name", Value::Null),
        ("member_count", json!(-1)),
        ("join_mode", json!("lottery")),
    ] {
        let mut changed = preview();
        changed[field] = value;
        let (_server, api) = answering(changed).await;
        let refused = api.preview_community(&book_club()).await;
        assert_eq!(failure(refused), unwell(), "{field}");
    }
}

#[tokio::test]
async fn a_community_is_made_on_this_server() {
    let new = NewCommunity {
        name: "Book club".to_owned(),
        description: Some("One book\na week".to_owned()),
        avatar: Some("mxc://example.org/abc".to_owned()),
        join_mode: JoinMode::Approval,
        retention_days: Some(30),
    };
    let plain = NewCommunity {
        description: None,
        avatar: None,
        join_mode: JoinMode::Open,
        retention_days: None,
        ..new.clone()
    };
    let (server, api) = answering(json!({ "v": 1, "space_id": "!new", "server_name": "example.org" })).await;
    for new in [&new, &plain] {
        let created = api.create_community(new, "request").await.unwrap();
        assert_eq!(created, community("example.org", "!new"));
    }
    let bodies: Vec<_> = server.received().into_iter().map(|request| request.body).collect();
    let expected = [
        json!({
            "v": 1, "name": "Book club", "description": "One book\na week", "avatar": "mxc://example.org/abc",
            "join_mode": "approval", "retention_days": 30, "request_id": "request",
        }),
        json!({ "v": 1, "name": "Book club", "join_mode": "open", "request_id": "request" }),
    ];
    assert_eq!(bodies, expected);
    assert_eq!(paths(&server), ["POST communities", "POST communities"]);

    for (space_id, server_name) in [
        ("!new", "other.example.org"),
        ("!new", "../example.org"),
        ("#new:example.org", "example.org"),
        ("!", "example.org"),
        ("!n e w", "example.org"),
    ] {
        let (_server, api) = answering(json!({ "v": 1, "space_id": space_id, "server_name": server_name })).await;
        let refused = api.create_community(&new, "request").await;
        assert_eq!(failure(refused), unwell(), "{space_id} on {server_name}");
    }
}

/// What is in the names does not change what is asked.
#[tokio::test]
async fn names_stay_in_their_place() {
    let (server, api) = answering(json!({})).await;
    let odd = community("[::1]:8448", "!a&server_name=b#c/../d?e=f+g h");
    let _ = api.preview_community(&odd).await;
    let _ = api.media_usage(Some(&odd)).await;
    let _ = api.media_usage(None).await;
    let _ = api.community_media(&odd, Some("a&b=c+/ d")).await;
    let _ = api.server_reachability("[::1]:8448").await;
    let _ = api.listing_status(&RoomId::new("!a/../b:example.org")).await;
    let named = "server_name=%5B%3A%3A1%5D%3A8448&space_id=%21a%26server_name%3Db%23c%2F..%2Fd%3Fe%3Df%2Bg+h";
    assert_eq!(
        paths(&server),
        [
            format!("GET communities/preview?{named}"),
            format!("GET media/usage?{named}"),
            "GET media/usage".to_owned(),
            format!("GET media/list?{named}&cursor=a%26b%3Dc%2B%2F+d"),
            "GET servers/[::1]:8448/reachability".to_owned(),
            "GET directory/communities/!a%2F..%2Fb:example.org".to_owned(),
        ]
    );
    for name in ["", ".", "..", "../auth", "a/b", "a?b", "a b", "a:port"] {
        let refused = api.server_reachability(name).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::InvalidInput, "{name:?}");
    }
    for id in ["", "!", "..", "books", "!a b", "!a?b", "!a#b"] {
        let refused = api.listing_status(&RoomId::new(id)).await.unwrap_err();
        assert_eq!(refused.kind, ErrorKind::InvalidInput, "{id:?}");
    }
    assert_eq!(server.lines().len(), 6);
}

fn card(name: &str) -> Value {
    json!({
        "server_name": "other.example.org", "space_id": "!space", "name": name,
        "description": "One book\na week", "avatar": "mxc://other.example.org/abc",
        "category": "learning", "tags": ["books", "tea"], "lang": "zh-Hans", "join_mode": "open",
        "member_count": 12, "updated_ts": DATE_MS, "of_a_newer_server": true,
    })
}

#[tokio::test]
async fn unusable_entries_of_the_directory_are_left_out() {
    let mut odd = card("\u{202e}\u{0}Odd");
    odd["description"] = json!(" \n ");
    odd["avatar"] = json!("mxc://other.example.org/../abc");
    odd["tags"] = json!(["1", "", "\u{7}", "2", "t".repeat(40), "4", "5", "6"]);
    odd["updated_ts"] = json!(i64::MAX);
    let mut items = vec![card("Good"), odd];
    for (field, value) in [
        ("server_name", json!("no server")),
        ("space_id", json!("@alice:example.org")),
        ("name", Value::Null),
        ("category", json!("No category")),
        ("tags", json!("books")),
        ("lang", json!("z\u{301}")),
        // Whoever finds it could not join.
        ("join_mode", json!("invite")),
        ("member_count", json!("many")),
        ("updated_ts", json!(1.5)),
    ] {
        let mut changed = card("Bad");
        changed[field] = value;
        items.push(changed);
    }
    items.push(json!("card"));
    let (server, api) = answering(json!({ "v": 1, "items": items, "next_cursor": "more" })).await;
    let query = DirectoryQuery {
        text: Some("books & tea".to_owned()),
        category: Some("learning".to_owned()),
        tag: Some("tea".to_owned()),
        language: Some("zh".to_owned()),
        cursor: Some("next".to_owned()),
    };
    let page = api.search_directory(&query).await.unwrap();
    assert_eq!(page.next_cursor.as_deref(), Some("more"));
    let [good, odd] = &page.items[..] else {
        panic!("two cards, not {:?}", page.items);
    };
    assert_eq!(good.community, community("other.example.org", "!space"));
    assert_eq!((good.name.as_str(), good.language.as_str()), ("Good", "zh-Hans"));
    assert_eq!(good.description.as_deref(), Some("One book\na week"));
    assert_eq!(good.avatar.as_deref(), Some("mxc://other.example.org/abc"));
    assert_eq!(
        (good.category.as_str(), &good.tags[..]),
        ("learning", &["books", "tea"].map(str::to_owned)[..])
    );
    assert_eq!((good.join_mode, good.member_count), (JoinMode::Open, 12));
    assert_eq!(good.updated, Timestamp::from_millis(DATE_MS));
    assert_eq!((&odd.description, &odd.avatar), (&None, &None));
    assert_eq!(odd.updated, Timestamp::LAST_DATE);
    assert_eq!(odd.tags, ["1", "2", &"t".repeat(32), "4", "5"]);

    api.search_directory(&DirectoryQuery::default()).await.unwrap();
    let bodies: Vec<_> = server.received().into_iter().map(|request| request.body).collect();
    let all = json!({
        "v": 1, "q": "books & tea", "category": "learning", "tag": "tea", "lang": "zh", "cursor": "next",
    });
    assert_eq!(bodies, [all, json!({ "v": 1 })]);
}

#[tokio::test]
async fn a_category_has_a_name() {
    let categories = json!({ "v": 1, "categories": [
        { "key": "learning", "names": { "zh-Hans": "\u{5b66}\u{4e60}\n", "en": "Learning", "": "?", "de": "\t" } },
        { "key": "Learning", "names": { "en": "Learning" } },
        { "key": "games", "names": {} },
        { "key": "music" },
        7,
    ] });
    let (_server, api) = answering(categories).await;
    let categories = api.directory_categories().await.unwrap();
    let [learning] = &categories[..] else {
        panic!("one category, not {categories:?}");
    };
    let names: Vec<_> = learning
        .names
        .iter()
        .map(|(tag, name)| (tag.as_str(), name.as_str()))
        .collect();
    assert_eq!(names, [("en", "Learning"), ("zh-Hans", "\u{5b66}\u{4e60}")]);
}

fn picture(used_for: MediaUse) -> MediaDeclaration {
    MediaDeclaration {
        uri: MediaUri::parse("mxc://example.org/abc").unwrap(),
        used_for,
        size: 12,
        media_type: Some("image/jpeg".to_owned()),
    }
}

#[tokio::test]
async fn the_server_hears_what_a_file_is_for() {
    let answer = json!({ "v": 1, "claim_id": "claim", "expires_ts": DATE_MS + 30_000 });
    let (server, api) = answering(answer).await;
    let community = json!({ "server_name": "example.org", "space_id": "!books:example.org" });
    let in_the_community = |place| MediaUse::Community(book_club(), place);
    let cases = [
        (
            in_the_community(InCommunity::Channel("general".to_owned())),
            json!({ "kind": "community", "community": community, "channel_key": "general" }),
        ),
        (
            in_the_community(InCommunity::Picture),
            json!({ "kind": "community", "community": community }),
        ),
        (
            in_the_community(InCommunity::MemberPicture),
            json!({ "kind": "member", "community": community }),
        ),
        (MediaUse::DirectChat, json!({ "kind": "dm" })),
        (MediaUse::Profile, json!({ "kind": "profile" })),
    ];
    for (used_for, mut expected) in cases {
        let claim = MediaClaim {
            id: "claim".to_owned(),
            valid_for: Duration::from_secs(30),
        };
        assert_eq!(api.declare_media(&picture(used_for)).await.unwrap(), claim);
        expected["v"] = json!(1);
        expected["mxc_uri"] = json!("mxc://example.org/abc");
        expected["size"] = json!(12);
        expected["media_type"] = json!("image/jpeg");
        assert_eq!(server.received().pop().unwrap().body, expected);
    }
    let encrypted = MediaDeclaration {
        media_type: None,
        ..picture(MediaUse::DirectChat)
    };
    api.declare_media(&encrypted).await.unwrap();
    assert_eq!(server.received().pop().unwrap().body.get("media_type"), None);

    for claim_id in [json!(""), json!("x".repeat(256)), Value::Null] {
        let (_server, api) = answering(json!({ "v": 1, "claim_id": claim_id, "expires_ts": DATE_MS })).await;
        assert_eq!(failure(api.declare_media(&encrypted).await), unwell());
    }
}

#[tokio::test]
async fn a_claim_is_confirmed_and_given_up() {
    let (server, api) = answering(json!({ "v": 1 })).await;
    let (room, event) = (RoomId::new("!general:example.org"), EventId::new("$picture"));
    api.confirm_media("claim", Some((&room, &event))).await.unwrap();
    api.confirm_media("claim", None).await.unwrap();
    api.release_media("claim").await.unwrap();
    assert_eq!(
        paths(&server),
        ["POST media/confirm", "POST media/confirm", "POST media/release"]
    );
    let bodies: Vec<_> = server.received().into_iter().map(|request| request.body).collect();
    let the_event = json!({ "v": 1, "claim_id": "claim", "room_id": room, "event_id": event });
    let nothing_else = json!({ "v": 1, "claim_id": "claim" });
    assert_eq!(bodies, [the_event, nothing_else.clone(), nothing_else]);

    let nobody = server.api(None);
    for refused in [
        nobody.confirm_media("claim", None).await,
        nobody.release_media("claim").await,
    ] {
        assert_eq!(refused.unwrap_err(), UsirError::no_session());
    }
    assert_eq!(server.received().len(), 3);
}

fn file(claim: &str) -> Value {
    json!({
        "claim_id": claim, "mxc_uri": "mxc://example.org/abc", "size": 12, "user_id": "@ualice:example.org",
        "ts": DATE_MS, "channel_key": "files", "event_id": "$event",
    })
}

#[tokio::test]
async fn files_belong_to_accounts() {
    let mut unsent = file("unsent");
    unsent["event_id"] = json!("not one");
    unsent["channel_key"] = Value::Null;
    unsent["ts"] = json!(i64::MIN);
    let mut files = vec![file("good"), unsent];
    for (field, value) in [
        ("mxc_uri", json!("https://example.org/abc")),
        ("mxc_uri", json!("mxc://example.org/a/b")),
        ("user_id", json!("alice")),
        ("user_id", json!("@:example.org")),
        ("size", json!(-1)),
    ] {
        let mut changed = file("bad");
        changed[field] = value;
        files.push(changed);
    }
    let members = json!([
        { "user_id": "@ualice:example.org", "used_bytes": 24 },
        { "user_id": "@ualice:example.org" },
        { "user_id": "", "used_bytes": 24 },
    ]);
    let (_server, api) = answering(json!({ "v": 1, "files": files, "members": members })).await;
    let media = api.community_media(&book_club(), None).await.unwrap();
    assert_eq!(media.next_cursor, None);
    let claims: Vec<_> = media.files.iter().map(|file| file.claim_id.as_str()).collect();
    assert_eq!(claims, ["good", "unsent"]);
    let event_ids: Vec<_> = media
        .files
        .iter()
        .map(|file| file.event_id.as_ref().map(|id| id.as_str()))
        .collect();
    assert_eq!(event_ids, [Some("$event"), None]);
    let uploaded: Vec<_> = media.files.iter().map(|file| file.uploaded).collect();
    assert_eq!(uploaded, [Timestamp::from_millis(DATE_MS), Timestamp::UNIX_EPOCH]);
    assert_eq!(media.files[0].uri.as_str(), "mxc://example.org/abc");
    let [member] = &media.members[..] else {
        panic!("one member, not {:?}", media.members);
    };
    assert_eq!((member.user_id.as_str(), member.used), ("@ualice:example.org", 24));

    let usage = json!({ "used_bytes": 1, "limit_bytes": 2 });
    let (_server, api) = answering(json!({ "v": 1, "account": usage })).await;
    let of_the_account = api.media_usage(None).await.unwrap();
    assert_eq!(of_the_account.account, Usage { used: 1, limit: 2 });
    assert_eq!(of_the_account.community, None);
}

#[tokio::test]
async fn a_file_says_what_it_is_for() {
    let of = |kind: Value, channel_key: Value| {
        let mut file = file("file");
        file["kind"] = kind;
        file["channel_key"] = channel_key;
        file
    };
    let files = [
        of(json!("community"), json!("files")),
        of(json!("community"), Value::Null),
        of(json!("member"), Value::Null),
        // A server of before `member`.
        of(Value::Null, json!("files")),
        of(Value::Null, Value::Null),
        // Nobody can say what these are.
        of(json!("member"), json!("files")),
        of(json!("dm"), Value::Null),
        of(json!("something new"), json!("files")),
    ];
    let (_server, api) = answering(json!({ "v": 1, "files": files, "members": [] })).await;
    let media = api.community_media(&book_club(), None).await.unwrap();
    let used_for: Vec<_> = media.files.into_iter().map(|file| file.used_for).collect();
    let in_files = InCommunity::Channel("files".to_owned());
    let expected = [
        in_files.clone(),
        InCommunity::Picture,
        InCommunity::MemberPicture,
        in_files,
        InCommunity::Picture,
    ];
    assert_eq!(used_for, expected);
}

/// Only the list of files is longer than other answers: with the usage of
/// all members.
#[tokio::test]
async fn an_answer_is_not_as_long_as_it_likes() {
    let filled = |bytes: usize| "x".repeat(bytes);
    let members = |count: usize| {
        let member = json!({ "user_id": format!("@u{}:example.org", filled(100)), "used_bytes": 1 });
        json!({ "v": 1, "files": [], "members": vec![member; count] })
    };
    let (_server, api) = answering(members(5000)).await;
    let media = api.community_media(&book_club(), None).await.unwrap();
    assert_eq!(media.members.len(), 5000);
    let (_server, api) = answering(members(16_000)).await;
    assert_eq!(failure(api.community_media(&book_club(), None).await), unwell());

    let mut long = preview();
    long["more"] = json!(filled(200 * 1024));
    let (_server, api) = answering(long.clone()).await;
    assert!(api.preview_community(&book_club()).await.is_ok());
    long["more"] = json!(filled(256 * 1024));
    let (_server, api) = answering(long).await;
    assert_eq!(failure(api.preview_community(&book_club()).await), unwell());
}

#[tokio::test]
async fn reaching_a_server_was_a_while_ago() {
    let answer = json!({
        "v": 1, "reachable": true, "last_success_ts": DATE_MS - 30_000, "last_failure_ts": DATE_MS - 600_000,
    });
    let (_server, api) = answering(answer).await;
    let expected = Reachability {
        reachable: true,
        last_success_ago: Some(Duration::from_secs(30)),
        last_failure_ago: Some(TEN_MINUTES),
    };
    assert_eq!(api.server_reachability("other.example.org").await.unwrap(), expected);

    let (_server, api) = answering(json!({ "v": 1, "reachable": false, "last_failure_ts": DATE_MS + 1 })).await;
    let expected = Reachability {
        reachable: false,
        last_success_ago: None,
        last_failure_ago: Some(Duration::ZERO),
    };
    assert_eq!(api.server_reachability("other.example.org").await.unwrap(), expected);
}

#[tokio::test]
async fn a_listing_has_a_state_and_the_reason_of_a_refusal() {
    let space = book_club().space_id;
    let status = async |answer: Value| {
        let (_server, api) = answering(answer).await;
        api.listing_status(&space).await.unwrap()
    };
    let removed = json!({
        "v": 1, "state": "refused", "reason": "removed", "since_ts": DATE_MS - 30_000, "answered_ts": DATE_MS,
        "removal": { "removed_ts": DATE_MS - 40_000, "reason": "scam", "message": "第一行\n第二行" },
        "directory": "directory.example.org",
    });
    let expected = ListingStatus {
        state: ListingState::Refused(ListingRefusal::Removed),
        since: Some(Timestamp::from_millis(DATE_MS - 30_000)),
        answered: Some(Timestamp::from_millis(DATE_MS)),
        removal: Some(Removal {
            at: Timestamp::from_millis(DATE_MS - 40_000),
            reason: Some(ReportReason::Scam),
            message: Some("第一行\n第二行".to_owned()),
        }),
        directory: Some("directory.example.org".to_owned()),
    };
    assert_eq!(status(removed).await, expected);
    let shown = status(json!({ "v": 1, "state": "taken", "since_ts": i64::MAX, "answered_ts": i64::MIN })).await;
    let limits = [Timestamp::LAST_DATE, Timestamp::UNIX_EPOCH].map(Some);
    assert_eq!([shown.since, shown.answered], limits);

    let refused = |reason| json!({ "v": 1, "state": "refused", "reason": reason });
    let cases = [
        (json!({ "v": 1, "state": "not_listed" }), ListingState::NotListed),
        (json!({ "v": 1, "state": "waiting" }), ListingState::Waiting),
        (json!({ "v": 1, "state": "no_answer" }), ListingState::NoAnswer),
        // A reason belongs to a refusal only.
        (
            json!({ "v": 1, "state": "taken", "reason": "removed" }),
            ListingState::Taken,
        ),
        (json!({ "v": 1, "state": "unreachable" }), ListingState::Unreachable),
        (
            refused("server_rejected"),
            ListingState::Refused(ListingRefusal::ServerRefused),
        ),
        (
            refused("invite_only"),
            ListingState::Refused(ListingRefusal::InviteOnly),
        ),
        (refused("listing_invalid"), ListingState::Refused(ListingRefusal::Other)),
        (
            json!({ "v": 1, "state": "refused" }),
            ListingState::Refused(ListingRefusal::Other),
        ),
        (json!({ "v": 1, "state": "of_a_newer_server" }), ListingState::Waiting),
    ];
    for (answer, state) in cases {
        let expected = ListingStatus {
            state,
            since: None,
            answered: None,
            removal: None,
            directory: None,
        };
        assert_eq!(status(answer.clone()).await, expected, "{answer}");
    }
}

#[tokio::test]
async fn the_operators_of_the_directory_say_why_they_removed_a_community() {
    let space = book_club().space_id;
    let status = async |answer: Value| {
        let (_server, api) = answering(answer).await;
        api.listing_status(&space).await.unwrap()
    };
    let removed = |removal: Value| {
        json!({
            "v": 1, "state": "refused", "reason": "removed", "removal": removal, "directory": "a.example",
        })
    };
    let told = async |removal: Value| status(removed(removal)).await.removal.unwrap();

    let bare = Removal {
        at: Timestamp::from_millis(DATE_MS),
        reason: None,
        message: None,
    };
    assert_eq!(told(json!({ "removed_ts": DATE_MS })).await, bare);
    // A rule that this version does not know is a rule all the same.
    let newer = json!({ "removed_ts": DATE_MS, "reason": "gambling", "message": " \n " });
    let newer = told(newer).await;
    assert_eq!((newer.reason, newer.message), (Some(ReportReason::Other), None));

    // The page shows the words as they are, and the time as a date.
    let odd = format!("\u{202e}a\r\nb\u{7}\t{}", "字".repeat(MAX_OPERATOR_MESSAGE));
    let odd = told(json!({ "removed_ts": i64::MAX, "message": odd })).await;
    let shown = format!("a\nb\t{}", "字".repeat(MAX_OPERATOR_MESSAGE - 4));
    assert_eq!((odd.at, odd.message), (Timestamp::LAST_DATE, Some(shown)));

    // It belongs to a removal, not to what the directory says of another.
    let mut other = removed(json!({ "removed_ts": DATE_MS }));
    other["reason"] = json!("server_rejected");
    assert_eq!(status(other).await.removal, None);

    let directory = async |name: &str| {
        let listed = json!({ "v": 1, "state": "not_listed", "directory": name });
        status(listed).await.directory
    };
    assert_eq!(directory("a.example").await.as_deref(), Some("a.example"));
    for odd in ["", "a.example\u{202e}", "ask me at a.example"] {
        assert_eq!(directory(odd).await, None, "{odd:?}");
    }
}

#[tokio::test]
async fn all_about_communities_needs_a_login() {
    let (server, _) = answering(json!({})).await;
    let new = NewCommunity {
        name: "Book club".to_owned(),
        description: None,
        avatar: None,
        join_mode: JoinMode::Open,
        retention_days: None,
    };
    let refusals = async |api: Arc<dyn ServerApi>| {
        [
            api.preview_community(&book_club()).await.unwrap_err(),
            api.create_community(&new, "request").await.unwrap_err(),
            api.directory_categories().await.unwrap_err(),
            api.search_directory(&DirectoryQuery::default()).await.unwrap_err(),
            api.listing_status(&book_club().space_id).await.unwrap_err(),
            api.closing(&book_club().space_id).await.unwrap_err(),
            api.declare_media(&picture(MediaUse::DirectChat)).await.unwrap_err(),
            api.media_usage(None).await.unwrap_err(),
            api.community_media(&book_club(), None).await.unwrap_err(),
            api.server_reachability("other.example.org").await.unwrap_err(),
        ]
    };
    let without = refusals(server.api(None)).await;
    assert!(
        without.iter().all(|refusal| *refusal == UsirError::no_session()),
        "{without:?}"
    );
    assert!(server.received().is_empty());

    // An answer with nothing in it is none, and errors do not say what the
    // question was about.
    for refusal in refusals(server.api(Some("s3cret"))).await {
        assert_eq!(
            (refusal.kind, refusal.code.as_str()),
            (ErrorKind::Unavailable, M_UNKNOWN)
        );
        assert!(!refusal.message.contains("example"), "{}", refusal.message);
    }
    let received = server.received();
    let bearer = Some("Bearer s3cret".to_owned());
    assert_eq!(received.len(), without.len());
    assert!(received.iter().all(|request| request.authorization == bearer));
}
