// SPDX-License-Identifier: AGPL-3.0-only

//! The messages that a sync leaves out.

use std::time::Duration;

use usir_dm::delivery::OutgoingState;
use usir_dm::engine::ChatState;
use usir_dm::events::RECEIPT;
use usir_testkit::matrix::TIMELINE_LIMIT;
use usir_types::matrix::{SyncItem, TimelineGap};
use usir_types::{ConversationId, ErrorKind, MessageId, UsirError};

use crate::network::{Call, Fault};
use crate::world::{self, Phone, World, room_of, said, through_server};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Alice and Bob in a chat of which neither phone misses anything.
fn talking() -> (World, Phone, Phone, ConversationId) {
    let (mut world, alice, bob, chat) = world::talking();
    world.sync_all(&[&alice, &bob]);
    pages(&bob);
    (world, alice, bob, chat)
}

/// The server deletes the room of `chat`, and a sync of `phone` notices.
fn delete_room(world: &mut World, phone: &Phone, chat: &ConversationId) {
    world.server.delete_room(&room_of(chat)).unwrap();
    world.pass(HOUR);
    for _ in 0..2 {
        world.sync(phone);
        world.pass(SECOND);
    }
}

/// `phone` writes the numbers from `from` up to `to`.
fn count(world: &mut World, phone: &Phone, chat: &ConversationId, from: usize, to: usize) -> Vec<MessageId> {
    (from..to)
        .map(|n| world.send(phone, chat, &n.to_string()).unwrap())
        .collect()
}

/// The numbers that `phone` has, in the order in which it shows them.
fn counted(world: &mut World, phone: &Phone, chat: &ConversationId) -> Vec<usize> {
    let messages = world.messages(phone, chat).into_iter();
    messages.map(|(_, body)| body.parse().unwrap()).collect()
}

/// How often `phone` asked for what a sync left out, since the last time. The
/// server says with an empty page that there is no more.
fn pages(phone: &Phone) -> usize {
    let calls = phone.network.take_calls().into_iter();
    calls.filter(|call| *call == Call::FillGap).count()
}

/// An answer of the server that says nothing about the gap.
fn broken() -> Fault {
    Fault::Refused(UsirError::new(ErrorKind::Internal, "M_UNKNOWN", "a broken server"))
}

#[test]
fn what_a_sync_leaves_out_comes_before_the_receipt_goes() {
    let (mut world, alice, bob, chat) = talking();
    let all = TIMELINE_LIMIT + 7;
    let ids = count(&mut world, &alice, &chat, 0, all);
    world.pass(2 * MINUTE);
    alice.network.take_posts();
    let gate = bob.network.hold(Call::FillGap);
    world.sync(&bob);
    let latest: Vec<_> = (7..all).collect();
    assert_eq!(counted(&mut world, &bob, &chat), latest);
    // A receipt that lacks the others would bring them a second time.
    world.sync(&alice);
    let last = ids.last().unwrap();
    assert_eq!(world.outgoing(&alice, &chat, last), through_server(OutgoingState::Sent));

    gate.open();
    world.run();
    let everything: Vec<_> = (0..all).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
    assert_eq!(world.unread(&bob, &chat), u32::try_from(all).unwrap());
    world.sync(&alice);
    for id in &ids {
        let status = world.outgoing(&alice, &chat, id);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
    assert!(alice.network.take_posts().is_empty());
    world.pass(DAY);
    assert_eq!(pages(&bob), 2);
}

#[test]
fn what_the_server_does_not_give_any_more_the_peer_sends_again() {
    // It has let go of the gap, or it fails each time.
    for refuses in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        let all = TIMELINE_LIMIT + 7;
        let ids = count(&mut world, &alice, &chat, 0, all);
        world.pass(2 * MINUTE);
        if refuses {
            let gate = bob.network.hold(Call::FillGap);
            world.sync(&bob);
            world.server.refuse_gaps();
            gate.open();
        } else {
            (0..10).for_each(|_| bob.network.fault(Call::FillGap, broken()));
            world.sync(&bob);
        }
        world.pass(10 * MINUTE);
        assert_eq!(pages(&bob), if refuses { 1 } else { 5 });
        // The receipt says which are missing.
        world.sync_all(&[&alice, &bob, &alice]);
        let everything: Vec<_> = (0..all).collect();
        assert_eq!(counted(&mut world, &bob, &chat), everything);
        assert_eq!(world.unread(&bob, &chat), u32::try_from(all).unwrap());
        for id in &ids {
            let status = world.outgoing(&alice, &chat, id);
            assert_eq!(status, through_server(OutgoingState::Delivered));
        }
    }
}

