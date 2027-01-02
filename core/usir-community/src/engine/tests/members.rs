// SPDX-License-Identifier: AGPL-3.0-only

//! What the app does while its device does not have all members of a
//! community. A server takes a moment for the list of a large one, and longer
//! when it is new to the community itself.

use super::start::{name, reader};
use super::*;

/// Neither all members of a room nor its whole state come from the server.
pub(super) fn unanswered(knobs: &Knobs, are: bool) {
    knobs.members_unanswered.store(are, Ordering::SeqCst);
    knobs.states_unanswered.store(are, Ordering::SeqCst);
}

pub(super) fn all_members(c: &Community) -> SyncItem {
    let room_id = c.space.clone();
    SyncItem::Members { room_id }
}

/// How many `member` sees in the community.
pub(super) fn listed(member: &Member, c: &Community) -> usize {
    member.engine.members(&c.space).expect("followed").len()
}

/// The next sync says what the community is long before a server that is new
/// to it can give its state.
#[tokio::test]
async fn a_community_shows_before_the_server_has_its_members() {
    for mode in ["open", "approval"] {
        let c = Community::new(mode).await;
        let (bob, knobs) = c.flaky_member("bob").await;
        unanswered(&knobs, true);
        let enters = async {
            if mode == "open" {
                bob.engine.join(c.here()).await.unwrap();
                return;
            }
            bob.engine.apply(c.here(), None).await.unwrap();
            c.owner.invite(&c.space, &bob.id).await.unwrap();
            for item in bob.client.sync_once(Duration::ZERO).await.unwrap() {
                bob.engine.handle(&item).await.unwrap();
            }
        };
        let syncs = async { bob.client.sync_once(Duration::ZERO).await.unwrap() };
        let start = c.clock.now();
        let both = async { futures::join!(enters, syncs) };
        let ((), items) = with_time(&c.clock, both).await;
        let took = c.clock.now().saturating_duration_since(start);
        assert_eq!(took, LOOK_AGAIN + MEMBERS_WITHIN, "{mode}");

        let view = bob.view(&c);
        assert_eq!((view.state, view.name.as_str()), (CommunityState::Member, "读书会"));
        assert_eq!(view.channels.len(), CHANNELS.len());
        assert_eq!(bob.shown_encrypted(&c), mode == "approval");
        assert_eq!(listed(&bob, &c), 1, "only himself");
        for item in &items {
            bob.engine.handle(item).await.unwrap();
        }
        assert_eq!(knobs.states_read(), std::slice::from_ref(&c.space));

        unanswered(&knobs, false);
        assert!(changed(&bob.engine.handle(&all_members(&c)).await.unwrap(), &c.space));
        assert_eq!(listed(&bob, &c), 2, "and the owner");
        assert_eq!(knobs.states_read(), []);
    }
}

/// The server answers just when the device looks at what it has itself, which
/// it does for one at a time. Nobody waits for the one that is not needed any
/// more.
#[tokio::test]
async fn a_community_shows_as_soon_as_the_server_says_what_it_is() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    c.server.have_stores_take_turns();
    let clock = c.clock.clone();
    let answers = async move { clock.sleep(LOOK_AGAIN).await };
    *knobs.state_waits_for.lock().unwrap() = Some(answers.boxed());
    let start = c.clock.now();
    with_time(&c.clock, bob.engine.join(c.here())).await.unwrap();
    assert_eq!(c.clock.now().saturating_duration_since(start), LOOK_AGAIN);
    assert_eq!(bob.view(&c).name, "读书会");
    assert_eq!(listed(&bob, &c), 2, "and the owner");
}

/// What the device still has of an earlier stay is not what the community is
/// now.
#[tokio::test]
async fn a_community_joined_again_shows_as_it_is_now() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.engine.join(c.here()).await.unwrap();
    bob.settle().await;
    bob.engine.leave(&c.space).await.unwrap();
    bob.settle().await;
    c.owner.send_state(&c.space, name("电影会")).await.unwrap();

    unanswered(&knobs, true);
    knobs.behind.store(true, Ordering::SeqCst);
    let joins = async { bob.engine.join(c.here()).await.unwrap() };
    let syncs = async {
        c.clock.sleep(MEMBERS_WITHIN * 5).await;
        bob.client.sync_once(Duration::ZERO).await.unwrap();
        knobs.behind.store(false, Ordering::SeqCst);
    };
    with_time(&c.clock, async { futures::join!(joins, syncs) }).await;
    let view = bob.view(&c);
    assert_eq!((view.state, view.name.as_str()), (CommunityState::Member, "电影会"));
}

