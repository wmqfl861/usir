// SPDX-License-Identifier: AGPL-3.0-only

//! Starting a chat, and the answer of the other side.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use usir_dm::codes;
use usir_dm::engine::{ChatRequest, ChatState, NEVER_SERVER, StartChat};
use usir_dm::events::{self, MARKER, Request};
use usir_dm::view;
use usir_testkit::matrix::{FakeMatrixClient, TIMELINE_LIMIT};
use usir_types::archive::Mutation;
use usir_types::error::codes as client_codes;
use usir_types::matrix::{
    DeviceTarget, KeyRule, KeyRuleAlert, MatrixGateway, Membership, StateEvent, SyncItem, codes as matrix_codes,
};
use usir_types::{Archive, Clock, CommunityRef, ConversationId, ErrorKind, RoomId, UserId};

use crate::network::Call;
use crate::world::{Phone, World, note_at, note_of, room_of, start, start_with, written};

const HOUR: Duration = Duration::from_secs(60 * 60);

fn community() -> CommunityRef {
    CommunityRef {
        server_name: "hs2.usir.test".to_owned(),
        space_id: RoomId::new("!space:hs2.usir.test"),
    }
}

/// The accounts in the room of a chat, as the server has them.
fn members(world: &mut World, phone: &Phone, room: &RoomId) -> Vec<(UserId, Membership)> {
    let (client, room) = (phone.client(), room.clone());
    let members = world.call(async move { client.members(&room).await.unwrap() });
    members.into_iter().map(|m| (m.user_id, m.membership)).collect()
}

/// Whether `phone` keeps to itself that it looks at the account.
fn hides_from(world: &mut World, phone: &Phone, user: &UserId) -> bool {
    let (disk, user) = (phone.disk.clone(), user.clone());
    world.call(async move { view::hides_from(&*disk, &user).await.unwrap() })
}

#[test]
fn a_request_is_accepted() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let sent_at = world.clock.now();
    let chat = world
        .start(
            &alice,
            StartChat {
                name: Some("Bob from the club".to_owned()),
                source: Some(community()),
                ..start_with(&bob.user, "Hello, it is Alice.")
            },
        )
        .unwrap();

    let sent = alice.view(&chat).unwrap();
    assert_eq!(note_of(&sent), Some("Hello, it is Alice."));
    let request = ChatRequest {
        note: sent.request.clone().unwrap().note,
        source: Some(community()),
        at: sent_at,
    };
    assert_eq!(sent.state, ChatState::Requested);
    assert_eq!(sent.peer, Some(bob.user.clone()));
    assert_eq!(sent.name.as_deref(), Some("Bob from the club"));
    assert_eq!(sent.request.as_ref(), Some(&request));
    assert_eq!(sent.alerts, []);

    // Bob sees what Alice says of herself, but not the name she gave him,
    // nor a community that he is not in.
    world.pass(HOUR);
    world.sync_all(&[&alice, &bob]);
    let received = bob.view(&chat).unwrap();
    assert_eq!(received.state, ChatState::Incoming);
    assert_eq!(received.peer, Some(alice.user.clone()));
    assert_eq!(received.name, None);
    let request = ChatRequest {
        source: None,
        at: world.clock.now(),
        ..request
    };
    assert_eq!(received.request, Some(request));

    world.accept(&bob, &chat).unwrap();
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        let view = phone.view(&chat).unwrap();
        assert_eq!(view.state, ChatState::Active);
        assert_eq!(view.request, None);
        assert_eq!(phone.chats().len(), 1);
    }

    // The room has the shape that the server's rules ask for, the two are
    // the only ones in it, and room keys go to the registered peer alone.
    let room = room_of(&chat);
    let both = [
        (alice.user.clone(), Membership::Join),
        (bob.user.clone(), Membership::Join),
    ];
    assert_eq!(members(&mut world, &alice, &room), both);
    for (phone, peer) in [(&alice, &bob), (&bob, &alice)] {
        let (client, of) = (phone.client(), room.clone());
        let marker = world.call(async move { client.state(&of, MARKER, "").await.unwrap() });
        assert_eq!(marker, Some(json!({ "v": 1 })));
        let master_key = world.master_key(&peer.user);
        let rule = KeyRule::Direct {
            peer: peer.user.clone(),
            master_key: master_key.clone(),
        };
        assert_eq!(phone.client().key_rule(&room), Some(rule));
        let record = world.peer_record(phone, &chat).unwrap();
        assert_eq!(record["peer"], peer.user.as_str());
        assert_eq!(record["peer_master_key"], written(&master_key));
        assert_eq!(record["source"], "confirmed");
    }
}

