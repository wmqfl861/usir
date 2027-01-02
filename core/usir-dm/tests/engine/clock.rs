// SPDX-License-Identifier: AGPL-3.0-only

//! The user sets the clock of the phone by days, ahead or back, while the app
//! is open or while it is not. What the engine waits for comes when it would
//! have come without that, and what the server has goes by the server's clock.

use std::time::Duration;

use usir_dm::delivery::OutgoingState;
use usir_dm::engine::{COMMUNITY_REQUESTS, ChatAlert, ChatState, NEVER_SERVER};
use usir_testkit::matrix::TIMELINE_LIMIT;
use usir_types::{Clock, UsirError};

use crate::channels::{MINUTE, SECOND, apps_open, clear, offers_in, signals};
use crate::communities::{Service, ask};
use crate::faults::fail_checks;
use crate::network::{Call, Fault};
use crate::peers::{key_phone, reset};
use crate::recalls::told;
use crate::requests::{ask as request, rooms_of};
use crate::world::{Phone, World, said, start, talking, through_server, waiting};

const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const MILLISECOND: Duration = Duration::from_millis(1);
/// By how many minutes the user sets the clock: further than anything here
/// takes that the engine waits for, but for the week of a request.
pub const FAR: i64 = 5 * 24 * 60;

/// The clock of `phone` was ahead. The user sets it right, with the app
/// `closed` or not.
pub fn set_back(world: &mut World, phone: &mut Phone, closed: bool) {
    if closed {
        world.close(phone);
    }
    world.set_clock(phone, 0);
    if closed {
        world.open(phone);
    }
    world.sync(phone);
}

/// How often `phone` did something with the server since the last time.
fn count(phone: &Phone, what: Call) -> usize {
    let calls = phone.network.take_calls().into_iter();
    calls.filter(|call| *call == what).count()
}

// --- What the engine waits for ----------------------------------------------

/// The engine sees the new time when something comes in, and otherwise when
/// the wait is over.
#[test]
fn the_next_try_comes_when_it_would_have() {
    for (minutes, comes_in) in [(-FAR, false), (-FAR, true), (FAR, false), (FAR, true)] {
        let (mut world, alice, _bob, chat) = talking();
        let down = Fault::Refused(UsirError::network("down"));
        alice.network.fault(Call::SendMessage, down);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.set_clock(&alice, minutes);
        if comes_in {
            world.sync(&alice);
        }
        world.pass(SECOND * 5 - MILLISECOND);
        let state = world.outgoing(&alice, &chat, &id).state;
        assert_eq!(state, OutgoingState::Pending, "{minutes} {comes_in}");
        world.pass(MILLISECOND);
        let sent = through_server(OutgoingState::Sent);
        assert_eq!(world.outgoing(&alice, &chat, &id), sent, "{minutes} {comes_in}");
    }
}

#[test]
fn a_message_waits_no_longer_for_a_channel() {
    for minutes in [-FAR, FAR] {
        let (mut world, alice, _bob, chat) = talking();
        world.show_app(&alice, true);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.pass(SECOND);
        world.set_clock(&alice, minutes);
        world.sync(&alice);
        world.pass(SECOND - MILLISECOND);
        assert_eq!(world.outgoing(&alice, &chat, &id), waiting(), "{minutes}");
        world.pass(MILLISECOND);
        let sent = through_server(OutgoingState::Sent);
        assert_eq!(world.outgoing(&alice, &chat, &id), sent, "{minutes}");
    }
}

#[test]
fn a_peer_that_is_away_is_asked_as_often() {
    for minutes in [-FAR, FAR] {
        let (mut world, alice, _bob, chat) = talking();
        world.show_app(&alice, true);
        clear(&[&alice]);
        let _shown = world.show(&alice, &chat);
        assert_eq!(offers_in(&mut world, &alice, SECOND * 39), [0, 30]);
        world.set_clock(&alice, minutes);
        world.sync(&alice);
        let later = [90, 210, 450, 930].map(|time| time - 40);
        assert_eq!(offers_in(&mut world, &alice, MINUTE * 20), later, "{minutes}");
    }
}

