// SPDX-License-Identifier: AGPL-3.0-only

//! The delivery settings: what they keep off the server, and how each side
//! learns those of the other.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use usir_dm::delivery::OutgoingState;
use usir_dm::engine::{HIDE_IP, NEVER_SERVER, Progress};
use usir_dm::events::{POLICY, Policy, REQUEST, Request};
use usir_dm::view::ChatSettings;
use usir_types::archive::Mutation;
use usir_types::error::codes as client_codes;
use usir_types::matrix::{SyncItem, ToDeviceEvent};
use usir_types::{Archive, Clock, ConversationId, ErrorKind, UsirError};

use crate::network::{Call, Fault, Gate};
use crate::world::{Phone, World, note_at, room_of, said, start, talking, text, through_server, waiting};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn settings(phone: &Phone, chat: &ConversationId) -> ChatSettings {
    phone.view(chat).unwrap().settings
}

/// Whether the engine gave the server a message since the last time.
fn has_posted(phone: &Phone) -> bool {
    phone.network.take_calls().contains(&Call::SendMessage)
}

#[test]
fn either_side_alone_keeps_the_messages_of_both_off_the_server() {
    for who in 0..2 {
        let (mut world, alice, bob, chat) = talking();
        let phones = [&alice, &bob];
        world.set_never_server(phones[who], &chat, Some(true)).unwrap();
        world.sync_all(&phones);
        let own = ChatSettings {
            never_server: Some(true),
            never_server_on: true,
            hide_ip: None,
            hide_ip_on: false,
            peer_never_server: Some(false),
        };
        assert_eq!(settings(phones[who], &chat), own);
        let other = ChatSettings {
            never_server: None,
            never_server_on: false,
            hide_ip: None,
            hide_ip_on: false,
            peer_never_server: Some(true),
        };
        assert_eq!(settings(phones[1 - who], &chat), other);

        let first = world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&phones);
        world.pass(HOUR);
        let second = world.send(&bob, &chat, "Hi").unwrap();
        world.pass(5 * DAY);
        world.sync_all(&phones);
        assert_eq!(world.outgoing(&alice, &chat, &first), waiting());
        assert_eq!(world.outgoing(&bob, &chat, &second), waiting());
        assert!(!has_posted(&alice) && !has_posted(&bob));

        // Once both allow it again, what waited goes.
        world.set_never_server(phones[who], &chat, None).unwrap();
        world.sync_all(&phones);
        for phone in phones {
            let expected = said(&[("alice", "Hello"), ("bob", "Hi")]);
            assert_eq!(world.messages(phone, &chat), expected);
        }
        let status = world.outgoing(&alice, &chat, &first);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
}

#[test]
fn a_default_holds_for_the_chats_without_a_choice_of_their_own() {
    let mut world = World::new();
    let (mut alice, bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let (with_bob, with_carol) = (world.chat(&alice, &bob), world.chat(&alice, &carol));
    world.set_never_server(&alice, &with_carol, Some(false)).unwrap();
    world.restart(&mut alice);
    world.set_default(&alice, NEVER_SERVER, true);
    world.set_default(&alice, HIDE_IP, true);
    let of = |choice, on| ChatSettings {
        never_server: choice,
        never_server_on: on,
        hide_ip: None,
        hide_ip_on: true,
        peer_never_server: Some(false),
    };
    assert_eq!(settings(&alice, &with_bob), of(None, true));
    assert_eq!(settings(&alice, &with_carol), of(Some(false), false));
    world.sync_all(&[&alice, &bob, &carol]);
    assert_eq!(settings(&bob, &with_bob).peer_never_server, Some(true));
    assert_eq!(settings(&carol, &with_carol).peer_never_server, Some(false));

    // Also when it changed while the engine was not there.
    world.close(&mut alice);
    world.set_default(&alice, NEVER_SERVER, false);
    world.open(&mut alice);
    assert_eq!(settings(&alice, &with_bob), of(None, false));
    world.sync_all(&[&alice, &bob, &carol]);
    assert_eq!(settings(&bob, &with_bob).peer_never_server, Some(false));

    // A new chat starts with them, and its request says so.
    world.set_default(&bob, NEVER_SERVER, true);
    let dave = world.phone("dave");
    let chat = world.chat(&bob, &dave);
    assert!(settings(&bob, &chat).never_server_on);
    assert_eq!(settings(&dave, &chat).peer_never_server, Some(true));
}

#[test]
fn while_the_defaults_cannot_be_read_nothing_goes_through_the_server_and_no_chat_starts() {
    let (mut world, alice, bob, chat) = talking();
    let carol = world.phone("carol");
    alice.disk.lose_settings(true);
    world.set_default(&alice, NEVER_SERVER, true);
    alice.network.take_calls();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert!(world.start(&alice, start(&carol.user)).is_err());
    let calls = alice.network.take_calls();
    assert!(!calls.contains(&Call::SendMessage) && !calls.contains(&Call::SendToDevice));
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());

    // The phone tries again by itself.
    alice.disk.lose_settings(false);
    world.pass(Duration::from_secs(60));
    assert!(settings(&alice, &chat).never_server_on);
    assert_eq!(world.progress(&alice, &chat), [Progress::AsksForServer]);
    assert!(!has_posted(&alice));
    world.sync(&bob);
    assert_eq!(settings(&bob, &chat).peer_never_server, Some(true));
    let with_carol = world.request(&alice, &carol);
    assert_eq!(settings(&carol, &with_carol).peer_never_server, Some(true));

    // Also when it has nothing else to do.
    world.decline(&carol, &with_carol).unwrap();
    world.sync_all(&[&alice, &bob, &carol]);
    alice.disk.lose_settings(true);
    world.set_default(&alice, NEVER_SERVER, false);
    // What the user would be asked may not be so any more.
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    alice.disk.lose_settings(false);
    world.pass(Duration::from_secs(60));
    assert!(!settings(&alice, &chat).never_server_on);
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
}