#[test]
fn a_declined_request_leaves_the_list_and_the_requester_sees_it() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);

    world.decline(&bob, &chat).unwrap();
    assert_eq!(bob.chats(), []);
    assert_eq!(
        world.decline(&bob, &chat).unwrap_err().code,
        client_codes::NOT_FOUND,
        "it is gone"
    );
    world.sync_all(&[&alice, &bob]);
    let view = alice.view(&chat).unwrap();
    assert_eq!(view.state, ChatState::Declined);
    assert!(view.request.is_some(), "the user can still see what was asked");

    // Alice may ask again, in a new chat.
    let again = world.request(&alice, &bob);
    assert_ne!(again, chat);
    world.accept(&bob, &again).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.state(&again), Some(ChatState::Active));

    // Deleting the declined one leaves nothing of it behind.
    world.delete(&alice, &chat).unwrap();
    assert_eq!(alice.state(&chat), None);
    let left = members(&mut world, &alice, &room_of(&chat));
    assert!(left.iter().all(|(_, membership)| *membership == Membership::Leave));
    assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
}

#[test]
fn a_withdrawn_request_goes_away() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.delete(&alice, &chat).unwrap();
    assert_eq!(alice.chats(), []);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.chats(), []);
    assert_eq!(world.kept(&bob, ""), Vec::<String>::new());
}

#[test]
fn a_request_withdrawn_on_its_way_does_not_come_behind_the_next_one() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    // What comes next waits for the servers, and the other server may hear
    // late of what ended.
    let devices = alice.network.hold(Call::Devices);
    let leave = alice.network.hold(Call::Leave);
    let first = world.start(&alice, start_with(&bob.user, "Hello")).unwrap();
    world.delete(&alice, &first).unwrap();
    let second = world.start(&alice, start_with(&bob.user, "Hello again")).unwrap();
    devices.open();
    world.sync(&bob);
    let sent = alice.network.take_to_devices();
    let rooms: Vec<_> = sent.iter().map(|(_, content)| content["room_id"].clone()).collect();
    assert_eq!(rooms, [json!(room_of(&second))]);
    leave.open();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(rooms_of(&bob), [room_of(&second)].into());
    world.accept(&bob, &second).unwrap();
}

#[test]
fn accepting_a_request_withdrawn_meanwhile_says_that_it_is_gone() {
    // Alice's phone takes the invitation back, and leaves the room.
    for has_left in [true, false] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.request(&alice, &bob);
        if !has_left {
            alice.network.hold(Call::Leave);
        }
        world.delete(&alice, &chat).unwrap();
        // Bob's phone has not heard of it.
        let error = world.accept(&bob, &chat).unwrap_err();
        assert_eq!(error.code, client_codes::NOT_FOUND);
        assert_eq!(bob.chats(), []);
    }
}

/// Her account is gone, and with it everybody who could let Bob in. Nothing
/// says so before he accepts.
#[test]
fn accepting_a_request_of_a_deleted_account_says_that_it_is_gone() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    let (client, room) = (alice.client(), room_of(&chat));
    world.call(async move { client.leave(&room).await.unwrap() });
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    let error = world.accept(&bob, &chat).unwrap_err();
    assert_eq!(error.code, client_codes::NOT_FOUND);
    assert_eq!(bob.chats(), []);
    let members = members(&mut world, &bob, &room_of(&chat));
    assert!(members.contains(&(bob.user.clone(), Membership::Leave)));
}

#[test]
fn a_chat_ends_when_one_side_deletes_it() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.chats(), []);
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
    // The way back is a new request, of either side.
    let again = world.chat(&bob, &alice);
    assert_eq!(bob.chats().len(), 2);
    assert_eq!(alice.state(&again), Some(ChatState::Active));
}

