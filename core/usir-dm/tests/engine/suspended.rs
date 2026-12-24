// SPDX-License-Identifier: AGPL-3.0-only

//! While the operator of the server has suspended the account: what the user
//! says goes nowhere, and all the rest goes on.

use std::time::Duration;

use usir_dm::delivery::OutgoingState;
use usir_dm::engine::{ChatState, NEVER_SERVER, Progress, WaitsFor};
use usir_types::UsirError;

use crate::channels::{apps_open, clear, connected, is_connected, signals};
use crate::network::Call;
use crate::world::{RECALLED, World, said, start, talking, through_server, waiting};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[test]
fn a_suspended_account_says_nothing() {
    let mut world = World::new();
    let [mut alice, bob, carol, dave] = ["alice", "bob", "carol", "dave"].map(|name| world.phone(name));
    let chat = world.chat(&alice, &bob);
    let asked = world.request(&carol, &alice);
    world.suspend(&mut alice, true);
    alice.network.take_calls();

    let refused = UsirError::suspended();
    assert_eq!(world.send(&alice, &chat, "Hello"), Err(refused.clone()));
    assert_eq!(world.nudge(&alice, &chat), Err(refused.clone()));
    assert_eq!(world.start(&alice, start(&dave.user)), Err(refused.clone()));
    assert_eq!(world.accept(&alice, &asked), Err(refused));
    assert_eq!(alice.network.take_calls(), [], "the server need not refuse it");
    assert_eq!(world.messages(&alice, &chat), []);
    assert_eq!(alice.chats().len(), 2);
    assert_eq!(alice.state(&asked), Some(ChatState::Incoming));
    assert_eq!(world.start(&alice, start(&bob.user)), Ok(chat.clone()), "it is there");

    world.suspend(&mut alice, false);
    world.send(&alice, &chat, "Hello").unwrap();
    world.accept(&alice, &asked).unwrap();
    assert_eq!(world.nudge(&alice, &chat), Ok(()));
    world.start(&alice, start(&dave.user)).unwrap();
}

#[test]
fn what_waits_goes_once_the_suspension_is_over() {
    let (mut world, mut alice, bob, chat) = talking();
    world.set_online(&alice, false);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.suspend(&mut alice, true);
    world.set_online(&alice, true);
    let refused = UsirError::suspended();
    assert_eq!(world.progress(&alice, &chat), [Progress::Failed(refused.clone())]);
    assert_eq!(world.send_now(&alice, &chat, &id), Err(refused.clone()));
    assert_eq!(world.allow(&alice, &chat, &id, true), Err(refused));
    world.pass(DAY);
    world.sync_all(&[&alice, &bob]);
    assert!(!alice.network.take_calls().contains(&Call::SendMessage));
    assert_eq!(world.messages(&bob, &chat), []);
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting(), "nothing left the phone");

    world.suspend(&mut alice, false);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), delivered);
}

#[test]
fn a_request_and_an_answer_wait_as_well() {
    let mut world = World::new();
    let [mut alice, mut bob, carol] = ["alice", "bob", "carol"].map(|name| world.phone(name));
    let answered = world.request(&carol, &bob);
    alice.network.hold(Call::SendToDevice);
    bob.network.hold(Call::Join);
    let asked = world.start(&alice, start(&carol.user)).unwrap();
    let _answer = world.begin(bob.accepting(&answered));
    world.suspend(&mut alice, true);
    world.suspend(&mut bob, true);
    for phone in [&alice, &bob] {
        phone.network.take_calls();
    }
    world.pass(2 * DAY);
    world.sync_all(&[&alice, &bob, &carol]);
    assert!(!alice.network.take_calls().contains(&Call::SendToDevice));
    assert!(!bob.network.take_calls().contains(&Call::Join));
    assert_eq!(carol.state(&asked), None);
    assert_eq!(carol.state(&answered), Some(ChatState::Requested));

    world.suspend(&mut alice, false);
    world.suspend(&mut bob, false);
    world.sync_all(&[&alice, &bob, &carol]);
    assert_eq!(carol.state(&asked), Some(ChatState::Incoming));
    for phone in [&bob, &carol] {
        assert_eq!(phone.state(&answered), Some(ChatState::Active));
    }
}

