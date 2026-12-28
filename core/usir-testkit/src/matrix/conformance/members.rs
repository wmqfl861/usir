// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of who is in a room. A sync names only the members who wrote
//! what it brings of a room that is new to a device, and those who come and
//! go from then on. The device asks for the others when somebody needs them.

use futures::future::join;

use super::community::lists_until;
use super::gaps::gap_in;
use super::*;

/// More events than a sync gives of a room.
const MANY: usize = 12;

/// `creator` creates a room that has a name, so that the server names no
/// members for an app to call it by. Anybody can join.
async fn named_room(creator: &TestAccount, encrypted: bool) -> RoomId {
    let public = StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }));
    let request = CreateRoom {
        encrypted,
        name: Some("读书会".to_owned()),
        initial_state: vec![public],
        ..CreateRoom::default()
    };
    creator.matrix.create_room(request).await.expect("create room")
}

/// `account` joins `room`, where it needs no invite, and hears of it.
async fn comes_to(harness: &dyn MatrixHarness, account: &TestAccount, room: &RoomId, creator: &TestAccount) {
    let via = [server_of(&creator.user_id)];
    account.matrix.join_via(room, &via).await.expect("join");
    sees_own(harness, account, room, "join").await;
}

async fn sees_own(harness: &dyn MatrixHarness, account: &TestAccount, room: &RoomId, membership: &str) {
    sync_until(harness, account, "the own membership", |item| {
        membership_event(item, room, &account.user_id, membership)
    })
    .await;
}

/// `writer` sets so many topics in `room` that a sync leaves out everything
/// before them. The last one.
async fn much_goes_on(writer: &TestAccount, room: &RoomId, what: &str) -> EventId {
    let mut last = None;
    for n in 0..MANY {
        let topic = StateEvent::new("m.room.topic", json!({ "topic": format!("{what} {n}") }));
        last = Some(writer.matrix.send_state(room, topic).await.expect("set the topic"));
    }
    last.expect("a topic")
}

/// The membership of `user` by the list that `reader` has.
async fn listed(reader: &TestAccount, room: &RoomId, user: &TestAccount) -> Option<Membership> {
    let members = reader.matrix.members(room).await.expect("the members");
    let member = members.iter().find(|member| member.user_id == user.user_id);
    member.map(|member| member.membership)
}

/// The same by the member events that `reader` has.
async fn by_event(reader: &TestAccount, room: &RoomId, user: &TestAccount) -> Option<Membership> {
    let events = reader.matrix.state_events(room, "m.room.member").await;
    let events = events.expect("the member events");
    let event = events
        .iter()
        .find(|event| event.state_key.as_deref() == Some(user.user_id.as_str()))?;
    event.content["membership"].as_str().and_then(Membership::parse)
}

/// The same when `reader` asks for this one alone.
async fn alone(reader: &TestAccount, room: &RoomId, user: &TestAccount) -> Option<Membership> {
    let content = reader.matrix.state(room, "m.room.member", user.user_id.as_str());
    let content = content.await.expect("the member event")?;
    content["membership"].as_str().and_then(Membership::parse)
}

/// A new device finds out who is in a room when somebody wants to know it,
/// whichever way they ask, also about those who have written nothing for
/// long. After the whole list has come a sync says so, once.
pub async fn members_come_when_somebody_needs_them(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let room = named_room(&alice, false).await;
    for account in [&bob, &carol] {
        comes_to(harness, account, &room, &alice).await;
    }
    carol.matrix.leave(&room).await.expect("leave");
    much_goes_on(&alice, &room, "before").await;

    let (join, leave) = (Some(Membership::Join), Some(Membership::Leave));
    for way in ["the list", "the events", "one alone"] {
        let device = harness.new_device(&alice).await;
        first_items_of(harness, &device, &room).await;
        let is_whole = match way {
            "the list" => {
                assert_eq!(listed(&device, &room, &bob).await, join);
                assert_ne!(listed(&device, &room, &carol).await, join);
                true
            }
            "the events" => {
                assert_eq!(by_event(&device, &room, &bob).await, join);
                assert_eq!(by_event(&device, &room, &carol).await, leave);
                true
            }
            _ => {
                assert_eq!(alone(&device, &room, &bob).await, join);
                assert_eq!(alone(&device, &room, &carol).await, leave);
                assert_eq!(alone(&device, &room, &alice).await, join);
                false
            }
        };
        let topic = StateEvent::new("m.room.topic", json!({ "topic": way }));
        let last = alice.matrix.send_state(&room, topic).await.expect("set the topic");
        let told = if is_whole { vec![room.clone()] } else { Vec::new() };
        assert_eq!(lists_until(harness, &device, &last).await, told, "{way}");
        // From then on it has everybody, and the syncs tell of every change.
        assert_eq!(by_event(&device, &room, &carol).await, leave);
        comes_to(harness, &carol, &room, &alice).await;
        sync_until(harness, &device, "who comes", |item| {
            membership_event(item, &room, &carol.user_id, "join")
        })
        .await;
        for (user, now) in [(&bob, join), (&carol, join)] {
            assert_eq!(listed(&device, &room, user).await, now);
            assert_eq!(by_event(&device, &room, user).await, now);
            assert_eq!(alone(&device, &room, user).await, now);
        }
        carol.matrix.leave(&room).await.expect("leave");
        sees_own(harness, &carol, &room, "leave").await;
    }
}