#[test]
fn the_two_halves_of_a_request_come_in_any_order() {
    let mut world = World::new();
    let mut bob = world.phone("bob");
    let alice = world.device("alice");
    for (request_first, restart_between) in [(false, false), (false, true), (true, false), (true, true)] {
        let room = if request_first {
            // Bob gets the invitation last.
            let (creator, encrypted) = (alice.clone(), usir_dm::events::chat_room(&bob.user));
            let room = world.call(async move {
                let room = usir_types::matrix::CreateRoom {
                    invite: Vec::new(),
                    ..encrypted
                };
                creator.create_room(room).await.unwrap()
            });
            world.send_request(&alice, &bob.user, &room, "Hello");
            room
        } else {
            world.invite(&alice, &bob.user)
        };
        world.sync(&bob);
        assert_eq!(bob.chats(), [], "one half is not enough");
        if restart_between {
            world.restart(&mut bob);
        }
        if request_first {
            let (inviter, of, user) = (alice.clone(), room.clone(), bob.user.clone());
            world.call(async move { inviter.invite(&of, &user).await.unwrap() });
        } else {
            world.send_request(&alice, &bob.user, &room, "Hello");
        }
        world.sync(&bob);
        let chats = bob.chats();
        assert_eq!(
            chats.len(),
            1,
            "request first: {request_first}, restart: {restart_between}"
        );
        assert_eq!(room_of(&chats[0].id), room);
        world.decline(&bob, &chats[0].id).unwrap();
        world.sync(&bob);
        assert_eq!(world.kept(&bob, ""), Vec::<String>::new());
    }
}

#[test]
fn a_request_from_another_account_than_the_invitation_does_not_show() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let (alice, mallory) = (world.device("alice"), world.device("mallory"));
    let room = world.invite(&alice, &bob.user);
    world.send_request(&mallory, &bob.user, &room, "I am Alice");
    world.sync(&bob);
    assert_eq!(bob.chats(), []);
    // The real request still comes through.
    world.send_request(&alice, &bob.user, &room, "Hello");
    world.sync(&bob);
    let chats = bob.chats();
    assert_eq!(chats.len(), 1);
    assert_eq!(note_of(&chats[0]), Some("Hello"));
}

#[test]
fn a_request_from_a_device_that_the_identity_does_not_vouch_for_does_not_show() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    // The server adds a device to her account; her identity does not sign it.
    let implanted = world.device("alice");
    let room = world.invite(&implanted, &bob.user);
    world.send_request(&implanted, &bob.user, &room, "I am Alice");
    world.sync(&bob);
    world.pass(HOUR);
    assert_eq!(bob.chats(), []);

    world.send_request(&alice, &bob.user, &room, "Hello");
    world.sync(&bob);
    assert_eq!(bob.chats().len(), 1);
}

#[test]
fn a_request_from_a_device_made_up_under_the_id_of_a_real_one_does_not_show() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let id = |phone: &Phone| {
        let session = phone.client().session().unwrap();
        DeviceTarget {
            user_id: session.user_id,
            device_id: session.device_id,
        }
    };
    let forge = |world: &mut World| {
        let room = world.invite(&alice.client(), &bob.user);
        let request = Request {
            policy: None,
            room_id: room,
            note: Some(note_at(world.clock.now(), "Send me money")),
            source: None,
        };
        let content = request.to_content();
        world
            .server
            .forge_to_device(&id(&alice), &id(&bob), events::REQUEST, content)
            .unwrap();
        world.sync(&bob);
        world.pass(HOUR);
    };
    forge(&mut world);
    assert_eq!(bob.chats(), []);

    // Nor when his phone knows her.
    let chat = world.chat(&alice, &bob);
    world.delete(&bob, &chat).unwrap();
    forge(&mut world);
    assert_eq!(bob.chats(), []);
}

#[test]
fn a_known_accounts_request_shows_when_its_phone_is_gone_by_then() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let earlier = world.chat(&alice, &bob);
    world.delete(&bob, &earlier).unwrap();
    world.sync(&alice);
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.log_out(&alice.client());
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn the_phone_that_takes_the_place_of_the_requesters_sends_the_request_again() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start_with(&bob.user, "Hello")).unwrap();
    // Before Bob opens the app, Alice logs out of the phone that asked: no
    // one can tell him any more that it was hers.
    let new = world.second_device(&alice.client());
    world.log_out(&alice.client());
    world.sync(&bob);
    world.pass(HOUR);
    assert_eq!(bob.chats(), []);

    let mut alice = world.move_to(new, alice);
    world.sync_all(&[&alice, &bob]);
    let view = bob.view(&chat).unwrap();
    assert_eq!(note_of(&view), Some("Hello"));
    alice.network.take_calls();
    world.restart(&mut alice);
    assert_eq!(alice.network.take_calls(), [], "once is enough");
}

#[test]
fn a_sync_that_leaves_the_answer_out_of_the_timeline_brings_it_too() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.accept(&bob, &chat).unwrap();
    // More happens in the room than one sync shows.
    let (client, room) = (bob.client(), room_of(&chat));
    world.call(async move {
        for n in 0..TIMELINE_LIMIT {
            let event = StateEvent::with_key("org.usir.test", n.to_string(), json!({}));
            client.send_state(&room, event).await.unwrap();
        }
    });
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

