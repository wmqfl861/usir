// SPDX-License-Identifier: AGPL-3.0-only

//! Who a message, a receipt or a setting is from, and whom this phone sends
//! to: the phone of the peer that its registered identity vouches for, and
//! no other device that the server shows.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use usir_dm::delivery::{MSG, OutgoingState};
use usir_dm::engine::{ChatAlert, ChatState};
use usir_dm::events::{POLICY, RECEIPT};
use usir_testkit::matrix::FakeMatrixClient;
use usir_types::error::codes as client_codes;
use usir_types::matrix::{DeviceTarget, EventEncryption, MatrixGateway, RoomEvent, SyncItem, ToDeviceEvent};
use usir_types::{
    Clock, ConversationId, DeviceKey, ErrorKind, EventId, MasterKey, MessageId, RoomKeyId, Timestamp, UserId, UsirError,
};

use crate::network::{Call, Fault};
use crate::peers::key_phone;
use crate::world::{Phone, World, room_of, said, start, talking, through_server, waiting};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn posts(phone: &Phone) -> usize {
    let calls = phone.network.take_calls();
    calls.into_iter().filter(|call| *call == Call::SendMessage).count()
}

/// A message as any client can write it.
pub fn message(body: &str, seq: u64) -> Value {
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

/// What `device` sends in the name of `user`; `identity` vouches for it.
pub fn from_device(
    user: &UserId,
    device: &DeviceKey,
    identity: Option<&MasterKey>,
    event_type: &str,
    content: Value,
) -> SyncItem {
    SyncItem::ToDevice(ToDeviceEvent {
        sender: user.clone(),
        sender_device: None,
        sender_key: Some(device.clone()),
        sender_master_key: identity.cloned(),
        event_type: event_type.to_owned(),
        content,
    })
}

/// The same when the phone cannot place the device.
pub fn from_unknown(user: &UserId, device: &DeviceKey, event_type: &str, content: Value) -> SyncItem {
    from_device(user, device, None, event_type, content)
}

/// The settings that a device tells for `chat`.
fn settings(chat: &ConversationId, never_server: bool, clock: Timestamp) -> Value {
    json!({
        "v": 1,
        "room_id": room_of(chat),
        "never_server": never_server,
        "hide_ip": never_server,
        "clock": clock,
    })
}

/// Settings later than any other.
pub fn no_server(world: &World, chat: &ConversationId) -> Value {
    settings(chat, true, world.clock.now().saturating_add(DAY))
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
    // The receipt gives the keys of what went to the old phone a moment.
    world.pass(MINUTE);
    world.sync(&alice);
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
fn a_message_that_was_noted_waits_for_a_look_at_the_devices_of_now() {
    // The app ends while it looks, and does not know the devices when it
    // opens again.
    let (mut world, mut alice, bob, chat) = talking();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    let id = world.send(&bob, &chat, "Hello").unwrap();
    alice.network.hold(Call::Devices);
    world.sync(&alice);
    world.close(&mut alice);
    let gate = alice.network.hold(Call::Devices);
    world.open(&mut alice);
    assert_eq!(alice.network.take_calls(), [Call::Devices, Call::Event]);
    assert_eq!(world.messages(&alice, &chat), []);
    gate.open();
    world.run();
    world.sync(&bob);
    let status = world.outgoing(&bob, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));

    // The look under way began before there was the new phone.
    let old = alice.network.hold_answer(Call::Devices);
    alice.identity.devices_changed(&bob.user);
    world.run();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    let id = world.send(&bob, &chat, "Me again").unwrap();
    world.sync(&alice);
    let new = alice.network.hold(Call::Devices);
    old.open();
    world.run();
    let first = said(&[("bob", "Hello")]);
    assert_eq!(world.messages(&alice, &chat), first);
    new.open();
    world.run();
    world.sync(&bob);
    let status = world.outgoing(&bob, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));

    // Carol's new phone is found before his, whose message the server sends
    // twice.
    let carol = world.phone("carol");
    let other = world.chat(&alice, &carol);
    let [bob, carol] = [bob, carol].map(|phone| {
        let backup = phone.disk.copy();
        let phone = world.replace_phone(phone, backup, &[]);
        world.sync(&phone);
        phone
    });
    let id = world.send(&bob, &chat, "A better one").unwrap();
    world.send(&carol, &other, "Hello").unwrap();
    let gate = alice.network.hold(Call::Devices);
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &other), said(&[("carol", "Hello")]));
    let (client, room) = (alice.client(), room_of(&chat));
    let noted = world.kept(&alice, "later/").pop().unwrap();
    let event = EventId::new(noted.rsplit_once('/').unwrap().1);
    let event = world.call(async move { client.event(&room, &event).await.unwrap() });
    alice.network.make_up(&SyncItem::Timeline(event));
    world.run();
    assert_eq!(world.messages(&alice, &chat).len(), 2);
    gate.open();
    world.run();
    world.sync(&bob);
    let status = world.outgoing(&bob, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn what_a_new_phone_wrote_before_the_peer_left_shows() {
    // Alice's phone gets no answer at first when it looks for the new one.
    let (mut world, alice, bob, chat) = talking();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    world.send(&bob, &chat, "Good bye").unwrap();
    world.delete(&bob, &chat).unwrap();
    let down = UsirError::network("down");
    alice.network.fault(Call::Devices, Fault::Refused(down));
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    world.pass(MINUTE);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Good bye")]));

    // The key of the message comes only after a restart.
    let (mut world, mut alice, bob, chat) = talking();
    alice.network.hold_keys();
    world.send(&bob, &chat, "Good bye").unwrap();
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    world.restart(&mut alice);
    assert_eq!(world.messages(&alice, &chat), []);
    alice.network.bring_keys();
    world.pass(MINUTE);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Good bye")]));
}

#[test]
fn what_the_peer_wrote_before_it_left_shows_also_when_this_phone_missed_the_answer() {
    for late in [false, true] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.start(&alice, start(&bob.user)).unwrap();
        world.sync(&bob);
        // He accepts, writes and leaves while her phone is away.
        world.accept(&bob, &chat).unwrap();
        world.send(&bob, &chat, "Sorry, wrong Bob").unwrap();
        world.delete(&bob, &chat).unwrap();
        if late {
            alice.network.hold_keys();
            world.sync(&alice);
            // As far as she knows by now.
            assert_eq!(alice.state(&chat), Some(ChatState::Declined));
            alice.network.bring_keys();
            world.pass(MINUTE);
        } else {
            world.sync(&alice);
        }
        assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
        assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Sorry, wrong Bob")]));
        assert_eq!(world.unread(&alice, &chat), 1);
        assert_eq!(world.kept(&alice, "later/"), Vec::<String>::new());
        assert_eq!(alice.view(&chat).unwrap().request, None);
    }
}

