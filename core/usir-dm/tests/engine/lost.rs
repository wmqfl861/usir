// SPDX-License-Identifier: AGPL-3.0-only

//! The account's own server has lost the room of a chat, like one that went
//! back to a backup from before the chat began. The peer's still has the
//! account in there.

use std::time::Duration;

use usir_dm::delivery::{OutgoingState, Path};
use usir_dm::engine::{ChatState, Progress, WaitsFor};
use usir_dm::events::RECALL;
use usir_testkit::matrix::TIMELINE_LIMIT;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ConversationId, ErrorKind, EventId, MatrixGateway, UsirError};

use crate::channels::over;
use crate::clock::FAR;
use crate::network::{Call, Fault};
use crate::world::{Phone, RECALLED, World, room_of, said, start_with, through_server};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The account `bob` of another server than Alice's.
const BOB: &str = "bob:hs2.usir.test";
const WAITS: [Progress; 1] = [Progress::Waits(WaitsFor::Network)];

/// Alice of one server and Bob of another in a chat that Bob began, in which
/// both have written.
fn apart() -> (World, Phone, Phone, ConversationId) {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone(BOB));
    let chat = world.chat(&bob, &alice);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.send(&bob, &chat, "Hi").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    alice.network.take_calls();
    (world, alice, bob, chat)
}

/// The same, and Alice's server has nothing of the chat any more.
fn lost() -> (World, Phone, Phone, ConversationId) {
    let (world, alice, bob, chat) = apart();
    lose(&world, &alice, &chat);
    (world, alice, bob, chat)
}

/// The server of `phone` has nothing of `chat` any more.
fn lose(world: &World, phone: &Phone, chat: &ConversationId) {
    world.server.lose_room(&room_of(chat), &phone.user).unwrap();
}

/// `phone` finds out what its server has lost: it compares its rooms with the
/// server's at most once an hour.
fn compare(world: &mut World, phone: &Phone) {
    world.pass(HOUR);
    world.sync(phone);
    world.sync(phone);
}

/// The server of `phone` has the account in the room again by itself, as it
/// does once the peer's sends it something.
fn bring_back(world: &mut World, phone: &Phone, chat: &ConversationId) {
    let (client, room, via) = (phone.client(), room_of(chat), "hs2.usir.test".to_owned());
    world.call(async move { client.join_via(&room, &[via]).await.unwrap() });
}

/// Whether the server of `phone` still says what the message `event` is.
fn gives(world: &mut World, phone: &Phone, chat: &ConversationId, event: &EventId) -> bool {
    let (client, room, event) = (phone.client(), room_of(chat), event.clone());
    world.call(async move { client.event(&room, &event).await.is_ok() })
}

/// Whether the peer's server still has `alice` in the room.
fn is_in(world: &mut World, alice: &Phone, bob: &Phone, chat: &ConversationId) -> bool {
    let (client, room, user) = (bob.client(), room_of(chat), alice.user.clone());
    let state = world.call(async move { client.state(&room, "m.room.member", user.as_str()).await.unwrap() });
    state.unwrap()["membership"] == "join"
}

/// The next `times` that `phone` does `call`, it gets a 502.
fn unanswered(phone: &Phone, call: Call, times: usize) {
    for _ in 0..times {
        let error = UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "502");
        phone.network.fault(call, Fault::Refused(error));
    }
}

/// Whether `phone` tried to come back since the last time.
fn has_tried(phone: &Phone) -> bool {
    phone.network.take_calls().contains(&Call::Join)
}

// --- Coming back ------------------------------------------------------------

#[test]
fn a_message_goes_once_the_account_is_back() {
    let (mut world, alice, bob, chat) = apart();
    let record = world.peer_record(&alice, &chat);
    lose(&world, &alice, &chat);
    assert_eq!(world.server_record(&alice, &chat), None);
    alice.network.take_calls();
    let id = world.send(&alice, &chat, "Are you there?").unwrap();
    let calls = alice.network.take_calls();
    let mut made = calls.iter();
    for call in [Call::SendMessage, Call::Event, Call::Join, Call::SendMessage] {
        assert!(made.any(|made| *made == call), "{call:?} is missing from {calls:?}");
    }
    world.sync_all(&[&alice, &bob]);
    let all = said(&[("alice", "Hello"), ("bob", "Hi"), ("alice", "Are you there?")]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), all);
        assert_eq!(phone.state(&chat), Some(ChatState::Active));
    }
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), delivered);
    assert_eq!(world.peer_record(&alice, &chat), record, "it is there again");
}

