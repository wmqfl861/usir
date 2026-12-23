// SPDX-License-Identifier: AGPL-3.0-only

//! Messages and receipts through the server.

use std::time::Duration;

use serde_json::json;
use usir_dm::codes;
use usir_dm::delivery::{MAX_CONTENT_LEN, OutgoingState};
use usir_testkit::matrix::TIMELINE_LIMIT;
use usir_types::error::codes as client_codes;
use usir_types::{Clock, ConversationId, ErrorKind, MessageId, UsirError};

use crate::network::{Call, Fault};
use crate::world::{World, said, start, talking, text, through_server, waiting};

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[test]
fn a_message_arrives_and_its_receipt_comes_back() {
    let (mut world, alice, bob, chat) = talking();
    world.pass(HOUR);
    let sent_at = world.clock.now();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.messages(&alice, &chat), said(&[("alice", "Hello")]));
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    assert_eq!(alice.view(&chat).unwrap().last_activity, sent_at);
    assert_eq!(world.unread(&alice, &chat), 0);

    world.pass(HOUR);
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    assert_eq!(world.unread(&bob, &chat), 1);
    assert_eq!(bob.view(&chat).unwrap().last_activity, world.clock.now());
    world.sync(&alice);
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        through_server(OutgoingState::Delivered)
    );

    // The answer comes after what it answers, and what was read stays read.
    world.mark_read(&bob, &chat).unwrap();
    assert_eq!(world.unread(&bob, &chat), 0);
    let (engine, to) = (bob.engine(), chat.clone());
    let answer = world.call(async move { engine.send(&to, text("Hi!"), Some(id)).await });
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        assert_eq!(
            world.messages(phone, &chat),
            said(&[("alice", "Hello"), ("bob", "Hi!")])
        );
    }
    assert_eq!(
        world.outgoing(&bob, &chat, &answer.unwrap()),
        through_server(OutgoingState::Delivered)
    );
    assert_eq!(world.unread(&alice, &chat), 1);
    assert_eq!(world.unread(&bob, &chat), 0);

    // Nothing is left to do.
    for phone in [&alice, &bob] {
        phone.network.take_calls();
    }
    world.pass(30 * DAY);
    for phone in [&alice, &bob] {
        assert_eq!(phone.network.take_calls(), []);
    }
}

#[test]
fn only_an_active_chat_takes_messages() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    for phone in [&alice, &bob] {
        let error = world.send(phone, &chat, "Hello").unwrap_err();
        assert_eq!(error.code, codes::WRONG_STATE);
    }
    let elsewhere = ConversationId::new("dm/!elsewhere:hs1.usir.test");
    let error = world.send(&alice, &elsewhere, "Hello").unwrap_err();
    assert_eq!(error.code, client_codes::NOT_FOUND);
    assert_eq!(world.mark_read(&alice, &elsewhere).unwrap_err().code, error.code);

    world.accept(&bob, &chat).unwrap();
    world.sync_all(&[&alice, &bob]);
    let too_long = "x".repeat(MAX_CONTENT_LEN);
    let reaction = json!({ "rel_type": "m.annotation", "event_id": "$event", "key": "+1" });
    let mut readable = text("Hello");
    readable.insert("m.relates_to".to_owned(), reaction);
    for content in [text(&too_long), serde_json::Map::new(), readable] {
        let (engine, to) = (alice.engine(), chat.clone());
        let refused = world.call(async move { engine.send(&to, content, None).await });
        assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput);
    }
    world.block(&alice, &bob.user).unwrap();
    let error = world.send(&alice, &chat, "Hello").unwrap_err();
    assert_eq!(error.code, codes::PEER_BLOCKED);
    world.unblock(&alice, &bob.user).unwrap();

    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    let error = world.send(&alice, &chat, "Hello").unwrap_err();
    assert_eq!(error.code, codes::WRONG_STATE, "the peer left");
    assert_eq!(world.messages(&alice, &chat), []);
}

#[test]
fn a_message_waits_for_the_network_and_outlives_the_app() {
    let (mut world, mut alice, bob, chat) = talking();
    world.set_online(&alice, false);
    let first = world.send(&alice, &chat, "one").unwrap();
    let second = world.send(&alice, &chat, "two").unwrap();
    let begun = through_server(OutgoingState::Pending);
    assert_eq!(
        world.outgoing(&alice, &chat, &first),
        begun,
        "the server may have seen it"
    );
    assert_eq!(world.outgoing(&alice, &chat, &second), waiting());
    world.restart(&mut alice);
    world.pass(DAY);
    world.set_online(&alice, true);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "one"), ("alice", "two")]));
    for id in [first, second] {
        let status = world.outgoing(&alice, &chat, &id);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
}