/// An offer is good for some seconds, and so is the answer.
#[test]
fn the_phones_connect_while_the_user_sets_the_clock() {
    for minutes in [-FAR, FAR] {
        for sets_hers in [true, false] {
            let (mut world, alice, bob, chat) = apps_open();
            let id = world.send(&alice, &chat, "Hello").unwrap();
            let phone = if sets_hers { &alice } else { &bob };
            world.set_clock(phone, minutes);
            world.sync_all(&[&alice, &bob, &alice, &bob]);
            assert_eq!(world.channels(&alice).len(), 1, "{minutes} {sets_hers}");
            assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
            let status = world.outgoing(&alice, &chat, &id);
            assert_eq!(status.state, OutgoingState::Delivered);
        }
    }
}

/// The phone cannot find out yet who sent a request.
#[test]
fn the_sender_of_a_request_is_looked_at_as_often() {
    for closed in [false, true] {
        let mut world = World::new();
        let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
        world.set_clock(&bob, FAR);
        let chat = world.start(&alice, start(&bob.user)).unwrap();
        fail_checks(&bob, &UsirError::not_found("no such account"), 1);
        world.sync(&bob);
        set_back(&mut world, &mut bob, closed);
        world.pass(MINUTE - SECOND);
        assert_eq!(bob.state(&chat), None, "{closed}");
        world.pass(SECOND);
        assert_eq!(bob.state(&chat), Some(ChatState::Incoming), "{closed}");
    }
}

// --- What counts for some time ----------------------------------------------

/// The phone looks at some things once a day. It did so while its clock was
/// ahead.
#[test]
fn what_comes_once_a_day_does_not_wait_for_longer() {
    for closed in [false, true] {
        // The identity of a peer.
        let mut world = World::new();
        let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
        world.set_clock(&alice, FAR);
        let chat = world.chat(&alice, &bob);
        set_back(&mut world, &mut alice, closed);
        alice.network.take_calls();
        world.pass(DAY - SECOND);
        world.check_peer(&alice, &chat).unwrap();
        assert_eq!(count(&alice, Call::CheckContact), 0, "{closed}");
        world.pass(SECOND);
        world.check_peer(&alice, &chat).unwrap();
        assert_eq!(count(&alice, Call::CheckContact), 1, "{closed}");

        // Whether the peer of a request has another phone by now.
        let mut carol = world.phone("carol");
        world.set_clock(&carol, FAR);
        let chat = world.start(&carol, start(&bob.user)).unwrap();
        set_back(&mut world, &mut carol, closed);
        let second = world.second_phone(&bob);
        world.pass(DAY - SECOND);
        world.sync(&second);
        assert_eq!(second.state(&chat), None, "{closed}");
        world.pass(SECOND);
        world.sync(&second);
        assert_eq!(second.state(&chat), Some(ChatState::Incoming), "{closed}");
    }
}

/// Only a start looks at the key of the account.
#[test]
fn a_start_does_not_wait_for_longer_to_compare_the_record_key() {
    let mut world = World::new();
    let mut alice = world.phone("alice");
    world.close(&mut alice);
    world.set_clock(&alice, FAR);
    world.open(&mut alice);
    world.close(&mut alice);
    world.set_clock(&alice, 0);
    alice.network.take_seals();
    for (closed_for, compared) in [(Duration::ZERO, 0), (DAY - SECOND, 0), (SECOND, 1)] {
        world.pass(closed_for);
        world.open(&mut alice);
        assert_eq!(alice.network.take_seals(), compared, "{closed_for:?}");
        world.close(&mut alice);
    }
}

/// The phone of a peer is to say when its app opens, and knows of that for a
/// day.
#[test]
fn a_peer_is_asked_again_before_its_day_is_over() {
    for closed in [false, true] {
        let (mut world, mut alice, bob, chat) = talking();
        world.set_default(&alice, NEVER_SERVER, true);
        world.sync_all(&[&alice, &bob]);
        world.set_clock(&alice, FAR);
        world.send(&alice, &chat, "Hello").unwrap();
        assert_eq!(signals(&alice), ["watch"]);
        set_back(&mut world, &mut alice, closed);
        world.pass(HOUR * 23 - SECOND);
        assert!(signals(&alice).is_empty(), "{closed}");
        world.pass(SECOND);
        assert_eq!(signals(&alice), ["watch"], "{closed}");
    }
}

#[test]
fn a_peer_that_asked_hears_for_a_day_that_the_app_opens() {
    for closed in [false, true] {
        let (mut world, mut alice, mut bob, chat) = talking();
        world.set_default(&alice, NEVER_SERVER, true);
        world.sync_all(&[&alice, &bob]);
        world.set_clock(&bob, FAR);
        world.send(&alice, &chat, "Hello").unwrap();
        world.sync(&bob);
        world.close(&mut alice);
        set_back(&mut world, &mut bob, closed);
        world.pass(DAY - SECOND);
        clear(&[&bob]);
        world.show_app(&bob, true);
        assert_eq!(signals(&bob), ["online"], "{closed}");
        world.show_app(&bob, false);
        world.pass(SECOND);
        clear(&[&bob]);
        world.show_app(&bob, true);
        assert!(signals(&bob).is_empty(), "{closed}");
    }
}