#[test]
fn what_the_peer_wrote_meanwhile_comes() {
    let (mut world, alice, bob, chat) = lost();
    world.send(&bob, &chat, "Are you there?").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat).len(), 2, "no sync says a word");
    compare(&mut world, &alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    world.sync_all(&[&alice, &bob]);
    let all = said(&[("alice", "Hello"), ("bob", "Hi"), ("bob", "Are you there?")]);
    assert_eq!(world.messages(&alice, &chat), all);
    assert_eq!(world.progress(&bob, &chat), [], "he hears that she has it");
}

#[test]
fn everything_waits_until_the_peers_server_answers() {
    let (mut world, mut alice, bob, chat) = lost();
    unanswered(&alice, Call::Join, 2);
    let id = world.send(&alice, &chat, "Are you there?").unwrap();
    assert_eq!(world.progress(&alice, &chat), WAITS);
    world.pass(6 * SECOND);
    alice.network.take_calls();
    // The app that starts again knows of it.
    world.close(&mut alice);
    unanswered(&alice, Call::Join, 1);
    world.open(&mut alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    assert_eq!(world.progress(&alice, &chat), WAITS);
    let calls = alice.network.take_calls();
    assert!(
        calls.contains(&Call::Join) && !calls.contains(&Call::SendMessage),
        "{calls:?}"
    );
    world.pass(6 * SECOND);
    world.sync_all(&[&alice, &bob]);
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), delivered);
}

#[test]
fn the_server_may_bring_the_account_back_first() {
    let (mut world, alice, bob, chat) = lost();
    unanswered(&alice, Call::Join, 5);
    let id = world.send(&alice, &chat, "Are you there?").unwrap();
    world.pass(MINUTE);
    world.send(&bob, &chat, "Alice?").unwrap();
    bring_back(&mut world, &alice, &chat);
    world.sync_all(&[&alice, &bob]);
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), delivered);
    assert_eq!(world.messages(&alice, &chat).len(), 4);
    alice.network.take_calls();
    world.pass(DAY);
    assert!(!has_tried(&alice), "nothing is left to do");
}

/// The server has lost what the account kept with the room as well. A phone
/// that gets nothing but what the server has goes by that.
#[test]
fn the_peer_record_is_written_once_more() {
    // The phone may never have heard that the room was gone.
    for (knows, logs_in) in [(false, false), (true, false), (false, true)] {
        let (mut world, mut alice, bob, chat) = lost();
        if knows {
            unanswered(&alice, Call::Join, 1);
            compare(&mut world, &alice);
        }
        assert_eq!(world.peer_record(&alice, &chat), None);
        bring_back(&mut world, &alice, &chat);
        if logs_in {
            let backup = alice.disk.copy();
            alice = world.replace_phone(alice, backup, &[&bob]);
        }
        world.sync(&alice);
        assert!(world.peer_record(&alice, &chat).is_some());
        // The next sync that brings the room as a new one has it.
        alice.network.take_calls();
        let backup = alice.disk.copy();
        let alice = world.replace_phone(alice, backup, &[&bob]);
        world.sync(&alice);
        let calls = alice.network.take_calls();
        let about_records = |call: &Call| matches!(call, Call::ReadRecord | Call::WriteRecord);
        assert!(!calls.iter().any(about_records), "{calls:?}");
    }
}

