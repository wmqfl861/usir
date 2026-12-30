// SPDX-License-Identifier: AGPL-3.0-only

//! What the engine makes of rooms that the server deleted while the phone
//! was off, as it does with those of a dissolved community. For those that
//! it lost see [`super::comeback`].

use usir_types::matrix::ROOM_LIST_INTERVAL;

use super::*;

impl Member {
    /// The phone was off for `away`; now it goes through the news, and
    /// compares its rooms with the server's list.
    pub(super) async fn comes_back(&self, community: &Community, away: Duration) -> Vec<Update> {
        community.clock.advance(away);
        let mut updates = self.settle().await;
        updates.extend(self.settle().await);
        updates
    }

    async fn hears_gone(&self, room: &RoomId) -> Vec<Update> {
        let room_id = room.clone();
        self.engine.handle(&SyncItem::Gone { room_id }).await.unwrap()
    }
}

/// Alice in an open community of her own server.
async fn alice_in(c: &Community) -> Member {
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;
    assert_eq!(alice.view(c).state, CommunityState::Member);
    alice
}

#[tokio::test]
async fn a_community_deleted_while_the_phone_was_off_shows_as_dissolved() {
    for closed in [false, true] {
        let c = Community::new("open").await;
        let other = Community::on(c.server.clone(), c.clock.clone(), "open").await;
        let mut alice = alice_in(&c).await;
        alice.engine.join(other.here()).await.unwrap();
        alice.settle().await;

        for room in c.rooms.values().chain([&c.space]) {
            c.server.delete_room(room).unwrap();
        }
        if closed {
            alice = alice.restart(&c).await;
            alice.engine.begin().await.unwrap();
            // All the server says is that the account is not in it.
            assert_eq!(alice.view(&c).state, CommunityState::Member);
        }
        // Nobody can tell that from a loss before the community's server says
        // that the account is not in there.
        assert_eq!(alice.comes_back(&c, ROOM_LIST_INTERVAL).await, []);
        assert_eq!(alice.view(&c).state, CommunityState::Member);
        let updates = alice.engine.tick().await.unwrap();
        assert_eq!(
            updates,
            [Update::Changed(c.space.clone())],
            "the app was closed: {closed}"
        );
        let gone = alice.view(&c);
        assert_eq!(gone.state, CommunityState::Dissolved { at: None });
        assert_eq!((gone.since, gone.actions.len()), (None, 0));
        // What the phone holds stays.
        assert_eq!((gone.name.as_str(), gone.channels.len()), ("读书会", CHANNELS.len()));
        for channel in &gone.channels {
            assert_eq!(channel.access, ChannelAccess::NotJoined, "{}", channel.key);
        }
        assert_eq!(alice.view(&other).state, CommunityState::Member);

        let alice = alice.restart(&c).await;
        alice.engine.begin().await.unwrap();
        alice.settle().await;
        assert_eq!(alice.view(&c), gone);
        assert_eq!(alice.view(&other).state, CommunityState::Member);
    }
}

/// The app was closed right after joining, and what came next is all over by
/// the time it opens again: no sync ever says a word about the community.
#[tokio::test]
async fn a_community_deleted_before_the_first_sync_shows_as_dissolved() {
    for closed in [false, true] {
        let c = Community::new("open").await;
        let mut alice = c.member("alice").await;
        alice.settle().await;
        alice.engine.join(c.here()).await.unwrap();
        for room in c.rooms.values().chain([&c.space]) {
            c.server.delete_room(room).unwrap();
        }
        // The app asks for the space when it opens. Its server has none, and
        // the device never heard of one.
        let mut state = CommunityState::Member;
        if closed {
            alice = alice.restart(&c).await;
            alice.engine.begin().await.unwrap();
            state = CommunityState::Left;
        }
        assert_eq!(alice.view(&c).state, state);
        alice.comes_back(&c, ROOM_LIST_INTERVAL).await;
        alice.engine.tick().await.unwrap();
        let state = alice.view(&c).state;
        assert_eq!(state, CommunityState::Dissolved { at: None }, "closed: {closed}");
    }
}

