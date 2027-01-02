// SPDX-License-Identifier: AGPL-3.0-only

//! The network, the disk and the app fail in the middle.

use std::collections::BTreeSet;
use std::time::Duration;

use usir_dm::engine::ChatState;
use usir_types::error::codes as client_codes;
use usir_types::matrix::{MatrixGateway, Membership, codes as matrix_codes};
use usir_types::{ConversationId, ErrorKind, UserId, UsirError};

use crate::network::{Call, Fault};
use crate::world::{Phone, World, room_of, said, start, start_with, talking};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

fn down() -> Fault {
    Fault::Refused(UsirError::network("down"))
}

/// Makes the next checks of an identity by `phone` fail with `error`.
pub fn fail_checks(phone: &Phone, error: &UsirError, times: usize) {
    for _ in 0..times {
        phone.network.fault(Call::CheckContact, Fault::Refused(error.clone()));
    }
}

/// How often the engine asked about an identity since the last time.
fn checks(phone: &Phone) -> usize {
    let calls = phone.network.take_calls();
    calls.into_iter().filter(|call| *call == Call::CheckContact).count()
}

/// The membership of `phone`'s account in the room of `chat`.
fn membership(world: &mut World, phone: &Phone, chat: &ConversationId) -> Option<Membership> {
    let (client, room, user) = (phone.client(), room_of(chat), phone.user.clone());
    let members = world.call(async move { client.members(&room).await.unwrap() });
    members.into_iter().find(|m| m.user_id == user).map(|m| m.membership)
}

#[test]
fn without_a_network_nothing_starts() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    world.set_online(&alice, false);
    let error = world.start(&alice, start(&bob.user)).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Network);
    assert_eq!(alice.chats(), []);
    world.set_online(&alice, true);
    world.pass(HOUR);
    assert_eq!(alice.chats(), [], "the user decides whether to try again");
}

#[test]
fn the_refusal_of_the_server_is_passed_on() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let refused = UsirError::new(ErrorKind::RateLimited, "USIR_DM_REQUEST_LIMIT_EXCEEDED", "20 a day")
        .with_retry_after_ms(3_600_000);
    alice.network.fault(Call::CreateRoom, Fault::Refused(refused.clone()));
    assert_eq!(world.start(&alice, start(&bob.user)), Err(refused));
}

#[test]
fn a_request_goes_out_once_the_network_lets_it() {
    // The invitation got through, and then the server of the peer went away.
    let is_away = UsirError::new(
        ErrorKind::Unavailable,
        matrix_codes::OTHER_SERVER_UNREACHABLE,
        "their server does not answer",
    );
    for error in [UsirError::network("down"), is_away] {
        let mut world = World::new();
        let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
        let fail = |phone: &Phone| phone.network.fault(Call::SendToDevice, Fault::Refused(error.clone()));
        for _ in 0..3 {
            fail(&alice);
        }
        let chat = world.start(&alice, start_with(&bob.user, "Hello")).unwrap();
        world.pass(5 * SECOND);
        world.sync(&bob);
        assert_eq!(bob.chats(), []);
        world.pass(30 * SECOND);
        world.sync(&bob);
        assert_eq!(bob.state(&chat), Some(ChatState::Incoming));

        // The same when the app ends in between, and as soon as the network
        // is back.
        world.delete(&alice, &chat).unwrap();
        fail(&alice);
        let chat = world.start(&alice, start(&bob.user)).unwrap();
        world.set_online(&alice, false);
        world.restart(&mut alice);
        world.pass(HOUR);
        world.set_online(&alice, true);
        world.sync(&bob);
        assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    }
}

#[test]
fn a_request_whose_answer_got_lost_does_no_harm() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    alice.network.fault(Call::SendToDevice, Fault::AnswerLost);
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    world.pass(HOUR);
    world.sync(&bob);
    assert_eq!(bob.chats().len(), 1, "the second copy changes nothing");
    world.decline(&bob, &chat).unwrap();
    assert_eq!(world.kept(&bob, ""), Vec::<String>::new());
}

