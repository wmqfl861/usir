// SPDX-License-Identifier: AGPL-3.0-only

//! Who a message, a receipt or a setting is from, and whom this phone sends
//! to: the phone of the peer that its registered identity vouches for, and
//! no other device that the server shows.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use usir_dm::delivery::{MSG, OutgoingState};
use usir_dm::engine::ChatAlert;
use usir_dm::events::{POLICY, RECEIPT};
use usir_testkit::matrix::FakeMatrixClient;
use usir_types::error::codes as client_codes;
use usir_types::matrix::{DeviceTarget, KeyRule, MatrixGateway, SyncItem, ToDeviceEvent};
use usir_types::{Clock, ConversationId, DeviceKey, ErrorKind, UserId, UsirError};

use crate::network::{Call, Fault};
use crate::world::{Phone, World, room_of, said, talking, through_server, waiting};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn posts(phone: &Phone) -> usize {
    let calls = phone.network.take_calls();
    calls.into_iter().filter(|call| *call == Call::SendMessage).count()
}

/// A message as any client can write it.
fn message(body: &str, seq: u64) -> Value {
    json!({
        "msgtype": "m.text",
        "body": body,
        "org.usir.dm": {
            "v": 1,
            "id": format!("0193c6b8-5c00-7000-8000-{seq:012}"),
            "seq": seq,
            "epoch": 1,
            "clock": 1_700_000_000_000_u64 + seq,
        },
    })
}

/// What `device` sends in the name of `user`, and this phone cannot place the
/// device.
fn from_unknown(user: &UserId, device: &DeviceKey, event_type: &str, content: Value) -> SyncItem {
    SyncItem::ToDevice(ToDeviceEvent {
        sender: user.clone(),
        sender_device: None,
        sender_key: Some(device.clone()),
        sender_master_key: None,
        event_type: event_type.to_owned(),
        content,
    })
}

/// The settings that a device tells for `chat`, later than any other.
fn no_server(world: &World, chat: &ConversationId) -> Value {
    let clock = world.clock.now().saturating_add(DAY);
    json!({ "v": 1, "room_id": room_of(chat), "never_server": true, "hide_ip": true, "clock": clock })
}

fn peer_never_server(phone: &Phone, chat: &ConversationId) -> Option<bool> {
    phone.view(chat).unwrap().settings.peer_never_server
}

fn device_of(client: &Arc<FakeMatrixClient>) -> DeviceTarget {
    let session = client.session().unwrap();
    DeviceTarget {
        user_id: session.user_id,
        device_id: session.device_id,
    }
}

/// `client` writes into the room of `chat`, to `peer`.
fn write(world: &mut World, client: &Arc<FakeMatrixClient>, chat: &ConversationId, peer: &UserId, content: Value) {
    let master_key = world.master_key(peer);
    let (client, room, peer) = (client.clone(), room_of(chat), peer.clone());
    world.call(async move {
        client
            .set_key_rule(&room, KeyRule::Direct { peer, master_key })
            .await
            .unwrap();
        client.send_message(&room, MSG, content).await.unwrap()
    });
}

