// SPDX-License-Identifier: AGPL-3.0-only

//! A phone shows its communities before it has heard from any server, and
//! catches up with them piece by piece.

use super::*;

/// A member of an open community on their own server, in every channel.
async fn reader(c: &Community, localpart: &str) -> Member {
    let member = c.member(localpart).await;
    member.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&member.id);
    member.settle().await;
    member
}

#[tokio::test]
async fn a_start_waits_for_no_server() {
    let c = Community::new("open").await;
    let bob = reader(&c, "bob").await;
    let before = bob.view(&c);
    let knobs = Knobs::default();
    let bob = bob.restart_flaky(&c, &knobs).await;
    let updates = bob.engine.start().await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(knobs.states_read(), []);
    assert_eq!(bob.view(&c), before);
    assert_eq!(bob.rules(&c), OPEN);

    // Then it reads the space, once.
    assert_eq!(bob.engine.next_deadline(), Some(c.clock.now()));
    let updates = bob.engine.tick().await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(knobs.states_read(), std::slice::from_ref(&c.space));
    assert_eq!(bob.engine.next_deadline(), None);
    assert_eq!(bob.engine.tick().await.unwrap(), []);
    assert_eq!(knobs.states_read(), []);
}

/// Each question to a server that does not answer takes its time, and the
/// user may have dozens of communities.
#[tokio::test]
async fn a_server_that_does_not_answer_is_asked_about_two_at_a_time() {
    let c = Community::new("open").await;
    let mut communities = vec![c.space.clone()];
    let bob = reader(&c, "bob").await;
    for _ in 0..4 {
        let another = Community::on(c.server.clone(), c.clock.clone(), "open").await;
        bob.engine.join(another.here()).await.unwrap();
        communities.push(another.space);
    }
    bob.settle().await;
    let knobs = Knobs::default();
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    let bob = bob.restart_flaky(&c, &knobs).await;
    bob.engine.start().await.unwrap();
    let mut asked = Vec::new();
    for round in 0..5 {
        bob.engine.tick().await.unwrap();
        let read = knobs.states_read();
        assert_eq!(read.len(), 2, "round {round}");
        asked.extend(read);
        let next = c.clock.now().saturating_add(RETRY_AFTER);
        assert_eq!(bob.engine.next_deadline(), Some(next));
        c.clock.set(next);
    }
    // All of them have their turn.
    communities.sort();
    let twice = [communities.clone(), communities.clone()].concat();
    assert_eq!(asked, twice);

    knobs.state_unreadable.store(false, Ordering::SeqCst);
    let updates = bob.engine.tick().await.unwrap();
    assert_eq!(knobs.states_read(), communities);
    assert!(communities.iter().all(|space| changed(&updates, space)));
    assert_eq!(bob.engine.next_deadline(), None);
}

/// A community that the account joined with another device, or that a new
/// phone hears of first, while the server says little.
#[tokio::test]
async fn a_community_found_without_an_answer_shows_all_the_same() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    bob.client.join_via(&c.space, &[SERVER.to_owned()]).await.unwrap();
    c.reconcile_join(&bob.id);
    assert!(changed(&bob.settle().await, &c.space));
    let shown = |bob: &Member| {
        let view = bob.view(&c);
        assert_eq!((view.state, view.name.as_str()), (CommunityState::Member, "读书会"));
        assert_eq!(view.community, c.here());
        assert_eq!(view.channels.len(), CHANNELS.len());
        assert!(!bob.shown_encrypted(&c));
        assert_eq!(bob.rules(&c), OPEN);
    };
    shown(&bob);

    // It is not lost when the app closes before the server answers.
    let bob = bob.restart_flaky(&c, &knobs).await;
    bob.engine.begin().await.unwrap();
    shown(&bob);
    assert_eq!(
        bob.engine.next_deadline(),
        Some(c.clock.now().saturating_add(RETRY_AFTER))
    );
    knobs.state_unreadable.store(false, Ordering::SeqCst);
    c.clock.advance(RETRY_AFTER);
    assert!(changed(&bob.engine.tick().await.unwrap(), &c.space));
    shown(&bob);
    let members = bob.engine.members(&c.space).unwrap();
    assert!(members.iter().any(|member| member.role == Role::Owner));
    assert_eq!(bob.engine.next_deadline(), None);
}