#[test]
fn a_request_waits_while_the_server_of_its_sender_is_down() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    fail_checks(&bob, &UsirError::network("down"), 3);
    world.sync(&bob);
    world.pass(HOUR);
    assert_eq!(bob.chats(), []);
    assert_eq!(checks(&bob), 3);
    world.restart(&mut bob);
    assert_eq!(checks(&bob), 0, "opening the app does not bring the next one forward");
    world.pass(HOUR);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn a_requester_whose_check_always_fails_is_checked_seven_times() {
    // The user sees nothing of the request, and the server of its sender may
    // learn from each check that the phone is online.
    for error in [
        UsirError::not_found("no such account"),
        UsirError::network("down"),
        UsirError::internal("made up"),
    ] {
        let mut world = World::new();
        let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
        world.start(&alice, start(&bob.user)).unwrap();
        bob.network.take_calls();
        fail_checks(&bob, &error, 10);
        world.sync(&bob);
        let mut checked = 0;
        for _ in 0..7 {
            world.pass(DAY);
            checked += checks(&bob);
            world.restart(&mut bob);
            fail_checks(&bob, &error, 10);
        }
        assert_eq!(checked, 7, "{error:?}");
        assert_eq!(world.kept(&bob, "request/"), Vec::<String>::new());
        world.pass(30 * DAY);
        assert_eq!(bob.network.take_calls(), []);
        assert_eq!(bob.chats(), []);
    }
}

#[test]
fn asking_again_and_again_gives_few_more_checks() {
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    fail_checks(&bob, &UsirError::not_found("no such account"), 1_000);
    let mut seen = 0;
    for _ in 0..90 {
        let room = world.invite(&alice, &bob.user);
        world.send_request(&alice, &bob.user, &room, "Hello");
        world.sync(&bob);
        world.pass(8 * HOUR);
        seen += usize::from(checks(&bob) > 0);
    }
    assert!((3..=13).contains(&seen), "in {seen} of 90 times of 8 hours each");
    // An account whose server is back comes through all the same.
    bob.network.clear_faults();
    world.pass(3 * DAY);
    assert_eq!(bob.chats().len(), 1);
}

#[test]
fn a_request_that_comes_again_within_a_moment_uses_up_no_checks() {
    let mut world = World::new();
    let (mut alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    // Alice changes her phone twice before Bob opens the app. Both that asked
    // are gone then, and he hears of both in the same moment.
    for asks in [true, false] {
        let new = world.second_device(&alice.client());
        world.log_out(&alice.client());
        alice = world.move_to(new, alice);
        if asks {
            world.sync(&alice);
        }
    }
    bob.network.take_calls();
    world.sync(&bob);
    assert_eq!(checks(&bob), 1);
    world.restart(&mut bob);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn tries_without_a_network_do_not_count_as_checks() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    fail_checks(&bob, &UsirError::network("down"), 1);
    world.sync(&bob);
    world.set_online(&bob, false);
    world.pass(5 * DAY);
    assert_eq!(bob.chats(), []);
    world.set_online(&bob, true);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn a_server_that_asks_to_wait_is_asked_later() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    let busy = UsirError::new(ErrorKind::RateLimited, "USIR_TEST_BUSY", "in 5 minutes").with_retry_after_ms(300_000);
    fail_checks(&bob, &busy, 1);
    world.sync(&bob);
    world.pass(5 * MINUTE - SECOND);
    assert_eq!(bob.chats(), []);
    world.pass(SECOND);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

#[test]
fn accepting_without_a_network_fails_and_can_be_tried_again() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    for fault in [down(), Fault::AnswerLost] {
        bob.network.fault(Call::Join, fault);
        assert_eq!(world.accept(&bob, &chat).unwrap_err().kind, ErrorKind::Network);
        world.sync_all(&[&alice, &bob]);
        world.pass(HOUR);
        assert_eq!(bob.state(&chat), Some(ChatState::Incoming), "only the user accepts");
        assert_eq!(world.server_record(&bob, &chat), None);
    }
    world.accept(&bob, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

#[test]
fn a_requester_who_left_leaves_nothing_to_accept() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    // Bob is in the room and Alice sees it, but his phone does not know.
    bob.network.fault(Call::Join, Fault::AnswerLost);
    world.accept(&bob, &chat).unwrap_err();
    world.sync_all(&[&alice, &bob]);
    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.chats(), []);
    assert_eq!(membership(&mut world, &bob, &chat), Some(Membership::Leave));
}

#[test]
fn an_accepted_request_is_carried_out_after_a_restart() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    let _gate = bob.network.hold(Call::Join);
    let accepting = bob.accepting(&chat);
    let accepting = world.begin(accepting);
    world.close(&mut bob);
    assert_eq!(accepting.answer().unwrap().unwrap_err().code, client_codes::CLOSED);
    bob.network.fault(Call::Join, down());
    bob.network.fault(Call::Join, down());
    world.open(&mut bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    world.pass(20 * SECOND);
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
}

#[test]
fn declining_and_deleting_need_no_network() {
    let mut world = World::new();
    let (alice, mut bob, carol) = (world.phone("alice"), world.phone("bob"), world.phone("carol"));
    let from_alice = world.request(&alice, &bob);
    let with_carol = world.chat(&bob, &carol);
    world.set_online(&bob, false);
    world.decline(&bob, &from_alice).unwrap();
    world.delete(&bob, &with_carol).unwrap();
    assert_eq!(bob.chats(), []);
    world.pass(HOUR);
    world.restart(&mut bob);
    assert_eq!(bob.chats(), []);
    world.sync_all(&[&alice, &carol]);
    assert_eq!(alice.state(&from_alice), Some(ChatState::Requested));

    world.set_online(&bob, true);
    world.sync_all(&[&alice, &bob, &carol]);
    assert_eq!(bob.chats(), []);
    assert_eq!(alice.state(&from_alice), Some(ChatState::Declined));
    assert_eq!(carol.state(&with_carol), Some(ChatState::PeerLeft));
    assert_eq!(world.kept(&bob, ""), [format!("known/{}", carol.user)]);
}

#[test]
fn a_withdrawal_that_was_cut_off_goes_on() {
    let mut world = World::new();
    let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    // The invitation is taken back, but the phone never hears of it, and
    // then does not leave.
    alice.network.fault(Call::Kick, Fault::AnswerLost);
    alice.network.fault(Call::Leave, down());
    world.delete(&alice, &chat).unwrap();
    assert_eq!(membership(&mut world, &alice, &chat), Some(Membership::Join));
    world.pass(6 * SECOND);
    world.restart(&mut alice);
    assert_eq!(membership(&mut world, &alice, &chat), Some(Membership::Leave));
    assert_eq!(world.kept(&alice, ""), [format!("known/{}", bob.user)]);
    world.sync(&bob);
    assert_eq!(bob.chats(), []);
}

#[test]
fn a_chat_deleted_while_joining_is_left_whatever_the_server_heard_first() {
    for leave_first in [false, true] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.request(&alice, &bob);
        let joining = if leave_first {
            bob.network.hold(Call::Join)
        } else {
            bob.network.hold_answer(Call::Join)
        };
        let accepting = bob.accepting(&chat);
        let accepting = world.begin(accepting);
        world.delete(&bob, &chat).unwrap();
        assert_eq!(accepting.answer().unwrap().unwrap_err().code, client_codes::NOT_FOUND);
        joining.open();
        world.run();
        world.sync_all(&[&alice, &bob]);
        assert_eq!(bob.chats(), []);
        assert_eq!(membership(&mut world, &bob, &chat), Some(Membership::Leave));
        assert_eq!(world.kept(&bob, ""), Vec::<String>::new());
    }
}