/// Also when it logged in again after the server had lost the room: this phone
/// cannot tell that from a chat that the user deleted on another one.
#[test]
fn a_new_phone_comes_back_as_well() {
    for knows in [false, true] {
        let (mut world, alice, bob, chat) = lost();
        if knows {
            unanswered(&alice, Call::Join, 1);
            compare(&mut world, &alice);
        }
        let backup = alice.disk.copy();
        let alice = world.replace_phone(alice, backup, &[&bob]);
        assert!(!has_tried(&alice), "the first sync may bring the room");
        world.sync(&alice);
        assert!(has_tried(&alice));
        world.send(&bob, &chat, "Are you there?").unwrap();
        world.sync_all(&[&alice, &bob]);
        assert_eq!(alice.state(&chat), Some(ChatState::Active));
        assert_eq!(world.messages(&alice, &chat).len(), 3);
    }
}

/// The server had not given it yet when it lost the room.
#[test]
fn what_a_sync_left_out_comes_afterwards() {
    let (mut world, alice, bob, chat) = apart();
    let all = 2 + TIMELINE_LIMIT + 7;
    for n in 2..all {
        world.send(&bob, &chat, &n.to_string()).unwrap();
    }
    let gate = alice.network.hold(Call::FillGap);
    world.sync(&alice);
    lose(&world, &alice, &chat);
    unanswered(&alice, Call::Join, 5);
    gate.open();
    world.run();
    world.pass(MINUTE);
    let calls = alice.network.take_calls();
    assert_eq!(calls.iter().filter(|call| **call == Call::FillGap).count(), 1);
    assert!(calls.contains(&Call::Join));
    assert!(world.messages(&alice, &chat).len() < all);
    world.pass(10 * MINUTE);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat), world.messages(&bob, &chat));
    assert_eq!(world.messages(&alice, &chat).len(), all);
}

/// Whatever the servers answer, this phone does not take it for the last word.
#[test]
fn an_answer_that_nobody_understands_is_not_the_last() {
    let (mut world, alice, bob, chat) = lost();
    for _ in 0..1000 {
        let error = UsirError::new(ErrorKind::Internal, "M_UNKNOWN", "500");
        alice.network.fault(Call::Join, Fault::Refused(error));
    }
    compare(&mut world, &alice);
    world.pass(2 * DAY);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    alice.network.clear_faults();
    world.pass(2 * HOUR);
    world.send(&bob, &chat, "Are you there?").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat).len(), 3);
}

#[test]
fn a_channel_carries_on_meanwhile() {
    let (mut world, alice, bob, chat) = apart();
    for phone in [&alice, &bob] {
        world.show_app(phone, true);
    }
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(!world.channels(&alice).is_empty());
    lose(&world, &alice, &chat);
    unanswered(&alice, Call::Join, 1000);
    compare(&mut world, &alice);
    let id = world.send(&alice, &chat, "Are you there?").unwrap();
    world.pass(SECOND);
    let delivered = over(Path::Direct, OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), delivered);
}

/// What the user took back has to go from the peer's server as well.
#[test]
fn a_copy_on_the_peers_server_is_deleted_once_the_account_is_back() {
    for knows in [false, true] {
        let (mut world, alice, bob, chat) = apart();
        let id = world.send(&alice, &chat, "Forget this").unwrap();
        world.sync_all(&[&alice, &bob]);
        let copy = world.copies(&alice, &chat, &id).remove(0);
        lose(&world, &alice, &chat);
        unanswered(&alice, Call::Join, 3);
        if knows {
            compare(&mut world, &alice);
        }
        alice.network.take_calls();
        world.recall(&alice, &chat, &id).unwrap();
        world.pass(6 * SECOND);
        let calls = alice.network.take_calls();
        let asked = calls.iter().filter(|call| **call == Call::Redact).count();
        assert_eq!(asked, usize::from(!knows), "{calls:?}");
        assert!(gives(&mut world, &bob, &chat, &copy));
        world.pass(10 * MINUTE);
        world.sync_all(&[&alice, &bob]);
        assert!(!gives(&mut world, &bob, &chat, &copy));
        let last = world.messages(&bob, &chat).pop();
        assert_eq!(last, said(&[("alice", RECALLED)]).pop());
    }
}