/// Of the requests of an account the last one shows, whichever the phone could
/// check first.
#[test]
fn the_last_request_shows_after_the_clock_was_set_back() {
    for first_waits in [false, true] {
        for closed in [false, true] {
            let mut world = World::new();
            let mut bob = world.phone("bob");
            let alice = world.device("alice");
            world.set_clock(&bob, FAR);
            let [first, second] = [(first_waits, "Hello"), (!first_waits, "Hello again")].map(|(waits, note)| {
                let room = request(&mut world, &alice, &bob.user, note);
                fail_checks(&bob, &UsirError::not_found("no such account"), usize::from(waits));
                world.sync(&bob);
                world.pass(SECOND);
                room
            });
            assert_eq!(bob.chats().len(), 1);
            set_back(&mut world, &mut bob, closed);
            world.pass(HOUR);
            assert_eq!(rooms_of(&bob), [second].into(), "{first_waits} {closed}");
            assert_eq!(world.kept(&bob, "leaving/"), [format!("leaving/{first}")]);
        }
    }
}

/// A request does not get lost when the user sets the clock while the phone
/// checks who sent it.
#[test]
fn a_request_shows_when_the_clock_was_set_back_during_its_check() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    let check = bob.network.hold(Call::Devices);
    world.sync(&bob);
    world.set_clock(&bob, -1);
    check.open();
    world.run();
    assert_eq!(bob.state(&chat), Some(ChatState::Incoming));
}

/// A new identity has a minute to show who it belongs to. Then the phone
/// warns.
#[test]
fn a_warning_does_not_wait_for_longer() {
    for closed in [false, true] {
        let mut world = World::new();
        let (mut alice, bob) = (world.phone("alice"), key_phone(&mut world));
        let chat = world.chat(&alice, &bob);
        world.set_clock(&alice, FAR);
        reset(&mut world, &bob);
        alice.identity.devices_changed(&bob.user);
        world.run();
        let alerts = |phone: &Phone| phone.view(&chat).unwrap().alerts;
        assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating], "{closed}");
        set_back(&mut world, &mut alice, closed);
        world.pass(MINUTE - SECOND);
        assert_eq!(alerts(&alice), [ChatAlert::IdentityUpdating], "{closed}");
        world.pass(SECOND);
        assert_eq!(alerts(&alice), [ChatAlert::IdentityRefused], "{closed}");
    }
}

/// The phone cannot find out who sent it.
#[test]
fn a_request_is_forgotten_after_a_week() {
    for closed in [false, true] {
        let mut world = World::new();
        let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
        world.set_clock(&bob, FAR);
        world.start(&alice, start(&bob.user)).unwrap();
        fail_checks(&bob, &UsirError::not_found("no such account"), 100);
        world.sync(&bob);
        assert_eq!(world.kept(&bob, "request/").len(), 1, "{closed}");
        if closed {
            world.close(&mut bob);
        }
        world.set_clock(&bob, 0);
        if closed {
            let runner = world.prepare_app(&mut bob);
            fail_checks(&bob, &UsirError::not_found("no such account"), 100);
            world.run_app(&mut bob, runner);
        }
        world.sync(&bob);
        world.pass(DAY * 7 - SECOND);
        assert_eq!(world.kept(&bob, "request/").len(), 1, "{closed}");
        world.pass(SECOND);
        assert_eq!(world.kept(&bob, "request/"), Vec::<String>::new(), "{closed}");
    }
}

/// The user wants no requests from members of the communities. An account
/// that asks again hears that once a day.
#[test]
fn an_account_is_declined_again_after_a_day() {
    for closed in [false, true] {
        let mut world = World::new();
        let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
        let club = Service::new(&mut world).community(&mut world, &[&alice, &bob]);
        world.set_default(&bob, COMMUNITY_REQUESTS, false);
        world.set_clock(&bob, FAR);
        let first = ask(&mut world, &alice, &bob, &club);
        assert_eq!(alice.state(&first), Some(ChatState::Declined));
        world.delete(&alice, &first).unwrap();
        world.sync(&bob);
        set_back(&mut world, &mut bob, closed);
        let second = ask(&mut world, &alice, &bob, &club);
        world.pass(DAY - SECOND);
        world.sync_all(&[&alice, &bob, &alice]);
        assert_eq!(alice.state(&second), Some(ChatState::Requested), "{closed}");
        world.pass(MINUTE);
        world.sync_all(&[&bob, &alice]);
        assert_eq!(alice.state(&second), Some(ChatState::Declined), "{closed}");
    }
}