/// On a new phone that has not had a sync yet the user came in and left again,
/// there or on another device, and the app was closed before it had stored
/// that. The first sync says nothing of it: the phone asks the server.
#[tokio::test]
async fn a_community_left_before_the_first_sync_shows_as_left() {
    for (mode, left_here) in [("open", true), ("open", false), ("approval", true), ("approval", false)] {
        let c = Community::new(mode).await;
        let alice = c.member("alice").await;
        if mode == "approval" {
            c.invites(&alice.id).await;
        }
        alice.engine.join(c.here()).await.unwrap();
        let elsewhere = c.server.logged_in_client("alice").await;
        let device: &dyn MatrixGateway = if left_here { &*alice.client } else { &elsewhere };
        device.leave(&c.space).await.unwrap();
        let alice = alice.restart(&c).await;
        alice.engine.begin().await.unwrap();
        for _ in 0..3 {
            let now = membership_in(&c.owner, &c.space, &alice.id).await;
            let shown = (now, alice.view(&c).state);
            assert_eq!(
                shown,
                (Some(Membership::Leave), CommunityState::Left),
                "{mode}, {left_here}"
            );
            alice.settle().await;
            alice.engine.tick().await.unwrap();
        }
    }
}

/// Nobody was let in when the app tried, and the community goes on all the
/// same.
#[tokio::test]
async fn a_community_that_is_still_there_can_be_joined_again() {
    for anew_here in [true, false] {
        let c = Community::new("open").await;
        let (alice, knobs) = c.flaky_member("alice").await;
        alice.engine.join(c.here()).await.unwrap();
        c.reconcile_join(&alice.id);
        alice.settle().await;
        let member = alice.view(&c);
        assert_eq!(member.state, CommunityState::Member);
        knobs.refuse([&c.space]);
        alice.hears_gone(&c.space).await;
        alice.engine.tick().await.unwrap();
        assert_eq!(alice.view(&c).state, CommunityState::Left);

        knobs.refuse([]);
        c.clock.advance(Duration::from_secs(60));
        alice.client.leave(&c.space).await.unwrap();
        if anew_here {
            alice.engine.join(c.here()).await.unwrap();
        } else {
            alice.client.join_via(&c.space, &[SERVER.to_owned()]).await.unwrap();
        }
        alice.settle().await;
        assert_eq!(alice.view(&c), member, "joined on this device: {anew_here}");
    }
}

#[tokio::test]
async fn what_is_known_of_the_end_stays_when_the_rooms_go() {
    // Left on this device, and the rooms went before a sync said so.
    let c = Community::new("open").await;
    let alice = alice_in(&c).await;
    alice.engine.leave(&c.space).await.unwrap();
    let left = alice.view(&c);
    assert_eq!(left.state, CommunityState::Left);
    alice.hears_gone(&c.space).await;
    assert_eq!(alice.view(&c), left);

    // Removed.
    let alice = alice_in(&c).await;
    c.owner.kick(&c.space, &alice.id, Some("刷屏")).await.unwrap();
    alice.settle().await;
    let removed = alice.view(&c);
    assert_eq!(removed.state, CommunityState::Removed { by_operator: false });
    alice.hears_gone(&c.space).await;
    assert_eq!(alice.view(&c), removed);

    // The space said when it was dissolved.
    let alice = alice_in(&c).await;
    let at = c.clock.now();
    let marker = StateEvent::new(events::DISSOLVED, json!({ "v": 1, "dissolved_ts": at.as_millis() }));
    c.service.send_state(&c.space, marker).await.unwrap();
    alice.settle().await;
    alice.hears_gone(&c.space).await;
    assert_eq!(alice.view(&c).state, CommunityState::Dissolved { at: Some(at) });
}

#[tokio::test]
async fn a_deleted_channel_leaves_the_rest_of_the_community() {
    let c = Community::new("open").await;
    let alice = alice_in(&c).await;
    c.server.delete_room(c.room("talk")).unwrap();
    assert_eq!(alice.comes_back(&c, ROOM_LIST_INTERVAL).await, []);
    let updates = alice.engine.tick().await.unwrap();
    assert_eq!(updates, [Update::Changed(c.space.clone())]);
    let view = alice.view(&c);
    assert_eq!(view.state, CommunityState::Member);
    for (key, ..) in CHANNELS {
        let joined = matches!(alice.access(&c, key), ChannelAccess::Joined { .. });
        assert_eq!(joined, key != "talk", "{key}");
    }
    let alice = alice.restart(&c).await;
    alice.engine.begin().await.unwrap();
    assert_eq!(alice.view(&c), view);
}

#[tokio::test]
async fn other_rooms_that_go_do_not_concern_it() {
    let c = Community::new("open").await;
    let alice = alice_in(&c).await;
    let (chat, _) = c.direct_chat(&alice, "bob").await;
    c.server.delete_room(&chat).unwrap();
    assert_eq!(alice.comes_back(&c, ROOM_LIST_INTERVAL).await, []);
}