#[test]
fn a_nudge_does_not_go_meanwhile() {
    let (mut world, alice, bob, chat) = lost();
    unanswered(&alice, Call::Join, 2);
    // The server refuses the first, and does not hear of the others.
    for asked in [true, false, false, false] {
        let error = world.nudge(&alice, &chat).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Unavailable);
        assert_eq!(error.code, matrix_codes::OTHER_SERVER_UNREACHABLE);
        assert_eq!(alice.network.take_calls().contains(&Call::Nudge), asked);
    }
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    for _ in 0..3 {
        assert_eq!(world.nudge(&alice, &chat), Ok(()), "none of those counts");
    }
}

// --- When the account does not come back --------------------------------------

#[test]
fn a_peer_that_removed_the_account_is_not_asked_again() {
    let (mut world, alice, bob, chat) = lost();
    let (client, room, user) = (bob.client(), room_of(&chat), alice.user.clone());
    world.call(async move { client.kick(&room, &user, None).await.unwrap() });
    let id = world.send(&alice, &chat, "Are you there?").unwrap();
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    assert!(has_tried(&alice));
    world.pass(DAY);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.network.take_calls(), []);
    assert_eq!(world.outgoing(&alice, &chat, &id).state, OutgoingState::Pending);
}

/// A peer that has left sounds like a server that does not answer.
#[test]
fn a_chat_is_over_after_a_day_without_an_answer() {
    ends_after_a_day(false);
}

#[test]
fn a_chat_is_over_after_a_day_without_an_answer_on_a_new_phone() {
    ends_after_a_day(true);
}

fn ends_after_a_day(on_new_phone: bool) {
    let (mut world, mut alice, bob, chat) = lost();
    world.delete(&bob, &chat).unwrap();
    if on_new_phone {
        let backup = alice.disk.copy();
        alice = world.replace_phone(alice, backup, &[&bob]);
    }
    compare(&mut world, &alice);
    world.pass(DAY - 20 * MINUTE);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    assert!(has_tried(&alice));
    // That this phone has no network says nothing about the peer.
    world.set_online(&alice, false);
    world.pass(2 * DAY);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    world.set_online(&alice, true);
    world.pass(10 * MINUTE);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    world.restart(&mut alice);
    world.sync(&alice);
    alice.network.take_calls();
    world.pass(DAY);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    assert_eq!(alice.network.take_calls(), []);
}

/// The user sets the clock back by days meanwhile.
#[test]
fn the_day_without_an_answer_does_not_take_longer() {
    for closed in [false, true] {
        let (mut world, mut alice, _bob, chat) = lost();
        world.set_clock(&alice, FAR);
        unanswered(&alice, Call::Join, 1000);
        compare(&mut world, &alice);
        assert!(has_tried(&alice));
        if closed {
            world.close(&mut alice);
            unanswered(&alice, Call::Join, 1000);
        }
        world.set_clock(&alice, 0);
        if closed {
            world.open(&mut alice);
        }
        world.sync(&alice);
        world.pass(DAY - 20 * MINUTE);
        assert_eq!(alice.state(&chat), Some(ChatState::Active), "{closed}");
        world.pass(30 * MINUTE);
        assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft), "{closed}");
    }
}

/// One try is not enough for that, however long ago the room was lost.
#[test]
fn a_day_without_an_answer_begins_with_the_first_try() {
    let (mut world, alice, bob, chat) = lost();
    world.block(&alice, &bob.user).unwrap();
    compare(&mut world, &alice);
    world.pass(3 * DAY);
    unanswered(&alice, Call::Join, 10);
    world.unblock(&alice, &bob.user).unwrap();
    assert!(has_tried(&alice));
    world.pass(HOUR);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

/// The account's own server is still not well, which says nothing about the
/// peer's.
#[test]
fn the_silence_of_the_own_server_does_not_end_a_chat() {
    for on_new_phone in [false, true] {
        let (mut world, mut alice, bob, chat) = lost();
        if on_new_phone {
            let backup = alice.disk.copy();
            alice = world.replace_phone(alice, backup, &[&bob]);
        }
        unanswered(&alice, Call::Join, 1);
        compare(&mut world, &alice);
        for call in [Call::Join, Call::ReadRecord] {
            unanswered(&alice, call, 1000);
        }
        world.pass(3 * DAY);
        assert!(has_tried(&alice));
        assert_eq!(alice.state(&chat), Some(ChatState::Active));
        alice.network.clear_faults();
        world.pass(10 * MINUTE);
        world.send(&bob, &chat, "Are you there?").unwrap();
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.messages(&alice, &chat).len(), 3);
    }
}