// --- What the server has ----------------------------------------------------

/// The user sets the clock before or after something happened.
const WHEN: [(i64, i64); 4] = [(-FAR, 0), (FAR, 0), (0, -FAR), (0, FAR)];

/// The server deletes messages after three days. The clock of the phone says
/// that they are over, or that they have not begun.
#[test]
fn a_message_counts_as_sent_for_as_long_as_the_server_has_it() {
    for minutes in WHEN {
        let (mut world, mut alice, bob, chat) = talking();
        world.set_clock(&alice, minutes.0);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.set_clock(&alice, minutes.1);
        world.sync(&alice);
        let sent = through_server(OutgoingState::Sent);
        assert_eq!(world.outgoing(&alice, &chat, &id), sent, "{minutes:?}");
        // The app begins after the user set the clock once more, and the
        // server has yet to say what time it is.
        world.close(&mut alice);
        world.set_clock(&alice, FAR - minutes.1);
        world.open(&mut alice);
        world.pass(SECOND);
        assert_eq!(world.outgoing(&alice, &chat, &id), sent, "{minutes:?}");
        world.sync(&alice);
        world.pass(DAY * 3 - SECOND);
        assert_eq!(world.outgoing(&alice, &chat, &id), sent, "{minutes:?}");
        world.pass(MINUTE);
        let lost = through_server(OutgoingState::NotReceived);
        assert_eq!(world.outgoing(&alice, &chat, &id), lost, "{minutes:?}");
        // It goes once more when the peer is there.
        bob.network.expire_messages(true);
        world.sync(&bob);
        bob.network.expire_messages(false);
        world.send(&bob, &chat, "Are you there?").unwrap();
        world.sync_all(&[&alice, &bob, &alice]);
        let arrived = through_server(OutgoingState::Delivered);
        assert_eq!(world.outgoing(&alice, &chat, &id), arrived, "{minutes:?}");
    }
}

/// The peer hears of a recall once, and again when the server has let go of
/// it.
#[test]
fn a_recall_goes_again_once_the_server_does_not_have_it() {
    for minutes in WHEN {
        let (mut world, alice, bob, chat) = talking();
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&bob, &alice]);
        clear(&[&alice]);
        world.set_clock(&alice, minutes.0);
        world.recall(&alice, &chat, &id).unwrap();
        world.set_clock(&alice, minutes.1);
        for (days, times) in [(0, 1), (2, 0), (1, 1)] {
            world.pass(DAY * days + MINUTE);
            // His phone sends this before it hears of anything.
            world.send(&bob, &chat, "Are you there?").unwrap();
            world.sync(&alice);
            assert_eq!(told(&alice).len(), times, "{minutes:?}: {days}");
        }
    }
}

/// The receipt says that a later message is there and this one is not.
#[test]
fn what_a_receipt_leaves_out_goes_again_a_minute_after_the_server_took_it() {
    for minutes in WHEN {
        let (mut world, alice, bob, chat) = talking();
        world.set_clock(&alice, minutes.0);
        world.send(&alice, &chat, "one").unwrap();
        bob.network.expire_messages(true);
        world.sync(&bob);
        bob.network.expire_messages(false);
        world.set_clock(&alice, minutes.1);
        world.send(&alice, &chat, "two").unwrap();
        world.sync_all(&[&bob, &alice, &bob]);
        let two = said(&[("alice", "two")]);
        assert_eq!(world.messages(&bob, &chat), two, "{minutes:?}");
        world.pass(MINUTE);
        world.send(&alice, &chat, "three").unwrap();
        world.sync_all(&[&bob, &alice, &bob]);
        let all = said(&[("alice", "one"), ("alice", "two"), ("alice", "three")]);
        assert_eq!(world.messages(&bob, &chat), all, "{minutes:?}");
    }
}