/// A room that is no community stays out of the list, whether or not the
/// server answers.
#[tokio::test]
async fn a_room_of_another_kind_is_none_without_an_answer_either() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    let room = bob.client.create_room(CreateRoom::default()).await.unwrap();
    bob.client.join_via(c.room("general"), &[SERVER.to_owned()]).await.ok();
    assert_eq!(bob.settle().await, []);
    assert_eq!(bob.engine.communities(), []);
    assert_eq!(bob.engine.view(&room), None);
}

/// What an operation changed is not lost when the archive cannot take it:
/// the next one brings it there, and to the user.
#[tokio::test]
async fn what_the_archive_did_not_take_is_saved_and_told_later() {
    let c = Community::new("open").await;
    let bob = reader(&c, "bob").await;
    let name = StateEvent::new("m.room.name", json!({ "name": "电影会" }));
    c.owner.send_state(&c.space, name).await.unwrap();
    let items = bob.client.sync_once(Duration::ZERO).await.unwrap();
    bob.archive.fail_next_commit();
    let mut failed = 0;
    let mut updates = Vec::new();
    for item in &items {
        match bob.engine.handle(item).await {
            Ok(more) => updates.extend(more),
            Err(_) => failed += 1,
        }
    }
    assert_eq!(failed, 1);
    assert_eq!(updates, []);
    let updates = bob.engine.tick().await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(bob.engine.tick().await.unwrap(), []);
    let bob = bob.restart(&c).await;
    bob.engine.start().await.unwrap();
    assert_eq!(bob.view(&c).name, "电影会");
}

/// What a round changed before something failed is not lost either.
#[tokio::test]
async fn a_round_that_fails_midway_tells_what_it_changed() {
    let c = Community::new("open").await;
    let bob = reader(&c, "bob").await;
    let another = Community::on(c.server.clone(), c.clock.clone(), "open").await;
    bob.engine.join(another.here()).await.unwrap();
    bob.settle().await;
    let bob = bob.restart(&c).await;
    bob.engine.start().await.unwrap();
    let mut spaces = [c.space.clone(), another.space.clone()];
    spaces.sort();
    bob.archive.fail_next_commit();
    bob.engine.tick().await.unwrap_err();
    // The next call tells of the first one, whatever that is about, and the
    // next round begins with the other one.
    let updates = bob.engine.handle(&SyncItem::OwnDevices).await.unwrap();
    assert_eq!(updates, [Update::Changed(spaces[0].clone())]);
    c.clock.advance(RETRY_AFTER);
    let updates = bob.engine.tick().await.unwrap();
    assert_eq!(updates, [Update::Changed(spaces[1].clone())]);
    assert_eq!(bob.engine.next_deadline(), None);
}

/// The invitations of a member can take a minute. Whatever else is due does
/// not wait for those of everybody.
#[tokio::test]
async fn invitations_leave_room_for_what_else_is_due() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let mut members = Vec::new();
    for name in ["carol", "dave", "erin"] {
        let member = c.cross_signed_member(name).await;
        member.engine.apply(c.here(), None).await.unwrap();
        members.push(member.id);
    }
    owner.settle().await;
    knobs.offline_after(0);
    for member in &members {
        let sent = owner.engine.approve(&c.space, member, &()).await.unwrap();
        assert!(sent.stopped.is_some());
        c.server.force_join(&c.space, member).unwrap();
    }
    let now = c.clock.now();
    let waiting: Vec<_> = members.iter().map(|member| (member, now, EVERY)).collect();
    c.write_status(&waiting).await;
    owner.settle().await;
    knobs.online();
    c.clock.set(owner.engine.next_deadline().unwrap());

    // The first member's take ten seconds.
    knobs.limited.store(2, Ordering::SeqCst);
    let begun = c.clock.now();
    with_time(&c.clock, owner.engine.tick()).await.unwrap();
    assert_eq!(c.clock.now(), begun.saturating_add(LIMIT * 2));
    assert_eq!(knobs.history_invites(), 4);
    // The others have their turn with the next call, which is due at once.
    assert!(owner.engine.next_deadline().unwrap() <= c.clock.now());
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 12);
    assert_eq!(owner.engine.next_deadline(), None);
}
