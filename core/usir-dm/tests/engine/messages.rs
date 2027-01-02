// SPDX-License-Identifier: AGPL-3.0-only

//! Messages and receipts through the server.

use std::time::Duration;

use serde_json::json;
use usir_dm::codes;
use usir_dm::delivery::{Delivery, MAX_CONTENT_LEN, OutgoingState, RECORD_MODULE};
use usir_dm::engine::{ChatState, HIDE_IP};
use usir_types::archive::Mutation;
use usir_types::error::codes as client_codes;
use usir_types::matrix::{EventEncryption, MatrixGateway, RoomEvent, SyncItem, codes as matrix_codes};
use usir_types::{Archive, Clock, ConversationId, ErrorKind, EventId, MessageId, UserId, UsirError};

use crate::network::{Call, Fault};
use crate::world::{Phone, World, room_of, said, start, talking, text, through_server, waiting};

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
    let read = world.mark_read_to(&alice, &elsewhere, &MessageId::new("a"));
    assert_eq!(read.unwrap_err().code, error.code);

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

/// The phone has a network all along, so nothing but the next sync says that
/// the server is back.
#[test]
fn what_failed_while_the_server_was_away_goes_once_it_is_back() {
    let busy = UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "502");
    for (error, opens) in [(None, false), (Some(busy), false), (None, true)] {
        let (mut world, mut alice, _bob, chat) = talking();
        world.sync(&alice);
        let is_away = error.is_none();
        for _ in 0..20 {
            let Some(error) = &error else { break };
            alice.network.fault(Call::SendMessage, Fault::Refused(error.clone()));
        }
        alice.network.set_online(!is_away);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        if opens {
            // The first sync of an app that opens while the server is away
            // is late as well.
            world.restart(&mut alice);
            alice.network.set_online(false);
        }
        world.pass(HOUR);
        alice.network.set_online(true);
        alice.network.clear_faults();
        world.run();
        let state = |world: &mut World, alice: &Phone| world.outgoing(alice, &chat, &id).state;
        assert_eq!(state(&mut world, &alice), OutgoingState::Pending);
        world.sync(&alice);
        assert_eq!(state(&mut world, &alice), OutgoingState::Sent, "opens: {opens}");
    }
}

/// Otherwise a phone whose syncs go well would send a large file that does
/// not get through again and again.
#[test]
fn what_fails_again_and_again_waits_longer_while_the_server_answers() {
    let (mut world, alice, _bob, chat) = talking();
    for _ in 0..40 {
        alice
            .network
            .fault(Call::SendMessage, Fault::Refused(UsirError::network("broken off")));
    }
    world.sync(&alice);
    alice.network.take_calls();
    world.send(&alice, &chat, "Hello").unwrap();
    for _ in 0..20 {
        world.pass(MINUTE / 2);
        world.sync(&alice);
    }
    let calls = alice.network.take_calls().into_iter();
    let tries = calls.filter(|call| *call == Call::SendMessage).count();
    assert_eq!(tries, 7, "after 5, 15, 35, 75, 155 and 315 seconds");
}

