// SPDX-License-Identifier: AGPL-3.0-only

//! The note of a request is the first message of the chat, on both phones,
//! and from then on a message like any other.

use std::slice::from_ref;
use std::time::Duration;

use usir_dm::delivery::{Delivery, OutgoingState};
use usir_dm::engine::{ChatState, StartChat};
use usir_dm::events::{REQUEST, Request};
use usir_types::archive::{ImportSource, MessageRecord, TimelineNote};
use usir_types::error::codes;
use usir_types::{Clock, ConversationId, MessageId};

use crate::world::{Phone, RECALLED, World, note_at, room_of, said, start, start_with, text, through_server};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);

const NOTE: &str = "It is Alice, from the club.";

/// Alice asked Bob with a note, and he accepted.
fn begun() -> (World, Phone, Phone, ConversationId) {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start_with(&bob.user, NOTE)).unwrap();
    world.sync_all(&[&alice, &bob]);
    accept(&mut world, &alice, &bob, &chat);
    (world, alice, bob, chat)
}

fn accept(world: &mut World, alice: &Phone, bob: &Phone, chat: &ConversationId) {
    world.accept(bob, chat).unwrap();
    world.sync_all(&[alice, bob]);
    assert_eq!(alice.state(chat), Some(ChatState::Active));
}

/// The first message of a chat.
fn first(world: &mut World, phone: &Phone, chat: &ConversationId) -> MessageRecord {
    world.archived(phone, chat).swap_remove(0)
}

#[test]
fn the_note_is_the_first_message_on_both_phones() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let written = world.clock.now();
    let chat = world.start(&alice, start_with(&bob.user, NOTE)).unwrap();
    world.pass(HOUR);
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), [], "he has not accepted");
    }
    accept(&mut world, &alice, &bob, &chat);

    let hers = first(&mut world, &alice, &chat);
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", NOTE)]));
    assert_eq!(hers.timestamp, written);
    assert_eq!(world.archived(&bob, &chat), from_ref(&hers));
    // It went through the server, and he has read it with the request.
    let status = world.outgoing(&alice, &chat, &hers.id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
    let came_on = Delivery::incoming_prefix(&chat, &hers.id);
    assert_eq!(world.kept(&bob, "in/"), [format!("{came_on}server")]);
    assert_eq!(world.unread(&bob, &chat), 0);
    // Nothing goes out for it, now or later.
    assert_eq!(world.progress(&alice, &chat), []);
    world.pass(HOUR);
    assert_eq!(world.on_server(&alice, &chat), Vec::<MessageId>::new());

    // The next ones come after it, and he can answer it.
    let engine = bob.engine();
    let (of, answered) = (chat.clone(), hers.id.clone());
    let answer = world.call(async move { engine.send(&of, text("Hi!"), Some(answered)).await });
    world.sync_all(&[&alice, &bob, &alice]);
    let answer = answer.unwrap();
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), said(&[("alice", NOTE), ("bob", "Hi!")]));
        let message = world.archived(phone, &chat).swap_remove(1);
        assert_eq!(message.id, answer);
        assert_eq!(message.content["org.usir.dm"]["reply_to"], hers.id.as_str());
    }
}

#[test]
fn a_chat_without_a_note_starts_empty() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    for request in [start(&bob.user), start_with(&bob.user, " \n")] {
        let chat = world.start(&alice, request).unwrap();
        world.sync_all(&[&alice, &bob]);
        accept(&mut world, &alice, &bob, &chat);
        for phone in [&alice, &bob] {
            assert_eq!(world.messages(phone, &chat), []);
        }
        world.delete(&alice, &chat).unwrap();
        world.sync(&bob);
        world.delete(&bob, &chat).unwrap();
    }
}

#[test]
fn a_note_can_be_taken_back_by_who_wrote_it() {
    let (mut world, alice, mut bob, chat) = begun();
    let id = first(&mut world, &alice, &chat).id;
    let not_his = world.recall(&bob, &chat, &id).unwrap_err();
    assert_eq!(not_his.code, codes::NOT_FOUND);

    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    world.recall(&alice, &chat, &id).unwrap();
    world.sync(&bob);
    let left = said(&[("alice", RECALLED), ("alice", "Hello")]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), left);
        assert!(!world.keeps(phone, NOTE), "nothing of it is left");
    }
    // He saw it before he accepted.
    assert_eq!(world.unread(&bob, &chat), 1);
    world.restart(&mut bob);
    assert_eq!(world.messages(&bob, &chat), left);
}