/// Until then those show whom the archive has, who run the community.
#[tokio::test]
async fn the_others_follow_after_a_start() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let (eve, bob) = (reader(&c, "eve").await, reader(&c, "bob").await);
    for (member, name) in [(&owner, "群主"), (&eve, "夏娃")] {
        member.engine.set_nickname(&c.space, Some(name)).await.unwrap();
    }
    bob.settle().await;
    let before = bob.view(&c);
    let knobs = Knobs::default();
    let bob = bob.restart_flaky(&c, &knobs).await;
    unanswered(&knobs, true);
    let start = c.clock.now();
    with_time(&c.clock, bob.engine.begin()).await.unwrap();
    assert_eq!(c.clock.now().saturating_duration_since(start), MEMBERS_WITHIN);
    assert_eq!(bob.view(&c), before);
    let names = || {
        let sender = |of: &Member| bob.engine.sender(&c.space, &of.id).expect("followed").display_name;
        [&owner, &eve].map(sender)
    };
    assert_eq!(names(), [Some("群主".to_owned()), None]);
    assert_eq!(listed(&bob, &c), 2);

    unanswered(&knobs, false);
    assert!(changed(&bob.engine.handle(&all_members(&c)).await.unwrap(), &c.space));
    assert_eq!(names(), ["群主", "夏娃"].map(|name| Some(name.to_owned())));
    assert_eq!(listed(&bob, &c), 3);
    assert_eq!(knobs.states_read(), []);
}

/// A community that the account joined with another device, unless it is out
/// again.
#[tokio::test]
async fn a_community_joined_elsewhere_shows_without_them() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    unanswered(&knobs, true);
    let via = [SERVER.to_owned()];
    let syncs = async || bob.client.sync_once(Duration::ZERO).await.unwrap();
    bob.client.join_via(&c.space, &via).await.unwrap();
    let came = syncs().await;
    bob.client.leave(&c.space).await.unwrap();
    for item in came.iter().chain(&syncs().await) {
        with_time(&c.clock, bob.engine.handle(item)).await.unwrap();
    }
    assert_eq!(bob.engine.communities(), []);

    bob.client.join_via(&c.space, &via).await.unwrap();
    c.reconcile_join(&bob.id);
    assert!(changed(&with_time(&c.clock, bob.settle()).await, &c.space));
    assert_eq!(bob.view(&c).state, CommunityState::Member);
    assert_eq!(bob.rules(&c), OPEN);
    assert_eq!(listed(&bob, &c), 1);
}

/// The archive has too little of a community to act there. When it could not
/// be read at the start, whatever comes from there is a reason to try again.
#[tokio::test]
async fn whatever_comes_brings_what_was_not_read() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let (_, bob) = (reader(&c, "eve").await, reader(&c, "bob").await);
    let bob = bob.restart(&c).await;
    bob.engine.start().await.unwrap();
    assert_eq!(listed(&bob, &c), 2);
    let events = bob.client.state_events(&c.space, "m.room.member").await.unwrap();
    let is_of_owner = |event: &RoomEvent| event.state_key.as_deref() == Some(owner.id.as_str());
    let event = events.into_iter().find(is_of_owner).unwrap();
    let updates = bob.engine.handle(&SyncItem::State(event)).await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(listed(&bob, &c), 3);
}

