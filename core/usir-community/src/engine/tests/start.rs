// SPDX-License-Identifier: AGPL-3.0-only

//! A phone shows its communities before it has heard from any server, and
//! catches up with them piece by piece.

use super::*;

/// A member of an open community on their own server, in every channel.
pub(super) async fn reader(c: &Community, localpart: &str) -> Member {
    let member = c.member(localpart).await;
    member.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&member.id);
    member.settle().await;
    member
}

/// The name of `user` that `member` sees at a message of theirs.
fn name_of(member: &Member, c: &Community, user: &UserId) -> Option<String> {
    let sender = member.engine.sender(&c.space, user);
    sender.and_then(|sender| sender.display_name)
}

/// Whether the engine of `member` knows that `user` is in the community.
fn knows(member: &Member, c: &Community, user: &UserId) -> bool {
    let sender = member.engine.sender(&c.space, user).expect("followed");
    sender.role.is_some()
}

/// First they show as the archive has them, then with everybody's name, as
/// the last sync left them. What has changed since comes with the next one.
#[tokio::test]
async fn a_start_waits_for_no_server() {
    let c = Community::new("open").await;
    let (eve, bob) = (reader(&c, "eve").await, reader(&c, "bob").await);
    eve.engine.set_nickname(&c.space, Some("夏娃")).await.unwrap();
    bob.settle().await;
    let before = bob.view(&c);
    eve.engine.set_nickname(&c.space, Some("小夏")).await.unwrap();
    let knobs = Knobs::default();
    let bob = bob.restart_flaky(&c, &knobs).await;
    let updates = bob.engine.start().await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(bob.view(&c), before);
    assert_eq!(bob.rules(&c), OPEN);
    assert_eq!(name_of(&bob, &c, &eve.id), None);

    let updates = bob.engine.recall().await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(bob.engine.recall().await, None);
    assert_eq!(bob.view(&c), before);
    assert_eq!(name_of(&bob, &c, &eve.id).as_deref(), Some("夏娃"));

    // Nor is there anything to ask for once there is a network.
    assert_eq!(bob.engine.next_deadline(), Some(c.clock.now()));
    assert_eq!(bob.engine.tick().await.unwrap(), []);
    assert_eq!(bob.engine.next_deadline(), None);
    bob.settle().await;
    assert_eq!(name_of(&bob, &c, &eve.id).as_deref(), Some("小夏"));
    assert_eq!(knobs.states_read(), []);
}

pub(super) fn name(name: &str) -> StateEvent {
    StateEvent::new("m.room.name", json!({ "name": name }))
}

/// Each community is read once, by whatever comes first, and what the app did
/// meanwhile is not undone. The device has all of it.
#[tokio::test]
async fn a_community_is_read_once_after_a_start() {
    let c = Community::new("open").await;
    let (eve, bob) = (reader(&c, "eve").await, reader(&c, "bob").await);
    let knobs = Knobs::default();
    for first in ["tick", "handle", "leave"] {
        let phone = bob.restart_flaky(&c, &knobs).await;
        phone.engine.start().await.unwrap();
        match first {
            "tick" => assert!(changed(&phone.engine.tick().await.unwrap(), &c.space)),
            "handle" => {
                c.owner.send_state(&c.space, name("电影会")).await.unwrap();
                phone.settle().await;
                assert_eq!(phone.view(&c).name, "电影会");
            }
            _ => {
                phone.engine.leave(&c.space).await.unwrap();
            }
        }
        let before = (phone.view(&c), phone.engine.members(&c.space));
        assert_eq!(phone.engine.recall().await, Some(Vec::new()), "{first}");
        assert_eq!(phone.engine.recall().await, None);
        assert_eq!((phone.view(&c), phone.engine.members(&c.space)), before, "{first}");
        assert_eq!(knows(&phone, &c, &eve.id), first != "leave", "{first}");
        assert_eq!(knobs.states_read(), [], "{first}");
    }
}

/// Whoever comes to a community sees it as it is, not as the device has it
/// from the last time that they were in.
#[tokio::test]
async fn who_comes_back_sees_what_has_changed() {
    for joins in [true, false] {
        let c = Community::new("open").await;
        let bob = reader(&c, "bob").await;
        c.owner.kick(&c.space, &bob.id, None).await.unwrap();
        c.owner.send_state(&c.space, name("电影会")).await.unwrap();
        if joins {
            bob.engine.join(c.here()).await.unwrap();
        } else {
            c.server.force_join(&c.space, &bob.id).unwrap();
            bob.engine.adopt(c.here()).await.unwrap();
        }
        assert_eq!(bob.view(&c).name, "电影会");
    }
}

/// The server did not answer when the account came back, and to the device it
/// is still out.
#[tokio::test]
async fn a_community_joined_again_is_not_the_one_that_was_left() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.engine.join(c.here()).await.unwrap();
    bob.settle().await;
    bob.engine.leave(&c.space).await.unwrap();
    bob.settle().await;
    c.owner.send_state(&c.space, name("电影会")).await.unwrap();
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    bob.engine.join(c.here()).await.unwrap();
    knobs.state_unreadable.store(false, Ordering::SeqCst);
    c.clock.advance(RETRY_AFTER);
    bob.engine.tick().await.unwrap();
    let view = bob.view(&c);
    assert_eq!((view.state, &*view.name), (CommunityState::Member, "电影会"));
}

/// The server has all of a community that the phone's own store cannot give.
#[tokio::test]
async fn a_community_that_the_phone_cannot_read_comes_from_the_server() {
    let c = Community::new("open").await;
    let (eve, bob) = (reader(&c, "eve").await, reader(&c, "bob").await);
    let knobs = Knobs::default();
    knobs.unreadable.lock().unwrap().insert("m.room.topic");
    let bob = bob.restart_flaky(&c, &knobs).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(knobs.states_read(), std::slice::from_ref(&c.space));
    assert!(knows(&bob, &c, &eve.id));
    assert_eq!(bob.engine.next_deadline(), None);
}

/// Each question to a server that does not answer takes its time, and a new
/// phone may have dozens of communities from a backup.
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
    let bob = bob.new_flaky_phone(&c, bob.backup().await, &knobs).await;
    let mut asked = Vec::new();
    for round in 0..5 {
        if round > 0 {
            bob.engine.tick().await.unwrap();
        }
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
/// phone hears of first, while the server says nothing but in its syncs.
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
        let members = bob.engine.members(&c.space).unwrap();
        assert!(members.iter().any(|member| member.role == Role::Owner));
        assert_eq!(bob.engine.next_deadline(), None);
    };
    shown(&bob);
    let bob = bob.restart_flaky(&c, &knobs).await;
    bob.engine.begin().await.unwrap();
    shown(&bob);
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
    // With the first event of a member the phone also gets the one of their
    // membership.
    c.owner.send_state(&c.space, name("诗会")).await.unwrap();
    bob.settle().await;
    c.owner.send_state(&c.space, name("电影会")).await.unwrap();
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
