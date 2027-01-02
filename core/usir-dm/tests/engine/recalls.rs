// SPDX-License-Identifier: AGPL-3.0-only

//! Messages that are taken back: what each side keeps, what goes to the
//! peer's phone, and which copies the server still has.

use std::time::Duration;

use serde_json::{Value, json};
use usir_dm::delivery::{OutgoingState, Path};
use usir_dm::engine::{ChatAlert, ChatState, NEVER_SERVER, Progress, WaitsFor};
use usir_dm::events::{RECALL, RECEIPT};
use usir_dm::view::ChatView;
use usir_types::error::codes as client_codes;
use usir_types::matrix::{SyncItem, ToDeviceEvent, codes as matrix_codes};
use usir_types::{Clock, ConversationId, ErrorKind, MatrixGateway, MessageId, UsirError};

use crate::channels::{apps_open, clear, connected, is_connected, over};
use crate::network::{Call, Fault};
use crate::trust::{from_device, from_unknown};
use crate::world::{Phone, RECALLED, World, room_of, said, start, start_with, talking, through_server};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The recalls that `phone` sent through the server since the last time.
pub fn told(phone: &Phone) -> Vec<Value> {
    sent(phone, RECALL)
}

/// The messages to devices of the type `kind` since the last time.
fn sent(phone: &Phone, kind: &str) -> Vec<Value> {
    let sent = phone.network.take_to_devices().into_iter();
    sent.filter_map(|(sent, content)| (sent == kind).then_some(content))
        .collect()
}

/// What `phone` shows of a chat in which one message of Alice was taken back.
fn only_the_recall(world: &mut World, phone: &Phone, chat: &ConversationId) {
    assert_eq!(world.messages(phone, chat), said(&[("alice", RECALLED)]));
    assert!(!world.keeps(phone, "Hello"));
}

/// The phones have nothing more to do, however much time passes.
fn all_is_done(world: &mut World, phones: &[&Phone]) {
    world.sync_all(phones);
    for phone in phones {
        phone.network.take_calls();
    }
    world.pass(30 * DAY);
    for phone in phones {
        assert_eq!(phone.network.take_calls(), []);
    }
}

fn limited(wait: Duration) -> UsirError {
    let error = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "too fast");
    error.with_retry_after_ms(wait.as_millis() as u64)
}

fn refusal() -> UsirError {
    UsirError::new(ErrorKind::Internal, "M_UNKNOWN", "no")
}

#[test]
fn what_went_through_the_server_is_gone_there_and_on_both_phones() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.on_server(&alice, &chat), std::slice::from_ref(&id));
    assert!(world.keeps(&bob, "Hello"));
    let shown = bob.view(&chat);

    world.pass(HOUR);
    world.recall(&alice, &chat, &id).unwrap();
    only_the_recall(&mut world, &alice, &chat);
    assert_eq!(world.on_server(&alice, &chat), []);
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        through_server(OutgoingState::Delivered)
    );
    assert_eq!(world.unread(&bob, &chat), 1);
    world.sync(&bob);
    only_the_recall(&mut world, &bob, &chat);
    assert_eq!(world.unread(&bob, &chat), 0, "there is nothing left to read");
    let nothing_new = shown.map(|chat| ChatView { unread: 0, ..chat });
    assert_eq!(bob.view(&chat), nothing_new);

    // Once is enough.
    all_is_done(&mut world, &[&alice, &bob]);
    world.recall(&alice, &chat, &id).unwrap();
    assert_eq!(alice.network.take_calls(), []);

    // What comes later goes as before.
    let later = world.send(&alice, &chat, "Good morning").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(
        world.messages(&bob, &chat),
        said(&[("alice", RECALLED), ("alice", "Good morning")])
    );
    assert_eq!(
        world.outgoing(&alice, &chat, &later),
        through_server(OutgoingState::Delivered)
    );
}

#[test]
fn only_a_message_of_this_side_can_be_taken_back() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    let elsewhere = ConversationId::new("dm/!elsewhere:hs1.usir.test");
    let unknown = MessageId::new("019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e");
    for (phone, chat, message) in [(&bob, &chat, &id), (&alice, &chat, &unknown), (&alice, &elsewhere, &id)] {
        let error = world.recall(phone, chat, message).unwrap_err();
        assert_eq!(error.code, client_codes::NOT_FOUND);
    }
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Hello")]));
}