/// The peer's server was away for longer than a day.
#[test]
fn a_chat_that_was_over_goes_on_when_the_peer_writes() {
    let (mut world, mut alice, bob, chat) = lost();
    unanswered(&alice, Call::Join, 1000);
    compare(&mut world, &alice);
    world.pass(DAY + HOUR);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    // This phone still has the two in the room.
    world.restart(&mut alice);
    world.sync(&alice);
    world.pass(HOUR);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    assert!(!has_tried(&alice));
    world.send(&bob, &chat, "Sorry, our server was away").unwrap();
    bring_back(&mut world, &alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    assert_eq!(world.messages(&alice, &chat).len(), 3);
    world.send(&alice, &chat, "Welcome back").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), world.messages(&alice, &chat));
}

/// Both of them have lost it.
#[test]
fn a_chat_of_two_accounts_of_the_same_server_is_over() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    world.sync_all(&[&alice, &bob]);
    lose(&world, &alice, &chat);
    alice.network.take_calls();
    compare(&mut world, &alice);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    assert!(!has_tried(&alice));
}

/// Neither has left, so both still have what was said.
#[test]
fn the_peer_hears_of_a_recall_in_a_chat_that_the_servers_have_lost() {
    for then_deletes in [false, true] {
        let mut world = World::new();
        let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.chat(&alice, &bob);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&alice, &bob]);
        world.pass(MINUTE);
        for phone in [&alice, &bob] {
            lose(&world, phone, &chat);
            compare(&mut world, phone);
        }
        assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
        assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
        world.restart(&mut alice);
        alice.network.take_to_devices();
        world.recall(&alice, &chat, &id).unwrap();
        if then_deletes {
            world.delete(&alice, &chat).unwrap();
        }
        world.pass(DAY);
        let told = alice.network.take_to_devices();
        assert_eq!(told.iter().filter(|(kind, _)| kind == RECALL).count(), 1);
        world.sync(&bob);
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", RECALLED)]));
        assert!(!world.keeps(&bob, "Hello"));
        assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
    }
}

/// The peer's server has not answered for a day.
#[test]
fn the_peer_hears_of_a_recall_in_a_chat_that_is_over_only_for_this_side() {
    let (mut world, alice, bob, chat) = lost();
    unanswered(&alice, Call::Join, 1000);
    compare(&mut world, &alice);
    world.pass(DAY + HOUR);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    let id = world.archived(&alice, &chat)[0].id.clone();
    world.recall(&alice, &chat, &id).unwrap();
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", RECALLED), ("bob", "Hi")]));
    world.sync(&alice);
    alice.network.take_calls();
    // He confirmed it, and there is no copy that this account could delete.
    world.pass(2 * DAY);
    assert_eq!(alice.network.take_calls(), []);
}

#[test]
fn a_refusal_for_another_reason_changes_nothing() {
    let (mut world, alice, _bob, chat) = apart();
    let refused = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "too long");
    for _ in 0..100 {
        alice.network.fault(Call::SendMessage, Fault::Refused(refused.clone()));
    }
    world.send(&alice, &chat, "Hello?").unwrap();
    world.pass(HOUR);
    let calls = alice.network.take_calls();
    let count = |call: Call| calls.iter().filter(|made| **made == call).count();
    assert_eq!(count(Call::Join), 0);
    assert!(count(Call::Event) <= count(Call::SendMessage), "{calls:?}");
    assert!(count(Call::SendMessage) < 10, "{calls:?}");
    assert_eq!(world.progress(&alice, &chat), [Progress::Failed(refused)]);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

// --- Whom this phone asks ----------------------------------------------------