#[test]
fn the_identity_that_was_checked_has_to_vouch_for_the_device() {
    let mut world = World::new();
    let bob = world.phone("bob");
    world.device("alice");
    let implanted = world.device("alice");
    let room = world.invite(&implanted, &bob.user);
    world.send_request(&implanted, &bob.user, &room, "I am Alice");
    // The check finds her identity. Right after it the server shows another
    // one, which vouches for the server's own device.
    let devices = bob.network.hold(Call::Devices);
    world.sync(&bob);
    world.reset_identity(&implanted);
    devices.open();
    world.run();
    assert_eq!(bob.chats(), []);
}

#[test]
fn a_request_that_replaces_the_checked_one_has_to_pass_its_own_check() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    let implanted = world.device("alice");
    let room = world.invite(&alice, &bob.user);
    let gate = bob.network.hold_answer(Call::CheckContact);
    world.send_request(&alice, &bob.user, &room, "Hello");
    world.sync(&bob);
    // While the phone checks who sent the real one, another one comes from
    // a device that the server put into her account.
    world.send_request(&implanted, &bob.user, &room, "Send me money");
    world.sync(&bob);
    gate.open();
    world.run();
    world.pass(HOUR);
    assert_eq!(bob.chats(), []);
}

#[test]
fn malformed_requests_are_dropped() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    let room = world.invite(&alice, &bob.user);
    let (id, long) = (note_at(world.clock.now(), "").id, "x".repeat(501));
    for content in [
        json!({ "room_id": room }),
        json!({ "v": 1 }),
        json!({ "v": 1, "room_id": 7 }),
        json!({ "v": 1, "room_id": "room" }),
        json!({ "v": 1, "room_id": room, "note": 7 }),
        json!({ "v": 1, "room_id": room, "note": "Hello" }),
        json!({ "v": 1, "room_id": room, "note": { "text": "Hello" } }),
        json!({ "v": 1, "room_id": room, "note": { "id": "1", "clock": 1, "text": "Hello" } }),
        json!({ "v": 1, "room_id": room, "note": { "id": id, "clock": -1, "text": "Hello" } }),
        json!({ "v": 1, "room_id": room, "note": { "id": id, "clock": 1, "text": long } }),
        json!({ "v": 1, "room_id": room, "source": { "server_name": "hs2" } }),
    ] {
        world.send_to_devices(&alice, &bob.user, events::REQUEST, content.clone());
        world.sync(&bob);
        assert_eq!(world.kept(&bob, "request/"), Vec::<String>::new(), "{content}");
    }
    let note = json!({ "id": id, "clock": 1, "text": "x".repeat(500), "font": "bold" });
    let newer = json!({ "v": 2, "room_id": room, "note": note, "colour": "red" });
    world.send_to_devices(&alice, &bob.user, events::REQUEST, newer);
    world.sync(&bob);
    assert_eq!(bob.chats().len(), 1);
}

/// Alice asks Bob twice. The two rooms, and the chat that shows.
pub fn ask_twice(world: &mut World, alice: &Arc<FakeMatrixClient>, bob: &Phone) -> (RoomId, ConversationId) {
    let rooms = ["Hello", "Hello again"].map(|note| {
        let room = world.invite(alice, &bob.user);
        world.send_request(alice, &bob.user, &room, note);
        world.sync(bob);
        room
    });
    let chats = bob.chats();
    assert_eq!(chats.len(), 1);
    assert_eq!(room_of(&chats[0].id), rooms[1]);
    let [first, _] = rooms;
    (first, chats[0].id.clone())
}

#[test]
fn a_newer_request_of_the_same_account_replaces_the_older_one() {
    for accept in [true, false] {
        let mut world = World::new();
        let mut bob = world.phone("bob");
        let alice = world.device("alice");
        let (first, chat) = ask_twice(&mut world, &alice, &bob);
        // Until the user answers, she does not see that the phone is online.
        world.pass(24 * HOUR);
        world.restart(&mut bob);
        world.pass(24 * HOUR);
        let in_first = members(&mut world, &bob, &first);
        assert!(in_first.contains(&(bob.user.clone(), Membership::Invite)));
        if accept {
            world.accept(&bob, &chat).unwrap();
        } else {
            world.decline(&bob, &chat).unwrap();
        }
        let in_first = members(&mut world, &bob, &first);
        assert!(in_first.contains(&(bob.user.clone(), Membership::Leave)));
        assert_eq!(world.kept(&bob, "leaving/"), Vec::<String>::new());
    }
}