#[test]
fn a_look_for_a_new_phone_that_a_block_ended_begins_anew() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), key_phone(&mut world));
    let chat = world.chat(&alice, &bob);
    // His server withholds what he declared, so nothing goes to him.
    world.identities.set_declaration(&bob.user, None);
    world.pass(DAY);
    world.check_peer(&alice, &chat).unwrap();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityRefused]);
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    world.send(&bob, &chat, "Hello").unwrap();
    for _ in 0..2 {
        // Once more when the sync is over.
        let down = UsirError::network("down");
        alice.network.fault(Call::Devices, Fault::Refused(down));
    }
    world.sync(&alice);
    world.block(&alice, &bob.user).unwrap();
    world.pass(MINUTE);
    assert_eq!(world.unread(&alice, &chat), 0);
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(world.unread(&alice, &chat), 1);
}

#[test]
fn what_turns_out_to_be_no_message_is_forgotten() {
    let (mut world, alice, bob, chat) = talking();
    alice.network.hold_keys();
    let reaction = json!({ "body": "a text for other clients" });
    let unnumbered = json!({ "msgtype": "m.text", "body": "Hello" });
    for (kind, content) in [("m.room.message", reaction), (MSG, unnumbered)] {
        world.write(&bob.client(), &chat, &alice.user, kind, content);
    }
    world.sync(&alice);
    assert_eq!(world.kept(&alice, "later/").len(), 2);
    alice.network.bring_keys();
    world.pass(MINUTE);
    assert_eq!(world.kept(&alice, "later/"), Vec::<String>::new());
    assert_eq!(world.messages(&alice, &chat), []);
}