/// The peer would see that this phone is online.
#[test]
fn a_blocked_peer_is_asked_once_the_user_unblocks_it() {
    let (mut world, mut alice, bob, chat) = lost();
    world.block(&alice, &bob.user).unwrap();
    compare(&mut world, &alice);
    world.pass(DAY);
    world.restart(&mut alice);
    assert!(!has_tried(&alice));
    world.unblock(&alice, &bob.user).unwrap();
    assert!(has_tried(&alice));
    world.send(&bob, &chat, "Are you there?").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    assert_eq!(world.messages(&alice, &chat).len(), 3);
}

/// Its server lets the account in nowhere.
#[test]
fn a_suspended_account_comes_back_afterwards() {
    let (mut world, mut alice, bob, chat) = lost();
    world.suspend(&mut alice, true);
    compare(&mut world, &alice);
    world.pass(2 * DAY);
    assert!(!has_tried(&alice));
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    world.suspend(&mut alice, false);
    assert!(has_tried(&alice));
    world.send(&alice, &chat, "I am back").unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat).len(), 3);
}

/// The peer's server never had more of it than an invitation.
#[test]
fn a_request_without_an_answer_is_lost() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone(BOB));
    let chat = world.request(&alice, &bob);
    world.sync(&alice);
    lose(&world, &alice, &chat);
    alice.network.take_calls();
    compare(&mut world, &alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Declined));
    assert!(!has_tried(&alice));
    // No server lets the peer in either.
    let error = world.accept(&bob, &chat).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Unavailable);
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

/// The phone does not know yet that it is lost.
#[test]
fn a_request_can_be_withdrawn_that_the_server_has_lost() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone(BOB));
    let chat = world.request(&alice, &bob);
    world.sync(&alice);
    lose(&world, &alice, &chat);
    world.delete(&alice, &chat).unwrap();
    world.pass(MINUTE);
    assert_eq!(alice.state(&chat), None);
    assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
}

/// Alice asked Bob, who said yes. Her server lost the room before it said that,
/// so to her phone he seems to have declined; nothing that his sent has come.
fn answer_lost() -> (World, Phone, Phone, ConversationId) {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone(BOB));
    let chat = world.request(&alice, &bob);
    unanswered(&bob, Call::SendToDevice, 1000);
    world.accept(&bob, &chat).unwrap();
    lose(&world, &alice, &chat);
    compare(&mut world, &alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Declined));
    bob.network.clear_faults();
    (world, alice, bob, chat)
}

/// Alice's phone knows that Bob accepted, and the two can talk.
fn went_on(mut world: World, alice: &Phone, bob: &Phone, chat: &ConversationId) {
    assert_eq!(alice.state(chat), Some(ChatState::Active));
    world.sync_all(&[alice, bob]);
    world.send(alice, chat, "Hello").unwrap();
    world.sync_all(&[alice, bob]);
    world.send(bob, chat, "Hi").unwrap();
    world.sync_all(&[alice, bob]);
    for phone in [alice, bob] {
        assert_eq!(world.messages(phone, chat), said(&[("alice", "Hello"), ("bob", "Hi")]));
        assert_eq!(phone.state(chat), Some(ChatState::Active));
    }
}

/// Bob's phone told its settings as soon as he had accepted.
#[test]
fn a_request_goes_on_that_was_answered_just_before() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone(BOB));
    let chat = world.request(&alice, &bob);
    world.accept(&bob, &chat).unwrap();
    lose(&world, &alice, &chat);
    compare(&mut world, &alice);
    went_on(world, &alice, &bob, &chat);
}

#[test]
fn a_request_that_seemed_declined_goes_on_once_the_peers_phone_tells_its_settings() {
    for restarts in [false, true] {
        let (mut world, mut alice, bob, chat) = answer_lost();
        if restarts {
            world.restart(&mut alice);
        }
        world.pass(HOUR);
        world.sync(&alice);
        went_on(world, &alice, &bob, &chat);
    }
}