#[test]
fn a_direct_message_is_taken_back_while_the_peer_is_away() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    for phone in [&alice, &bob] {
        world.set_default(phone, NEVER_SERVER, true);
    }
    world.sync_all(&[&alice, &bob]);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let direct = over(Path::Direct, OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), direct);
    world.close(&mut bob);
    world.pass(MINUTE);
    assert!(!is_connected(&world, &alice));

    clear(&[&alice, &bob]);
    alice.network.take_calls();
    world.recall(&alice, &chat, &id).unwrap();
    only_the_recall(&mut world, &alice, &chat);
    assert_eq!(world.outgoing(&alice, &chat, &id), direct, "it says how it went");
    // The server hears which message is meant and nothing of what it said.
    let recalls = told(&alice);
    let [recall] = recalls.as_slice() else {
        panic!("one recall: {recalls:?}");
    };
    let clock = recall["clock"].as_u64().unwrap();
    let epoch = recall["epoch"].as_u64().unwrap();
    let expected = json!({
        "v": 1,
        "room_id": room_of(&chat),
        "message_id": id,
        "seq": 2,
        "epoch": epoch,
        "clock": clock,
    });
    assert_eq!(*recall, expected);
    world.pass(DAY);

    world.open(&mut bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    world.sync_all(&[&bob, &alice]);
    only_the_recall(&mut world, &bob, &chat);
    for phone in [&alice, &bob] {
        assert!(phone.network.take_posts().is_empty(), "no message in the room");
        assert!(
            !phone.network.take_calls().contains(&Call::Redact),
            "nothing to delete there"
        );
    }
}

#[test]
fn a_recall_goes_over_the_channel_when_there_is_one() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    alice.network.take_calls();
    world.recall(&alice, &chat, &id).unwrap();
    for phone in [&alice, &bob] {
        only_the_recall(&mut world, phone, &chat);
    }
    assert_eq!(alice.network.take_calls(), []);

    // The channel breaks off before Bob confirms.
    let id = world.send(&alice, &chat, "Hello again").unwrap();
    world.set_online(&bob, false);
    world.recall(&alice, &chat, &id).unwrap();
    assert_eq!(told(&alice), Vec::<Value>::new());
    world.pass(HOUR);
    assert_eq!(told(&alice).len(), 1);
    world.set_online(&bob, true);
    world.sync_all(&[&bob, &alice]);
    assert_eq!(
        world.messages(&bob, &chat),
        said(&[("alice", RECALLED), ("alice", RECALLED)])
    );
}

#[test]
fn a_message_that_never_left_goes_without_a_trace() {
    let (mut world, mut alice, bob, chat) = talking();
    world.set_online(&alice, false);
    let first = world.send(&alice, &chat, "Hello").unwrap();
    world.send(&alice, &chat, "How are you?").unwrap();
    world.pass(HOUR);
    world.restart(&mut alice);
    world.recall(&alice, &chat, &first).unwrap();
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "How are you?")]));
    assert!(!world.keeps(&alice, "Hello"));
    let records = world.kept(&alice, "out/");
    assert!(!records.iter().any(|key| key.contains(first.as_str())), "{records:?}");
    let error = world.recall(&alice, &chat, &first).unwrap_err();
    assert_eq!(error.code, client_codes::NOT_FOUND);

    // Nor does Bob learn that there was one: the next has its number.
    clear(&[&alice]);
    world.set_online(&alice, true);
    world.pass(MINUTE);
    let in_room = alice.network.take_in_rooms();
    let numbers: Vec<_> = in_room.iter().map(|content| &content["org.usir.dm"]["seq"]).collect();
    assert_eq!(numbers, [1]);
    assert_eq!(told(&alice), Vec::<Value>::new());
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "How are you?")]));
    assert_eq!(world.progress(&alice, &chat), []);
}

#[test]
fn a_message_on_its_way_to_the_server_is_deleted_there() {
    // The server has it before the user takes it back, or gets it after.
    for (reached, restarts) in [(true, false), (false, false), (true, true)] {
        let (mut world, mut alice, bob, chat) = talking();
        let gate = if reached {
            alice.network.hold_answer(Call::SendMessage)
        } else {
            alice.network.hold(Call::SendMessage)
        };
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.recall(&alice, &chat, &id).unwrap();
        only_the_recall(&mut world, &alice, &chat);
        if restarts {
            // Its answer never comes, but the next sync brings the message.
            world.restart(&mut alice);
            assert_eq!(world.on_server(&alice, &chat), [id]);
            world.sync(&alice);
        } else {
            gate.open();
            world.run();
        }
        assert_eq!(world.on_server(&alice, &chat), [], "{reached} {restarts}");
        world.sync(&bob);
        only_the_recall(&mut world, &bob, &chat);
        all_is_done(&mut world, &[&alice, &bob]);
    }
}