#[test]
fn messages_go_one_after_the_other() {
    let (mut world, alice, bob, chat) = talking();
    let gate = alice.network.hold(Call::SendMessage);
    alice.network.take_calls();
    let ids: Vec<_> = ["one", "two", "three"]
        .iter()
        .map(|body| world.send(&alice, &chat, body).unwrap())
        .collect();
    assert_eq!(
        alice.network.take_calls(),
        [Call::SendMessage],
        "the others wait their turn"
    );
    assert_eq!(world.outgoing(&alice, &chat, &ids[1]), waiting());
    gate.open();
    world.run();
    assert_eq!(alice.network.take_calls(), [Call::SendMessage; 2]);
    world.sync(&bob);
    let expected = said(&[("alice", "one"), ("alice", "two"), ("alice", "three")]);
    assert_eq!(world.messages(&bob, &chat), expected);
}

#[test]
fn a_message_whose_answer_gets_lost_shows_once() {
    let (mut world, mut alice, bob, chat) = talking();
    alice.network.fault(Call::SendMessage, Fault::AnswerLost);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let begun = through_server(OutgoingState::Pending);
    assert_eq!(world.outgoing(&alice, &chat, &id), begun);
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    world.pass(MINUTE);
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.unread(&bob, &chat), 1, "the second copy is not new");

    // The app ends while the server's answer is on its way.
    let gate = alice.network.hold_answer(Call::SendMessage);
    world.send(&alice, &chat, "Again").unwrap();
    world.restart(&mut alice);
    gate.open();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(
        world.messages(&bob, &chat),
        said(&[("alice", "Hello"), ("alice", "Again")])
    );
    assert_eq!(world.unread(&bob, &chat), 2);
}

#[test]
fn more_messages_than_a_sync_gives_arrive_in_the_end() {
    let (mut world, alice, bob, chat) = talking();
    let count = TIMELINE_LIMIT + 7;
    let ids: Vec<_> = (0..count)
        .map(|n| world.send(&alice, &chat, &n.to_string()).unwrap())
        .collect();
    world.pass(2 * MINUTE);
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat).len(), TIMELINE_LIMIT);
    // The receipt says which are missing.
    world.sync_all(&[&alice, &bob]);
    let everything: Vec<_> = (0..count).map(|n| ("alice".to_owned(), n.to_string())).collect();
    assert_eq!(world.messages(&bob, &chat), everything, "and in the right order");
    assert_eq!(world.unread(&bob, &chat), u32::try_from(count).unwrap());
    for id in &ids {
        let status = world.outgoing(&alice, &chat, id);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
}