#[test]
fn a_message_waits_for_the_network_and_outlives_the_app() {
    let (mut world, mut alice, bob, chat) = talking();
    world.set_online(&alice, false);
    let first = world.send(&alice, &chat, "one").unwrap();
    let second = world.send(&alice, &chat, "two").unwrap();
    for id in [&first, &second] {
        assert_eq!(world.outgoing(&alice, &chat, id), waiting(), "nothing left the phone");
    }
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
fn what_the_server_deleted_comes_again_once_the_peer_is_there() {
    for writes in [true, false] {
        deleted_by_the_server(writes);
    }
}

fn deleted_by_the_server(writes: bool) {
    let (mut world, mut alice, bob, chat) = talking();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(3 * DAY);
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
    world.pass(MINUTE);
    let lost = through_server(OutgoingState::NotReceived);
    assert_eq!(world.outgoing(&alice, &chat, &id), lost);
    world.restart(&mut alice);
    alice.network.take_calls();
    alice.network.take_posts();
    world.pass(30 * DAY);
    assert_eq!(world.outgoing(&alice, &chat, &id), lost);
    // The peer is not there. His phone is to say when he opens the app.
    let calls = alice.network.take_calls();
    assert!(calls.iter().all(|call| *call == Call::SendToDevice));
    assert!(alice.network.take_posts().is_empty());

    bob.network.expire_messages(true);
    world.sync(&bob);
    bob.network.expire_messages(false);
    assert_eq!(world.messages(&bob, &chat), []);
    // Anything that his phone sends tells that it is there.
    let bodies: &[&str] = if writes { &["Hello", "I am back"] } else { &["Hello"] };
    if writes {
        world.send(&bob, &chat, "I am back").unwrap();
    } else {
        world.set_default(&bob, HIDE_IP, true);
        world.run();
    }
    world.sync_all(&[&alice, &bob]);
    for phone in [&alice, &bob] {
        let messages = world.messages(phone, &chat).into_iter();
        assert_eq!(messages.map(|(_, body)| body).collect::<Vec<_>>(), bodies);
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
    world.pass(3 * DAY + 7 * HOUR);
    let tries = bob.network.take_calls().len();
    assert!((20..30).contains(&tries), "{tries} tries");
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

    // The server may delete a message earlier than it says, or not give it
    // to this account.
    bob.network.hold_keys();
    let gone = UsirError::not_found("no such event");
    let refused = UsirError::new(ErrorKind::Forbidden, client_codes::M_FORBIDDEN, "no");
    for (error, times) in [(gone, 1), (refused, 5)] {
        world.send(&alice, &chat, "Still there?").unwrap();
        world.sync(&bob);
        assert_eq!(world.kept(&bob, "later/").len(), 1);
        for _ in 0..times {
            bob.network.fault(Call::Event, Fault::Refused(error.clone()));
        }
        world.pass(5 * MINUTE);
        assert_eq!(world.kept(&bob, "later/"), Vec::<String>::new());
    }
}

#[test]
fn a_message_is_forgotten_once_the_server_deleted_it() {
    let (mut world, alice, mut bob, chat) = talking();
    bob.network.hold_keys();
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    world.close(&mut bob);
    world.pass(4 * DAY);
    // The server has yet to say what time it is.
    world.open(&mut bob);
    assert_eq!(world.kept(&bob, "later/").len(), 1);
    world.sync(&bob);
    assert_eq!(world.kept(&bob, "later/"), Vec::<String>::new());
}

/// A message of `sender` that the server makes up, so that it never opens.
fn unreadable(world: &World, chat: &ConversationId, sender: &UserId, id: &str) -> SyncItem {
    SyncItem::Timeline(RoomEvent {
        event_id: EventId::new(id),
        room_id: room_of(chat),
        sender: sender.clone(),
        origin_server_ts: world.clock.now(),
        event_type: "m.room.encrypted".to_owned(),
        state_key: None,
        content: json!({ "algorithm": "m.megolm.v1.aes-sha2" }),
        encryption: EventEncryption::UnableToDecrypt,
        replaces: None,
        sent_as: None,
    })
}

#[test]
fn a_message_that_comes_before_the_answer_is_not_looked_up() {
    let mut world = World::new();
    let (alice, mut bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    bob.network.take_calls();
    // As if he were in the room already.
    bob.network.make_up(&unreadable(&world, &chat, &alice.user, "$one"));
    world.run();
    world.pass(MINUTE);
    world.restart(&mut bob);
    world.pass(MINUTE);
    assert_eq!(bob.network.take_calls(), [], "Alice does not see that Bob is there");
    world.accept(&bob, &chat).unwrap();
    assert!(bob.network.take_calls().contains(&Call::Event));
}

#[test]
fn only_so_many_messages_wait_for_their_keys() {
    let (mut world, alice, bob, chat) = talking();
    // Each is the first to go when there are too many.
    for n in (0..210).rev() {
        let id = format!("${n:03}");
        bob.network.make_up(&unreadable(&world, &chat, &alice.user, &id));
    }
    world.run();
    assert_eq!(world.kept(&bob, "later/").len(), 200);
    bob.network.take_calls();
    world.pass(Duration::from_secs(5));
    assert_eq!(bob.network.take_calls(), [Call::Event; 200]);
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
fn messages_that_come_while_the_disk_is_full_are_kept_once_there_is_room() {
    let (mut world, alice, bob, chat) = talking();
    // The first one comes twice.
    bob.network.fault(Call::SendMessage, Fault::AnswerLost);
    for body in ["one", "two", "three"] {
        world.send(&bob, &chat, body).unwrap();
    }
    world.pass(MINUTE);
    alice.disk.set_full(true);
    world.sync(&alice);
    assert_eq!(world.messages(&alice, &chat), []);
    alice.disk.set_full(false);
    world.pass(MINUTE);
    let all = said(&[("bob", "one"), ("bob", "two"), ("bob", "three")]);
    assert_eq!(world.messages(&alice, &chat), all);
    assert_eq!(world.unread(&alice, &chat), 3);
    world.sync(&bob);
    for message in world.archived(&bob, &chat) {
        let status = world.outgoing(&bob, &chat, &message.id);
        assert_eq!(status, through_server(OutgoingState::Delivered));
    }
}

#[test]
fn a_message_that_the_user_sends_right_after_the_disk_was_full_outlives_the_app() {
    let (mut world, mut alice, bob, chat) = talking();
    world.send(&bob, &chat, "one").unwrap();
    alice.disk.set_full(true);
    world.sync(&alice);
    alice.disk.set_full(false);
    for call in [Call::SendMessage, Call::SendToDevice] {
        alice.network.hold(call);
    }
    let id = world.send(&alice, &chat, "two").unwrap();
    world.restart(&mut alice);
    world.sync_all(&[&alice, &bob]);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
    let both = said(&[("bob", "one"), ("alice", "two")]);
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), both);
    }
}

#[test]
fn a_chat_whose_delivery_cannot_be_read_goes_on_with_a_new_one() {
    let (mut world, mut alice, bob, chat) = talking();
    world.send(&alice, &chat, "one").unwrap();
    world.sync_all(&[&bob, &alice]);
    let (disk, damaged) = (
        alice.disk.clone(),
        Mutation::SetRecord {
            module: RECORD_MODULE.to_owned(),
            key: Delivery::record_key(&chat),
            value: Some(b"damaged".to_vec()),
        },
    );
    world.call(async move { disk.commit(vec![damaged]).await }).unwrap();
    world.restart(&mut alice);
    world.pass(Duration::from_secs(1));
    let id = world.send(&alice, &chat, "two").unwrap();
    world.sync_all(&[&bob, &alice]);
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        through_server(OutgoingState::Delivered)
    );
    let both = said(&[("alice", "one"), ("alice", "two")]);
    assert_eq!(world.messages(&bob, &chat), both);
}