#[test]
fn the_note_is_the_first_message_after_an_import_too() {
    let (mut world, alice, bob, chat) = begun();
    let backup = world.backup(&bob);
    let mut bob = world.blank_phone(bob, &[&alice]);
    world.import(&mut bob, &backup, ImportSource::File);
    world.sync(&bob);
    let timeline = world.timeline(&bob, &chat).into_iter();
    let lines: Vec<_> = timeline.map(|message| message.note()).collect();
    assert_eq!(lines, [None, Some(TimelineNote::ChatStarted)]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", NOTE)]));
}

#[test]
fn the_note_stays_the_first_message_when_a_clock_is_set() {
    // Back, after the request went.
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let now = world.clock.now();
    let chat = world.start(&alice, start_with(&bob.user, NOTE)).unwrap();
    world.sync(&bob);
    world.clock.set(now.saturating_sub(HOUR));
    accept(&mut world, &alice, &bob, &chat);
    world.send(&bob, &chat, "Hi!").unwrap();
    world.sync(&alice);
    world.send(&alice, &chat, "How are you?").unwrap();
    world.sync(&bob);
    let all = said(&[("alice", NOTE), ("bob", "Hi!"), ("alice", "How are you?")]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), all);
    }

    // Far ahead, when she wrote the request: it is from when it came.
    let mut world = World::new();
    let bob = world.phone("bob");
    let alice = world.device("alice");
    let room = world.invite(&alice, &bob.user);
    let came = world.clock.now();
    let request = Request {
        room_id: room,
        note: Some(note_at(came.saturating_add(24 * HOUR), NOTE)),
        source: None,
        policy: None,
    };
    world.send_to_devices(&alice, &bob.user, REQUEST, request.to_content());
    world.sync(&bob);
    let chat = bob.chats()[0].id.clone();
    world.pass(MINUTE);
    world.accept(&bob, &chat).unwrap();
    world.send(&bob, &chat, "Hi!").unwrap();
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", NOTE), ("bob", "Hi!")]));
    assert_eq!(first(&mut world, &bob, &chat).timestamp, came);
}

#[test]
fn the_note_is_there_once_whatever_comes_between() {
    let mut world = World::new();
    let (mut alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start_with(&bob.user, NOTE)).unwrap();
    world.sync_all(&[&alice, &bob]);
    let id = |phone: &Phone| {
        let request = phone.view(&chat).unwrap().request.unwrap();
        request.note.unwrap().id
    };
    let note = id(&alice);
    assert_eq!(id(&bob), note);

    // Her new phone sends the request again, and his new phone gets it.
    let backup = alice.disk.copy();
    alice = world.replace_phone(alice, backup, &[&bob]);
    world.sync_all(&[&alice, &bob]);
    let backup = bob.disk.copy();
    bob = world.replace_phone(bob, backup, &[&alice]);
    world.sync_all(&[&alice, &bob, &alice]);
    assert_eq!([id(&alice), id(&bob)], [note.clone(), note.clone()]);

    accept(&mut world, &alice, &bob, &chat);
    world.restart(&mut alice);
    world.restart(&mut bob);
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), said(&[("alice", NOTE)]));
        assert_eq!(first(&mut world, phone, &chat).id, note);
    }

    // She sends the chat's request once more to a phone that has the chat.
    let again = Request {
        room_id: room_of(&chat),
        note: Some(note_at(world.clock.now(), "Another one")),
        source: None,
        policy: None,
    };
    world.send_to_devices(&alice.client(), &bob.user, REQUEST, again.to_content());
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", NOTE)]));
}

#[test]
fn a_note_of_a_request_that_is_not_accepted_is_no_message() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let request = StartChat {
        name: Some("Bob".to_owned()),
        ..start_with(&bob.user, NOTE)
    };
    let chat = world.start(&alice, request).unwrap();
    world.sync_all(&[&alice, &bob]);
    world.decline(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Declined));
    assert_eq!(world.messages(&alice, &chat), []);
    assert!(!world.keeps(&bob, NOTE));
    world.delete(&alice, &chat).unwrap();
    assert!(!world.keeps(&alice, NOTE));
}