#[test]
fn a_receipt_waits_only_moments_for_a_server_that_fails() {
    let (mut world, alice, bob, chat) = talking();
    let ids = count(&mut world, &alice, &chat, 0, TIMELINE_LIMIT + 7);
    let last = ids.last().unwrap();
    let delivered = through_server(OutgoingState::Delivered);
    // The tries are due at once, and after 5, 15 and 35 seconds.
    (0..3).for_each(|_| bob.network.fault(Call::FillGap, broken()));
    world.sync(&bob);
    world.pass(14 * SECOND);
    world.sync(&alice);
    assert_eq!(world.outgoing(&alice, &chat, last), through_server(OutgoingState::Sent));
    world.pass(SECOND);
    world.sync(&alice);
    assert_eq!(world.outgoing(&alice, &chat, last), delivered);
    assert_eq!(
        world.outgoing(&alice, &chat, &ids[0]),
        through_server(OutgoingState::Sent)
    );
    world.pass(20 * SECOND);
    world.sync(&alice);
    assert_eq!(world.outgoing(&alice, &chat, &ids[0]), delivered);
}

#[test]
fn a_long_absence_is_made_up_for_page_by_page() {
    let (mut world, alice, mut bob, chat) = talking();
    let all = TIMELINE_LIMIT + 230;
    count(&mut world, &alice, &chat, 0, all);
    // The first page arrives, and the app ends before the second one does.
    let gate = bob.network.hold(Call::FillGap);
    let second = bob.network.hold(Call::FillGap);
    world.sync(&bob);
    gate.open();
    world.run();
    let latest: Vec<_> = (130..all).collect();
    assert_eq!(counted(&mut world, &bob, &chat), latest, "the latest come first");
    world.restart(&mut bob);
    second.open();
    world.run();
    let everything: Vec<_> = (0..all).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
    assert_eq!(pages(&bob), 3, "the first one not again");
}

#[test]
fn the_latest_of_two_absences_is_made_up_for_first() {
    let (mut world, alice, bob, chat) = talking();
    let part = TIMELINE_LIMIT + 5;
    count(&mut world, &alice, &chat, 0, part);
    bob.network.fault(Call::FillGap, broken());
    world.sync(&bob);
    count(&mut world, &alice, &chat, part, 2 * part);
    world.sync(&bob);
    let some: Vec<_> = (5..2 * part).collect();
    assert_eq!(counted(&mut world, &bob, &chat), some);
    world.pass(SECOND * 5);
    let everything: Vec<_> = (0..2 * part).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
}

#[test]
fn an_earlier_absence_waits_until_the_later_one_is_made_up_for() {
    let (mut world, alice, bob, chat) = talking();
    let part = TIMELINE_LIMIT + 5;
    count(&mut world, &alice, &chat, 0, part);
    bob.network.fault(Call::FillGap, broken());
    world.sync(&bob);
    count(&mut world, &alice, &chat, part, 2 * part);
    let gate = bob.network.hold(Call::FillGap);
    world.sync(&bob);
    // The next try for the first one is due meanwhile.
    world.pass(SECOND * 5);
    gate.open();
    world.run();
    let everything: Vec<_> = (0..2 * part).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
    assert_eq!(pages(&bob), 5);
}

#[test]
fn what_is_missing_is_known_after_the_app_ended() {
    let (mut world, mut alice, bob, chat) = talking();
    world.send(&bob, &chat, "0").unwrap();
    world.pass(SECOND);
    // Nothing of Bob is in the next sync itself.
    count(&mut world, &alice, &chat, 1, TIMELINE_LIMIT + 1);
    let _gate = alice.network.hold(Call::FillGap);
    world.sync(&alice);
    let own: Vec<_> = (1..=TIMELINE_LIMIT).collect();
    assert_eq!(counted(&mut world, &alice, &chat), own);
    world.restart(&mut alice);
    let everything: Vec<_> = (0..=TIMELINE_LIMIT).collect();
    assert_eq!(counted(&mut world, &alice, &chat), everything);
}