/// A sync that waits for news does not go on waiting once a whole list has
/// come. It tells of the list.
pub async fn a_whole_list_is_news(harness: &dyn MatrixHarness) {
    let (alice, bob) = (harness.new_account().await, harness.new_account().await);
    let room = named_room(&alice, false).await;
    comes_to(harness, &bob, &room, &alice).await;
    much_goes_on(&alice, &room, "before").await;
    let device = harness.new_device(&alice).await;
    first_items_of(harness, &device, &room).await;

    let list = SyncItem::Members { room_id: room.clone() };
    let tells = async {
        for _ in 0..harness.max_syncs() {
            let items = device.matrix.sync_once(Duration::from_secs(60)).await.expect("sync");
            if items.contains(&list) {
                return;
            }
        }
        panic!("no sync tells of the list");
    };
    let ((), found) = join(tells, by_event(&device, &room, &bob)).await;
    assert_eq!(found, Some(Membership::Join));
}

/// Whoever left a room while the account was not in it is not there when the
/// account comes back, although no sync says so and the device had them.
pub async fn who_left_meanwhile_is_not_there(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let carol = harness.new_account().await;
    let room = named_room(&alice, false).await;
    for account in [&carol, &bob] {
        comes_to(harness, account, &room, &alice).await;
    }
    assert_eq!(by_event(&bob, &room, &carol).await, Some(Membership::Join));
    bob.matrix.leave(&room).await.expect("leave");
    sees_own(harness, &bob, &room, "leave").await;
    carol.matrix.leave(&room).await.expect("leave");
    much_goes_on(&alice, &room, "meanwhile").await;

    comes_to(harness, &bob, &room, &alice).await;
    let leave = Some(Membership::Leave);
    assert_eq!(alone(&bob, &room, &carol).await, leave);
    assert_ne!(listed(&bob, &room, &carol).await, Some(Membership::Join));
    assert_eq!(by_event(&bob, &room, &carol).await, leave);
    assert_eq!(listed(&bob, &room, &alice).await, Some(Membership::Join));
}

/// The app ends before it has stored the sync that brought a room, and the
/// next one brings the room as new once more, when it has read who is there
/// already. Who came in between, that sync does not say. The device asks for
/// the whole list again, for whoever goes by the one before. Whom the sync
/// does tell of is known at once.
pub async fn the_list_of_a_room_that_comes_as_new_again_does_too(harness: &dyn MatrixHarness) {
    let [alice, bob, carol, dave] = [
        harness.new_account().await,
        harness.new_account().await,
        harness.new_account().await,
        harness.new_account().await,
    ];
    let (join, ban) = (Some(Membership::Join), Some(Membership::Ban));
    bob.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let bob = harness.restart(bob).await;
    let room = named_room(&alice, false).await;
    comes_to(harness, &dave, &room, &alice).await;
    comes_to(harness, &bob, &room, &alice).await;
    assert_eq!(by_event(&bob, &room, &dave).await, join);

    let bob = harness.reopen(bob).await;
    assert_eq!(by_event(&bob, &room, &dave).await, join);
    comes_to(harness, &carol, &room, &alice).await;
    much_goes_on(&alice, &room, "meanwhile").await;
    alice.matrix.ban(&room, &dave.user_id, None).await.expect("ban");
    // A sync gives nothing yet that came after an event, of any room, that the
    // server is still writing.
    sync_until(harness, &alice, "the ban", |item| {
        membership_event(item, &room, &dave.user_id, "ban")
    })
    .await;
    // For two minutes Synapse gives the answer from before to who asks just
    // the same. The app was closed for longer than that.
    let otherwise = harness.sync_timeout() + Duration::from_millis(1);
    let items = bob.matrix.sync_once(otherwise).await.expect("sync");
    let mut state = state_section(&items, &room).into_iter();
    assert!(state.any(|event| event.event_type == "m.room.create"), "{items:?}");
    let tells_of = |user: &TestAccount, membership: &str| {
        let mut items = items.iter();
        items.any(|item| membership_event(item, &room, &user.user_id, membership).is_some())
    };
    assert!(tells_of(&dave, "ban") && !tells_of(&carol, "join"), "{items:?}");
    assert_eq!(alone(&bob, &room, &dave).await, ban);
    let news = SyncItem::Members { room_id: room.clone() };
    sync_until(harness, &bob, "the list", |item| (*item == news).then_some(())).await;
    assert_eq!(by_event(&bob, &room, &carol).await, join);
    assert_eq!(by_event(&bob, &room, &dave).await, ban);
}

