// SPDX-License-Identifier: AGPL-3.0-only

//! Channels that are dead, and nobody says so: a router got another address,
//! or the other app is gone without a word.

use usir_dm::delivery::{OutgoingState, Path};
use usir_types::ConversationId;

use crate::channels::{MINUTE, SECOND, clear, connected, is_connected, over, signals};
use crate::files::{self, Attached, KIB};
use crate::world::{NOTICED, Phone, RECALLED, World, said, status_of};

/// Nothing gets through between the two any more, either way.
fn cut(world: &mut World, alice: &Phone, bob: &Phone) {
    world.stall(alice);
    world.stall(bob);
}

/// What `phone` gave to the server since the last time: messages, recalls,
/// receipts.
fn given(phone: &Phone) -> [usize; 3] {
    let to_devices = phone.network.take_to_devices();
    let of = |kind: &str| to_devices.iter().filter(|(sent, _)| sent == kind).count();
    let (recalls, receipts) = (of("org.usir.dm.recall"), of("org.usir.dm.ack"));
    [phone.network.take_messages().len(), recalls, receipts]
}

/// A chat with a channel that Alice's messages go over, and nothing else.
fn on_channel() -> (World, Phone, Phone, ConversationId, usir_dm::engine::OpenChat) {
    let (mut world, alice, bob, chat, shown) = connected();
    world.send(&alice, &chat, "first").unwrap();
    world.pass(MINUTE);
    assert_eq!([&alice, &bob].map(given), [[0; 3]; 2]);
    (world, alice, bob, chat, shown)
}

#[test]
fn what_is_on_a_silent_channel_goes_through_the_server_too() {
    let (mut world, alice, bob, chat, _shown) = on_channel();
    cut(&mut world, &alice, &bob);
    let both = |state| status_of(state, [Path::Direct, Path::Server].into());
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(SECOND);
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Sent)
    );
    assert_eq!(given(&alice), [0; 3]);
    world.pass(SECOND);
    assert_eq!(world.outgoing(&alice, &chat, &id), both(OutgoingState::Sent));
    assert_eq!(given(&alice), [1, 0, 0]);
    world.sync(&bob);
    assert_eq!(
        world.messages(&bob, &chat),
        said(&[("alice", "first"), ("alice", "Hello")])
    );
    // His phone still takes the channel for one that works, and confirms what
    // came through the server there as well.
    assert_eq!(given(&bob), [0, 0, 1]);
    world.sync(&alice);
    assert_eq!(world.outgoing(&alice, &chat, &id), both(OutgoingState::Delivered));
    // What follows does not wait.
    let next = world.send(&alice, &chat, "Are you there?").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &next), both(OutgoingState::Sent));
    assert_eq!(given(&alice), [1, 0, 0]);
    // The phones notice in the end, and look for another channel.
    world.pass(NOTICED - SECOND * 3);
    clear(&[&alice, &bob]);
    world.pass(SECOND);
    assert_eq!(signals(&alice), ["offer"]);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    let last = world.send(&alice, &chat, "Here you are").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &last),
        over(Path::Direct, OutgoingState::Delivered)
    );
    assert_eq!(world.outgoing(&alice, &chat, &next), both(OutgoingState::Delivered));
    assert_eq!(world.messages(&bob, &chat).len(), 4);
}

#[test]
fn a_line_that_gets_better_goes_on() {
    let (mut world, alice, bob, chat, _shown) = on_channel();
    cut(&mut world, &alice, &bob);
    world.send(&alice, &chat, "one").unwrap();
    world.pass(SECOND * 5);
    world.send(&alice, &chat, "two").unwrap();
    assert_eq!(given(&alice), [2, 0, 0]);
    world.resume(&alice);
    world.resume(&bob);
    // Nobody has asked the server for anything yet.
    let all = [("alice", "first"), ("alice", "one"), ("alice", "two")];
    assert_eq!(world.messages(&bob, &chat), said(&all));
    let id = world.send(&alice, &chat, "three").unwrap();
    world.pass(SECOND * 10);
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
    assert_eq!([&alice, &bob].map(given), [[0; 3]; 2]);
    // The copies there are old news.
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat).len(), 4);
    assert_eq!(world.unread(&bob, &chat), 4);
}