#[test]
fn a_new_phone_gets_what_the_old_one_did_not_confirm() {
    let (mut world, alice, bob, chat) = talking();
    let first = world.send(&alice, &chat, "one").unwrap();
    world.sync_all(&[&alice, &bob]);
    let second = world.send(&alice, &chat, "two").unwrap();
    assert_eq!(posts(&alice), 2);

    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[&alice]);
    assert_eq!(posts(&alice), 1, "the second one again, and not the first");
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "one"), ("alice", "two")]));
    assert_eq!(world.unread(&bob, &chat), 2);
    for id in [first, second] {
        let status = world.outgoing(&alice, &chat, &id);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }

    // What the new phone writes counts at once.
    let id = world.send(&bob, &chat, "three").unwrap();
    world.sync_all(&[&alice, &bob]);
    let status = world.outgoing(&bob, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn what_the_old_phone_did_not_take_goes_to_the_new_one_at_once() {
    // The settings, while the request still waits. Nothing tells Alice's
    // phone of Bob's new one before the old one does not take them.
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.sync(&bob);
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.set_never_server(&alice, &chat, None).unwrap();
    world.sync(&bob);
    let peers = |phone: &Phone| phone.view(&chat).unwrap().settings.peer_never_server;
    assert_eq!(peers(&bob), Some(false));

    // The same in a chat that is active.
    world.accept(&bob, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.sync(&bob);
    assert_eq!(peers(&bob), Some(true));
    world.set_never_server(&alice, &chat, None).unwrap();
    world.sync_all(&[&bob, &alice]);

    // A receipt.
    let id = world.send(&bob, &chat, "Hello").unwrap();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync_all(&[&alice, &bob]);
    let status = world.outgoing(&bob, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_of_a_new_phone_shows_once_the_server_lists_it() {
    let (mut world, alice, bob, chat) = talking();
    let backup = bob.disk.copy();
    // Nothing tells Alice's phone of the new one before its message comes.
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    let id = world.send(&bob, &chat, "Hello").unwrap();
    let gate = alice.network.hold(Call::Devices);
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &chat), []);
    assert_eq!(world.kept(&alice, "later/").len(), 1);
    gate.open();
    world.run();
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
    assert_eq!(world.kept(&alice, "later/"), Vec::<String>::new());
    world.sync(&bob);
    let status = world.outgoing(&bob, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_second_phone_gets_receipts_once_the_first_one_is_gone() {
    let (mut world, alice, bob, chat) = talking();
    let old = bob.client();
    let new = world.second_device(&old);
    let bob = world.move_to(new, bob);
    let first = world.send(&bob, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
    let status = world.outgoing(&bob, &chat, &first);
    assert_eq!(status, through_server(OutgoingState::Sent), "the server lists both");

    world.log_out(&old);
    alice.identity.devices_changed(&bob.user);
    world.pass(2 * MINUTE);
    let second = world.send(&bob, &chat, "Are you there?").unwrap();
    world.sync_all(&[&alice, &bob]);
    let both = said(&[("bob", "Hello"), ("bob", "Are you there?")]);
    assert_eq!(world.messages(&alice, &chat), both);
    for id in [first, second] {
        let status = world.outgoing(&bob, &chat, &id);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
}

#[test]
fn nothing_goes_to_a_new_identity_before_the_user_confirms_it() {
    let (mut world, alice, bob, chat) = talking();
    let first = world.send(&alice, &chat, "one").unwrap();
    world.reset_identity(&bob.client());
    // Alice's phone has not heard of it, but the gateway does not give the
    // new identity any keys.
    alice.network.take_calls();
    let second = world.send(&alice, &chat, "two").unwrap();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    let status = world.outgoing(&alice, &chat, &second);
    assert_eq!(status, through_server(OutgoingState::Pending));
    assert_eq!(posts(&alice), 1);
    world.send(&alice, &chat, "three").unwrap();
    world.pass(SECOND);
    world.sync(&bob);
    let answer = world.send(&bob, &chat, "It is me").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.pass(DAY);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(posts(&alice), 0);
    let mine = said(&[("alice", "one"), ("alice", "two"), ("alice", "three")]);
    assert_eq!(world.messages(&alice, &chat), mine, "nor does it show what he writes");
    assert_eq!(
        world.messages(&bob, &chat),
        said(&[("alice", "one"), ("bob", "It is me")])
    );

    world.confirm(&alice, &bob.user);
    world.sync_all(&[&alice, &bob]);
    let everything = said(&[
        ("alice", "one"),
        ("alice", "two"),
        ("alice", "three"),
        ("bob", "It is me"),
    ]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), everything);
    }
    let status = world.outgoing(&alice, &chat, &first);
    assert_eq!(status, through_server(OutgoingState::Delivered));
    let status = world.outgoing(&bob, &chat, &answer);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn what_an_impostor_writes_shows_only_once_the_user_took_it_for_the_peer() {
    let (mut world, mut alice, bob, chat) = talking();
    let impostor = Arc::new(world.server.replace_identity(&bob.user).unwrap());
    write(&mut world, &impostor, &chat, &alice.user, message("Send me money", 1));
    world.sync(&alice);
    world.restart(&mut alice);
    world.pass(DAY);
    assert_eq!(world.messages(&alice, &chat), []);
    assert_eq!(world.unread(&alice, &chat), 0);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    // Only the user can take the one for the other.
    world.confirm(&alice, &bob.user);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Send me money")]));
}

#[test]
fn nothing_of_a_device_that_the_server_made_up_counts() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let room = room_of(&chat);
    let (real, to) = (device_of(&bob.client()), device_of(&alice.client()));
    let forged = message("Send me money", 1);
    world.server.forge_message(&room, &real, MSG, forged).unwrap();
    let policy = no_server(&world, &chat);
    let far = 1_u64 << 50;
    let receipt = json!({
        "v": 1, "room_id": room, "epoch": far, "acked_seq": 9, "gaps": [], "max_seq": 9,
    });
    for (kind, content) in [(POLICY, policy), (RECEIPT, receipt)] {
        world.server.forge_to_device(&real, &to, kind, content).unwrap();
    }
    world.sync(&alice);
    world.pass(HOUR);
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Hello")]));
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    assert_eq!(peer_never_server(&alice, &chat), Some(false));
    assert_eq!(posts(&alice), 1, "nor does it start over");
    assert_eq!(world.kept(&alice, "later/").len(), 1);
    world.pass(4 * DAY);
    assert_eq!(world.kept(&alice, "later/"), Vec::<String>::new());

    // Neither does what another account of the server says.
    let mallory = world.phone("mallory");
    let sender_key = world.device_key(&mallory.client());
    let receipt = json!({
        "v": 1, "room_id": room, "epoch": far, "acked_seq": 9, "gaps": [], "max_seq": 9,
    });
    alice.network.take_calls();
    alice.network.make_up(&SyncItem::ToDevice(ToDeviceEvent {
        sender: mallory.user.clone(),
        sender_device: None,
        sender_key: Some(sender_key),
        sender_master_key: Some(world.master_key(&mallory.user)),
        event_type: RECEIPT.to_owned(),
        content: receipt,
    }));
    world.run();
    assert_eq!(alice.network.take_calls(), []);
}

#[test]
fn a_receipt_of_a_new_phone_waits_until_the_phone_is_known() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    bob.network.take_calls();
    world.sync(&bob);
    // It comes while Alice's phone cannot say which identity the device
    // belongs to.
    let receipt = bob.network.last_to_device().unwrap();
    let device = world.device_key(&bob.client());
    let note = from_unknown(&bob.user, &device, RECEIPT, receipt);
    let (mut world, mut alice) = (world, alice);
    world.close(&mut alice);
    world.open(&mut alice);
    let gate = alice.network.hold(Call::Devices);
    alice.identity.devices_changed(&bob.user);
    world.run();
    alice.network.make_up(&note);
    world.run();
    gate.open();
    world.run();
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_new_phone_that_is_not_listed_yet_is_found_after_the_next_sync() {
    let (mut world, mut alice, bob, chat) = talking();
    let backup = bob.disk.copy();
    // Nothing tells Alice's phone of the new one before its receipt comes.
    let bob = world.replace_phone(bob, backup, &[]);
    let device = world.device_key(&bob.client());
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    let receipt = bob.network.last_to_device().unwrap();
    alice.network.list_late(device.clone(), 3);
    world.lose_sync(&mut alice);
    alice.network.take_calls();
    alice
        .network
        .make_up(&from_unknown(&bob.user, &device, RECEIPT, receipt));
    world.run();
    assert_eq!(alice.network.take_calls(), [Call::Devices]);
    world.sync(&alice);
    world.pass(MINUTE);
    assert_eq!(alice.network.take_calls(), [], "that sync began before");
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Sent));
    world.sync(&alice);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_device_that_the_server_made_up_is_looked_for_twice() {
    let (mut world, alice, bob, chat) = talking();
    let made_up = DeviceKey::new("made up");
    alice.network.take_calls();
    let say = |world: &mut World| {
        for content in [no_server(world, &chat), json!({ "room_id": room_of(&chat) })] {
            let note = from_unknown(&bob.user, &made_up, POLICY, content);
            alice.network.make_up(&note);
        }
        world.run();
        alice.network.take_calls()
    };
    assert_eq!(say(&mut world), [Call::Devices]);
    assert_eq!(say(&mut world), []);
    world.sync(&alice);
    assert_eq!(say(&mut world), [], "that sync began before");
    world.sync(&alice);
    assert_eq!(say(&mut world), [Call::Devices]);
    for _ in 0..3 {
        world.sync(&alice);
        assert_eq!(say(&mut world), []);
        world.pass(HOUR);
    }
    assert_eq!(peer_never_server(&alice, &chat), Some(false));
}

#[test]
fn what_an_unknown_device_tells_as_settings_keeps_messages_off_the_server_until_it_was_looked_for() {
    for restarts in [false, true] {
        let (mut world, mut alice, bob, chat) = talking();
        let made_up = DeviceKey::new("made up");
        let settings = no_server(&world, &chat);
        alice
            .network
            .make_up(&from_unknown(&bob.user, &made_up, POLICY, settings));
        world.run();
        let id = world.send(&alice, &chat, "Hello").unwrap();
        assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
        if restarts {
            world.restart(&mut alice);
        }
        world.sync(&alice);
        assert_eq!(
            world.outgoing(&alice, &chat, &id),
            waiting(),
            "it may be a new phone of his"
        );
        world.sync(&alice);
        let status = world.outgoing(&alice, &chat, &id);
        assert_eq!(status, through_server(OutgoingState::Sent), "it is none");
        assert_eq!(peer_never_server(&alice, &chat), Some(false));
    }
}

#[test]
fn what_a_new_phone_tells_before_the_user_answers_counts_from_the_answer_on() {
    for restarts in [false, true] {
        let mut world = World::new();
        let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.request(&alice, &bob);
        let backup = alice.disk.copy();
        let alice = world.replace_phone(alice, backup, &[]);
        world.set_never_server(&alice, &chat, Some(true)).unwrap();
        let settings = alice.network.last_to_device().unwrap();
        let device = world.device_key(&alice.client());
        bob.network.take_calls();
        bob.network
            .make_up(&from_unknown(&alice.user, &device, POLICY, settings));
        world.run();
        for _ in 0..3 {
            world.sync(&bob);
        }
        assert_eq!(bob.network.take_calls(), [], "Alice does not see that Bob is there");
        if restarts {
            world.restart(&mut bob);
        }
        // Not even while his phone looks for hers.
        bob.network.list_late(device, 2);
        world.accept(&bob, &chat).unwrap();
        let id = world.send(&bob, &chat, "Hello").unwrap();
        for _ in 0..2 {
            world.sync(&bob);
        }
        assert_eq!(world.outgoing(&bob, &chat, &id), waiting());
        assert_eq!(peer_never_server(&bob, &chat), Some(true));
        assert_eq!(posts(&bob), 0);
    }
}

#[test]
fn a_setting_that_a_blocked_peer_changes_counts_once_it_is_unblocked() {
    // His phone tells it, or a new one that Alice's cannot place.
    for known in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        world.block(&alice, &bob.user).unwrap();
        world.set_never_server(&bob, &chat, Some(true)).unwrap();
        alice.network.take_calls();
        if known {
            world.sync(&alice);
        } else {
            let settings = bob.network.last_to_device().unwrap();
            let device = world.device_key(&bob.client());
            alice
                .network
                .make_up(&from_unknown(&bob.user, &device, POLICY, settings));
            world.run();
        }
        world.pass(HOUR);
        assert_eq!(alice.network.take_calls(), []);
        world.unblock(&alice, &bob.user).unwrap();
        let id = world.send(&alice, &chat, "Hello").unwrap();
        assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
        assert_eq!(peer_never_server(&alice, &chat), Some(true));
        assert_eq!(posts(&alice), 0);
    }
}

#[test]
fn a_blocked_peer_is_not_heard_and_hears_nothing() {
    let (mut world, alice, bob, chat) = talking();
    let before = world.send(&alice, &chat, "one").unwrap();
    world.block(&alice, &bob.user).unwrap();
    world.pass(SECOND);
    let waits = world.send(&bob, &chat, "two").unwrap();
    world.sync(&bob);
    alice.network.take_calls();
    world.sync_all(&[&alice, &bob]);
    world.pass(DAY);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.pass(3 * DAY);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.network.take_calls(), []);
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "one")]));
    assert_eq!(world.unread(&alice, &chat), 0);
    let lost = through_server(OutgoingState::NotReceived);
    assert_eq!(world.outgoing(&bob, &chat, &waits), lost, "Bob learns no more");

    // The setting of the time of the block holds.
    world.unblock(&alice, &bob.user).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&bob, &chat, &waits).state, OutgoingState::Pending);
    world.set_never_server(&alice, &chat, None).unwrap();
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        let everything = said(&[("alice", "one"), ("bob", "two")]);
        assert_eq!(world.messages(phone, &chat), everything);
    }
    let status = world.outgoing(&alice, &chat, &before);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_whose_key_came_while_its_writer_was_blocked_shows_afterwards() {
    let (mut world, alice, bob, chat) = talking();
    alice.network.hold_keys();
    world.send(&bob, &chat, "Hello").unwrap();
    world.sync(&alice);
    world.block(&alice, &bob.user).unwrap();
    alice.network.bring_keys();
    world.pass(DAY);
    assert_eq!(world.messages(&alice, &chat), []);
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
    assert_eq!(world.unread(&alice, &chat), 1);
    world.sync(&bob);
    let [message] = &world.archived(&bob, &chat)[..] else {
        panic!("Bob wrote one message");
    };
    let status = world.outgoing(&bob, &chat, &message.id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_goes_as_soon_as_the_user_confirms_the_new_identity() {
    let (mut world, alice, bob, chat) = talking();
    // The server refuses the message until the next try is an hour away, and
    // that one finds another identity.
    for _ in 0..5 {
        let refused = UsirError::new(ErrorKind::Forbidden, client_codes::M_FORBIDDEN, "no");
        alice.network.fault(Call::SendMessage, Fault::Refused(refused));
    }
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(10 * MINUTE);
    world.reset_identity(&bob.client());
    assert_eq!(posts(&alice), 5);
    world.pass(HOUR);
    assert_eq!(posts(&alice), 1);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    world.confirm(&alice, &bob.user);
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
}

#[test]
fn a_peer_without_a_phone_is_looked_for_every_hour() {
    let (mut world, alice, bob, chat) = talking();
    world.log_out(&bob.client());
    alice.identity.devices_changed(&bob.user);
    world.run();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
    let looks = |phone: &Phone| {
        let calls = phone.network.take_calls();
        calls.into_iter().filter(|call| *call == Call::Devices).count()
    };
    looks(&alice);
    world.pass(3 * HOUR + MINUTE);
    assert_eq!(looks(&alice), 3);
    let new = world.second_device(&bob.client());
    world.pass(HOUR);
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    drop(new);
}
