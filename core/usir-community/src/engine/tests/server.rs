// SPDX-License-Identifier: AGPL-3.0-only

//! What the engine has the modules of the account's server do.

use usir_testkit::server_api::file_of;
use usir_types::error_codes::USIR_COMMUNITY_LIMIT_EXCEEDED;

use super::super::server::CREATED_WITHIN;
use super::*;
use crate::view::CommunityBlock;

impl Script {
    /// The next requests to create a community fail so.
    fn fails(&self, failures: impl IntoIterator<Item = (bool, UsirError)>) {
        self.failures.lock().unwrap().extend(failures);
    }

    /// Under which numbers the server was to create communities since the
    /// last call.
    fn requests(&self) -> Vec<String> {
        assert!(self.failures.lock().unwrap().is_empty(), "asked less than expected");
        std::mem::take(&mut self.requests.lock().unwrap())
    }

    pub(super) fn questions(&self) -> u32 {
        self.questions.swap(0, Ordering::SeqCst)
    }
}

impl Member {
    /// Creates a community, with the clock going on while the app waits.
    async fn creates(&self, c: &Community, new: &NewCommunity) -> usir_types::Result<RoomId> {
        let (community, updates) = with_time(&c.clock, self.engine.create(new.clone())).await?;
        assert_eq!(community.server_name, SERVER);
        assert!(changed(&updates, &community.space_id));
        Ok(community.space_id)
    }

    /// The space of each community that the app lists.
    fn spaces(&self) -> Vec<RoomId> {
        let all = self.engine.communities().into_iter();
        all.map(|view| view.community.space_id).collect()
    }
}

fn new_community(join_mode: JoinMode) -> NewCommunity {
    NewCommunity {
        name: "摄影社".into(),
        description: Some("周末去拍照".into()),
        avatar: None,
        join_mode,
        retention_days: Some(30),
    }
}

/// The server does what it was asked, and nobody hears of it.
fn lost() -> (bool, UsirError) {
    (true, UsirError::network("connection reset"))
}

fn limited(retry_after_ms: Option<u64>) -> (bool, UsirError) {
    let mut error = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "too fast");
    error.retry_after_ms = retry_after_ms;
    (false, error)
}

#[tokio::test]
async fn a_new_community_is_there_at_once() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    for mode in [JoinMode::Open, JoinMode::Approval, JoinMode::Invite] {
        let mut new = new_community(mode);
        new.name = " 摄影社\n".into();
        new.description = Some("\t周末去拍照 ".into());
        let space = alice.creates(&c, &new).await.unwrap();
        for synced in [false, true] {
            if synced {
                alice.settle().await;
            }
            let view = alice.engine.view(&space).unwrap();
            assert_eq!(view.state, CommunityState::Member, "{mode:?}, {synced}");
            assert_eq!(view.role, Role::Owner, "{mode:?}, {synced}");
            assert_eq!(view.name, "摄影社");
            assert_eq!(view.description.as_deref(), Some("周末去拍照"));
            assert_eq!(view.join_mode, Some(mode));
            assert_eq!(view.settings.map(|s| s.retention_days), Some(30));
            let channels = view.channels.iter().map(|ch| (ch.key.as_str(), ch.access));
            let expected = ["general", "announcements", "files"].map(|key| (key, full()));
            assert_eq!(channels.collect::<Vec<_>>(), expected, "{mode:?}, {synced}");
            assert_eq!(
                view.hints.contains(&Hint::Encryption { encrypted: true }),
                mode.encrypted()
            );
        }
    }
    assert_eq!(alice.spaces().len(), 3);

    // It is there after a restart, too.
    let restarted = alice.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    let before: Vec<_> = alice.engine.communities().into_iter().map(without_warning).collect();
    assert_eq!(restarted.engine.communities(), before);

    // A blank description is none.
    let mut new = new_community(JoinMode::Open);
    new.description = Some(" \n".into());
    let space = alice.creates(&c, &new).await.unwrap();
    assert_eq!(alice.engine.view(&space).unwrap().description, None);
}