#[test]
fn the_peer_never_sees_what_it_did_not_fetch() {
    let (mut world, alice, bob, chat) = talking();
    // The clock of a phone does not say where that is.
    world.set_clock(&bob, -60);
    world.pass(MINUTE);
    let sent = world.clock.now();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let last = world.send(&alice, &chat, "Good night").unwrap();
    let shown = bob.view(&chat).unwrap().last_activity;
    world.pass(MINUTE);
    world.recall(&alice, &chat, &id).unwrap();
    world.recall(&alice, &chat, &last).unwrap();
    world.sync_all(&[&bob, &alice]);
    // It stands where the message was.
    for phone in [&alice, &bob] {
        let messages = world.archived(phone, &chat);
        assert_eq!(messages.iter().map(|m| &m.id).collect::<Vec<_>>(), [&id, &last]);
        assert!(messages.iter().all(|m| m.timestamp >= sent), "{}", phone.user);
        assert!(!world.keeps(phone, "Hello") && !world.keeps(phone, "Good night"));
    }
    assert_eq!(world.unread(&bob, &chat), 0);
    assert_eq!(bob.view(&chat).unwrap().last_activity, shown);
    all_is_done(&mut world, &[&alice, &bob]);
}

#[test]
fn every_copy_is_deleted_also_those_that_only_a_sync_tells_of() {
    let (mut world, mut alice, bob, chat) = talking();
    for _ in 0..2 {
        alice.network.fault(Call::SendMessage, Fault::AnswerLost);
    }
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(6 * SECOND);
    world.restart(&mut alice);
    world.pass(MINUTE);
    assert_eq!(world.on_server(&alice, &chat), vec![id.clone(); 3]);
    assert_eq!(world.copies(&alice, &chat, &id).len(), 1);
    world.sync(&alice);
    assert_eq!(world.copies(&alice, &chat, &id).len(), 3);

    // The server lets an account delete only a few messages a minute.
    alice.network.take_calls();
    alice.network.fault(Call::Redact, Fault::AnswerLost);
    alice.network.fault(Call::Redact, Fault::Refused(limited(MINUTE)));
    world.recall(&alice, &chat, &id).unwrap();
    world.pass(6 * SECOND);
    world.pass(50 * SECOND);
    let tries = |calls: Vec<Call>| calls.into_iter().filter(|call| *call == Call::Redact).count();
    assert_eq!(tries(alice.network.take_calls()), 2);
    world.pass(20 * SECOND);
    assert_eq!(tries(alice.network.take_calls()), 3);
    assert_eq!(world.on_server(&alice, &chat), []);
    all_is_done(&mut world, &[&alice, &bob]);
    only_the_recall(&mut world, &bob, &chat);
}

#[test]
fn a_recall_waits_for_the_network_and_outlives_the_app() {
    let (mut world, mut alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.set_online(&alice, false);
    world.recall(&alice, &chat, &id).unwrap();
    only_the_recall(&mut world, &alice, &chat);
    world.restart(&mut alice);
    world.pass(DAY);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    world.set_online(&alice, true);
    assert_eq!(world.on_server(&alice, &chat), []);
    world.sync(&bob);
    only_the_recall(&mut world, &bob, &chat);
    all_is_done(&mut world, &[&alice, &bob]);
}

#[test]
fn a_recall_outlives_what_a_full_disk_held_up() {
    let (mut world, mut alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    // The phone cannot note what the receipt says. Neither can it tell Bob of
    // anything before the user confirms his new identity.
    alice.disk.set_full(true);
    world.sync(&alice);
    world.reset_identity(&bob.client());
    world.check_elsewhere(&alice, &bob.user);
    world.set_online(&alice, false);
    alice.disk.set_full(false);
    // What waited comes to the disk now. It must not undo what the user does.
    world.recall(&alice, &chat, &id).unwrap();
    world.restart(&mut alice);
    world.set_online(&alice, true);
    assert_eq!(world.on_server(&alice, &chat), []);
    world.confirm(&alice, &bob.user);
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        only_the_recall(&mut world, phone, &chat);
    }
}

#[test]
fn a_new_phone_takes_up_a_recall_after_its_first_sync() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.set_online(&alice, false);
    world.recall(&alice, &chat, &id).unwrap();
    let backup = alice.disk.copy();
    // The phone does not know the room yet, and the server has the message.
    let alice = world.replace_phone(alice, backup, &[&bob]);
    world.pass(HOUR);
    assert_eq!(world.on_server(&bob, &chat), []);
    world.sync(&alice);
    assert!(alice.network.take_calls().contains(&Call::Redact));
    world.sync(&bob);
    for phone in [&alice, &bob] {
        only_the_recall(&mut world, phone, &chat);
    }
    all_is_done(&mut world, &[&alice, &bob]);
}