#[test]
fn a_setting_holds_for_the_message_that_the_user_sends_right_after_it() {
    let (mut world, alice, bob, chat) = talking();
    alice.network.take_calls();
    let (disk, sending) = (alice.disk.clone(), alice.sending(&chat, "Hello"));
    let setting = Mutation::SetSetting {
        key: NEVER_SERVER.to_owned(),
        value: Some(true.into()),
    };
    let id = world.call(async move {
        disk.commit(vec![setting]).await.unwrap();
        sending.await.unwrap()
    });
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
    assert!(!has_posted(&alice));

    world.set_default(&alice, NEVER_SERVER, false);
    alice.network.take_calls();
    let (engine, to) = (alice.engine(), chat.clone());
    let id = world.call(async move {
        let set = engine.set_never_server(&to, Some(true));
        let sent = engine.send(&to, text("Again"), None);
        let (set, sent) = futures::join!(set, sent);
        set.unwrap();
        sent.unwrap()
    });
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
    assert!(!has_posted(&alice));
    drop(bob);
}

#[test]
fn a_message_that_has_not_begun_stays_off_the_server_when_a_setting_changes() {
    let (mut world, alice, bob, chat) = talking();
    alice
        .network
        .fault(Call::SendMessage, Fault::Refused(UsirError::network("down")));
    let tried = world.send(&alice, &chat, "one").unwrap();
    let next = world.send(&alice, &chat, "two").unwrap();
    world.set_never_server(&bob, &chat, Some(true)).unwrap();
    world.sync(&alice);
    alice.network.take_calls();
    world.pass(DAY);
    assert!(!has_posted(&alice));
    // The marker says that the server may have seen the first one.
    let status = world.outgoing(&alice, &chat, &tried);
    assert_eq!(status, through_server(OutgoingState::Pending));
    assert_eq!(world.outgoing(&alice, &chat, &next), waiting());

    // One that is on its way ends as it does, once, and the next one waits.
    world.set_never_server(&bob, &chat, None).unwrap();
    let gate = alice.network.hold(Call::SendMessage);
    world.sync(&alice);
    alice.network.take_calls();
    for choice in [Some(true), None, Some(true)] {
        world.set_never_server(&alice, &chat, choice).unwrap();
    }
    assert!(!has_posted(&alice));
    gate.open();
    world.run();
    let status = world.outgoing(&alice, &chat, &tried);
    assert_eq!(status, through_server(OutgoingState::Sent));
    assert_eq!(world.outgoing(&alice, &chat, &next), waiting());
}

#[test]
fn what_failed_before_goes_at_once_when_the_server_may_be_used_again() {
    let (mut world, alice, bob, chat) = talking();
    let refuse = |phone: &Phone, call| {
        for _ in 0..5 {
            let refused = UsirError::new(ErrorKind::Forbidden, client_codes::M_FORBIDDEN, "no");
            phone.network.fault(call, Fault::Refused(refused));
        }
    };
    // Alice's next message and Bob's receipt for the first one wait an hour
    // each for another try.
    let first = world.send(&alice, &chat, "Hello").unwrap();
    refuse(&bob, Call::SendToDevice);
    world.sync(&bob);
    refuse(&alice, Call::SendMessage);
    let second = world.send(&alice, &chat, "Are you there?").unwrap();
    world.pass(10 * MINUTE);
    let state = |world: &mut World, id| world.outgoing(&alice, &chat, id).state;
    assert_eq!(state(&mut world, &first), OutgoingState::Sent);
    assert_eq!(state(&mut world, &second), OutgoingState::Pending);
    for phone in [&alice, &bob] {
        world.set_never_server(phone, &chat, Some(true)).unwrap();
    }
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        world.set_never_server(phone, &chat, None).unwrap();
    }
    world.sync_all(&[&alice, &bob]);
    assert_eq!(state(&mut world, &first), OutgoingState::Delivered);
    assert_eq!(state(&mut world, &second), OutgoingState::Delivered);

    // But not before the time that the server asked to wait for.
    let limited =
        UsirError::new(ErrorKind::RateLimited, client_codes::M_LIMIT_EXCEEDED, "429").with_retry_after_ms(90_000);
    alice.network.fault(Call::SendMessage, Fault::Refused(limited));
    let third = world.send(&alice, &chat, "Fine").unwrap();
    alice.network.take_calls();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.set_never_server(&alice, &chat, None).unwrap();
    world.pass(MINUTE);
    assert!(!has_posted(&alice));
    world.pass(MINUTE);
    assert_eq!(state(&mut world, &third), OutgoingState::Sent);
}

