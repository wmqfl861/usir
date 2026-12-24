// SPDX-License-Identifier: AGPL-3.0-only

//! The part of the suite about communities, their files, the directory and
//! other servers.

use usir_types::matrix::StateEvent;
use usir_types::media::InCommunity;
use usir_types::server_api::{CommunityPreview, DirectoryQuery, ListingState, ListingStatus, NewCommunity};
use usir_types::{CommunityRef, JoinMode, RoomId};

use super::*;

/// How long a server may take for what it does on its own.
const PATIENCE: Duration = Duration::from_secs(60);

const LISTING: &str = "org.usir.community.listing";

/// Asks again and again until the answer is there.
pub(super) async fn at_last<T>(h: &dyn ServerHarness, what: &str, ask: impl AsyncFn() -> Option<T>) -> T {
    let mut waited = Duration::ZERO;
    loop {
        if let Some(answer) = ask().await {
            return answer;
        }
        assert!(waited < PATIENCE, "{what}");
        let step = Duration::from_millis(500);
        h.pass(step).await;
        waited += step;
    }
}

/// An account with an address, which may have as many communities as any.
pub(super) async fn somebody(h: &dyn ServerHarness) -> (Device, Session, Arc<dyn ServerApi>) {
    let address = h.new_address(LoginMethod::Email);
    let (sent, right) = send_code(h, &address).await;
    let result = h.server().verify_code(&sent.session, &right, None).await;
    let (device, server) = log_in(h, &result.expect("a new account")).await;
    let session = device.matrix.session().expect("logged in");
    (device, session, server)
}

/// The owner of a community changes something about it.
pub(super) async fn change(owner: &Device, community: &CommunityRef, event_type: &str, content: Value) {
    // The device first has to hear of the community.
    owner.matrix.sync_once(Duration::ZERO).await.unwrap();
    let event = StateEvent::new(event_type, content);
    owner.matrix.send_state(&community.space_id, event).await.unwrap();
}

pub(super) fn book_club() -> NewCommunity {
    NewCommunity {
        name: "读书会 📚".to_owned(),
        description: Some("每周一本书\n第二行".to_owned()),
        avatar: None,
        join_mode: JoinMode::Approval,
        retention_days: Some(30),
    }
}

pub async fn a_community_is_created_once<H: ServerHarness>(h: &H) {
    let (owner, session, server) = somebody(h).await;
    let new = book_club();
    let created = server.create_community(&new, "first!").await.unwrap();
    assert_eq!(created.server_name, server.address().name);

    // Its owner is in it, and so are the first channels.
    let space = &created.space_id;
    let state = owner.matrix.room_state(space).await.unwrap();
    let content = |event_type: &str| {
        let event = state.iter().find(|event| event.event_type == event_type);
        event.map_or(Value::Null, |event| event.content.clone())
    };
    assert_eq!(content("m.room.name"), json!({ "name": new.name }));
    assert_eq!(content("m.room.topic")["topic"], json!(new.description));
    let settings = content("org.usir.community");
    assert_eq!(settings["owner"], json!(session.user_id));
    assert_eq!(settings["join_mode"], json!("approval"));
    assert_eq!(settings["retention_days"], json!(30));
    let channels = content("org.usir.community.status")["channels"].clone();
    let channels = channels.as_object().expect("the channels");
    let keys: Vec<_> = channels.keys().map(String::as_str).collect();
    assert_eq!(keys, ["announcements", "files", "general"]);
    owner.matrix.sync_once(Duration::ZERO).await.unwrap();
    for room in channels.values().filter_map(Value::as_str).chain([space.as_str()]) {
        let room = RoomId::new(room);
        let own = owner.matrix.state(&room, "m.room.member", session.user_id.as_str());
        let own = own.await.unwrap().expect("the owner is in it");
        assert_eq!(own["membership"], "join");
    }

    // The same request once more changes nothing, whatever it says.
    let other = NewCommunity {
        name: "另一个名字".to_owned(),
        join_mode: JoinMode::Open,
        ..book_club()
    };
    assert_eq!(server.create_community(&other, "first!").await.unwrap(), created);
    let second = server.create_community(&other, "second").await.unwrap();
    assert_ne!(second, created);
    let shown = server.preview_community(&second).await.unwrap();
    assert_eq!((shown.name, shown.join_mode), (other.name, JoinMode::Open));

    // The ID counts for the account that made it.
    let (_, _, server) = somebody(h).await;
    let of_another = server.create_community(&book_club(), "first!").await.unwrap();
    assert_ne!(of_another, created);
}