#[tokio::test]
async fn a_lost_answer_makes_no_second_community() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    let new = new_community(JoinMode::Approval);

    // The app asks again on its own.
    let start = c.clock.now();
    c.script.fails([lost(), lost()]);
    let first = alice.creates(&c, &new).await.unwrap();
    let requests = c.script.requests();
    assert_eq!(requests, vec![requests[0].clone(); 3]);
    assert_eq!(c.clock.now().saturating_duration_since(start), Duration::from_secs(3));
    alice.settle().await;
    assert_eq!(alice.spaces(), std::slice::from_ref(&first));

    // It stops some time. A sync brings the community, and the user asks
    // for it once more.
    c.script.fails([lost(), lost(), lost()]);
    let error = alice.creates(&c, &new).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    let requests = [c.script.requests(), requests].concat();
    assert_eq!(requests[..3], vec![requests[0].clone(); 3]);
    assert_ne!(requests[0], requests[3], "another community");
    alice.settle().await;
    let spaces = alice.spaces();
    assert_eq!(spaces.len(), 2);
    let second = alice.creates(&c, &new).await.unwrap();
    assert_ne!(second, first);
    assert_eq!(c.script.requests(), requests[..1]);
    assert_eq!(alice.spaces(), spaces);

    // The next one is another one again, though it is called the same.
    alice.creates(&c, &new).await.unwrap();
    assert!(!requests.contains(&c.script.requests()[0]));
    assert_eq!(alice.spaces().len(), 3);
}

#[tokio::test]
async fn another_community_is_not_taken_for_the_one_before() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    c.script.fails([lost(), lost(), lost()]);
    alice.creates(&c, &new_community(JoinMode::Open)).await.unwrap_err();
    let before = c.script.requests();
    let mut new = new_community(JoinMode::Open);
    new.name = "胶片社".into();
    let space = alice.creates(&c, &new).await.unwrap();
    assert_eq!(alice.engine.view(&space).unwrap().name, "胶片社");
    assert_ne!(c.script.requests(), before[..1]);
    alice.settle().await;
    let mut names: Vec<_> = alice.engine.communities().into_iter().map(|v| v.name).collect();
    names.sort();
    assert_eq!(names, ["摄影社", "胶片社"]);
}

/// The community that came of the request whose answer was lost is over by
/// the time that the user asks again.
#[tokio::test]
async fn a_community_that_is_over_is_not_taken_for_the_new_one() {
    for dissolved in [true, false] {
        let c = Community::new("open").await;
        let alice = c.member("alice").await;
        let new = new_community(JoinMode::Open);
        c.script.fails([lost(), lost(), lost()]);
        alice.creates(&c, &new).await.unwrap_err();
        let before = c.script.requests();
        alice.settle().await;
        let first = alice.spaces().remove(0);
        if dissolved {
            let marker = json!({ "v": 1, "dissolved_ts": c.clock.now().as_millis() });
            let marker = StateEvent::new(events::DISSOLVED, marker);
            c.service.send_state(&first, marker).await.unwrap();
        } else {
            c.service.kick(&first, &alice.id, None).await.unwrap();
        }
        alice.settle().await;
        let ended = alice.engine.view(&first).unwrap();

        let second = alice.creates(&c, &new).await.unwrap();
        assert_ne!(second, first, "dissolved: {dissolved}");
        let requests = c.script.requests();
        assert_eq!((requests.len(), &requests[0]), (2, &before[0]));
        assert_ne!(requests[1], before[0]);
        assert_eq!(alice.engine.view(&second).unwrap().state, CommunityState::Member);
        assert_eq!(alice.engine.view(&first).unwrap(), ended);
    }
}

#[tokio::test]
async fn what_the_server_refuses_to_create_is_over() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    let new = new_community(JoinMode::Invite);
    c.modules.set_info(|info| info.limits.owned_communities = Some(0));
    let error = alice.creates(&c, &new).await.unwrap_err();
    assert_eq!(
        (error.kind, error.code.as_str()),
        (ErrorKind::Forbidden, USIR_COMMUNITY_LIMIT_EXCEEDED)
    );
    let params = error.params.expect("says which limit");
    assert_eq!(
        (params.limit.as_deref(), params.max),
        (Some("owned_communities"), Some(0))
    );
    let refused = c.script.requests();
    assert_eq!((refused.len(), alice.spaces().len()), (1, 0));
    c.modules.set_info(|info| info.limits.owned_communities = Some(1));
    alice.creates(&c, &new).await.unwrap();
    assert_ne!(c.script.requests(), refused);

    // The app does not ask for what no server creates.
    let long = |max: usize| Some("字".repeat(max + 1));
    for (name, description) in [
        (Some(String::new()), None),
        (Some(" \n".into()), None),
        (long(events::MAX_NAME), None),
        (None, long(events::MAX_DESCRIPTION)),
    ] {
        let mut new = new_community(JoinMode::Open);
        new.name = name.unwrap_or(new.name);
        new.description = description;
        let error = alice.creates(&c, &new).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput);
    }
    assert_eq!(c.script.requests(), [""; 0]);
}