#[test]
fn the_settings_are_told_until_the_peer_has_them() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.sync(&bob);
    let down = UsirError::network("down");
    bob.network.fault(Call::SendToDevice, Fault::Refused(down));
    world.accept(&bob, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(settings(&alice, &chat).peer_never_server, None);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting(), "Bob may not want it");
    // Bob's phone tries again, but the message gets lost on Alice's phone,
    // which asks for it after a while.
    world.pass(Duration::from_secs(60));
    world.lose_sync(&mut alice);
    assert_eq!(settings(&alice, &chat).peer_never_server, None);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
    world.pass(HOUR);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(settings(&alice, &chat).peer_never_server, Some(false));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
}

#[test]
fn a_change_before_the_answer_to_the_request_counts() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    bob.network.take_calls();
    world.set_never_server(&bob, &chat, Some(true)).unwrap();
    world.set_never_server(&bob, &chat, Some(false)).unwrap();
    world.sync(&bob);
    assert_eq!(settings(&bob, &chat).peer_never_server, Some(true));
    assert_eq!(bob.network.take_calls(), [], "Bob has not answered the request");
    world.accept(&bob, &chat).unwrap();
    let id = world.send(&bob, &chat, "Hello").unwrap();
    assert_eq!(world.outgoing(&bob, &chat, &id), waiting());
    world.sync(&alice);
    assert_eq!(settings(&alice, &chat).peer_never_server, Some(false));
}

#[test]
fn a_change_that_overtakes_the_request_counts() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let gate = alice.network.hold(Call::SendToDevice);
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.sync(&bob);
    assert_eq!(bob.state(&chat), None, "the change alone shows nothing");
    gate.open();
    world.run();
    world.sync(&bob);
    assert_eq!(settings(&bob, &chat).peer_never_server, Some(true));
}

#[test]
fn a_new_phone_is_told_what_the_old_one_never_saw() {
    // Bob's settings go to Alice's phone, which is replaced before its next
    // sync: while his request waits, when she accepted it and his phone has
    // not heard of that, and when it has.
    for (accepted, heard) in [(false, false), (true, false), (true, true)] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.request(&bob, &alice);
        if accepted {
            world.accept(&alice, &chat).unwrap();
        }
        if heard {
            world.sync_all(&[&alice, &bob]);
        }
        world.set_never_server(&bob, &chat, Some(true)).unwrap();
        let backup = alice.disk.copy();
        let alice = world.replace_phone(alice, backup, &[&bob]);
        world.sync(&alice);
        let told = settings(&alice, &chat).peer_never_server;
        assert_eq!(told, Some(true), "{accepted} {heard}");
    }
}

#[test]
fn a_request_that_comes_again_brings_the_settings_of_now() {
    for (accepted, blocked) in [(false, false), (true, false), (true, true)] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.request(&alice, &bob);
        if accepted {
            world.accept(&bob, &chat).unwrap();
            world.sync_all(&[&alice, &bob]);
        }
        if blocked {
            world.block(&bob, &alice.user).unwrap();
        }
        // As her phone sends it to a new phone of his, which already has the
        // chat when it comes from a backup, or as her new phone does whose
        // backup is from before his answer.
        let again = Request {
            room_id: room_of(&chat),
            note: Some(note_at(world.clock.now(), "Hello again")),
            source: None,
            policy: Some(Policy {
                never_server: true,
                hide_ip: true,
                clock: world.clock.now().saturating_add(HOUR),
            }),
        };
        let before = bob.view(&chat).unwrap();
        world.send_to_devices(&alice.client(), &bob.user, REQUEST, again.to_content());
        world.sync(&bob);
        let after = bob.view(&chat).unwrap();
        assert_eq!(after.settings.peer_never_server, Some(true), "{accepted} {blocked}");
        assert_eq!(after.request, before.request, "nothing else changes");
        assert_eq!(after.state, before.state);
    }
}