pub async fn a_server_says_why_there_is_no_community<H: ServerHarness>(h: &H) {
    let (_, _, server) = somebody(h).await;
    let most = server
        .server_info()
        .await
        .unwrap()
        .retention
        .community_days_max
        .unwrap();
    let too_long = NewCommunity {
        retention_days: Some(most + 1),
        ..book_club()
    };
    let refused = server.create_community(&too_long, "request").await.unwrap_err();
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Forbidden, USIR_COMMUNITY_LIMIT_EXCEEDED)
    );
    let params = refused.params.unwrap();
    assert_eq!(params.limit.as_deref(), Some("retention_days"));
    assert_eq!(params.max, Some(i64::from(most)));

    let nameless = NewCommunity {
        name: String::new(),
        ..book_club()
    };
    let long_name = NewCommunity {
        name: "名".repeat(65),
        ..book_club()
    };
    for new in [nameless, long_name] {
        assert_eq!(code(server.create_community(&new, "request").await), M_INVALID_PARAM);
    }
    let refused = server.create_community(&book_club(), "no request").await;
    assert_eq!(code(refused), M_INVALID_PARAM);

    // None of these used the ID up.
    server.create_community(&book_club(), "request").await.unwrap();
}

pub async fn a_community_shows_itself_to_strangers<H: ServerHarness>(h: &H) {
    let (owner, _, server) = somebody(h).await;
    let community = server.create_community(&book_club(), "request").await.unwrap();
    let (_, _, stranger) = somebody(h).await;
    let shown = stranger.preview_community(&community).await.unwrap();
    let expected = CommunityPreview {
        name: "读书会 📚".to_owned(),
        avatar: None,
        member_count: 1,
        max_members: stranger.server_info().await.unwrap().limits.members,
        join_mode: JoinMode::Approval,
        join_question: None,
        dissolves: None,
    };
    assert_eq!(shown, expected);

    // Only the operator can close a community, and the suite is none. What
    // the server tells its owner then is in `tests/e2e/wp10/`.
    let space = &community.space_id;
    for (account, space) in [
        (&server, space),
        (&stranger, space),
        (&server, &RoomId::new("!nowhere")),
    ] {
        assert_eq!(account.closing(space).await, Ok(None));
    }
    let no_room = server.closing(&RoomId::new("nowhere")).await.unwrap_err();
    assert_eq!(no_room.kind, ErrorKind::InvalidInput);

    let question = "你最近在读什么？\n为什么？";
    let asks = json!({ "v": 1, "question": question });
    change(&owner, &community, "org.usir.community.join_question", asks).await;
    let asked = at_last(h, "the question shows", async || {
        stranger.preview_community(&community).await.unwrap().join_question
    });
    assert_eq!(asked.await, question);

    let ended = json!({ "v": 1, "dissolved_ts": 1_797_465_600_000_i64 });
    change(&owner, &community, "org.usir.community.dissolved", ended).await;
    let over = at_last(h, "the community is over", async || {
        stranger.preview_community(&community).await.err()
    });
    let over = over.await;
    assert_eq!(
        (over.kind, over.code.as_str()),
        (ErrorKind::NotFound, USIR_COMMUNITY_DISSOLVED)
    );
}