#[test]
fn only_a_message_that_is_missing_is_asked_for() {
    let other = ("m.room.message", json!({ "msgtype": "m.text", "body": "Hello" }));
    let another = MasterKey::new("another");
    let cases = [
        // The key came from the backup, which does not say whose it is.
        (None, (MSG, message("Hello", 1)), 0),
        (None, (MSG, message("Bye", 2)), 1),
        (None, other.clone(), 0),
        // The user did not confirm the identity that vouches for the device.
        (Some(&another), (MSG, message("Bye", 2)), 1),
        (Some(&another), other, 0),
    ];
    for (n, (identity, (event_type, content), missing)) in cases.into_iter().enumerate() {
        let (mut world, alice, bob, chat) = talking();
        world.write(&bob.client(), &chat, &alice.user, MSG, message("Hello", 1));
        world.sync(&alice);
        assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
        alice.network.make_up(&SyncItem::Timeline(RoomEvent {
            event_id: EventId::new("$one"),
            room_id: room_of(&chat),
            sender: bob.user.clone(),
            origin_server_ts: world.clock.now(),
            event_type: event_type.to_owned(),
            state_key: None,
            content,
            replaces: None,
            sent_as: None,
            encryption: EventEncryption::Decrypted {
                sender_device: None,
                sender_master_key: identity.cloned(),
                room_key: RoomKeyId::new("session"),
            },
        }));
        world.run();
        assert_eq!(world.kept(&alice, "later/").len(), missing, "case {n}");
    }
}