#[tokio::test]
async fn the_app_waits_for_a_server_that_is_busy_but_not_for_long() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    let new = new_community(JoinMode::Open);
    let created = async |failures: Vec<(bool, UsirError)>| {
        let start = c.clock.now();
        c.script.fails(failures);
        let created = alice.creates(&c, &new).await;
        let waited = c.clock.now().saturating_duration_since(start);
        (created.err().map(|e| e.kind), waited, c.script.requests())
    };
    let (error, waited, _) = created(vec![limited(Some(2_000)), limited(None)]).await;
    assert_eq!((error, waited), (None, Duration::from_secs(3)));

    // As long as it says that it is at it, up to a point.
    let (error, waited, requests) = created(vec![limited(Some(2_000)); 16]).await;
    assert_eq!((error, waited), (Some(ErrorKind::RateLimited), CREATED_WITHIN));
    // Longer than that is no wait for somebody who looks at the screen.
    let (error, waited, again) = created(vec![limited(Some(3_600_000))]).await;
    assert_eq!((error, waited), (Some(ErrorKind::RateLimited), Duration::ZERO));
    let (error, _, last) = created(vec![]).await;
    assert_eq!(error, None);
    let number = last[0].clone();
    assert_eq!([requests, again, last].concat(), vec![number; 18]);
}

#[tokio::test]
async fn the_owner_and_admins_see_how_much_space_each_member_takes() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let (dave, erin) = (c.insider("dave").await, c.insider("erin").await);
    dave.engine.set_nickname(&c.space, Some("阿戴")).await.unwrap();
    owner.settle().await;
    c.owner.kick(&c.space, &erin.id, None).await.unwrap();
    owner.settle().await;
    let now = c.clock.now();
    let (owner_id, stranger) = (user("owner"), user("stranger"));
    for (id, name, size) in [
        (&dave.id, "a", 5),
        (&owner_id, "b", 7),
        (&dave.id, "c", 3),
        (&erin.id, "d", 9),
        (&stranger, "e", 0),
    ] {
        c.modules.add_file(&c.space, file_of(id, name, "files", size, now));
    }
    let usage = owner.engine.file_usage(&c.space).await.unwrap();
    let shown: Vec<_> = usage.iter().map(|u| (&u.user_id, u.used)).collect();
    assert_eq!(shown, [(&erin.id, 9), (&dave.id, 8), (&owner_id, 7)]);
    for member in &usage {
        assert_eq!(
            owner.engine.member(&c.space, &member.handle).as_ref(),
            Some(&member.user_id)
        );
    }
    assert_eq!(usage[1].display_name.as_deref(), Some("阿戴"));
    assert_eq!(c.script.questions(), 1);

    let error = dave.engine.file_usage(&c.space).await.unwrap_err();
    assert_eq!((error.kind, error.code.as_str()), (ErrorKind::Forbidden, "M_FORBIDDEN"));
    let error = owner.engine.file_usage(c.room("files")).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotFound);
    assert_eq!(c.script.questions(), 0, "known without the server");
}

#[tokio::test]
async fn the_view_says_when_the_server_of_a_community_does_not_answer() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    bob.join_uninvited(&c).await;
    let hint = |bob: &Member| bob.view(&c).hints.contains(&Hint::ServerUnreachable);
    assert!(!hint(&bob));
    let changed = [Update::Changed(c.space.clone())];
    assert_eq!(bob.engine.check_server(&c.space).await.unwrap(), changed);
    assert!(hint(&bob));
    assert_eq!(bob.engine.check_server(&c.space).await.unwrap(), []);
    c.modules.set_server_answers(ELSEWHERE, true);
    c.clock.advance(Duration::from_secs(60));
    assert_eq!(bob.engine.check_server(&c.space).await.unwrap(), changed);
    assert!(!hint(&bob));
    assert_eq!(c.script.questions(), 3);

    // Without an answer of the account's own server nobody knows.
    c.modules.set_reachable(false);
    let error = bob.engine.check_server(&c.space).await.unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    assert!(!hint(&bob));
    c.modules.set_reachable(true);
    c.script.questions();

    // There is nothing to ask about the account's own server, nor for
    // somebody who left.
    let owner = c.owner_app().await;
    bob.engine.leave(&c.space).await.unwrap();
    for app in [&owner, &bob] {
        assert_eq!(app.engine.check_server(&c.space).await.unwrap(), []);
    }
    assert_eq!(c.script.questions(), 0);
}