#[test]
fn a_full_disk_fails_the_calls_and_nothing_reaches_the_server() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    bob.network.take_calls();
    bob.disk.set_full(true);
    let error = world.accept(&bob, &chat).unwrap_err();
    assert_eq!(error.code, client_codes::INTERNAL);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    world.pass(60 * SECOND);
    assert_eq!(bob.network.take_calls(), []);

    bob.disk.set_full(false);
    world.pass(5 * SECOND);
    assert_eq!(
        bob.state(&chat),
        Some(ChatState::Incoming),
        "the user was told that it failed"
    );
    world.accept(&bob, &chat).unwrap();
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
}

#[test]
fn a_chat_that_could_not_be_saved_does_not_start_later() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let answer = alice.network.hold_answer(Call::CreateRoom);
    let starting = alice.starting(start(&bob.user));
    let starting = world.begin(starting);
    alice.disk.set_full(true);
    answer.open();
    world.run();
    let error = starting.answer().unwrap().unwrap_err();
    assert_eq!(error.code, client_codes::INTERNAL);
    assert_eq!(alice.chats(), [], "the user was told that it failed");
    world.pass(HOUR);
    alice.disk.set_full(false);
    world.pass(HOUR);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.chats(), []);
    assert_eq!(bob.chats(), []);
    let calls = alice.network.take_calls();
    assert_eq!(
        calls,
        [Call::CheckContact, Call::CreateRoom, Call::Kick, Call::Leave],
        "no request went out, and the room is given up"
    );
    assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
    world.request(&alice, &bob);
}