/// The server lets nobody take an invitation back who is suspended. The peer
/// would be left with it, had the phone given up.
#[test]
fn a_request_that_the_user_withdraws_is_taken_back_afterwards() {
    for knows in [true, false] {
        let mut world = World::new();
        let (mut alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.request(&alice, &bob);
        world.server.set_suspended(&alice.user, true);
        if knows {
            world.suspend(&mut alice, true);
        }
        alice.network.take_calls();
        world.delete(&alice, &chat).unwrap();
        assert_eq!(alice.state(&chat), None);
        world.pass(DAY);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(alice.network.take_calls().contains(&Call::Kick), !knows);
        assert_eq!(bob.state(&chat), Some(ChatState::Incoming));

        world.server.set_suspended(&alice.user, false);
        if knows {
            world.suspend(&mut alice, false);
        }
        world.pass(HOUR);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(bob.state(&chat), None);
        assert_eq!(world.kept(&alice, "leaving/"), Vec::<String>::new());
    }
}

#[test]
fn nothing_goes_past_the_server() {
    let (mut world, mut alice, bob, chat, shown) = connected();
    let _of_bob = world.show(&bob, &chat);
    drop(shown);
    world.suspend(&mut alice, true);
    let shown = world.show(&alice, &chat);
    world.pass(MINUTE);
    clear(&[&alice, &bob]);
    let mut offers = 0;
    for _ in 0..60 {
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
        offers += signals(&bob).iter().filter(|kind| *kind == "offer").count();
        assert_eq!(signals(&alice), Vec::<String>::new());
        assert!(!is_connected(&world, &alice));
    }
    assert!(offers > 0, "bob's phone does not know why");

    // What he writes comes through the server, and he hears that it did.
    let id = world.send(&bob, &chat, "Hello").unwrap();
    world.pass(5 * SECOND);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello")]));
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&bob, &chat, &id), delivered);

    drop(shown);
    world.suspend(&mut alice, false);
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
}

/// The peer's phone is not asked to say when its app opens, and does not hear
/// that this one is open.
#[test]
fn nobody_is_asked_for_a_channel() {
    let (mut world, mut alice, bob, chat) = apps_open();
    for phone in [&alice, &bob] {
        world.set_default(phone, NEVER_SERVER, true);
    }
    world.sync_all(&[&alice, &bob]);
    world.show_app(&alice, false);
    let from_bob = world.send(&bob, &chat, "Are you there?").unwrap();
    world.pass(MINUTE);
    assert!(signals(&bob).contains(&"watch".to_owned()));
    world.set_online(&alice, false);
    let from_alice = world.send(&alice, &chat, "Yes").unwrap();
    world.suspend(&mut alice, true);
    world.set_online(&alice, true);
    world.show_app(&alice, true);
    for _ in 0..10 {
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
    }
    assert_eq!(signals(&alice), Vec::<String>::new());
    assert_eq!(world.progress(&bob, &chat), [Progress::Waits(WaitsFor::BothChoices)]);
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Yes")]));

    world.suspend(&mut alice, false);
    for _ in 0..10 {
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
    }
    for (phone, id) in [(&alice, &from_alice), (&bob, &from_bob)] {
        assert_eq!(world.outgoing(phone, &chat, id).state, OutgoingState::Delivered);
        assert_eq!(world.on_server(phone, &chat), []);
    }
}

#[test]
fn the_rest_goes_on() {
    let (mut world, mut alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.suspend(&mut alice, true);

    world.recall(&alice, &chat, &id).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", RECALLED)]));
    assert_eq!(world.on_server(&bob, &chat), []);

    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.sync_all(&[&alice, &bob]);
    world.send(&bob, &chat, "Why?").unwrap();
    world.pass(MINUTE);
    assert_eq!(world.progress(&bob, &chat), [Progress::Waits(WaitsFor::PeerChoice)]);

    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
    assert_eq!(alice.refusals(), 0, "the server refused nothing");
}

#[test]
fn the_app_hears_what_the_server_refuses() {
    let (mut world, mut alice, bob, chat) = talking();
    world.server.set_suspended(&alice.user, true);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(alice.refusals(), 1);
    let refused = world.nudge(&alice, &chat).unwrap_err();
    assert!(refused.is_suspended(), "{refused:?}");
    assert_eq!(alice.refusals(), 1, "whoever called knows");

    // Once the app knows as well, there is nothing left to refuse.
    world.suspend(&mut alice, true);
    world.pass(DAY);
    assert_eq!(alice.refusals(), 1);
    world.suspend(&mut alice, false);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &id), delivered);
}