/// A new device sees in the list of a direct chat that the peer has left, or
/// turned the invite down, however much has happened there since: the list of
/// a room without a name has the last ones who left when nobody else is there.
pub async fn new_devices_know_who_left_a_direct_chat(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    for has_joined in [true, false] {
        let room = plain_room(&alice, Vec::new()).await;
        if has_joined {
            invite_and_join(harness, &alice, &bob, &room).await;
        } else {
            alice.matrix.invite(&room, &bob.user_id).await.expect("invite");
            sync_until(harness, &bob, "the invite", |item| invited(item, &room)).await;
        }
        bob.matrix.leave(&room).await.expect("leave");
        for is_long_ago in [false, true] {
            if is_long_ago {
                much_goes_on(&alice, &room, "since").await;
            }
            let device = harness.new_device(&alice).await;
            first_items_of(harness, &device, &room).await;
            let leave = Some(Membership::Leave);
            assert_eq!(listed(&device, &room, &bob).await, leave, "{has_joined}, {is_long_ago}");
        }
    }
}

/// A member of whom the device has heard nothing writes, and the sync leaves
/// the message out. When the device fetches it, the next sync asks for the
/// member's identity, and [`MatrixGateway::room_keys`] says that there is more
/// to know about the message.
pub async fn senders_in_a_gap_are_known_after_the_next_sync(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let room = named_room(&operator, true).await;
    comes_to(harness, &carol, &room, &operator).await;
    much_goes_on(&operator, &room, "before").await;
    comes_to(harness, &bob, &room, &operator).await;
    sync_until(harness, &carol, "bob's join", |item| {
        membership_event(item, &room, &bob.user_id, "join")
    })
    .await;
    set_rule(harness, &carol, &room, its_own_space(&room)).await;
    let sent = send_text(&carol, &room, "hello").await;
    let last = much_goes_on(&operator, &room, "after").await;

    let mut keys = bob.matrix.room_keys();
    let mut left_out = None;
    for _ in 0..harness.max_syncs() {
        let items = bob.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        let named = items.iter().filter_map(|item| match item {
            SyncItem::State(event) | SyncItem::Timeline(event) => Some(&event.sender),
            _ => None,
        });
        assert!(!named.into_iter().any(|user| *user == carol.user_id), "{items:?}");
        left_out = left_out.or_else(|| gap_in(&items, &room));
        if items.iter().any(|item| timeline_event(item, &last).is_some()) {
            break;
        }
    }
    let gap = left_out.expect("messages are missing");
    let page = bob.matrix.fill_gap(&room, &gap, 100).await.expect("fill the gap");
    let mut read = page.events.into_iter().find(|event| event.event_id == sent);
    let mut read = read.take().expect("carol's message");
    assert_eq!(read.content["body"], "hello");
    let room_key = room_key_of(&read);
    assert_eq!(sender_of(read.clone()), (Some(carol.device_id()), None));

    let carols = carol.crypto.own_cross_signing().await.expect("carol's own").master_key;
    assert!(carols.is_some());
    for _ in 0..harness.max_syncs() {
        if sender_of(read.clone()).1.is_some() {
            break;
        }
        bob.matrix.sync_once(Duration::ZERO).await.expect("sync");
        read = bob.matrix.look_again(&read).await.expect("look again");
    }
    assert_eq!(sender_of(read), (Some(carol.device_id()), carols));
    let mut told = Vec::new();
    while let Some(Some(more)) = keys.next().now_or_never() {
        told.extend(more);
    }
    assert!(told.contains(&(room, room_key)), "{told:?}");
}