#[test]
fn a_change_that_comes_with_the_request_counts() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    // The change comes in the same sync as the request and before the server
    // told who sent that, even when the check has begun by then.
    for held in [false, true] {
        let chat = world.start(&alice, start(&bob.user)).unwrap();
        world.set_never_server(&alice, &chat, Some(true)).unwrap();
        let gate = held.then(|| bob.network.hold(Call::CheckContact));
        world.sync(&bob);
        gate.iter().for_each(Gate::open);
        world.run();
        assert_eq!(settings(&bob, &chat).peer_never_server, Some(true), "{held}");
        world.accept(&bob, &chat).unwrap();
        world.send(&bob, &chat, "Hello").unwrap();
        assert!(!has_posted(&bob));
        world.delete(&bob, &chat).unwrap();
        world.sync_all(&[&alice, &bob]);
        world.delete(&alice, &chat).unwrap();
    }

    // Only from the device that sent the request, and nothing older.
    let mallory = world.device("mallory");
    let (hers, another) = (world.device_key(&alice.client()), world.device_key(&mallory));
    let now = world.clock.now().as_millis();
    for (sender_key, clock, counts) in [
        (&hers, now + 1, true),
        (&hers, now - 1, false),
        (&another, now + 1, false),
    ] {
        let chat = world.start(&alice, start(&bob.user)).unwrap();
        let gate = bob.network.hold(Call::CheckContact);
        world.sync(&bob);
        bob.network.make_up(&SyncItem::ToDevice(ToDeviceEvent {
            sender: alice.user.clone(),
            sender_device: None,
            sender_key: Some(sender_key.clone()),
            sender_master_key: None,
            event_type: POLICY.to_owned(),
            content: json!({
                "v": 1, "room_id": room_of(&chat), "never_server": true, "hide_ip": false, "clock": clock,
            }),
        }));
        world.run();
        gate.open();
        world.run();
        assert_eq!(
            settings(&bob, &chat).peer_never_server,
            Some(counts),
            "{sender_key} {clock}"
        );
        world.delete(&bob, &chat).unwrap();
        world.sync_all(&[&alice, &bob]);
        world.delete(&alice, &chat).unwrap();
    }
}

#[test]
fn a_phone_with_an_older_backup_takes_up_the_settings_again() {
    let (mut world, alice, bob, chat) = talking();
    let backup = alice.disk.copy();
    world.pass(HOUR);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.set_never_server(&bob, &chat, Some(true)).unwrap();
    world.sync_all(&[&alice, &bob]);
    let alice = world.replace_phone(alice, backup, &[&bob]);
    assert!(!settings(&alice, &chat).never_server_on, "the backup is older");
    assert_eq!(settings(&alice, &chat).peer_never_server, Some(false));
    world.sync_all(&[&alice, &bob]);
    // Bob's phone told its settings to the new phone, and got the current
    // ones, although their clock was behind.
    assert_eq!(settings(&alice, &chat).peer_never_server, Some(true));
    assert_eq!(settings(&bob, &chat).peer_never_server, Some(false));
}

#[test]
fn a_phone_that_goes_back_to_older_settings_hears_that_there_are_later_ones() {
    let (mut world, mut alice, bob, chat) = talking();
    world.set_online(&alice, false);
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    // At that time it had still to tell them.
    let earlier = alice.disk.copy();
    world.set_online(&alice, true);
    world.pass(HOUR);
    world.set_never_server(&alice, &chat, None).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(settings(&bob, &chat).peer_never_server, Some(false));
    world.close(&mut alice);
    alice.disk = Arc::new(earlier);
    world.open(&mut alice);
    assert!(settings(&alice, &chat).never_server_on);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(settings(&bob, &chat).peer_never_server, Some(true));
}

#[test]
fn the_server_cannot_read_the_settings_anywhere() {
    let (mut world, alice, bob, chat) = talking();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.set_default(&bob, HIDE_IP, true);
    world.sync_all(&[&alice, &bob]);
    world.set_never_server(&alice, &chat, Some(false)).unwrap();
    world.sync_all(&[&alice, &bob]);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat).len(), 1);
    for phone in [&alice, &bob] {
        let in_rooms = phone.network.take_in_rooms();
        assert!(!in_rooms.is_empty());
        for content in in_rooms {
            let content = content.to_string();
            for name in ["never_server", "hide_ip", "policy"] {
                assert!(!content.contains(name), "{name} in {content}");
            }
        }
    }
}

#[test]
fn a_choice_for_no_chat_is_refused() {
    let mut world = World::new();
    let alice = world.phone("alice");
    let elsewhere = ConversationId::new("dm/!elsewhere:hs1.usir.test");
    let error = world.set_never_server(&alice, &elsewhere, Some(true)).unwrap_err();
    assert_eq!(error.code, client_codes::NOT_FOUND);
}