#[test]
fn a_copy_that_is_gone_already_is_not_deleted_again_and_again() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.set_online(&alice, false);
    world.recall(&alice, &chat, &id).unwrap();
    let gone = UsirError::not_found("the server let go of it");
    alice.network.fault(Call::Redact, Fault::Refused(gone));
    alice.network.take_calls();
    world.set_online(&alice, true);
    world.pass(DAY);
    let calls = alice.network.take_calls().into_iter();
    assert_eq!(calls.filter(|call| *call == Call::Redact).count(), 1);
}

#[test]
fn what_waited_behind_a_refused_message_goes_once_that_is_taken_back() {
    let (mut world, alice, bob, chat) = talking();
    for _ in 0..5 {
        alice.network.fault(Call::SendMessage, Fault::Refused(refusal()));
    }
    let refused = world.send(&alice, &chat, "Hello").unwrap();
    let next = world.send(&alice, &chat, "How are you?").unwrap();
    world.pass(10 * MINUTE);
    let failed = [Progress::Failed(refusal()), Progress::Failed(refusal())];
    assert_eq!(world.progress(&alice, &chat), failed);
    world.recall(&alice, &chat, &refused).unwrap();
    assert_eq!(world.on_server(&alice, &chat), [next]);
    world.sync_all(&[&bob, &alice]);
    let expected = said(&[("alice", RECALLED), ("alice", "How are you?")]);
    assert_eq!(world.messages(&bob, &chat), expected, "the server may have had it");
    assert_eq!(world.progress(&alice, &chat), []);
}

#[test]
fn no_setting_and_no_wait_holds_a_recall_up() {
    let (mut world, alice, bob, chat) = apps_open();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        world.set_never_server(phone, &chat, Some(true)).unwrap();
        world.show_app(phone, false);
    }
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    let waits = world.send(&alice, &chat, "Are you there?").unwrap();
    assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::BothChoices)]);
    clear(&[&alice]);
    world.recall(&alice, &chat, &id).unwrap();
    assert_eq!(told(&alice).len(), 1);
    assert_eq!(world.on_server(&alice, &chat), []);
    world.sync_all(&[&bob, &alice]);
    only_the_recall(&mut world, &bob, &chat);

    // The one that waits never went anywhere.
    world.recall(&alice, &chat, &waits).unwrap();
    assert_eq!(told(&alice), Vec::<Value>::new());
    only_the_recall(&mut world, &alice, &chat);
}

#[test]
fn an_account_that_the_user_blocked_hears_of_a_recall_once() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.block(&alice, &bob.user).unwrap();
    world.pass(DAY);
    alice.network.take_calls();
    world.recall(&alice, &chat, &id).unwrap();
    let mut calls = alice.network.take_calls();
    calls.sort();
    assert_eq!(calls, [Call::Devices, Call::Redact, Call::SendToDevice]);
    world.sync(&bob);
    only_the_recall(&mut world, &bob, &chat);

    // Whatever Bob does then, Alice's phone does not stir.
    world.send(&bob, &chat, "Why?").unwrap();
    world.set_default(&bob, NEVER_SERVER, true);
    world.run();
    world.sync_all(&[&alice, &bob]);
    world.pass(30 * DAY);
    assert_eq!(alice.network.take_calls(), []);
    // Nor when the server has long dropped the recall.
    world.set_default(&bob, NEVER_SERVER, false);
    world.run();
    world.sync(&alice);
    world.pass(DAY);
    assert_eq!(alice.network.take_calls(), []);
    let bob = world.replace_phone(bob, Default::default(), &[&alice]);
    world.sync_all(&[&alice, &bob]);
    world.pass(30 * DAY);
    assert_eq!(alice.network.take_calls(), []);
}