#[test]
fn nothing_that_the_user_wrote_is_missing() {
    let (mut world, mut alice, _bob, chat) = talking();
    count(&mut world, &alice, &chat, 0, TIMELINE_LIMIT + 7);
    // Her phone cannot open what it wrote itself.
    alice.network.hold_keys();
    world.sync(&alice);
    world.pass(DAY);
    assert_eq!(pages(&alice), 2);
    assert_eq!(world.kept(&alice, "later/"), Vec::<String>::new());
    world.restart(&mut alice);
    world.pass(DAY);
    assert_eq!(pages(&alice), 0);
}

#[test]
fn what_the_peer_wrote_before_it_left_is_all_there() {
    let (mut world, alice, bob, chat) = talking();
    let all = TIMELINE_LIMIT + 130;
    count(&mut world, &alice, &chat, 0, all);
    world.delete(&alice, &chat).unwrap();
    // He learns that she left before he has the first page.
    let gate = bob.network.hold(Call::FillGap);
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
    assert_eq!(counted(&mut world, &bob, &chat).len(), TIMELINE_LIMIT - 1);
    gate.open();
    world.run();
    let everything: Vec<_> = (0..all).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
}

#[test]
fn the_first_sync_of_a_new_phone_brings_everything_since_it_is_there() {
    let (mut world, alice, bob, chat) = talking();
    count(&mut world, &alice, &chat, 0, 5);
    world.sync_all(&[&bob, &alice]);
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[&alice]);
    let all = TIMELINE_LIMIT + 20;
    count(&mut world, &alice, &chat, 5, all);
    world.sync(&bob);
    let everything: Vec<_> = (0..all).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
}

#[test]
fn messages_that_an_answer_brought_along_are_all_there() {
    // The peer accepted and wrote more than a sync gives.
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.accept(&bob, &chat).unwrap();
    world.sync(&bob);
    let all = TIMELINE_LIMIT + 7;
    count(&mut world, &bob, &chat, 0, all);
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    let everything: Vec<_> = (0..all).collect();
    assert_eq!(counted(&mut world, &alice, &chat), everything);
}

#[test]
fn nobody_hears_what_a_blocked_peer_wrote_meanwhile() {
    let (mut world, alice, bob, chat) = talking();
    let part = TIMELINE_LIMIT + 5;
    count(&mut world, &alice, &chat, 0, part);
    let gate = bob.network.hold(Call::FillGap);
    let fails = bob.network.hold(Call::FillGap);
    world.sync(&bob);
    world.block(&bob, &alice.user).unwrap();
    bob.network.set_online(false);
    gate.open();
    world.run();
    world.set_online(&bob, true);
    world.pass(MINUTE);
    pages(&bob);
    count(&mut world, &alice, &chat, part, 2 * part);
    world.sync(&bob);
    world.pass(DAY);
    assert_eq!(pages(&bob), 0);
    assert_eq!(counted(&mut world, &bob, &chat).len(), TIMELINE_LIMIT);
    // All of it comes once the user unblocks the peer, and what was missing
    // before that.
    fails.open();
    world.unblock(&bob, &alice.user).unwrap();
    let everything: Vec<_> = (0..2 * part).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
}

#[test]
fn what_a_peer_wrote_comes_once_the_user_unblocks_it() {
    // Without an answer to a request there is nothing to go back over.
    for is_answered in [true, false] {
        let mut world = World::new();
        let (alice, bob) = (world.phone("alice"), world.phone("bob"));
        let chat = world.request(&alice, &bob);
        if is_answered {
            world.accept(&bob, &chat).unwrap();
            world.sync_all(&[&alice, &bob]);
        }
        world.block(&bob, &alice.user).unwrap();
        if is_answered {
            world.send(&alice, &chat, "Are you there?").unwrap();
        }
        world.sync_all(&[&bob, &alice]);
        world.pass(HOUR);
        bob.network.take_calls();
        world.unblock(&bob, &alice.user).unwrap();
        if is_answered {
            assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Are you there?")]));
            assert_eq!(world.unread(&bob, &chat), 1);
            assert_eq!(pages(&bob), 1);
            world.sync(&alice);
            let [message] = world.archived(&alice, &chat).try_into().ok().expect("one message");
            let delivered = through_server(OutgoingState::Delivered);
            assert_eq!(world.outgoing(&alice, &chat, &message.id), delivered);
        } else {
            assert_eq!((bob.state(&chat), pages(&bob)), (Some(ChatState::Incoming), 0));
            world.accept(&bob, &chat).unwrap();
            assert_eq!(pages(&bob), 0);
        }
    }
}