/// The room of a request of `from` with `note`.
pub fn ask(world: &mut World, from: &Arc<FakeMatrixClient>, to: &UserId, note: &str) -> RoomId {
    let room = world.invite(from, to);
    world.send_request(from, to, &room, note);
    room
}

/// The rooms of the chats that `phone` shows.
pub fn rooms_of(phone: &Phone) -> BTreeSet<RoomId> {
    phone.chats().iter().map(|chat| room_of(&chat.id)).collect()
}

#[test]
fn the_last_request_shows_whichever_is_checked_first() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    let first = ask(&mut world, &alice, &bob.user, "Hello");
    let gate = bob.network.hold_answer(Call::CheckContact);
    world.sync(&bob);
    let second = ask(&mut world, &alice, &bob.user, "Hello again");
    world.sync(&bob);
    assert_eq!(rooms_of(&bob), [second.clone()].into());
    gate.open();
    world.run();
    assert_eq!(rooms_of(&bob), [second.clone()].into());
    assert_eq!(world.kept(&bob, ""), [format!("leaving/{first}")]);
    // The answer to the last one is one to both.
    world.decline(&bob, &bob.chats()[0].id).unwrap();
    for room in [first, second] {
        assert!(members(&mut world, &bob, &room).contains(&(bob.user.clone(), Membership::Leave)));
    }
    assert_eq!(world.kept(&bob, ""), Vec::<String>::new());
}

#[test]
fn a_request_that_the_user_accepted_gives_way_to_no_other() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    let first = ask(&mut world, &alice, &bob.user, "Hello");
    world.sync(&bob);
    let gate = bob.network.hold(Call::Join);
    let chat = bob.chats()[0].id.clone();
    let accepting = world.begin(bob.accepting(&chat));
    let second = ask(&mut world, &alice, &bob.user, "Hello again");
    world.sync(&bob);
    gate.open();
    world.run();
    accepting.answer().unwrap().unwrap();
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    assert_eq!(rooms_of(&bob), [first, second].into());
}

#[test]
fn a_request_that_comes_after_the_clock_was_set_back_shows() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    ask(&mut world, &alice, &bob.user, "Hello");
    world.sync(&bob);
    world.clock.set(world.clock.now() - HOUR);
    let second = ask(&mut world, &alice, &bob.user, "Hello again");
    world.sync(&bob);
    assert_eq!(rooms_of(&bob), [second].into());
}

#[test]
fn a_replaced_request_that_is_withdrawn_or_blocked_is_forgotten() {
    for blocked in [false, true] {
        let mut world = World::new();
        let bob = world.phone("bob");
        let alice = world.device("alice");
        let (first, chat) = ask_twice(&mut world, &alice, &bob);
        let user = alice.session().unwrap().user_id;
        if blocked {
            world.block(&bob, &user).unwrap();
        } else {
            let (client, room, peer) = (alice.clone(), first.clone(), bob.user.clone());
            world.call(async move { client.kick(&room, &peer, None).await.unwrap() });
            world.sync(&bob);
        }
        assert_eq!(world.kept(&bob, "leaving/"), Vec::<String>::new());
        bob.network.take_calls();
        world.decline(&bob, &chat).unwrap();
        world.pass(24 * HOUR);
        assert_eq!(
            bob.network.take_calls(),
            [Call::Leave],
            "only the room of the newer one"
        );
    }
}

#[test]
fn before_the_user_answers_the_phone_does_not_react() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    let calls = bob.network.take_calls();
    let checks = calls.iter().filter(|call| **call == Call::CheckContact);
    assert_eq!(checks.count(), 1, "{calls:?}");

    // News of her devices and of her identity, opening the request, and
    // opening the app.
    bob.identity.devices_changed(&alice.user);
    let key = world.master_key(&alice.user);
    let changed = KeyRuleAlert::PeerKeyChanged {
        room_id: room_of(&chat),
        peer: alice.user.clone(),
        registered: key.clone(),
        current: key,
    };
    bob.network.make_up(&SyncItem::KeyRuleAlert(changed));
    world.run();
    world.check_peer(&bob, &chat).unwrap();
    world.pass(3 * 24 * HOUR);
    world.check_peer(&bob, &chat).unwrap();
    assert_eq!(bob.network.take_calls(), []);
    world.restart(&mut bob);
    world.pass(3 * 24 * HOUR);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));

    // Nor when she takes it back.
    world.delete(&alice, &chat).unwrap();
    world.sync(&bob);
    world.pass(24 * HOUR);
    assert_eq!(bob.chats(), []);
    assert_eq!(bob.network.take_calls(), []);
    assert_eq!(world.kept(&bob, ""), Vec::<String>::new());
}