#[test]
fn a_blocked_account_that_nothing_reaches_is_not_tried_for_ever() {
    for has_phone in [false, true] {
        let (mut world, mut alice, bob, chat) = talking();
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&alice, &bob]);
        world.block(&alice, &bob.user).unwrap();
        world.sync(&alice);
        world.set_online(&alice, false);
        world.recall(&alice, &chat, &id).unwrap();
        if has_phone {
            // Its server lists one, and lets nobody write to it.
            for _ in 0..100 {
                let gone = UsirError::not_found("no session with the device");
                alice.network.fault(Call::SendToDevice, Fault::Refused(gone));
            }
        } else {
            world.log_out(&bob.client());
        }
        alice.network.take_calls();
        world.set_online(&alice, true);
        world.pass(HOUR);
        let calls = alice.network.take_calls();
        assert!(calls.len() < 20, "{calls:?}");
        world.pass(30 * DAY);
        assert_eq!(alice.network.take_calls(), [], "{has_phone}");
        world.restart(&mut alice);
        world.sync(&alice);
        world.pass(DAY);
        assert_eq!(alice.network.take_calls(), [], "{has_phone}");

        // Once the user wants to hear from Bob again, his phone gets it, or
        // the next one that he has.
        alice.network.clear_faults();
        let bob = if has_phone {
            bob
        } else {
            let backup = bob.disk.copy();
            world.replace_phone(bob, backup, &[&alice])
        };
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
        clear(&[&alice]);
        world.unblock(&alice, &bob.user).unwrap();
        world.sync(&alice);
        world.sync(&bob);
        only_the_recall(&mut world, &bob, &chat);
    }
}

#[test]
fn a_recall_of_a_blocked_account_counts_once_the_user_unblocks_it() {
    // While the server would still have the recall, and later.
    for blocked_for in [MINUTE, 4 * DAY] {
        let (mut world, alice, bob, chat) = talking();
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&alice, &bob]);
        world.block(&bob, &alice.user).unwrap();
        world.recall(&alice, &chat, &id).unwrap();
        bob.network.take_calls();
        world.sync(&bob);
        world.pass(blocked_for);
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
        assert_eq!(bob.network.take_calls(), []);
        world.unblock(&bob, &alice.user).unwrap();
        for _ in 0..3 {
            world.sync_all(&[&alice, &bob]);
            world.pass(MINUTE);
        }
        only_the_recall(&mut world, &bob, &chat);
        all_is_done(&mut world, &[&alice, &bob]);
    }
}

#[test]
fn the_peers_next_phone_hears_of_a_recall_that_the_last_one_did_not_confirm() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    let backup = bob.disk.copy();
    world.recall(&alice, &chat, &id).unwrap();
    assert_eq!(told(&alice).len(), 1);
    // The old phone never fetches it.
    let bob = world.replace_phone(bob, backup, &[&alice]);
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    only_the_recall(&mut world, &bob, &chat);
    all_is_done(&mut world, &[&alice, &bob]);
}

#[test]
fn a_recall_from_a_phone_that_is_new_here_counts() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    let backup = alice.disk.copy();
    // Bob's phone does not hear at once that Alice has another one.
    let alice = world.replace_phone(alice, backup, &[]);
    let key = world.device_key(&alice.client());
    bob.network.list_late(key, 3);
    world.sync(&alice);
    world.recall(&alice, &chat, &id).unwrap();
    world.sync(&bob);
    only_the_recall(&mut world, &bob, &chat);
    for _ in 0..4 {
        world.sync_all(&[&bob, &alice]);
        world.pass(MINUTE);
        world.send(&alice, &chat, "Still me").unwrap();
        world.sync(&bob);
    }
    world.sync_all(&[&bob, &alice]);
    world.pass(DAY);
    alice.network.take_calls();
    world.pass(30 * DAY);
    assert_eq!(alice.network.take_calls(), [], "Bob's phone confirmed it");
}

#[test]
fn a_new_phone_that_only_takes_a_message_back_hears_that_this_counts() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    let backup = alice.disk.copy();
    let alice = world.replace_phone(alice, backup, &[]);
    let key = world.device_key(&alice.client());
    bob.network.list_late(key, 2);
    world.sync(&alice);
    clear(&[&bob]);
    world.recall(&alice, &chat, &id).unwrap();
    world.sync(&bob);
    only_the_recall(&mut world, &bob, &chat);
    for _ in 0..3 {
        world.sync(&bob);
    }
    assert_eq!(sent(&bob, RECEIPT).len(), 1);
    all_is_done(&mut world, &[&alice, &bob]);
}