#[test]
fn receipts_that_do_not_come_back_make_a_channel_silent_too() {
    let (mut world, alice, bob, chat, _shown) = on_channel();
    world.stall(&bob);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.messages(&bob, &chat).len(), 2);
    // What he writes does not get through either.
    world.send(&bob, &chat, "Hi").unwrap();
    world.pass(SECOND * 2);
    assert_eq!([&alice, &bob].map(given), [[1, 0, 0]; 2]);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &id).state, OutgoingState::Delivered);
    for phone in [&alice, &bob] {
        let all = [("alice", "first"), ("alice", "Hello"), ("bob", "Hi")];
        assert_eq!(world.messages(phone, &chat), said(&all));
    }
}

#[test]
fn a_slow_answer_is_an_answer() {
    for (millis, copies) in [(950, 0), (1050, 1)] {
        let (mut world, alice, bob, chat, _shown) = on_channel();
        for link in world.channels(&alice) {
            link.set_conditions(usir_testkit::transport::LinkConditions {
                delay: std::time::Duration::from_millis(millis),
                ..link.conditions()
            });
        }
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.pass(MINUTE);
        assert_eq!(given(&alice), [copies, 0, 0], "{millis}");
        assert_eq!(world.outgoing(&alice, &chat, &id).state, OutgoingState::Delivered);
        assert_eq!(world.messages(&bob, &chat).len(), 2);
    }
}

#[test]
fn a_chat_that_stays_off_the_server_waits_for_the_next_channel() {
    let (mut world, alice, bob, chat, _shown) = on_channel();
    world.set_never_server(&bob, &chat, Some(true)).unwrap();
    world.sync_all(&[&alice, &bob]);
    clear(&[&alice, &bob]);
    cut(&mut world, &alice, &bob);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(NOTICED - SECOND);
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Sent)
    );
    assert_eq!(given(&alice), [0; 3]);
    // Taking it back is not for the settings to forbid.
    world.recall(&alice, &chat, &id).unwrap();
    world.pass(SECOND);
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    assert!(is_connected(&world, &alice));
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
    cut(&mut world, &alice, &bob);
    world.recall(&alice, &chat, &id).unwrap();
    clear(&[&alice, &bob]);
    world.pass(SECOND * 2);
    assert_eq!(given(&alice), [0, 1, 0]);
    world.sync_all(&[&alice, &bob]);
    let all = [("alice", "first"), ("alice", RECALLED), ("alice", RECALLED)];
    assert_eq!(world.messages(&bob, &chat), said(&all));
}

#[test]
fn files_stay_on_a_silent_channel() {
    let (mut world, alice, bob, chat, _shown) = on_channel();
    cut(&mut world, &alice, &bob);
    let picture = files::send(&mut world, &alice, &chat, &Attached::document(30 * KIB)).unwrap();
    let text = world.send(&alice, &chat, "Did you get it?").unwrap();
    world.pass(SECOND * 10);
    assert_eq!(given(&alice), [1, 0, 0]);
    assert_eq!(
        world.outgoing(&alice, &chat, &picture),
        over(Path::Direct, OutgoingState::Transferring)
    );
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &text).state, OutgoingState::Delivered);
    // They take the next channel.
    world.pass(NOTICED - SECOND * 10);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(
        world.outgoing(&alice, &chat, &picture),
        over(Path::Direct, OutgoingState::Delivered)
    );
}

#[test]
fn the_server_gets_what_is_on_a_silent_channel_in_order() {
    let (mut world, alice, bob, chat, _shown) = on_channel();
    cut(&mut world, &alice, &bob);
    for n in 0..5 {
        world.send(&alice, &chat, &n.to_string()).unwrap();
    }
    clear(&[&alice]);
    world.pass(SECOND * 2);
    let bodies: Vec<_> = alice.network.take_messages();
    let bodies: Vec<_> = bodies.iter().map(|content| content["body"].as_str().unwrap()).collect();
    assert_eq!(bodies, ["0", "1", "2", "3", "4"]);
}