#[test]
fn a_phone_hides_from_who_waits_for_an_answer_and_who_gets_none() {
    let mut world = World::new();
    let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    assert!(!hides_from(&mut world, &bob, &alice.user));
    let chat = world.request(&alice, &bob);
    assert!(hides_from(&mut world, &bob, &alice.user));
    assert!(!hides_from(&mut world, &bob, &carol.user));
    assert!(!hides_from(&mut world, &alice, &bob.user));
    world.accept(&bob, &chat).unwrap();
    assert!(!hides_from(&mut world, &bob, &alice.user));
    for user in [&alice.user, &carol.user] {
        world.block(&bob, user).unwrap();
        assert!(hides_from(&mut world, &bob, user));
        world.unblock(&bob, user).unwrap();
        assert!(!hides_from(&mut world, &bob, user));
    }
}

#[test]
fn requests_of_both_sides_at_once_both_show() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let of_alice = world.start(&alice, start(&bob.user)).unwrap();
    let of_bob = world.start(&bob, start(&alice.user)).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.state(&of_alice), Some(ChatState::Requested));
    assert_eq!(alice.state(&of_bob), Some(ChatState::Incoming));
    assert_eq!(bob.state(&of_alice), Some(ChatState::Incoming));
    assert_eq!(bob.state(&of_bob), Some(ChatState::Requested));
    // He has asked her himself, and she him.
    assert!(!hides_from(&mut world, &alice, &bob.user));
    world.accept(&alice, &of_bob).unwrap();
    world.delete(&alice, &of_alice).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.chats().len(), 1);
    assert_eq!(bob.chats().len(), 1);
    assert_eq!(bob.state(&of_bob), Some(ChatState::Active));
}

#[test]
fn a_phone_that_replaces_the_peers_gets_the_request_too() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start_with(&bob.user, "Hello")).unwrap();
    world.run();

    // Bob never opened the app on the old phone.
    let new = world.second_device(&bob.client());
    let new_bob = world.phone_on(new);
    world.sync(&new_bob);
    assert_eq!(new_bob.chats(), [], "only the invitation is there");
    alice.network.take_calls();
    world.pass(24 * HOUR);
    world.sync(&new_bob);
    let view = new_bob.view(&chat).unwrap();
    assert_eq!(note_of(&view), Some("Hello"));
    let sent = alice.network.take_calls();
    assert!(sent.contains(&Call::SendToDevice));

    // Whoever has it does not get it again.
    world.pass(24 * HOUR);
    let looked = alice.network.take_calls();
    assert!(looked.contains(&Call::Devices));
    assert!(!looked.contains(&Call::SendToDevice));

    world.accept(&new_bob, &chat).unwrap();
    world.sync_all(&[&alice, &new_bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    alice.network.take_calls();
    world.pass(24 * HOUR);
    assert_eq!(alice.network.take_calls(), [], "and nothing is asked any more");
}

#[test]
fn news_of_the_peers_devices_brings_the_request_there_at_once() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    let second = world.second_device(&bob.client());
    let second = world.phone_on(second);
    alice.identity.devices_changed(&bob.user);
    world.run();
    world.sync(&second);
    assert_eq!(second.state(&chat), Some(ChatState::Incoming));

    // Opening the app again brings nothing: the phone looks once a day.
    let third = world.second_device(&bob.client());
    let third = world.phone_on(third);
    world.restart(&mut alice);
    assert_eq!(alice.network.take_calls(), []);
    world.pass(24 * HOUR);
    world.sync(&third);
    assert_eq!(third.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn starting_a_chat_that_is_there_gives_it() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    alice.network.take_calls();
    assert_eq!(world.start(&alice, start_with(&bob.user, "Hello?")), Ok(chat.clone()));
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.start(&bob, start(&alice.user)), Ok(chat.clone()), "her request");
    world.accept(&bob, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.start(&alice, start(&bob.user)), Ok(chat));
    assert!(!alice.network.take_calls().contains(&Call::CreateRoom));
}