/// Nobody looks at the community any more, and so nobody asks.
#[tokio::test]
async fn that_a_server_does_not_answer_holds_for_two_minutes() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    bob.join_uninvited(&c).await;
    let hint = |bob: &Member| bob.view(&c).hints.contains(&Hint::ServerUnreachable);
    let changed = [Update::Changed(c.space.clone())];
    let asked = c.clock.now();
    assert_eq!(bob.engine.check_server(&c.space).await.unwrap(), changed);
    let until = asked.saturating_add(Duration::from_secs(120));
    assert_eq!(bob.engine.next_deadline(), Some(until));

    // Asked again, it holds for longer.
    c.clock.advance(Duration::from_secs(60));
    assert_eq!(bob.engine.check_server(&c.space).await.unwrap(), []);
    let until = until.saturating_add(Duration::from_secs(60));
    assert_eq!(bob.engine.next_deadline(), Some(until));
    c.clock.set(until.saturating_sub(Duration::from_millis(1)));
    assert_eq!(bob.engine.tick().await.unwrap(), []);
    assert!(hint(&bob));
    c.clock.set(until);
    assert_eq!(bob.engine.tick().await.unwrap(), changed);
    assert!(!hint(&bob));
    assert_eq!(bob.engine.next_deadline(), None);
}

/// `bob` was in a community on another server, and his app has no idea what
/// became of that: his server has it no longer. The phone is the one that saw
/// him there, or a new one with an old backup. The knobs are those of his
/// device.
async fn bob_in_the_dark(c: &Community, new_phone: bool) -> (Member, Knobs) {
    let (bob, knobs) = c.flaky_member("bob").await;
    if !new_phone {
        vanishes(c, &bob, &knobs).await;
        return (bob, knobs);
    }
    bob.join_uninvited(c).await;
    let backup = bob.backup().await;
    bob.engine.leave(&c.space).await.unwrap();
    c.server.lose_room(&c.space, &bob.id).unwrap();
    let phone = bob.new_flaky_phone(c, backup, &knobs).await;
    phone.settle().await;
    assert_eq!(phone.view(c).state, CommunityState::Left);
    (phone, knobs)
}

/// A community that `bob` joins vanishes from his server without a word why,
/// and does not let him in again. The community is on another server.
async fn vanishes(c: &Community, bob: &Member, knobs: &Knobs) {
    knobs.refuse([]);
    bob.join_uninvited(c).await;
    bob.settle().await;
    knobs.refuse([&c.space]);
    let room_id = c.space.clone();
    bob.engine.handle(&SyncItem::Gone { room_id }).await.unwrap();
    // As long as nobody says otherwise.
    assert_eq!(bob.view(c).state, CommunityState::Member);
}

pub(super) fn preview() -> CommunityPreview {
    CommunityPreview {
        name: "读书会".into(),
        avatar: None,
        member_count: 7,
        max_members: None,
        join_mode: JoinMode::Open,
        join_question: None,
        dissolves: None,
    }
}