#[test]
fn a_new_identity_hears_nothing_before_the_user_confirms_it() {
    let (mut world, mut alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.reset_identity(&bob.client());
    world.check_elsewhere(&alice, &bob.user);
    world.run();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    world.restart(&mut alice);
    clear(&[&alice]);
    alice.network.take_calls();
    world.recall(&alice, &chat, &id).unwrap();
    only_the_recall(&mut world, &alice, &chat);
    world.pass(DAY);
    assert_eq!(
        alice.network.take_calls(),
        [Call::Redact],
        "the server lets go of it all the same"
    );
    assert_eq!(world.on_server(&alice, &chat), []);
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));

    world.confirm(&alice, &bob.user);
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    only_the_recall(&mut world, &bob, &chat);
}

#[test]
fn a_chat_deleted_right_after_a_recall_is_left_once_the_others_know() {
    for restarts in [false, true] {
        let (mut world, mut alice, bob, chat) = talking();
        let ids = ["Hello", "Hello again"].map(|body| world.send(&alice, &chat, body).unwrap());
        world.sync_all(&[&alice, &bob]);
        world.set_online(&alice, false);
        for id in &ids {
            world.recall(&alice, &chat, id).unwrap();
        }
        world.delete(&alice, &chat).unwrap();
        assert_eq!(world.messages(&alice, &chat), []);
        world.pass(HOUR);
        if restarts {
            world.restart(&mut alice);
        }
        alice.network.take_calls();
        alice.network.fault(Call::Redact, Fault::Refused(limited(MINUTE)));
        world.set_online(&alice, true);
        world.pass(2 * MINUTE);
        let sends = |call: &Call| matches!(call, Call::SendToDevice | Call::Redact | Call::Leave);
        let calls: Vec<_> = alice.network.take_calls().into_iter().filter(sends).collect();
        let (told, redacted) = ([Call::SendToDevice; 2], [Call::Redact; 3]);
        assert_eq!(calls, [&told[..], &redacted, &[Call::Leave]].concat());
        assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
        world.sync(&bob);
        assert_eq!(
            world.messages(&bob, &chat),
            said(&[("alice", RECALLED), ("alice", RECALLED)])
        );
        assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
        assert!(!world.keeps(&bob, "Hello"));
    }
}

#[test]
fn a_recall_that_nobody_confirmed_on_the_channel_is_told_again_when_the_chat_is_deleted() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    // Alice's phone does not notice that Bob's has lost the network.
    world.set_online(&bob, false);
    clear(&[&alice]);
    world.recall(&alice, &chat, &id).unwrap();
    assert_eq!(told(&alice), Vec::<Value>::new());
    world.delete(&alice, &chat).unwrap();
    assert_eq!(told(&alice).len(), 1);
    world.set_online(&bob, true);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", RECALLED)]));
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
}

#[test]
fn nothing_keeps_an_account_in_the_room_of_a_deleted_chat() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    for call in [Call::SendToDevice, Call::Redact] {
        for _ in 0..10 {
            alice.network.fault(call, Fault::Refused(refusal()));
        }
    }
    world.set_online(&alice, false);
    world.recall(&alice, &chat, &id).unwrap();
    world.delete(&alice, &chat).unwrap();
    world.set_online(&alice, true);
    world.pass(HOUR);
    assert!(alice.network.take_calls().contains(&Call::Leave));
    assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());

    // Nor is there anyone to tell when the peer has no phone any more.
    alice.network.clear_faults();
    let chat = world.chat(&alice, &bob);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.set_online(&alice, false);
    world.recall(&alice, &chat, &id).unwrap();
    world.delete(&alice, &chat).unwrap();
    world.log_out(&bob.client());
    clear(&[&alice]);
    world.set_online(&alice, true);
    assert_eq!(told(&alice), Vec::<Value>::new());
    assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
}

#[test]
fn once_the_peer_left_only_the_server_has_to_let_go() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    clear(&[&alice]);
    alice.network.take_calls();
    world.recall(&alice, &chat, &id).unwrap();
    only_the_recall(&mut world, &alice, &chat);
    world.pass(DAY);
    assert_eq!(alice.network.take_calls(), [Call::Redact]);
    assert_eq!(world.on_server(&alice, &chat), []);
    world.delete(&alice, &chat).unwrap();
    assert_eq!(alice.network.take_calls(), [Call::Leave]);
}