#[test]
fn a_page_comes_again_until_its_keys_are_here() {
    let (mut world, alice, bob, chat) = talking();
    let all = TIMELINE_LIMIT + 130;
    let ids = count(&mut world, &alice, &chat, 0, all);
    world.pass(2 * MINUTE);
    alice.network.take_posts();
    bob.network.hold_keys();
    world.sync(&bob);
    world.pass(SECOND * 12);
    assert_eq!(counted(&mut world, &bob, &chat), Vec::<usize>::new());
    // Only those of the sync are fetched one by one.
    assert_eq!(world.kept(&bob, "later/").len(), TIMELINE_LIMIT);
    assert_eq!(pages(&bob), 2);
    bob.network.bring_keys();
    world.pass(SECOND * 8);
    let everything: Vec<_> = (0..all).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
    assert_eq!(pages(&bob), 3, "the first page once more, the second one, and no more");
    world.sync(&alice);
    for id in &ids {
        let status = world.outgoing(&alice, &chat, id);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
    assert!(alice.network.take_posts().is_empty());
}

#[test]
fn what_this_phone_never_opens_the_peer_sends_again() {
    let (mut world, alice, bob, chat) = talking();
    let all = TIMELINE_LIMIT + 130;
    count(&mut world, &alice, &chat, 0, all);
    bob.network.hold_keys();
    world.sync(&bob);
    world.pass(5 * MINUTE);
    bob.network.lose_keys();
    assert_eq!(pages(&bob), 11, "five times each of two pages, and no more");
    assert_eq!(counted(&mut world, &bob, &chat), Vec::<usize>::new());
    let last = world.send(&alice, &chat, &all.to_string()).unwrap();
    world.sync_all(&[&bob, &alice]);
    let everything: Vec<_> = (0..=all).collect();
    assert_eq!(counted(&mut world, &bob, &chat), everything);
    let status = world.outgoing(&alice, &chat, &last);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn what_the_peer_wrote_on_a_new_phone_comes_once() {
    for all in [3, TIMELINE_LIMIT + 20] {
        let (mut world, alice, bob, chat) = talking();
        let backup = alice.disk.copy();
        let alice = world.replace_phone(alice, backup, &[]);
        world.sync(&alice);
        let ids = count(&mut world, &alice, &chat, 0, all);
        world.pass(2 * MINUTE);
        alice.network.take_posts();
        // No word of the new phone reached Bob before its messages do. One
        // of them takes longer than the others.
        let gate = bob.network.hold(Call::Event);
        bob.network.take_to_devices();
        world.sync(&bob);
        assert!(counted(&mut world, &bob, &chat).len() < all);
        let sent = bob.network.take_to_devices();
        assert!(sent.iter().all(|(kind, _)| kind != RECEIPT), "for {all} messages");
        gate.open();
        world.sync_all(&[&bob, &alice]);
        let everything: Vec<_> = (0..all).collect();
        assert_eq!(counted(&mut world, &bob, &chat), everything);
        assert!(alice.network.take_posts().is_empty(), "with {all} messages");
        let last = ids.last().unwrap();
        let status = world.outgoing(&alice, &chat, last);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
}

#[test]
fn nothing_is_asked_for_before_the_user_answers_a_request() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    // As if he were in the room already.
    bob.network.make_up(&SyncItem::Gap {
        room_id: room_of(&chat),
        gap: TimelineGap::new("made up"),
    });
    world.run();
    world.pass(DAY);
    assert_eq!(pages(&bob), 0);
    world.accept(&bob, &chat).unwrap();
    assert!(pages(&bob) > 0);
}

#[test]
fn a_chat_whose_room_the_server_deleted_is_over_and_keeps_its_messages() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&bob, &alice]);
    delete_room(&mut world, &bob, &chat);
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    world.delete(&bob, &chat).unwrap();
    assert_eq!(bob.chats(), []);
    assert_eq!(world.kept(&bob, "leaving/"), Vec::<String>::new());
}