pub async fn communities_can_be_on_other_servers<H: ServerHarness>(h: &H) {
    let (_, _, server) = somebody(h).await;
    let there = h.community_elsewhere("在别处").await;
    assert_ne!(there.server_name, server.address().name);
    let shown = server.preview_community(&there).await.unwrap();
    assert_eq!((shown.name.as_str(), shown.member_count), ("在别处", 1));
    assert!(server.server_reachability(&there.server_name).await.unwrap().reachable);

    let nobody_knows = |server_name: &str| CommunityRef {
        server_name: server_name.to_owned(),
        space_id: RoomId::new("!nobody-knows-this-one"),
    };
    for (server_name, expected, kind) in [
        (
            server.address().name.as_str(),
            USIR_COMMUNITY_NOT_FOUND,
            ErrorKind::NotFound,
        ),
        (&there.server_name, USIR_COMMUNITY_NOT_FOUND, ErrorKind::NotFound),
        (NOWHERE, USIR_COMMUNITY_REMOTE_UNREACHABLE, ErrorKind::Unavailable),
    ] {
        let refused = server.preview_community(&nobody_knows(server_name)).await.unwrap_err();
        assert_eq!((refused.kind, refused.code.as_str()), (kind, expected), "{server_name}");
    }
    let refused = server.preview_community(&nobody_knows("No Server")).await;
    assert_eq!(code(refused), M_INVALID_PARAM);
}

/// The name of a server that is not there.
const NOWHERE: &str = "nowhere.invalid";

pub async fn servers_know_whom_they_reach<H: ServerHarness>(h: &H) {
    let (_, _, server) = somebody(h).await;
    let own = server.server_reachability(&server.address().name).await.unwrap();
    assert!(own.reachable && own.last_failure_ago.is_none());

    let gone = server.server_reachability(NOWHERE).await.unwrap();
    assert!(!gone.reachable && gone.last_success_ago.is_none());
    assert!(gone.last_failure_ago.unwrap() < PATIENCE);
    let no_name = server.server_reachability("no/server").await.unwrap_err();
    assert_eq!(no_name.kind, ErrorKind::InvalidInput);
}

pub async fn the_directory_finds_listed_communities<H: ServerHarness>(h: &H) {
    let (owner, session, server) = somebody(h).await;
    let categories = server.directory_categories().await.unwrap();
    let category = categories.first().expect("a category");
    assert!(category.names.contains_key("zh-Hans") && category.names.contains_key("en"));

    // A tag that no other community has.
    let tag: String = session.user_id.localpart().unwrap().chars().take(20).collect();
    let tagged = DirectoryQuery {
        tag: Some(tag.clone()),
        ..DirectoryQuery::default()
    };
    let nothing = server.search_directory(&tagged).await.unwrap();
    assert!(nothing.items.is_empty() && nothing.next_cursor.is_none());

    let community = server.create_community(&book_club(), "request").await.unwrap();
    let listing = json!({
        "v": 1, "listed": true, "category": category.key, "tags": [tag, "读书"], "lang": "zh-Hans",
    });
    change(&owner, &community, LISTING, listing).await;
    let found = at_last(h, "the directory has it", async || {
        let page = server.search_directory(&tagged).await.unwrap();
        page.items.into_iter().next()
    });
    let card = found.await;
    let new = book_club();
    assert_eq!(card.community, community);
    assert_eq!((&card.name, &card.description), (&new.name, &new.description));
    assert_eq!((&card.category, card.tags.len()), (&category.key, 2));
    assert_eq!(
        (card.language.as_str(), card.join_mode),
        ("zh-Hans", JoinMode::Approval)
    );
    assert_eq!((card.member_count, card.avatar), (1, None));

    // All that a query names has to match.
    let more = |change: fn(&mut DirectoryQuery)| {
        let mut query = tagged.clone();
        change(&mut query);
        query
    };
    let matching = [
        more(|query| query.text = Some("读书".to_owned())),
        more(|query| query.language = Some("zh".to_owned())),
    ];
    for query in matching {
        assert_eq!(
            server.search_directory(&query).await.unwrap().items.len(),
            1,
            "{query:?}"
        );
    }
    let missing = [
        more(|query| query.text = Some("登山".to_owned())),
        more(|query| query.language = Some("en".to_owned())),
        more(|query| query.category = Some("no_such_category".to_owned())),
    ];
    for query in missing {
        assert!(
            server.search_directory(&query).await.unwrap().items.is_empty(),
            "{query:?}"
        );
    }
    let refused = server
        .search_directory(&more(|query| query.text = Some("字".repeat(101))))
        .await;
    assert_eq!(code(refused), M_INVALID_PARAM);
}