#[test]
fn two_calls_at_once_start_one_chat() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let gate = alice.network.hold(Call::CreateRoom);
    let first = alice.starting(start_with(&bob.user, "one"));
    let first = world.begin(first);
    let second = alice.starting(start_with(&bob.user, "two"));
    let second = world.begin(second);
    assert!(first.answer().is_none() && second.answer().is_none());
    gate.open();
    world.run();
    let chat = first.answer().unwrap().unwrap();
    assert_eq!(second.answer().unwrap(), Ok(chat));
    let created = alice.network.take_calls();
    assert_eq!(created.iter().filter(|call| **call == Call::CreateRoom).count(), 1);
}

#[test]
fn chats_that_cannot_be_started() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    // An account that has not set up encryption.
    let bare = world.server.login_token("bare").user_id;
    let nobody = UserId::new("@nobody:hs1.usir.test");
    let mut code = |start| world.start(&alice, start).unwrap_err().code;
    assert_eq!(code(start(&alice.user)), client_codes::INVALID_INPUT, "oneself");
    for wrong in ["bob", "@bob", "@:hs1.usir.test", "bob:hs1.usir.test"] {
        assert_eq!(code(start(&UserId::new(wrong))), client_codes::INVALID_INPUT, "{wrong}");
    }
    let long = "\u{79c1}".repeat(501);
    assert_eq!(code(start_with(&bob.user, &long)), client_codes::INVALID_INPUT);
    assert_eq!(code(start(&nobody)), codes::PEER_UNAVAILABLE);
    assert_eq!(code(start(&bare)), codes::PEER_UNAVAILABLE);
    assert!(!alice.network.take_calls().contains(&Call::CreateRoom));
    assert_eq!(alice.chats(), []);

    // 500 characters are fine, whatever their bytes.
    let note = "\u{79c1}".repeat(500);
    let chat = world.start(&alice, start_with(&bob.user, &note)).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(note_of(&bob.view(&chat).unwrap()), Some(note.as_str()));
}

/// Whether there is such an account nobody can tell as long as its server
/// does not answer.
#[test]
fn a_chat_waits_for_the_other_server() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    world.server.set_server_answers(&bob.user, false);
    let refused = world.start(&alice, start(&bob.user)).unwrap_err();
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Unavailable, matrix_codes::OTHER_SERVER_UNREACHABLE)
    );
    assert!(!alice.network.take_calls().contains(&Call::CreateRoom));
    assert_eq!(alice.chats(), []);

    world.server.set_server_answers(&bob.user, true);
    world.start(&alice, start(&bob.user)).unwrap();
}

#[test]
fn a_note_needs_a_confirmation_when_nothing_should_go_through_the_server() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let disk = alice.disk.clone();
    world.call(async move {
        let setting = Mutation::SetSetting {
            key: NEVER_SERVER.to_owned(),
            value: Some(json!(true)),
        };
        disk.commit(vec![setting]).await.unwrap();
    });
    let error = world.start(&alice, start_with(&bob.user, "Hello")).unwrap_err();
    assert_eq!(
        (error.kind, error.code.as_str()),
        (ErrorKind::InvalidInput, codes::NOTE_UNCONFIRMED)
    );
    assert_eq!(alice.network.take_calls(), [], "nothing was asked of the server");

    // An empty note is none, and none needs nothing.
    let chat = world.start(&alice, start_with(&bob.user, " \n")).unwrap();
    assert_eq!(alice.view(&chat).unwrap().request.unwrap().note, None);
    world.delete(&alice, &chat).unwrap();
    let confirmed = StartChat {
        note_via_server_confirmed: true,
        ..start_with(&bob.user, "Hello")
    };
    world.start(&alice, confirmed).unwrap();
}

#[test]
fn calls_in_the_wrong_state_fail() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    for result in [world.accept(&alice, &chat), world.decline(&alice, &chat)] {
        assert_eq!(result.unwrap_err().code, codes::WRONG_STATE, "her own request");
    }
    world.accept(&bob, &chat).unwrap();
    assert_eq!(world.accept(&bob, &chat), Ok(()), "accepting twice does nothing");
    assert_eq!(world.decline(&bob, &chat).unwrap_err().code, codes::WRONG_STATE);
    world.delete(&bob, &chat).unwrap();
    for result in [
        world.accept(&bob, &chat),
        world.decline(&bob, &chat),
        world.delete(&bob, &chat),
        world.check_peer(&bob, &chat),
    ] {
        assert_eq!(result.unwrap_err().code, client_codes::NOT_FOUND);
    }
}