#[tokio::test]
async fn the_server_of_a_vanished_community_says_what_became_of_it() {
    type Case = (&'static str, fn(&Community), CommunityState);
    let dissolved = CommunityState::Dissolved { at: None };
    let blocked = |block| CommunityState::Blocked { block };
    let cases: [Case; 5] = [
        (
            "it goes on",
            |c| c.modules.add_community_elsewhere(&c.elsewhere(), Some(preview())),
            CommunityState::Left,
        ),
        (
            "dissolved",
            |c| c.modules.add_community_elsewhere(&c.elsewhere(), None),
            dissolved,
        ),
        (
            "unknown there",
            |c| c.modules.set_server_answers(ELSEWHERE, true),
            dissolved,
        ),
        (
            "the server is blocked",
            |c| c.modules.block_server(ELSEWHERE),
            blocked(CommunityBlock::ServerHere),
        ),
        (
            "the community is blocked",
            |c| c.modules.block_community(&c.space),
            blocked(CommunityBlock::CommunityHere),
        ),
    ];
    let cases = cases.into_iter().flat_map(|case| [(false, case), (true, case)]);
    for (new_phone, (case, there, state)) in cases {
        let c = Community::new("open").await;
        let (bob, knobs) = bob_in_the_dark(&c, new_phone).await;
        there(&c);
        let state = match case {
            // It shows as it did.
            "unknown there" if new_phone => CommunityState::Left,
            _ => state,
        };
        // The app was closed before it could ask.
        let bob = bob.restart_flaky(&c, &knobs).await;
        bob.engine.begin().await.unwrap();
        assert!(bob.engine.next_deadline() <= Some(c.clock.now()), "{case}");
        let updates = bob.engine.tick().await.unwrap();
        assert_eq!(updates, [Update::Changed(c.space.clone())], "{case}");
        assert_eq!(bob.view(&c).state, state, "{case}");
        assert_eq!(bob.engine.next_deadline(), None, "{case}");
        assert_eq!(bob.engine.tick().await.unwrap(), [], "{case}");
        let bob = bob.restart(&c).await;
        bob.engine.begin().await.unwrap();
        assert_eq!(bob.view(&c).state, state, "{case}");
        assert_eq!(bob.engine.next_deadline(), None, "{case}");
        // Once more after it did not take him back.
        let refused = !new_phone && state == CommunityState::Left;
        assert_eq!(c.script.questions(), 1 + u32::from(refused), "{case}");
    }
}

#[tokio::test]
async fn the_app_asks_again_what_became_of_a_community_less_and_less_often() {
    for new_phone in [false, true] {
        let c = Community::new("open").await;
        let (bob, knobs) = bob_in_the_dark(&c, new_phone).await;
        let before = bob.view(&c);
        for minutes in [1, 2, 4, 8] {
            assert_eq!(bob.engine.tick().await.unwrap(), []);
            assert_eq!(bob.view(&c), before);
            let next = c.clock.now().saturating_add(Duration::from_secs(minutes * 60));
            assert_eq!(bob.engine.next_deadline(), Some(next));
            assert_eq!(bob.engine.tick().await.unwrap(), [], "not yet");
            c.clock.set(next);
        }
        assert_eq!(c.script.questions(), 4);
        c.modules.add_community_elsewhere(&c.elsewhere(), None);
        bob.engine.tick().await.unwrap();
        assert_eq!(bob.view(&c).state, CommunityState::Dissolved { at: None });

        // It vanishes again: the app asks right away.
        let start = c.clock.now();
        vanishes(&c, &bob, &knobs).await;
        assert!(bob.engine.next_deadline() < Some(start));
        bob.engine.tick().await.unwrap();
        assert_eq!(bob.view(&c).state, CommunityState::Dissolved { at: None });
    }
}

/// The login was over before the app could ask. The next one can.
#[tokio::test]
async fn a_login_that_is_over_says_nothing_about_a_community() {
    for new_phone in [false, true] {
        let c = Community::new("open").await;
        let (bob, _) = bob_in_the_dark(&c, new_phone).await;
        let before = bob.view(&c);
        c.modules.add_community_elsewhere(&c.elsewhere(), None);
        bob.client.log_out().await.unwrap();
        assert!(bob.engine.tick().await.unwrap_err().is_login_over());
        assert_eq!(bob.view(&c), before);

        let login = c.server.logged_in_client("bob").await;
        let bob = Member::new(&c, login, bob.archive.clone(), bob.id.clone());
        bob.engine.begin().await.unwrap();
        bob.engine.tick().await.unwrap();
        assert_eq!(bob.view(&c).state, CommunityState::Dissolved { at: None });
    }
}

/// A new phone with an old backup: the community may have been dissolved
/// since, or its user may have left it. The first sync says neither. Its server
/// tells how the community was when the user left, as long as it has that.
#[tokio::test]
async fn a_new_phone_asks_what_became_of_a_community_of_the_backup() {
    for (dissolved, has_it, state) in [
        (false, true, CommunityState::Left),
        (false, false, CommunityState::Left),
        (true, true, CommunityState::Left),
        (true, false, CommunityState::Dissolved { at: None }),
    ] {
        let c = Community::new("approval").await;
        let dave = c.insider("dave").await;
        let backup = dave.backup().await;
        dave.engine.leave(&c.space).await.unwrap();
        if dissolved {
            let marker = StateEvent::new(events::DISSOLVED, json!({ "v": 1, "dissolved_ts": 5 }));
            c.service.send_state(&c.space, marker).await.unwrap();
        }
        if !has_it {
            c.server.lose_room(&c.space, &dave.id).unwrap();
        }
        let phone = dave.new_phone(&c, backup).await;
        phone.settle().await;
        assert_eq!(phone.view(&c).state, CommunityState::Left);
        phone.engine.tick().await.unwrap();
        assert_eq!(phone.view(&c).state, state);
        let asks = (phone.engine.next_deadline(), c.script.questions());
        assert_eq!(asks, (None, u32::from(!has_it)), "dissolved: {dissolved}");
    }
}

/// Whoever only waited outside has no stake in what became of a community
/// since, and its server need not hear that they were interested.
#[tokio::test]
async fn a_new_phone_does_not_ask_about_communities_that_the_account_was_never_in() {
    for applied in [true, false] {
        let c = Community::new("approval").await;
        let dave = c.member("dave").await;
        if applied {
            dave.engine.apply(c.here(), None).await.unwrap();
        } else {
            c.owner.invite(&c.space, &dave.id).await.unwrap();
        }
        dave.settle().await;
        let backup = dave.backup().await;
        dave.engine.leave(&c.space).await.unwrap();
        let phone = dave.new_phone(&c, backup).await;
        phone.settle().await;
        phone.engine.tick().await.unwrap();
        // Of an invitation nothing is left to show.
        let state = phone.engine.view(&c.space).map(|view| view.state);
        assert_eq!(state, applied.then_some(CommunityState::Left));
        let asks = (phone.engine.next_deadline(), c.script.questions());
        assert_eq!(asks, (None, 0), "applied: {applied}");
    }
}

/// The user joined again before the app could ask. That is known before the
/// app can read the space.
#[tokio::test]
async fn nobody_asks_about_a_community_that_the_account_is_in_again() {
    for new_phone in [false, true] {
        let c = Community::new("open").await;
        let (bob, knobs) = bob_in_the_dark(&c, new_phone).await;
        c.modules.add_community_elsewhere(&c.elsewhere(), None);
        knobs.state_unreadable.store(true, Ordering::SeqCst);
        knobs.refuse([]);
        bob.join_uninvited(&c).await;
        assert_eq!(bob.view(&c).state, CommunityState::Member);
        assert_eq!(c.script.questions(), 0);
    }
}

/// What comes with a sync is about the account itself, and counts for more
/// than what the community shows to everybody. The sync goes on while the
/// question is open.
#[tokio::test]
async fn what_a_sync_says_of_the_end_counts_for_more() {
    for new_phone in [false, true] {
        let c = Community::new("open").await;
        let (bob, _) = bob_in_the_dark(&c, new_phone).await;
        c.modules.add_community_elsewhere(&c.elsewhere(), None);
        c.script.stuck.store(true, Ordering::SeqCst);
        let mut tick = Box::pin(bob.engine.tick());
        while c.script.questions() == 0 {
            assert!(futures::poll!(tick.as_mut()).is_pending());
        }
        // Of a room that his server has no longer, it hears of an invitation.
        let state = if new_phone {
            c.owner.invite(&c.space, &bob.id).await.unwrap();
            CommunityState::Invited
        } else {
            c.owner.ban(&c.space, &bob.id, Some("发广告")).await.unwrap();
            CommunityState::Banned { by_operator: false }
        };
        bob.settle().await;
        let heard = bob.view(&c);
        assert_eq!(heard.state, state);
        c.script.stuck.store(false, Ordering::SeqCst);
        tick.await.unwrap();
        assert_eq!(bob.view(&c), heard);
        assert_eq!(bob.engine.next_deadline(), None);
    }
}

/// Somebody who waits outside a community that vanishes was no member.
#[tokio::test]
async fn an_invitation_to_a_vanished_community_is_over() {
    let c = Community::new("approval").await;
    let dave = c.member("dave").await;
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Invited);
    let room_id = c.space.clone();
    let updates = dave.engine.handle(&SyncItem::Gone { room_id }).await.unwrap();
    assert_eq!(updates, [Update::Changed(c.space.clone())]);
    assert_eq!(dave.view(&c).state, CommunityState::Dissolved { at: None });
    dave.engine.tick().await.unwrap();
    assert_eq!(dave.view(&c).state, CommunityState::Left);
}