#[test]
fn what_the_server_deleted_comes_again_once_the_peer_is_there() {
    let (mut world, mut alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(3 * DAY);
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    world.pass(MINUTE);
    let lost = through_server(OutgoingState::NotReceived);
    assert_eq!(world.outgoing(&alice, &chat, &id), lost);
    world.restart(&mut alice);
    alice.network.take_calls();
    world.pass(30 * DAY);
    assert_eq!(world.outgoing(&alice, &chat, &id), lost);
    assert_eq!(alice.network.take_calls(), [], "the peer is not there");

    bob.network.expire_messages(true);
    world.sync(&bob);
    bob.network.expire_messages(false);
    assert_eq!(world.messages(&bob, &chat), []);
    world.send(&bob, &chat, "I am back").unwrap();
    world.sync_all(&[&alice, &bob]);
    let expected = said(&[("alice", "Hello"), ("bob", "I am back")]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), expected);
    }
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_whose_key_comes_late_is_fetched() {
    let (mut world, alice, mut bob, chat) = talking();
    bob.network.hold_keys();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    assert_eq!(world.messages(&bob, &chat), []);
    assert_eq!(world.kept(&bob, "later/").len(), 1);
    world.pass(MINUTE);
    world.restart(&mut bob);
    world.pass(HOUR);
    assert_eq!(world.messages(&bob, &chat), []);
    bob.network.bring_keys();
    world.pass(HOUR);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    assert_eq!(world.kept(&bob, "later/"), Vec::<String>::new());
    world.sync(&alice);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_that_never_opens_is_forgotten_with_the_servers_copy() {
    let (mut world, alice, bob, chat) = talking();
    bob.network.hold_keys();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    bob.network.take_calls();
    world.pass(3 * DAY + 2 * HOUR);
    let tries = bob.network.take_calls().len();
    assert!((60..100).contains(&tries), "{tries} tries");
    assert_eq!(world.kept(&bob, "later/"), Vec::<String>::new());
    assert_eq!(world.messages(&bob, &chat), []);

    // Alice sends it again once she hears of Bob, and this time the key is
    // there.
    let lost = through_server(OutgoingState::NotReceived);
    assert_eq!(world.outgoing(&alice, &chat, &id), lost);
    bob.network.bring_keys();
    world.send(&bob, &chat, "Are you there?").unwrap();
    world.sync_all(&[&alice, &bob]);
    let expected = said(&[("alice", "Hello"), ("bob", "Are you there?")]);
    assert_eq!(world.messages(&bob, &chat), expected);

    // The server may delete a message earlier than it says.
    bob.network.hold_keys();
    world.send(&alice, &chat, "Still there?").unwrap();
    world.sync(&bob);
    let gone = UsirError::not_found("no such event");
    bob.network.fault(Call::Event, Fault::Refused(gone));
    world.pass(MINUTE);
    assert_eq!(world.kept(&bob, "later/"), Vec::<String>::new());
}

#[test]
fn a_receipt_waits_for_the_network_and_outlives_the_app() {
    let (mut world, alice, mut bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let down = UsirError::network("down");
    bob.network.fault(Call::SendToDevice, Fault::Refused(down));
    world.sync(&bob);
    world.sync(&alice);
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    world.restart(&mut bob);
    world.sync(&alice);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_that_the_archive_did_not_take_is_not_sent() {
    let (mut world, alice, bob, chat) = talking();
    alice.disk.set_full(true);
    alice.network.take_calls();
    assert!(world.send(&alice, &chat, "Hello").is_err());
    alice.disk.set_full(false);
    world.pass(HOUR);
    assert_eq!(world.messages(&alice, &chat), []);
    assert_eq!(alice.network.take_calls(), []);

    // One that comes while nothing can be saved gets no receipt before it is.
    let id = world.send(&alice, &chat, "Hello again").unwrap();
    bob.disk.set_full(true);
    bob.network.take_calls();
    world.sync(&bob);
    world.pass(MINUTE);
    assert_eq!(bob.network.take_calls(), []);
    bob.disk.set_full(false);
    world.pass(MINUTE);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello again")]));
    assert_eq!(world.unread(&bob, &chat), 1);
    world.sync(&alice);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn a_message_that_comes_with_the_answer_to_the_request_shows() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    world.sync(&bob);
    world.accept(&bob, &chat).unwrap();
    world.sync(&bob);
    // Alice is not there, but Bob knows her settings from the request.
    let id = world.send(&bob, &chat, "Hello Alice").unwrap();
    assert_eq!(world.outgoing(&bob, &chat, &id), through_server(OutgoingState::Sent));
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "Hello Alice")]));
    world.sync(&bob);
    let status = world.outgoing(&bob, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}

#[test]
fn deleting_a_chat_leaves_nothing_of_its_messages() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&bob, &chat, "Hello").unwrap();
    world.sync(&alice);
    world.set_online(&alice, false);
    world.send(&alice, &chat, "Good bye").unwrap();
    world.set_online(&alice, true);
    alice.network.hold_keys();
    world.send(&bob, &chat, "Wait").unwrap();
    world.sync(&alice);
    assert_eq!(world.kept(&alice, "later/").len(), 1);
    let kept = world.kept(&alice, "");
    for kind in ["delivery/", "out/", "in/"] {
        assert!(kept.iter().any(|key| key.starts_with(kind)), "{kind} in {kept:?}");
    }
    world.delete(&alice, &chat).unwrap();
    world.pass(HOUR);
    assert_eq!(world.kept(&alice, ""), [format!("known/{}", bob.user)]);
}

#[test]
fn the_server_may_refuse_for_a_while() {
    let (mut world, alice, bob, chat) = talking();
    let limited =
        UsirError::new(ErrorKind::RateLimited, client_codes::M_LIMIT_EXCEEDED, "429").with_retry_after_ms(90_000);
    alice.network.fault(Call::SendMessage, Fault::Refused(limited));
    world.send(&alice, &chat, "Hello").unwrap();
    alice.network.take_calls();
    world.pass(MINUTE);
    assert_eq!(alice.network.take_calls(), [], "not before the time it said");
    world.pass(MINUTE);
    assert_eq!(alice.network.take_calls(), [Call::SendMessage]);

    // What it refuses for good is tried again every hour.
    for _ in 0..6 {
        let refused = UsirError::new(ErrorKind::Forbidden, client_codes::M_FORBIDDEN, "no");
        alice.network.fault(Call::SendMessage, Fault::Refused(refused));
    }
    let id: MessageId = world.send(&alice, &chat, "Hello again").unwrap();
    world.pass(30 * MINUTE);
    assert_eq!(alice.network.take_calls(), [Call::SendMessage; 5]);
    let begun = through_server(OutgoingState::Pending);
    assert_eq!(world.outgoing(&alice, &chat, &id), begun);
    world.pass(2 * HOUR);
    assert_eq!(alice.network.take_calls(), [Call::SendMessage; 2]);
    world.sync_all(&[&alice, &bob]);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
}