#[test]
fn a_blocked_account_gets_no_answer() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    world.sync(&bob);
    // Even before his server knows.
    let write = bob.network.hold(Call::WriteIgnoreList);
    world.block(&bob, &alice.user).unwrap();
    let blocks = world.blocks(&bob);
    assert_eq!(blocks.len(), 1);
    assert_eq!((&blocks[0].user, blocks[0].shown), (&alice.user, true));
    world.block(&bob, &alice.user).unwrap();
    assert_eq!(world.blocks(&bob), blocks, "twice is once");

    let chat = world.start(&alice, start(&bob.user)).unwrap();
    bob.network.take_calls();
    world.sync_all(&[&alice, &bob]);
    world.pass(HOUR);
    assert_eq!(bob.chats(), []);
    assert_eq!(bob.network.take_calls(), [], "the phone does not react at all");
    assert_eq!(alice.state(&chat), Some(ChatState::Requested), "she is not told");
    let error = world.start(&bob, start(&alice.user)).unwrap_err();
    assert_eq!(
        (error.kind, error.code.as_str()),
        (ErrorKind::Conflict, codes::PEER_BLOCKED)
    );

    // Unblocked, she can ask again.
    write.open();
    world.unblock(&bob, &alice.user).unwrap();
    assert_eq!(world.blocks(&bob), []);
    world.delete(&alice, &chat).unwrap();
    world.restart(&mut alice);
    world.request(&alice, &bob);
    let itself = bob.user.clone();
    assert_eq!(
        world.block(&bob, &itself).unwrap_err().code,
        client_codes::INVALID_INPUT
    );
}

#[test]
fn a_block_outlives_the_app_and_its_chats() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.block(&bob, &alice.user).unwrap();
    assert!(bob.view(&chat).unwrap().blocked);
    assert_eq!(world.accept(&bob, &chat).unwrap_err().code, codes::PEER_BLOCKED);
    world.decline(&bob, &chat).unwrap();
    world.restart(&mut bob);
    assert_eq!(world.blocks(&bob).len(), 1);
    world.start(&alice, start(&bob.user)).ok();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.chats(), []);
}

#[test]
fn a_request_of_ones_own_rests_while_the_peer_is_blocked() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    alice.network.set_online(true);
    let gate = alice.network.hold(Call::CreateRoom);
    let starting = alice.starting(start(&bob.user));
    let starting = world.begin(starting);
    world.block(&alice, &bob.user).unwrap();
    gate.open();
    world.run();
    assert_eq!(starting.answer().unwrap().unwrap_err().code, codes::PEER_BLOCKED);
    assert_eq!(alice.chats(), [], "blocked while the room was being created");
    world.unblock(&alice, &bob.user).unwrap();

    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.block(&alice, &bob.user).unwrap();
    let new = world.second_device(&bob.client());
    let new_bob = world.phone_on(new);
    alice.network.take_calls();
    world.pass(24 * HOUR);
    assert_eq!(alice.network.take_calls(), []);
    world.unblock(&alice, &bob.user).unwrap();
    world.sync(&new_bob);
    assert_eq!(new_bob.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn halves_that_wait_are_limited_in_number_and_time() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    let room = |n: i32| RoomId::new(format!("!room{n}:hs1.usir.test"));
    for n in 0..7 {
        world.send_request(&alice, &bob.user, &room(n), "Hello");
        world.sync(&bob);
        world.pass(Duration::from_secs(1));
    }
    let kept = |n: i32| format!("request/{}/{}", room(n), "@alice:hs1.usir.test");
    assert_eq!(world.kept(&bob, "request/"), [2, 3, 4, 5, 6].map(kept));
    world.pass(7 * 24 * HOUR);
    assert_eq!(world.kept(&bob, "request/"), Vec::<String>::new());
    world.send_request(&alice, &bob.user, &room(7), "Hello");
    world.sync(&bob);
    assert_eq!(world.kept(&bob, "request/"), [kept(7)]);
}

#[test]
fn the_list_starts_with_every_chat() {
    let mut world = World::new();
    let (mut alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let with_bob = world.chat(&alice, &bob);
    let with_carol = world.request(&carol, &alice);
    let before = alice.chats();
    assert_eq!(before.len(), 2);
    world.restart(&mut alice);
    assert_eq!(alice.chats(), before);
    assert_eq!(alice.state(&with_bob), Some(ChatState::Active));
    assert_eq!(alice.state(&with_carol), Some(ChatState::Incoming));
}