#[test]
fn what_a_full_disk_kept_from_being_saved_is_saved_later() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    bob.disk.set_full(true);
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.sync(&bob);
    assert_eq!(
        bob.chats(),
        [],
        "the phone cannot ask who it is before it kept what came"
    );
    world.pass(60 * SECOND);
    bob.disk.set_full(false);
    world.pass(5 * SECOND);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
    world.restart(&mut bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

/// The phone is full when it has checked a request, so that does not show.
#[test]
fn a_block_keeps_a_request_away_that_is_not_saved_yet() {
    for is_known in [false, true] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        if is_known {
            let chat = world.request(&alice, &bob);
            world.decline(&bob, &chat).unwrap();
            world.sync_all(&[&alice, &bob]);
        }
        let answer = bob.network.hold_answer(Call::CheckContact);
        let chat = world.start(&alice, start(&bob.user)).unwrap();
        world.sync(&bob);
        bob.disk.set_full(true);
        answer.open();
        world.run();
        assert_eq!(bob.state(&chat), None);
        let error = world.block(&bob, &alice.user).unwrap_err();
        assert_eq!(error.code, client_codes::INTERNAL);
        bob.disk.set_full(false);
        bob.network.take_calls();
        world.pass(5 * SECOND);
        assert_eq!(world.blocked(&bob), BTreeSet::from([alice.user.clone()]));
        assert_eq!(bob.state(&chat), None, "{is_known}");
        assert_eq!(membership(&mut world, &bob, &chat), Some(Membership::Invite));
        // Nobody hears of it, and nothing is left of it.
        assert_eq!(bob.network.take_calls(), [Call::WriteIgnoreList]);
        for prefix in ["request/", "invite/", "leaving/"] {
            assert_eq!(world.kept(&bob, prefix), Vec::<String>::new());
        }
    }
}

#[test]
fn a_restart_at_any_moment_keeps_the_chat_whole() {
    // The app of the peer ends at every call of accepting a request, once
    // before the server hears of it and once after.
    for call in [Call::CheckContact, Call::Join, Call::WriteRecord] {
        for heard in [false, true] {
            let mut world = World::new();
            let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
            let chat = world.request(&alice, &bob);
            let gate = if heard {
                bob.network.hold_answer(call)
            } else {
                bob.network.hold(call)
            };
            let accepting = bob.accepting(&chat);
            let accepting = world.begin(accepting);
            world.restart(&mut bob);
            drop((gate, accepting));
            world.sync_all(&[&alice, &bob]);
            for phone in [&alice, &bob] {
                assert_eq!(phone.state(&chat), Some(ChatState::Active), "{call:?}, heard: {heard}");
            }
            assert!(world.peer_record(&bob, &chat).is_some());
        }
    }
}

/// The server gives most of a sync only once. Whoever keeps it for the case
/// that the app ends in between lets go of it when the archive has it.
#[test]
fn a_sync_is_over_once_the_archive_has_what_it_brought() {
    let (mut world, alice, mut bob, chat) = talking();
    let engine = bob.engine();
    bob.disk.set_full(true);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    let over = world.begin(engine.synced());
    world.pass(MINUTE);
    assert_eq!(over.answer(), None);
    bob.disk.set_full(false);
    world.pass(5 * SECOND);
    assert_eq!(over.answer(), Some(true));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));

    // The app closes before there is room for it.
    bob.disk.set_full(true);
    world.send(&alice, &chat, "Hello?").unwrap();
    world.sync(&bob);
    let waits = world.begin(engine.synced());
    assert_eq!(waits.answer(), None);
    world.close(&mut bob);
    assert_eq!(waits.answer(), Some(false));
    assert!(!world.call(engine.synced()));
}

/// The sync comes in while the engine is still writing something else.
#[test]
fn a_sync_is_not_over_before_its_items_are_taken_in() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&alice, &chat, "Hello").unwrap();
    let (writing, engine) = (bob.disk.hold(), bob.engine());
    let blocked = UserId::new("@somebody:hs1.usir.test");
    let blocking = world.begin(async move { engine.block(blocked, None, true).await });
    world.sync(&bob);
    let over = world.begin(bob.engine().synced());
    assert_eq!(over.answer(), None);
    bob.disk.set_full(true);
    writing.open();
    world.run();
    assert_eq!(blocking.answer(), Some(Ok(())));
    assert_eq!(over.answer(), None, "there was no room for the message");
    bob.disk.set_full(false);
    world.pass(5 * SECOND);
    assert_eq!(over.answer(), Some(true));
}

/// While an account moves to a phone, the phone syncs before its archive is
/// there.
#[test]
fn an_engine_takes_in_what_came_before_it_ran() {
    let (mut world, alice, mut bob, chat) = talking();
    world.close(&mut bob);
    let runner = world.prepare_app(&mut bob);
    let engine = bob.engine();
    let first = world.begin(engine.synced());
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    let second = world.begin(engine.synced());
    world.pass(DAY);
    assert_eq!((first.answer(), second.answer()), (None, None));
    world.run_app(&mut bob, runner);
    world.run();
    assert_eq!((first.answer(), second.answer()), (Some(true), Some(true)));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
}