pub async fn the_owner_learns_what_the_directory_made_of_a_listing<H: ServerHarness>(h: &H) {
    let (owner, _, server) = somebody(h).await;
    let category = server.directory_categories().await.unwrap().remove(0).key;
    let community = server.create_community(&book_club(), "request").await.unwrap();
    let space = &community.space_id;
    let never_listed = ListingStatus {
        state: ListingState::NotListed,
        since: None,
        answered: None,
    };
    assert_eq!(server.listing_status(space).await.unwrap(), never_listed);

    let listing =
        |listed: bool| json!({ "v": 1, "listed": listed, "category": category, "tags": ["读书"], "lang": "zh" });
    let comes_to = async |state: ListingState| {
        let arrived = async || {
            let status = server.listing_status(space).await.unwrap();
            (status.state == state).then_some(status)
        };
        at_last(h, "the directory answers", arrived).await
    };
    change(&owner, &community, LISTING, listing(true)).await;
    let taken = comes_to(ListingState::Taken).await;
    assert!(taken.since.is_some() && taken.answered >= taken.since, "{taken:?}");

    // Nobody else learns it, nor whether there is such a community.
    let (_, _, stranger) = somebody(h).await;
    for space in [space, &RoomId::new("!nowhere")] {
        let refused = stranger.listing_status(space).await.unwrap_err();
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::Forbidden, M_FORBIDDEN)
        );
    }
    let no_room = server.listing_status(&RoomId::new("nowhere")).await.unwrap_err();
    assert_eq!(no_room.kind, ErrorKind::InvalidInput);

    change(&owner, &community, LISTING, listing(false)).await;
    assert_eq!(comes_to(ListingState::NotListed).await.since, None);
}

pub async fn files_take_space<H: ServerHarness>(h: &H) {
    let (_, session, server) = somebody(h).await;
    let community = server.create_community(&book_club(), "request").await.unwrap();
    let before = server.media_usage(None).await.unwrap();
    assert_eq!((before.account.used, before.community), (0, None));
    assert!(before.account.limit > 0);
    let empty = server.community_media(&community, None).await.unwrap();
    assert!(empty.files.is_empty() && empty.members.is_empty() && empty.next_cursor.is_none());

    let address = h.declare_file(&session, &community, "general", 12_345).await;
    let after = server.media_usage(Some(&community)).await.unwrap();
    let of_the_community = after.community.unwrap();
    assert_eq!((after.account.used, of_the_community.used), (12_345, 12_345));
    assert!(of_the_community.limit > 0);
    let listed = server.community_media(&community, None).await.unwrap();
    let [file] = &listed.files[..] else {
        panic!("one file, not {listed:?}");
    };
    assert_eq!((file.uri.as_str(), file.size), (address.as_str(), 12_345));
    let in_the_channel = InCommunity::Channel("general".to_owned());
    assert_eq!((&file.user_id, &file.used_for), (&session.user_id, &in_the_channel));
    let [member] = &listed.members[..] else {
        panic!("one member, not {listed:?}");
    };
    assert_eq!((&member.user_id, member.used), (&session.user_id, 12_345));
    assert_eq!(listed.next_cursor, None);

    // Nobody else sees who has which files.
    let (_, _, stranger) = somebody(h).await;
    let refused = stranger.community_media(&community, None).await.unwrap_err();
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Forbidden, M_FORBIDDEN)
    );
}

pub async fn communities_need_a_login<H: ServerHarness>(h: &H) {
    let server = h.server();
    let community = CommunityRef {
        server_name: server.address().name.clone(),
        space_id: RoomId::new("!space"),
    };
    let query = DirectoryQuery::default();
    let refusals = [
        code(server.preview_community(&community).await),
        code(server.create_community(&book_club(), "request").await),
        code(server.directory_categories().await),
        code(server.search_directory(&query).await),
        code(server.listing_status(&community.space_id).await),
        code(server.closing(&community.space_id).await),
        code(server.media_usage(None).await),
        code(server.community_media(&community, None).await),
        code(server.server_reachability(NOWHERE).await),
    ];
    assert!(refusals.iter().all(|refusal| refusal == NO_SESSION), "{refusals:?}");
}