/// It came before its key, and waits for as long as the server has it.
#[test]
fn a_message_without_a_key_is_not_forgotten_early() {
    for minutes in WHEN {
        let (mut world, alice, mut bob, chat) = talking();
        bob.network.hold_keys();
        world.set_clock(&bob, minutes.0);
        world.send(&alice, &chat, "Hello").unwrap();
        world.sync(&bob);
        world.set_clock(&bob, minutes.1);
        world.sync(&bob);
        world.restart(&mut bob);
        world.sync(&bob);
        assert_eq!(world.kept(&bob, "later/").len(), 1, "{minutes:?}");
        bob.network.bring_keys();
        world.pass(HOUR * 6);
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]), "{minutes:?}");
    }
}

// --- Before the server says what time it is ---------------------------------

/// The app begins without a network, so the server does not say what time it
/// is. The clock is ahead by as much as it was before, or as the user sets it
/// now.
#[test]
fn a_phone_that_begins_knows_that_its_clock_is_ahead() {
    for (before, now) in [(60, 60), (0, 60), (60, 120), (60, 0), (-60, 60)] {
        let (mut world, mut alice, bob, chat) = talking();
        world.set_clock(&alice, before);
        world.sync(&alice);
        world.set_online(&alice, false);
        world.restart(&mut alice);
        world.pass(MINUTE);
        world.set_clock(&alice, now);
        world.send(&alice, &chat, "How are you?").unwrap();
        let written = world.archived(&alice, &chat).pop().unwrap().timestamp;
        assert_eq!(written, world.clock.now(), "{before} {now}");

        world.pass(SECOND);
        world.send(&bob, &chat, "Are you there?").unwrap();
        world.set_online(&alice, true);
        world.sync_all(&[&alice, &bob, &alice]);
        let both = said(&[("alice", "How are you?"), ("bob", "Are you there?")]);
        for phone in [&alice, &bob] {
            assert_eq!(world.messages(phone, &chat), both, "{before} {now}: {}", phone.user);
        }
    }
}

/// The same for one that is behind. What the peer wrote does not count as
/// being from later, so what a sync left out comes to its place.
#[test]
fn a_phone_that_begins_knows_that_its_clock_is_behind() {
    for (before, now) in [(-60, -60), (0, -60), (-60, -120), (60, -60)] {
        let (mut world, alice, mut bob, chat) = talking();
        world.sync(&bob);
        world.set_clock(&bob, before);
        let all: Vec<_> = (0..TIMELINE_LIMIT + 7).map(|n| n.to_string()).collect();
        for body in &all {
            world.send(&alice, &chat, body).unwrap();
        }
        world.pass(MINUTE);
        let gate = bob.network.hold(Call::FillGap);
        world.sync(&bob);
        world.set_online(&bob, false);
        world.restart(&mut bob);
        drop(gate);
        world.set_clock(&bob, now);
        world.set_online(&bob, true);
        let messages = world.messages(&bob, &chat).into_iter();
        let bodies: Vec<_> = messages.map(|(_, body)| body).collect();
        assert_eq!(bodies, all, "{before} {now}");
    }
}

/// The user sets the clock right while the app is closed. What the phone
/// writes before it hears of that may say that it is older than it is, but
/// never that it is from later, and is in its place all the same.
#[test]
fn a_clock_that_was_set_right_is_soon_trusted_again() {
    for before in [60, -60] {
        let (mut world, mut alice, bob, chat) = talking();
        world.set_clock(&alice, before);
        world.send(&alice, &chat, "one").unwrap();
        world.set_online(&alice, false);
        world.close(&mut alice);
        world.set_clock(&alice, 0);
        world.open(&mut alice);
        world.pass(SECOND);
        world.send(&alice, &chat, "two").unwrap();
        let written = world.archived(&alice, &chat).pop().unwrap().timestamp;
        assert!(written <= world.clock.now(), "{before}");
        world.set_online(&alice, true);
        world.sync_all(&[&bob, &alice]);
        world.pass(SECOND);
        // From now on the phone goes by its clock, also when it begins anew.
        world.set_online(&alice, false);
        world.restart(&mut alice);
        world.send(&alice, &chat, "three").unwrap();
        let written = world.archived(&alice, &chat).pop().unwrap().timestamp;
        assert_eq!(written, world.clock.now(), "{before}");
        world.set_online(&alice, true);
        world.sync_all(&[&alice, &bob]);
        let all = said(&[("alice", "one"), ("alice", "two"), ("alice", "three")]);
        for phone in [&alice, &bob] {
            assert_eq!(world.messages(phone, &chat), all, "{before}: {}", phone.user);
        }
    }
}