/// Somebody whom the device does not know may be a member all the same: it
/// asks for this one.
#[tokio::test]
async fn an_admin_need_not_know_everybody() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let [carol, dave, erin] = [
        c.cross_signed_member("carol").await,
        c.cross_signed_member("dave").await,
        c.cross_signed_member("erin").await,
    ];
    for member in [&carol, &dave] {
        member.engine.apply(c.here(), None).await.unwrap();
        c.owner.invite(&c.space, &member.id).await.unwrap();
        member.settle().await;
    }
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, &["general"]), (&dave.id, now, &["general"])])
        .await;
    dave.engine.leave(&c.space).await.unwrap();
    c.owner.ban(&c.space, &erin.id, None).await.unwrap();
    owner.settle().await;

    let knobs = Knobs::default();
    let owner = owner.restart_flaky(&c, &knobs).await;
    unanswered(&knobs, true);
    with_time(&c.clock, owner.engine.begin()).await.unwrap();
    assert_eq!(listed(&owner, &c), 1);
    let everybody = [carol.id.clone(), dave.id.clone()];
    let completes = async || {
        let sent = owner.engine.complete_invites(&c.space, &everybody, &()).await.unwrap();
        let outcome = sent.into_iter().map(|(user, sent)| {
            let stopped = sent.stopped.map(|(_, error)| error.kind);
            (user, sent.invited, stopped)
        });
        outcome.collect::<Vec<_>>()
    };
    let nobody = |why: ErrorKind| everybody.clone().map(|user| (user, Vec::new(), Some(why)));
    knobs.unreadable.lock().unwrap().insert("m.room.member");
    assert_eq!(completes().await, nobody(ErrorKind::Internal));
    knobs.unreadable.lock().unwrap().clear();
    let [_, dave] = nobody(gone().kind);
    assert_eq!(
        completes().await,
        [(carol.id.clone(), vec!["general".to_owned()], None), dave]
    );

    let invites = async |user: &UserId, reporter: &dyn Reporter| {
        let sent = owner.engine.invite(&c.space, user, reporter).await;
        sent.map(|sent| (sent.invited.len(), sent.stopped))
            .map_err(|error| error.code)
    };
    for (user, why) in [(&carol.id, ALREADY_MEMBER), (&erin.id, BANNED)] {
        assert_eq!(invites(user, &()).await, Err(why.to_owned()));
    }
    // Once is enough: from then on it is this phone that has invited them.
    let nobody_answers = || {
        knobs.unreadable.lock().unwrap().insert("m.room.member");
    };
    let once = Midway::at((Step::Space, 1), nobody_answers);
    let frank = c.cross_signed_member("frank").await;
    assert_eq!(invites(&frank.id, &once).await, Ok((CHANNELS.len(), None)));
    // Nor does it ask for whom it knows.
    knobs.unreadable.lock().unwrap().clear();
    unanswered(&knobs, false);
    owner.engine.handle(&all_members(&c)).await.unwrap();
    nobody_answers();
    assert_eq!(invites(&carol.id, &()).await, Err(ALREADY_MEMBER.to_owned()));
}

/// Nobody goes on inviting who is out, and that is for good, also when the
/// list has said it before the event does.
#[tokio::test]
async fn whoever_is_out_by_the_list_is_let_go() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    knobs.offline_after(0);
    owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    carol.settle().await;
    c.write_status(&[(&carol.id, c.clock.now(), &["general"])]).await;
    owner.settle().await;
    let goes_on = |phone: &Member| phone.engine.waiting(&c.space).unwrap()[0].continued_here;
    assert!(goes_on(&owner));

    carol.engine.leave(&c.space).await.unwrap();
    let mut items = owner.client.sync_once(Duration::ZERO).await.unwrap();
    items.insert(0, all_members(&c));
    for item in &items {
        owner.engine.handle(item).await.unwrap();
    }
    let owner = owner.restart(&c).await;
    owner.engine.begin().await.unwrap();
    assert!(!goes_on(&owner));
}

/// A sync names whoever wrote something once more. That is no news, and
/// nothing is written.
#[tokio::test]
async fn whoever_is_named_once_more_is_no_news() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let (eve, bob) = (reader(&c, "eve").await, reader(&c, "bob").await);
    let events = bob.client.state_events(&c.space, "m.room.member").await.unwrap();
    bob.archive.fail_next_commit();
    for event in events {
        if event.state_key.as_deref() != Some(bob.id.as_str()) {
            assert_eq!(bob.engine.handle(&SyncItem::State(event)).await.unwrap(), []);
        }
    }
    assert_eq!(bob.engine.handle(&all_members(&c)).await.unwrap(), []);

    for member in [&eve, &owner] {
        member.engine.set_nickname(&c.space, Some("新名字")).await.unwrap();
    }
    let items = bob.client.sync_once(Duration::ZERO).await.unwrap();
    let mut told = Vec::new();
    for item in &items {
        told.push(bob.engine.handle(item).await.map(|updates| changed(&updates, &c.space)));
    }
    assert!(told.contains(&Ok(true)), "Eve has another name");
    // The archive has the owner.
    assert!(told.iter().any(Result::is_err));
}