/// Bob writes and takes it back before his phone tells its settings again.
#[test]
fn a_request_that_seemed_declined_goes_on_when_the_peer_takes_a_message_back() {
    let (mut world, alice, bob, chat) = answer_lost();
    let id = world.send(&bob, &chat, "Oops").unwrap();
    world.recall(&bob, &chat, &id).unwrap();
    world.sync(&alice);
    assert_eq!(alice.view(&chat).unwrap().settings.peer_never_server, None);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
}

/// Nothing comes from Bob's phone but what he writes.
#[test]
fn a_request_that_seemed_declined_goes_on_once_the_server_has_the_room_again() {
    let (mut world, alice, bob, chat) = answer_lost();
    bring_back(&mut world, &alice, &chat);
    world.sync_all(&[&alice, &bob]);
    went_on(world, &alice, &bob, &chat);
}

/// Both servers have lost it. Bob's phone still hears what she takes back.
#[test]
fn a_request_of_two_accounts_of_the_same_server_is_over_when_it_was_accepted() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start_with(&bob.user, "It is me")).unwrap();
    world.sync_all(&[&alice, &bob]);
    world.accept(&bob, &chat).unwrap();
    lose(&world, &alice, &chat);
    alice.network.take_calls();
    compare(&mut world, &alice);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    assert!(!has_tried(&alice));
    let note = world.archived(&alice, &chat)[0].id.clone();
    world.recall(&alice, &chat, &note).unwrap();
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", RECALLED)]));
}

#[test]
fn a_request_can_be_accepted_that_the_server_has_lost() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone(BOB));
    let chat = world.start(&bob, start_with(&alice.user, "It is me")).unwrap();
    world.sync_all(&[&alice, &bob]);
    lose(&world, &alice, &chat);
    compare(&mut world, &alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Incoming));
    world.accept(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        assert_eq!(phone.state(&chat), Some(ChatState::Active));
    }
}

/// Bob asked Alice, who said yes. Her phone did not hear that her server had
/// let her in, and that has lost the room since.
fn let_in_unheard() -> (World, Phone, Phone, ConversationId) {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone(BOB));
    let chat = world.start(&bob, start_with(&alice.user, "It is me")).unwrap();
    world.sync_all(&[&alice, &bob]);
    alice.network.fault(Call::Join, Fault::AnswerLost);
    world.accept(&alice, &chat).unwrap_err();
    world.sync_all(&[&alice, &bob]);
    let states = [&alice, &bob].map(|phone| phone.state(&chat));
    assert_eq!(states, [Some(ChatState::Incoming), Some(ChatState::Active)]);
    lose(&world, &alice, &chat);
    (world, alice, bob, chat)
}

#[test]
fn a_request_can_be_accepted_again_when_the_server_has_lost_the_room_since() {
    let (mut world, alice, bob, chat) = let_in_unheard();
    compare(&mut world, &alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Incoming));
    world.accept(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        assert_eq!(phone.state(&chat), Some(ChatState::Active));
        assert_eq!(world.messages(phone, &chat), said(&[("bob", "It is me")]));
    }
}

/// Neither phone has anything of the chat then.
#[test]
fn a_request_from_the_same_server_goes_with_the_room_that_the_user_was_let_into() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&bob, &alice);
    alice.network.fault(Call::Join, Fault::AnswerLost);
    world.accept(&alice, &chat).unwrap_err();
    world.sync_all(&[&alice, &bob]);
    lose(&world, &alice, &chat);
    compare(&mut world, &alice);
    assert_eq!(alice.state(&chat), None);
}

// --- Leaving ------------------------------------------------------------------

#[test]
fn the_peer_hears_that_the_user_deleted_the_chat() {
    for (knows, on_new_phone) in [(false, false), (true, false), (false, true), (true, true)] {
        let (mut world, mut alice, bob, chat) = lost();
        if on_new_phone {
            let backup = alice.disk.copy();
            alice = world.replace_phone(alice, backup, &[&bob]);
        }
        if knows {
            unanswered(&alice, Call::Join, 1);
            compare(&mut world, &alice);
        }
        world.set_online(&alice, false);
        world.delete(&alice, &chat).unwrap();
        world.restart(&mut alice);
        world.pass(MINUTE);
        assert!(is_in(&mut world, &alice, &bob, &chat));
        world.set_online(&alice, true);
        // A new phone waits for its first sync.
        world.sync(&alice);
        world.pass(10 * MINUTE);
        assert!(!is_in(&mut world, &alice, &bob, &chat));
        world.sync_all(&[&alice, &bob]);
        assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
        assert_eq!(alice.state(&chat), None);
        assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
    }
}