#[test]
fn a_peer_that_accepts_and_takes_back_at_once_is_understood() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.sync(&bob);
    world.accept(&bob, &chat).unwrap();
    world.sync(&bob);
    let id = world.send(&bob, &chat, "Hello").unwrap();
    world.recall(&bob, &chat, &id).unwrap();
    // All of it comes in one sync, the recall first.
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", RECALLED)]));
    all_is_done(&mut world, &[&alice, &bob]);
}

#[test]
fn a_recall_that_is_quicker_than_the_answer_to_the_request_counts() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.sync(&bob);
    world.accept(&bob, &chat).unwrap();
    world.sync(&bob);
    // His server does not delete the message.
    for _ in 0..10 {
        bob.network.fault(Call::Redact, Fault::Refused(refusal()));
    }
    let id = world.send(&bob, &chat, "Hello").unwrap();
    clear(&[&bob]);
    world.recall(&bob, &chat, &id).unwrap();
    let recall = told(&bob).remove(0);
    // Between two servers a message to a device can overtake those in rooms.
    alice.network.make_up(&SyncItem::ToDevice(ToDeviceEvent {
        sender: bob.user.clone(),
        sender_device: Some(bob.target().device_id),
        sender_key: Some(world.device_key(&bob.client())),
        sender_master_key: Some(world.master_key(&bob.user)),
        event_type: RECALL.to_owned(),
        content: recall,
    }));
    world.run();
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    world.sync(&alice);
    assert_eq!(world.on_server(&bob, &chat), [id]);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", RECALLED)]));
    assert!(!world.keeps(&alice, "Hello"));
    assert_eq!(world.unread(&alice, &chat), 0);
}

/// The user has accepted, and the answer of the server has not come yet.
#[test]
fn a_recall_that_is_quicker_than_the_answer_to_the_user_counts() {
    for leaves in [false, true] {
        let mut world = World::new();
        let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.start(&alice, start_with(&bob.user, "Hello")).unwrap();
        world.sync(&bob);
        let gate = bob.network.hold_answer(Call::Join);
        let accepting = world.begin(bob.accepting(&chat));
        world.sync(&alice);
        let id = world.archived(&alice, &chat)[0].id.clone();
        world.recall(&alice, &chat, &id).unwrap();
        assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
        world.sync(&bob);
        assert_eq!(bob.state(&chat), Some(ChatState::Active));
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", RECALLED)]));
        accepting.answer().unwrap().unwrap();
        if leaves {
            // Nobody tells him again.
            world.delete(&alice, &chat).unwrap();
        }
        gate.open();
        world.run();
        world.restart(&mut bob);
        world.sync_all(&[&alice, &bob]);
        world.pass(HOUR);
        all_is_done(&mut world, &[&alice, &bob]);
        let state = if leaves { ChatState::PeerLeft } else { ChatState::Active };
        assert_eq!(bob.state(&chat), Some(state));
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", RECALLED)]));
        assert!(!world.keeps(&bob, "Hello"));
    }
}

#[test]
fn a_peer_that_takes_back_and_leaves_before_this_phone_hears_of_it_is_understood() {
    for late in [false, true] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.start(&alice, start(&bob.user)).unwrap();
        world.sync(&bob);
        world.accept(&bob, &chat).unwrap();
        world.sync(&bob);
        // He deletes the chat before his phone hears of the copy on the
        // server, so that one stays.
        let gate = bob.network.hold_answer(Call::SendMessage);
        let id = world.send(&bob, &chat, "Hello").unwrap();
        world.recall(&bob, &chat, &id).unwrap();
        world.delete(&bob, &chat).unwrap();
        gate.open();
        world.run();
        assert_eq!(world.on_server(&bob, &chat), std::slice::from_ref(&id));

        if late {
            alice.network.hold_keys();
        }
        world.sync(&alice);
        assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
        assert_eq!(world.messages(&alice, &chat), said(&[("bob", RECALLED)]));
        alice.network.bring_keys();
        world.pass(HOUR);
        all_is_done(&mut world, &[&alice, &bob]);
        assert_eq!(world.messages(&alice, &chat), said(&[("bob", RECALLED)]));
        assert_eq!(world.unread(&alice, &chat), 0);
        assert_eq!(world.kept(&alice, "later/"), Vec::<String>::new());
    }
}