#[test]
fn the_numbers_go_on_when_the_peer_comes_back() {
    let (mut world, mut alice, bob, chat) = talking();
    let last = |alice: &Phone| {
        let posted = alice.network.take_in_rooms().pop().expect("a message");
        (
            posted["org.usir.dm"]["epoch"].clone(),
            posted["org.usir.dm"]["seq"].clone(),
        )
    };
    world.send(&alice, &chat, "one").unwrap();
    let (epoch, first) = last(&alice);
    world.delete(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::PeerLeft));
    world.restart(&mut alice);
    // Another client can do this.
    let (hers, his, room, peer) = (alice.client(), bob.client(), room_of(&chat), bob.user.clone());
    world.call(async move {
        hers.invite(&room, &peer).await.unwrap();
        his.join(&room).await.unwrap();
    });
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    world.send(&alice, &chat, "two").unwrap();
    assert_eq!(first, 1);
    assert_eq!(last(&alice), (epoch, json!(2)));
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
fn a_message_that_comes_before_the_phone_knows_that_the_peer_accepted_shows() {
    for opens in [true, false] {
        accepted_unnoticed(opens);
    }
}

fn accepted_unnoticed(opens: bool) {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.start(&alice, start(&bob.user)).unwrap();
    // It knows his already, from a setting that it told.
    world.set_default(&alice, HIDE_IP, true);
    world.sync(&bob);
    world.accept(&bob, &chat).unwrap();
    // Alice's phone cannot read who is in the room when the answer comes.
    alice.network.set_unreadable(true);
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    if !opens {
        alice.network.hold_keys();
    }
    world.send(&bob, &chat, "one").unwrap();
    world.sync(&alice);
    if !opens {
        // Nobody can tell yet that this is from him. Whatever else happens to
        // him in the room says that he is there.
        assert_eq!(alice.state(&chat), Some(ChatState::Requested));
        alice.network.bring_keys();
        alice.network.set_unreadable(false);
        alice.network.make_up(&SyncItem::State(RoomEvent {
            event_id: EventId::new("$member"),
            room_id: room_of(&chat),
            sender: bob.user.clone(),
            origin_server_ts: world.clock.now(),
            event_type: "m.room.member".to_owned(),
            state_key: Some(bob.user.to_string()),
            content: json!({ "membership": "join" }),
            encryption: EventEncryption::Plain,
            replaces: None,
            sent_as: None,
        }));
        world.run();
    }
    assert_eq!(alice.state(&chat), Some(ChatState::Active));
    assert_eq!(world.messages(&alice, &chat), said(&[("bob", "one")]));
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
    // One more comes while nothing can be written.
    alice.network.bring_keys();
    world.send(&bob, &chat, "Do not go").unwrap();
    alice.disk.set_full(true);
    world.sync(&alice);
    assert!(world.delete(&alice, &chat).is_err());
    alice.disk.set_full(false);
    world.pass(5 * DAY);
    assert_eq!(world.kept(&alice, ""), [format!("known/{}", bob.user)]);
    assert_eq!(world.messages(&alice, &chat), []);
}

#[test]
fn a_message_waits_until_the_user_ends_a_key_rotation() {
    let (mut world, alice, bob, chat) = talking();
    // The gateway sends nothing while it is under way, and it stays so until
    // the user goes on with it.
    let under_way = UsirError::new(ErrorKind::Unavailable, matrix_codes::KEY_ROTATION_UNDER_WAY, "not now");
    for _ in 0..1_000 {
        alice
            .network
            .fault(Call::SendMessage, Fault::Refused(under_way.clone()));
    }
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(2 * DAY);
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting(), "nothing left the phone");
    alice.network.clear_faults();
    world.pass(10 * MINUTE);
    world.sync_all(&[&bob, &alice]);
    let status = world.outgoing(&alice, &chat, &id);
    assert_eq!(status, through_server(OutgoingState::Delivered));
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