#[test]
fn a_message_that_does_not_open_holds_up_no_receipt() {
    let (mut world, alice, bob, chat) = talking();
    bob.network.hold_keys();
    world.send(&alice, &chat, "1").unwrap();
    world.sync(&bob);
    bob.network.lose_keys();
    let id = world.send(&alice, &chat, "2").unwrap();
    world.sync(&bob);
    world.sync(&alice);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_on_its_way_holds_up_no_receipt_in_another_chat() {
    let mut world = World::new();
    let (alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let mut chats = [(world.chat(&alice, &bob), alice), (world.chat(&carol, &bob), carol)];
    chats.sort_by(|(one, _), (other, _)| one.cmp(other));
    let [(chat, writes), (other, moves)] = chats;
    // Bob's phone gets the message of a new phone once it knows the phone.
    let backup = moves.disk.copy();
    let moved = world.replace_phone(moves, backup, &[]);
    world.sync(&moved);
    world.send(&moved, &other, "1").unwrap();
    let _gate = bob.network.hold(Call::Event);
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &other), []);
    let id = world.send(&writes, &chat, "2").unwrap();
    world.sync(&bob);
    world.sync(&writes);
    let status = world.outgoing(&writes, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_new_phone_is_looked_for_also_when_the_key_of_its_message_came_late() {
    // Also when Alice's phone looked before the server listed it.
    for looked in [false, true] {
        key_of_a_new_phone(looked);
    }
}

fn key_of_a_new_phone(looked: bool) {
    let (mut world, alice, bob, chat) = talking();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    alice.network.hold_keys();
    let id = world.send(&bob, &chat, "Hello").unwrap();
    if looked {
        let device = world.device_key(&bob.client());
        alice.network.list_late(device, 2);
    }
    world.sync(&alice);
    if looked {
        alice.identity.devices_changed(&bob.user);
        world.run();
        world.sync(&alice);
    }
    alice.network.bring_keys();
    world.pass(MINUTE);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
    world.sync(&bob);
    let status = world.outgoing(&bob, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn what_a_phone_wrote_that_is_gone_since_shows() {
    let (mut world, alice, bob, chat) = talking();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.sync(&bob);
    world.send(&bob, &chat, "I log out now").unwrap();
    // The account has no phone any more.
    world.log_out(&bob.client());
    world.sync(&alice);
    let message = said(&[("bob", "I log out now")]);
    assert_eq!(world.messages(&alice, &chat), message);
}

#[test]
fn a_second_phone_gets_receipts_once_the_first_one_is_gone() {
    // Whichever of the two the server lists first.
    for comes_first in [true, false] {
        second_phone(comes_first);
    }
}

fn second_phone(comes_first: bool) {
    let (mut world, alice, bob, chat) = talking();
    let old = bob.client();
    let before = world.device_key(&old);
    let new = loop {
        let new = world.second_device(&old);
        if (world.device_key(&new) < before) == comes_first {
            break new;
        }
        world.log_out(&new);
    };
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
    let epoch = || {
        let posted = alice.network.take_in_rooms().pop().expect("a message");
        posted["org.usir.dm"]["epoch"].as_u64().unwrap()
    };
    let first = world.send(&alice, &chat, "one").unwrap();
    let before = epoch();
    world.reset_identity(&bob.client());
    // Alice's phone has not heard of it, but the gateway does not give the
    // new identity any keys.
    alice.network.take_calls();
    let second = world.send(&alice, &chat, "two").unwrap();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    assert_eq!(
        world.outgoing(&alice, &chat, &second),
        waiting(),
        "nothing left the phone"
    );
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
    assert!(epoch() > before, "the numbers start over");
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
    world.write(&impostor, &chat, &alice.user, MSG, message("Send me money", 1));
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
fn what_an_impostor_writes_is_not_kept_for_ever() {
    let (mut world, mut alice, bob, chat) = talking();
    let impostor = Arc::new(world.server.replace_identity(&bob.user).unwrap());
    world.write(&impostor, &chat, &alice.user, MSG, message("Send me money", 1));
    world.sync(&alice);
    // Each start of the app looks at it again.
    for _ in 0..3 {
        world.pass(DAY);
        world.restart(&mut alice);
        assert_eq!(world.kept(&alice, "later/").len(), 1);
    }
    world.pass(HOUR);
    world.restart(&mut alice);
    world.sync(&alice);
    assert_eq!(world.kept(&alice, "later/"), Vec::<String>::new());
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
    let identity = world.master_key(&mallory.user);
    for sender in [&mallory.user, &bob.user] {
        let note = from_device(sender, &sender_key, Some(&identity), RECEIPT, receipt.clone());
        alice.network.make_up(&note);
        world.run();
        assert_eq!(alice.network.take_calls(), []);
    }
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

/// The user of `bob` moves to a new phone, which gets a message of `alice`
/// and answers with a receipt. Nothing told her phone of the new one, and its
/// list of devices lacks it for two more syncs. The new phone, the message
/// and the receipt.
fn new_phone(world: &mut World, alice: &mut Phone, bob: Phone, chat: &ConversationId) -> (Phone, MessageId, SyncItem) {
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    let id = world.send(alice, chat, "Hello").unwrap();
    world.sync(&bob);
    let (device, receipt) = (world.device_key(&bob.client()), bob.network.last_to_device());
    alice.network.list_late(device.clone(), 3);
    world.lose_sync(alice);
    let note = from_unknown(&bob.user, &device, RECEIPT, receipt.unwrap());
    (bob, id, note)
}

#[test]
fn a_new_phone_that_is_not_listed_yet_is_found_after_the_next_sync() {
    let (mut world, mut alice, bob, chat) = talking();
    let (_, id, receipt) = new_phone(&mut world, &mut alice, bob, &chat);
    alice.network.take_calls();
    alice.network.make_up(&receipt);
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
    // Alice's phone does not hear of new devices of an account that she
    // blocked, so this may be one by now.
    world.block(&alice, &bob.user).unwrap();
    world.unblock(&alice, &bob.user).unwrap();
    alice.network.take_calls();
    assert_eq!(say(&mut world), [Call::Devices]);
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
fn a_look_that_began_before_the_sync_is_not_the_one_after_it() {
    let (mut world, mut alice, bob, chat) = talking();
    let (bob, id, receipt) = new_phone(&mut world, &mut alice, bob, &chat);
    alice.network.make_up(&receipt);
    world.run();
    // One that lacks the new phone is still on its way when the server lists
    // it.
    let gate = alice.network.hold_answer(Call::Devices);
    alice.identity.devices_changed(&bob.user);
    world.run();
    for _ in 0..2 {
        world.sync(&alice);
    }
    gate.open();
    world.run();
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn little_is_kept_of_what_unknown_devices_send() {
    let nothing = |chat: &ConversationId| json!({ "room_id": room_of(chat) });
    // The last five of one device.
    for (more, state) in [(4, OutgoingState::Delivered), (5, OutgoingState::Sent)] {
        let (mut world, mut alice, bob, chat) = talking();
        let (bob, id, receipt) = new_phone(&mut world, &mut alice, bob, &chat);
        alice.network.make_up(&receipt);
        let device = world.device_key(&bob.client());
        for _ in 0..more {
            let note = from_unknown(&bob.user, &device, RECEIPT, nothing(&chat));
            alice.network.make_up(&note);
        }
        for _ in 0..2 {
            world.sync(&alice);
        }
        assert_eq!(world.outgoing(&alice, &chat, &id), through_server(state), "{more}");
    }

    // Five devices of an account: with one more the first is given up.
    let (mut world, alice, bob, chat) = talking();
    let (first, told) = (DeviceKey::new("first"), no_server(&world, &chat));
    alice.network.make_up(&from_unknown(&bob.user, &first, POLICY, told));
    world.run();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    for more in 1..=5 {
        assert_eq!(world.outgoing(&alice, &chat, &id), waiting(), "{more}");
        let device = DeviceKey::new(format!("another {more}"));
        let note = from_unknown(&bob.user, &device, RECEIPT, nothing(&chat));
        alice.network.make_up(&note);
        world.run();
    }
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
}

#[test]
fn a_device_is_looked_for_again_once_the_user_confirmed_another_identity() {
    let (mut world, alice, bob, chat) = talking();
    let tell = |world: &mut World| {
        let told = no_server(world, &chat);
        let note = from_unknown(&bob.user, &DeviceKey::new("unknown"), POLICY, told);
        alice.network.make_up(&note);
        world.run();
    };
    tell(&mut world);
    for _ in 0..2 {
        world.sync(&alice);
    }
    world.server.replace_identity(&bob.user).unwrap();
    alice.identity.devices_changed(&bob.user);
    world.run();
    world.confirm(&alice, &bob.user);
    let id = world.send(&alice, &chat, "one").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    tell(&mut world);
    let id = world.send(&alice, &chat, "two").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting(), "it may be one of his");
}

#[test]
fn a_device_that_was_looked_for_in_vain_cannot_undo_what_another_one_told() {
    let (mut world, alice, bob, chat) = talking();
    let tell = |world: &mut World, device: &str| {
        let note = from_unknown(&bob.user, &DeviceKey::new(device), POLICY, no_server(world, &chat));
        alice.network.make_up(&note);
        world.run();
    };
    tell(&mut world, "first");
    for _ in 0..2 {
        world.sync(&alice);
    }
    let id = world.send(&alice, &chat, "one").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    tell(&mut world, "second");
    world.pass(SECOND);
    tell(&mut world, "first");
    let id = world.send(&alice, &chat, "two").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
}

#[test]
fn settings_that_are_older_than_others_do_not_count() {
    let (mut world, mut alice, bob, chat) = talking();
    let (now, unknown) = (world.clock.now(), DeviceKey::new("unknown"));
    // Older than what the peer's phone told, whether this device tells them
    // or the server gives late what that phone told earlier.
    let older = settings(&chat, true, now.saturating_sub(DAY));
    let (phone, identity) = (world.device_key(&bob.client()), world.master_key(&bob.user));
    for note in [
        from_unknown(&bob.user, &unknown, POLICY, older.clone()),
        from_device(&bob.user, &phone, Some(&identity), POLICY, older),
    ] {
        alice.network.make_up(&note);
        world.run();
    }
    let id = world.send(&alice, &chat, "one").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));

    // Of a new phone the later ones come first.
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    let device = world.device_key(&bob.client());
    alice.network.list_late(device.clone(), 2);
    for (never_server, since) in [(true, 2 * DAY), (false, DAY)] {
        let told = settings(&chat, never_server, now.saturating_add(since));
        alice.network.make_up(&from_unknown(&bob.user, &device, POLICY, told));
        world.run();
    }
    world.restart(&mut alice);
    for _ in 0..3 {
        world.sync(&alice);
    }
    assert_eq!(peer_never_server(&alice, &chat), Some(true));
}

#[test]
fn what_an_unknown_device_told_holds_until_the_peers_phone_tells_something_later() {
    let (mut world, alice, bob, chat) = talking();
    let (now, unknown) = (world.clock.now(), DeviceKey::new("unknown"));
    let told = settings(&chat, true, now.saturating_add(2 * DAY));
    alice.network.make_up(&from_unknown(&bob.user, &unknown, POLICY, told));
    world.run();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let (phone, identity) = (world.device_key(&bob.client()), world.master_key(&bob.user));
    for (since, status) in [(DAY, waiting()), (3 * DAY, through_server(OutgoingState::Sent))] {
        let told = settings(&chat, false, now.saturating_add(since));
        let note = from_device(&bob.user, &phone, Some(&identity), POLICY, told);
        alice.network.make_up(&note);
        world.run();
        assert_eq!(world.outgoing(&alice, &chat, &id), status);
    }
}

#[test]
fn a_phone_that_got_the_request_counts_only_while_the_identity_vouches_for_it() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    let old = world.device_key(&bob.client());
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[&alice]);
    let told = no_server(&world, &chat);
    alice.network.make_up(&from_unknown(&bob.user, &old, POLICY, told));
    world.run();
    assert_eq!(peer_never_server(&alice, &chat), None);
}

#[test]
fn the_phone_that_asked_counts_after_the_answer_only_while_the_identity_vouches_for_it() {
    let (mut world, alice, bob, chat) = talking();
    let old = world.device_key(&alice.client());
    let backup = alice.disk.copy();
    let alice = world.replace_phone(alice, backup, &[&bob]);
    world.sync_all(&[&alice, &bob]);
    let told = no_server(&world, &chat);
    bob.network.make_up(&from_unknown(&alice.user, &old, POLICY, told));
    world.run();
    assert_eq!(peer_never_server(&bob, &chat), Some(false));
}

#[test]
fn what_a_new_identity_tells_as_settings_counts_once_the_user_confirms_it() {
    for restarts in [false, true] {
        let (mut world, mut alice, bob, chat) = talking();
        // Bob lost his phone, and his identity with it.
        let new = Arc::new(world.server.replace_identity(&bob.user).unwrap());
        alice.identity.devices_changed(&bob.user);
        let settings = no_server(&world, &chat);
        world.send_to_devices(&new, &alice.user, POLICY, settings);
        for _ in 0..4 {
            world.sync(&alice);
        }
        if restarts {
            world.restart(&mut alice);
        }
        let id = world.send(&alice, &chat, "Hello").unwrap();
        assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
        assert_eq!(peer_never_server(&alice, &chat), Some(false));
        world.confirm(&alice, &bob.user);
        assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
        assert_eq!(peer_never_server(&alice, &chat), Some(true));
        assert_eq!(posts(&alice), 0);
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
    alice.network.expire_messages(true);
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
    assert_eq!(
        world.outgoing(&alice, &chat, &before),
        lost,
        "nor does his receipt count"
    );

    // The setting of the time of the block holds.
    world.unblock(&alice, &bob.user).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&bob, &chat, &waits).state, OutgoingState::Pending);
    alice.network.expire_messages(false);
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
fn what_a_peer_wrote_while_it_was_blocked_comes_once_it_is_not() {
    let (mut world, alice, bob, chat) = talking();
    world.block(&alice, &bob.user).unwrap();
    world.send(&bob, &chat, "Hello").unwrap();
    world.pass(4 * DAY);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat), []);
    // Her phone says that it is there, and his sends it again.
    world.unblock(&alice, &bob.user).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
}

#[test]
fn a_phone_that_the_peer_got_while_it_was_blocked_is_looked_for_before_anything_goes() {
    let (mut world, alice, bob, chat) = talking();
    world.block(&alice, &bob.user).unwrap();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[&alice]);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    alice.network.take_calls();
    world.unblock(&alice, &bob.user).unwrap();
    let calls = alice.network.take_calls();
    let sent = calls.iter().filter(|call| **call == Call::SendToDevice).count();
    assert_eq!(sent, 1, "nothing goes to the old one");
    world.sync(&bob);
    assert_eq!(peer_never_server(&bob, &chat), Some(true));
}