#[test]
fn nobody_else_can_take_a_message_back() {
    let (mut world, alice, bob, chat) = talking();
    let carol = world.phone("carol");
    let hers = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(SECOND);
    let his = world.send(&bob, &chat, "Hi").unwrap();
    world.sync_all(&[&alice, &bob]);
    let expected = said(&[("alice", "Hello"), ("bob", "Hi")]);
    let recall = |message: &MessageId, seq: u64| {
        let (room_id, clock) = (room_of(&chat), world.clock.now());
        json!({ "v": 1, "room_id": room_id, "message_id": message, "seq": seq, "epoch": 1, "clock": clock })
    };
    let (of_hers, of_his) = (recall(&hers, 7), recall(&his, 7));

    // The server makes up a device of Bob, or Carol says so.
    let forged = alice.target();
    world
        .server
        .forge_to_device(&bob.target(), &forged, RECALL, of_his.clone())
        .unwrap();
    world.send_to_devices(&carol.client(), &alice.user, RECALL, of_his.clone());
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat), expected);

    // Bob says that Alice took back what she wrote.
    world.send_to_devices(&bob.client(), &alice.user, RECALL, of_hers);
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &chat), expected);

    // Another identity than the registered one vouches for the device.
    let (key, other) = (world.device_key(&bob.client()), world.master_key(&carol.user));
    let stranger = world.device_key(&carol.client());
    for item in [
        from_device(&bob.user, &stranger, Some(&other), RECALL, of_his.clone()),
        from_unknown(&bob.user, &stranger, RECALL, of_his.clone()),
    ] {
        alice.network.make_up(&item);
        world.run();
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.messages(&alice, &chat), expected);
    }

    // The server deletes the message without anyone asking for that.
    let copies = bob.network.copies_in(&room_of(&chat));
    let (client, room) = (bob.client(), room_of(&chat));
    for (_, event) in copies {
        let (client, room) = (client.clone(), room.clone());
        world.call(async move { client.redact(&room, &event).await.unwrap() });
    }
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat), expected);

    // The same from Bob's phone counts.
    alice.network.make_up(&from_unknown(&bob.user, &key, RECALL, of_his));
    world.run();
    let expected = said(&[("alice", "Hello"), ("bob", RECALLED)]);
    assert_eq!(world.messages(&alice, &chat), expected);
}

#[test]
fn a_disk_that_is_full_keeps_the_message() {
    let (mut world, alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    alice.disk.set_full(true);
    alice.network.take_calls();
    assert!(world.recall(&alice, &chat, &id).is_err());
    alice.disk.set_full(false);
    world.pass(HOUR);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.network.take_calls(), []);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), said(&[("alice", "Hello")]));
    }

    // Nothing was read of a recall that could not be saved.
    let id = world.send(&alice, &chat, "Hi").unwrap();
    world.sync_all(&[&alice, &bob]);
    bob.disk.set_full(true);
    world.recall(&alice, &chat, &id).unwrap();
    world.sync(&bob);
    assert_eq!(
        world.messages(&bob, &chat),
        said(&[("alice", "Hello"), ("alice", "Hi")])
    );
    bob.disk.set_full(false);
    world.pass(MINUTE);
    assert_eq!(
        world.messages(&bob, &chat),
        said(&[("alice", "Hello"), ("alice", RECALLED)])
    );
}

#[test]
fn a_post_that_never_left_leaves_the_recall_alone() {
    let (mut world, alice, bob, chat) = talking();
    let gate = alice.network.hold(Call::SendMessage);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.recall(&alice, &chat, &id).unwrap();
    alice.network.set_online(false);
    gate.open();
    world.run();
    alice.network.set_online(true);
    world.pass(MINUTE);
    assert_eq!(alice.network.copies_in(&room_of(&chat)), []);
    // While the try was under way nobody could tell.
    world.sync(&bob);
    for phone in [&alice, &bob] {
        only_the_recall(&mut world, phone, &chat);
    }
    let refused = UsirError::new(ErrorKind::Conflict, matrix_codes::PEER_KEY_CHANGED, "no");
    alice.network.fault(Call::SendMessage, Fault::Refused(refused));
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.recall(&alice, &chat, &id).unwrap();
    only_the_recall(&mut world, &alice, &chat);
    all_is_done(&mut world, &[&alice, &bob]);
    only_the_recall(&mut world, &bob, &chat);
}