/// No sync has brought the room yet to which the user said yes.
#[test]
fn the_peer_hears_that_the_user_deleted_a_chat_that_has_just_begun() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone(BOB));
    let chat = world.request(&bob, &alice);
    world.accept(&alice, &chat).unwrap();
    world.sync(&bob);
    lose(&world, &alice, &chat);
    world.delete(&alice, &chat).unwrap();
    world.pass(MINUTE);
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
}

/// The user said yes, heard that it had failed, and then said no.
#[test]
fn the_peer_hears_that_the_user_declined_a_request_that_was_accepted() {
    for knows in [false, true] {
        let (mut world, alice, bob, chat) = let_in_unheard();
        if knows {
            compare(&mut world, &alice);
        }
        world.decline(&alice, &chat).unwrap();
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
        assert_eq!(alice.state(&chat), None);
        assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
    }
}

/// This phone did not hear that the peer had said yes.
#[test]
fn the_peer_hears_that_the_user_withdrew_a_request_that_was_accepted() {
    for knows in [false, true] {
        let (mut world, alice, bob, chat) = if knows {
            answer_lost()
        } else {
            let mut world = World::new();
            let (alice, bob) = (world.phone("alice"), world.phone(BOB));
            let chat = world.request(&alice, &bob);
            world.accept(&bob, &chat).unwrap();
            lose(&world, &alice, &chat);
            (world, alice, bob, chat)
        };
        world.delete(&alice, &chat).unwrap();
        world.pass(MINUTE);
        world.sync(&bob);
        assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
        assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
    }
}

/// Its server lets the account in nowhere until then.
#[test]
fn the_peer_of_a_suspended_account_hears_that_afterwards() {
    for (requested, knows) in [(false, false), (false, true), (true, false), (true, true)] {
        let (mut world, mut alice, bob, chat) = if requested {
            let mut world = World::new();
            let (alice, bob) = (world.phone("alice"), world.phone(BOB));
            let chat = world.request(&alice, &bob);
            world.accept(&bob, &chat).unwrap();
            lose(&world, &alice, &chat);
            (world, alice, bob, chat)
        } else {
            lost()
        };
        world.server.set_suspended(&alice.user, true);
        if knows {
            world.suspend(&mut alice, true);
        }
        world.delete(&alice, &chat).unwrap();
        world.suspend(&mut alice, true);
        world.pass(HOUR);
        assert!(is_in(&mut world, &alice, &bob, &chat));
        assert_eq!(alice.state(&chat), None);
        world.suspend(&mut alice, false);
        world.pass(MINUTE);
        world.sync(&bob);
        assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft), "{requested} {knows}");
        assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
    }
}

#[test]
fn a_network_that_goes_does_not_keep_that_from_the_peer() {
    let (mut world, alice, bob, chat) = lost();
    let gate = alice.network.hold(Call::Join);
    world.delete(&alice, &chat).unwrap();
    world.set_online(&alice, false);
    gate.open();
    world.pass(MINUTE);
    assert!(is_in(&mut world, &alice, &bob, &chat));
    world.set_online(&alice, true);
    assert!(!is_in(&mut world, &alice, &bob, &chat));
}

#[test]
fn a_chat_can_be_deleted_whose_peer_does_not_answer() {
    let (mut world, alice, _bob, chat) = lost();
    unanswered(&alice, Call::Join, 1000);
    alice.network.take_calls();
    world.delete(&alice, &chat).unwrap();
    assert_eq!(alice.network.take_calls(), [Call::Event, Call::Join, Call::Leave]);
    assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
}