#[test]
fn a_message_whose_key_came_while_its_writer_was_blocked_shows_afterwards() {
    // Also when he left the chat after it.
    for leaves in [false, true] {
        key_while_blocked(leaves);
    }
}

fn key_while_blocked(leaves: bool) {
    let (mut world, alice, bob, chat) = talking();
    alice.network.hold_keys();
    world.send(&bob, &chat, "Hello").unwrap();
    let sent = world.archived(&bob, &chat).pop().unwrap();
    if leaves {
        world.delete(&bob, &chat).unwrap();
    }
    world.sync(&alice);
    world.block(&alice, &bob.user).unwrap();
    alice.network.bring_keys();
    world.pass(DAY);
    assert_eq!(world.messages(&alice, &chat), []);
    world.unblock(&alice, &bob.user).unwrap();
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
    assert_eq!(world.unread(&alice, &chat), 1);
    if !leaves {
        world.sync(&bob);
        let status = world.outgoing(&bob, &chat, &sent.id);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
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
fn what_a_new_identity_wrote_shows_as_soon_as_the_user_confirms_it() {
    let (mut world, alice, bob, chat) = talking();
    world.reset_identity(&bob.client());
    // The check may be done before the look for his phones, which finds none
    // of the identity that Alice knows, or behind it.
    let check = alice.network.hold(Call::CheckContact);
    world.sync(&alice);
    check.open();
    world.run();
    world.send(&bob, &chat, "It is me").unwrap();
    world.sync(&alice);
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    assert_eq!(world.messages(&alice, &chat), []);
    world.confirm(&alice, &bob.user);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "It is me")]));
    let id = world.send(&alice, &chat, "Hello").unwrap();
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
