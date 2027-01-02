// SPDX-License-Identifier: AGPL-3.0-only

// The tests drive the state machine without an archive: the steps they do
// not look at are dropped.
#![allow(unused_must_use)]

use std::collections::BTreeMap;

use serde_json::json;
use usir_testkit::platform::SeededRng;
use usir_types::archive::{Doubt, ImportSource, Marks, TimelineNote};
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::transport::MAX_FRAME_LEN;
use usir_types::{EventId, RoomKeyId};

use super::*;
use crate::frame::{self, Gap, Msg, MsgKind, Recall};

mod beside;
mod files;
mod silence;
mod uploads;

const T0: i64 = 1_797_465_600_000;
const DAY: i64 = 24 * 60 * 60 * 1000;

fn at(ms: i64) -> Timestamp {
    Timestamp::from_millis(T0 + ms)
}

fn chat(me: &str, device: &str, peer: &str) -> Chat {
    Chat {
        conversation: ConversationId::new("dm-alice-bob"),
        room_id: RoomId::new("!dm:example.org"),
        me: UserId::new(me),
        device: DeviceId::new(device),
        peer: UserId::new(peer),
    }
}

fn alice_chat() -> Chat {
    chat("@alice:example.org", "ALICEPHONE", "@bob:example.org")
}

fn bob_chat() -> Chat {
    chat("@bob:example.org", "BOBPHONE", "@alice:example.org")
}

fn alice() -> Delivery {
    Delivery::new(alice_chat(), DeliveryConfig::default(), at(0))
}

fn bob() -> Delivery {
    Delivery::new(bob_chat(), DeliveryConfig::default(), at(0))
}

fn text(body: &str) -> Map<String, Value> {
    let Value::Object(content) = json!({ "msgtype": "m.text", "body": body }) else {
        unreachable!()
    };
    content
}

fn send(delivery: &mut Delivery, body: &str, now: impl Into<Moment>, rng: &SeededRng) -> (MessageId, Step) {
    delivery.send(text(body), None, now, rng).expect("valid content")
}

/// An event of the room with `content`, which `device` encrypted.
fn room_event(content: Value, event_id: &str, device: &str) -> RoomEvent {
    RoomEvent {
        room_id: RoomId::new("!dm:example.org"),
        event_id: EventId::new(event_id),
        sender: UserId::new("@peer:example.org"),
        event_type: MSG.to_owned(),
        state_key: None,
        origin_server_ts: at(0),
        content,
        encryption: EventEncryption::Decrypted {
            sender_device: Some(DeviceId::new(device)),
            sender_master_key: None,
            room_key: RoomKeyId::new("session"),
        },
        replaces: None,
        sent_as: None,
    }
}

/// The message in `content` as it comes from the room, where `device` sent
/// it.
fn from_room(content: Value, event_id: &str, device: &str) -> IncomingMsg {
    IncomingMsg::from_room_event(&room_event(content, event_id, device)).expect("a valid message")
}

fn frames(step: &Step) -> Vec<Body> {
    step.actions
        .iter()
        .filter_map(|action| match action {
            Action::Frame(body) => Some(body.clone()),
            _ => None,
        })
        .collect()
}

fn msgs(step: &Step) -> Vec<Msg> {
    frames(step)
        .into_iter()
        .filter_map(|body| match body {
            Body::Msg(msg) => Some(msg),
            _ => None,
        })
        .collect()
}

fn acks(step: &Step) -> Vec<Ack> {
    frames(step)
        .into_iter()
        .filter_map(|body| match body {
            Body::Ack(ack) => Some(ack),
            _ => None,
        })
        .collect()
}

fn posts(step: &Step) -> Vec<(MessageId, u64, Value)> {
    step.actions
        .iter()
        .filter_map(|action| match action {
            Action::Post(post) => Some((post.id.clone(), post.attempt, post.content.clone())),
            _ => None,
        })
        .collect()
}

fn hellos(step: &Step) -> Vec<Summary> {
    step.actions
        .iter()
        .filter_map(|action| match action {
            Action::Hello(summary) => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

fn to_device_acks(step: &Step) -> Vec<Value> {
    step.actions
        .iter()
        .filter_map(|action| match action {
            Action::SendAck(content) => Some(content.clone()),
            _ => None,
        })
        .collect()
}

fn inserted(step: &Step) -> Vec<MessageRecord> {
    step.mutations
        .iter()
        .filter_map(|mutation| match mutation {
            Mutation::InsertMessage(record) => Some(record.clone()),
            _ => None,
        })
        .collect()
}

/// The value the step leaves in record `key` of the module, if it sets it.
fn record(step: &Step, key: &str) -> Option<Option<Vec<u8>>> {
    step.mutations.iter().rev().find_map(|mutation| match mutation {
        Mutation::SetRecord { module, key: k, value } if module == RECORD_MODULE && k == key => Some(value.clone()),
        _ => None,
    })
}

/// A status of a message with no copy on the server that this phone knows.
fn status_with(state: OutgoingState, on: &[Path]) -> OutgoingStatus {
    OutgoingStatus {
        state,
        paths: paths(on),
        events: Vec::new(),
    }
}

fn status_in(step: &Step, conversation: &ConversationId, id: &MessageId) -> Option<OutgoingStatus> {
    let bytes = record(step, &Delivery::outgoing_key(conversation, id))??;
    Some(serde_json::from_slice(&bytes).expect("a status"))
}

fn status(delivery: &Delivery, id: &MessageId) -> Option<OutgoingStatus> {
    let mut unconfirmed = delivery.unconfirmed();
    unconfirmed.find_map(|message| (message.id == *id).then_some(message.status))
}

fn state_bytes(step: &Step, conversation: &ConversationId) -> Vec<u8> {
    record(step, &Delivery::record_key(conversation))
        .expect("every step saves the state")
        .expect("a value")
}

fn paths(list: &[Path]) -> BTreeSet<Path> {
    list.iter().copied().collect()
}

/// The ack that receiving `seqs` of `epoch` produces.
fn ack_for(epoch: u64, seqs: &[u64]) -> Ack {
    let mut set = SeqSet::default();
    for &seq in seqs {
        set.insert(seq);
    }
    set.to_ack(epoch)
}

/// The server took the post `attempt`, as an event of the same number.
fn took(delivery: &mut Delivery, attempt: u64, now: Timestamp) -> Step {
    delivery.server_sent(attempt, &copy(attempt), now)
}

fn copy(attempt: u64) -> EventId {
    EventId::new(format!("$copy{attempt}"))
}

/// The device of the phone at the other end of `to`'s chat.
fn peer_device(to: &Delivery) -> DeviceId {
    if to.chat().me.as_str().starts_with("@alice") {
        DeviceId::new("BOBPHONE")
    } else {
        DeviceId::new("ALICEPHONE")
    }
}

/// Hands every frame of `step` to `to`, as if it crossed the open channel.
fn cross(step: &Step, to: &mut Delivery, path: Path, now: impl Into<Moment>) -> Vec<Step> {
    let now = now.into();
    step.actions
        .iter()
        .filter_map(|action| match action {
            Action::Hello(summary) => Some(to.on_summary(summary, now.phone)),
            Action::Frame(Body::Msg(msg)) => Some(to.on_msg(
                IncomingMsg::from_frame(msg, &peer_device(to)).expect("a valid Msg"),
                path,
                now,
            )),
            Action::Frame(Body::Ack(ack)) => Some(to.on_ack(ack, path, now.phone)),
            _ => None,
        })
        .collect()
}

#[test]
fn messages_wait_without_a_path() {
    let rng = SeededRng::new(1);
    let mut alice = alice();
    let (id, step) = send(&mut alice, "hello", at(10), &rng);
    assert!(step.actions.is_empty(), "no channel and no server");
    let [stored] = inserted(&step).try_into().expect("one message stored");
    assert_eq!(stored.id, id);
    assert_eq!(stored.sender, UserId::new("@alice:example.org"));
    assert_eq!(stored.timestamp, at(10), "positioned by its clock");
    assert_eq!(stored.content["body"], json!("hello"));
    let fields = json!({ "v": 1, "id": id, "clock": T0 + 10 });
    assert_eq!(stored.content[DM_KEY], fields, "it has no number yet");
    let pending = status_with(OutgoingState::Pending, &[]);
    assert_eq!(status_in(&step, &alice.chat().conversation, &id), Some(pending.clone()));
    assert_eq!(status(&alice, &id), Some(pending));
    assert!(
        matches!(step.mutations.last(), Some(Mutation::SetRecord { key, .. }) if *key == Delivery::record_key(&alice.chat().conversation))
    );
}

#[test]
fn messages_go_on_the_open_channel_after_the_summary() {
    let rng = SeededRng::new(2);
    let mut alice = alice();
    let (waiting, _) = send(&mut alice, "first", at(5), &rng);
    let step = alice.channel_opened(Path::Direct);
    assert_eq!(
        hellos(&step),
        [Summary {
            epoch: T0 as u64,
            sent_max_seq: 0,
            received: None,
        }]
    );
    assert!(
        matches!(step.actions.first(), Some(Action::Hello(_))),
        "the summary goes first, before anything is sent"
    );
    assert_eq!(msgs(&step).len(), 1, "what waited goes too");
    let (id, step) = send(&mut alice, "second", at(10), &rng);
    let [msg] = msgs(&step).try_into().expect("one frame");
    assert_eq!(msg.message_id, id.to_string());
    assert_eq!((msg.epoch, msg.seq, msg.clock), (T0 as u64, 2, (T0 + 10) as u64));
    assert_eq!(msg.kind, MsgKind::Text as i32);
    assert!(msg.reply_to.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&msg.body).unwrap(),
        json!({ "msgtype": "m.text", "body": "second" })
    );
    for id in [waiting, id] {
        let sent = status(&alice, &id).unwrap();
        assert_eq!(sent.state, OutgoingState::Sent);
        assert_eq!(sent.paths, paths(&[Path::Direct]));
    }
}

#[test]
fn clocks_increase_even_when_the_time_does_not() {
    let rng = SeededRng::new(3);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let clocks: Vec<u64> = (0..3)
        .map(|_| msgs(&send(&mut alice, "x", at(10), &rng).1)[0].clock)
        .collect();
    assert_eq!(clocks, [(T0 + 10) as u64, (T0 + 11) as u64, (T0 + 12) as u64]);
    let (_, step) = send(&mut alice, "earlier", at(0), &rng);
    assert_eq!(
        msgs(&step)[0].clock,
        (T0 + 13) as u64,
        "a clock set back does not reorder"
    );
}

#[test]
fn messages_go_through_the_server_when_allowed() {
    let rng = SeededRng::new(4);
    let mut alice = alice();
    assert!(alice.set_server_use(ServerUse::Everything).actions.is_empty());
    let (id, step) = send(&mut alice, "hi", at(10), &rng);
    let [(posted, attempt, content)] = posts(&step).try_into().expect("one post");
    assert_eq!(posted, id);
    assert_eq!(content["body"], json!("hi"));
    assert_eq!(
        content[DM_KEY],
        json!({ "v": 1, "id": id, "seq": 1, "epoch": T0, "clock": T0 + 10 })
    );
    let pending = |on: &[Path]| Some(status_with(OutgoingState::Pending, on));
    assert_eq!(status(&alice, &id), pending(&[]), "it did not leave the phone yet");
    assert!(!alice.has_begun(attempt));
    let conversation = alice.chat().conversation.clone();
    let step = alice.post_begins(attempt);
    assert!(alice.has_begun(attempt) && step.actions.is_empty());
    assert_eq!(
        status_in(&step, &conversation, &id),
        pending(&[Path::Server]),
        "the server may have it from now on"
    );
    assert_eq!(took(&mut alice, attempt + 1, at(20)), Step::default(), "another post");
    let step = took(&mut alice, attempt, at(20));
    let sent = status_in(&step, &conversation, &id).unwrap();
    assert_eq!(sent.state, OutgoingState::Sent);
    assert_eq!(sent.events, [copy(attempt)]);
    assert!(
        alice.retry().actions.is_empty(),
        "what is on the server is not sent again"
    );
    assert!(
        alice.channel_opened(Path::Direct).actions.len() == 1,
        "only the summary: the copy is on its way"
    );
}

/// Before the key of a message leaves the phone.
#[test]
fn a_copy_on_the_server_is_the_message_that_the_phone_has() {
    const ID: &str = "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e";
    const OTHER: &str = "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0f";
    let fields = json!({ "v": 1, "id": ID, "seq": 1, "epoch": T0, "clock": T0, "reply_to": OTHER });
    // This phone took out what the sender may not write.
    let content = json!({ "msgtype": "m.text", "body": "one", "org.usir.recalled": "operator", DM_KEY: fields });
    let event = RoomEvent {
        sender: alice_chat().me,
        ..room_event(content, "$one", "ALICEPHONE")
    };
    let came = bob().on_msg(IncomingMsg::from_room_event(&event).unwrap(), Path::Server, at(5));
    let [message] = inserted(&came).try_into().expect("one message");
    assert!(is_copy(&event, &message));

    let changed = |change: fn(&mut RoomEvent)| {
        let mut event = event.clone();
        change(&mut event);
        event
    };
    let numbered_anew = changed(|event| event.content[DM_KEY]["seq"] = json!(2));
    assert!(is_copy(&numbered_anew, &message), "the number is not kept");
    let elsewhere = changed(|event| event.content["file"] = json!({ "url": "mxc://hs/one" }));
    assert!(is_copy(&elsewhere, &message), "each copy has its own files");
    let others = [
        changed(|event| event.content["body"] = json!("two")),
        changed(|event| event.content["format"] = json!("org.matrix.custom.html")),
        changed(|event| event.content[DM_KEY]["id"] = json!(OTHER)),
        changed(|event| event.content[DM_KEY]["clock"] = json!(T0 + 1)),
        changed(|event| drop(event.content[DM_KEY].as_object_mut().unwrap().remove("reply_to"))),
        changed(|event| event.sender = bob_chat().me),
        changed(|event| event.encryption = EventEncryption::Plain),
        changed(|event| event.content = json!({})),
    ];
    for other in others {
        assert!(!is_copy(&other, &message), "{other:?}");
    }

    let mut restored = message.clone();
    assert!(restored.mark_from_old_backup());
    assert!(is_copy(&event, &restored), "nobody vouched for it before");
    let mut recalled = message;
    recalled.recall(RecalledBy::Sender);
    assert!(!is_copy(&event, &recalled), "nothing of it is left here");
}

#[test]
fn receipts_confirm_what_they_cover() {
    let rng = SeededRng::new(5);
    let mut alice = alice();
    alice.channel_opened(Path::Relayed);
    let ids: Vec<MessageId> = (0..3)
        .map(|n| send(&mut alice, &format!("m{n}"), at(n), &rng).0)
        .collect();
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 3]), Path::Relayed, at(10));
    let conversation = alice.chat().conversation.clone();
    for (index, id) in ids.iter().enumerate() {
        let expected = (index != 1).then(|| status_with(OutgoingState::Delivered, &[Path::Relayed]));
        assert_eq!(status_in(&step, &conversation, id), expected, "message {index}");
    }
    let left: Vec<_> = alice.unconfirmed().map(|message| message.id).collect();
    assert_eq!(left, [ids[1].clone()]);
    assert!(msgs(&step).is_empty(), "nothing is sent again while the channel is up");
}

#[test]
fn receipts_for_an_older_epoch_or_malformed_ones_change_nothing() {
    let rng = SeededRng::new(6);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let (id, _) = send(&mut alice, "x", at(1), &rng);
    let _ = alice.on_ack(&ack_for(T0 as u64 - 1, &[1]), Path::Direct, at(2));
    let broken = Ack {
        epoch: T0 as u64,
        acked_seq: 1,
        gaps: vec![Gap { first: 1, last: 1 }],
        max_seq: 1,
    };
    let _ = alice.on_ack(&broken, Path::Direct, at(2));
    assert!(status(&alice, &id).is_some(), "still unconfirmed");
    assert_eq!(alice.epoch(), T0 as u64);
}

#[test]
fn two_phones_talk_over_a_channel() {
    let rng = SeededRng::new(7);
    let (mut alice, mut bob) = (alice(), bob());
    let a_open = alice.channel_opened(Path::Direct);
    let b_open = bob.channel_opened(Path::Direct);
    cross(&a_open, &mut bob, Path::Direct, at(1));
    cross(&b_open, &mut alice, Path::Direct, at(1));
    let (id, step) = send(&mut alice, "ping", at(2), &rng);
    let [received] = cross(&step, &mut bob, Path::Direct, at(3))
        .try_into()
        .expect("one frame");
    let [stored] = inserted(&received).try_into().expect("stored");
    assert_eq!(stored.id, id);
    assert_eq!(stored.sender, UserId::new("@alice:example.org"));
    assert_eq!(stored.timestamp, at(2), "the sender's clock");
    let [sent] = inserted(&step).try_into().expect("the sender has the same");
    assert_eq!(stored.content, sent.content);
    assert_eq!(
        record(
            &received,
            &Delivery::incoming_key(&bob.chat().conversation, &id, Path::Direct)
        ),
        Some(Some(Vec::new()))
    );
    assert_eq!(bob.peer_epoch(), Some(T0 as u64));
    assert_eq!(acks(&received), [ack_for(T0 as u64, &[1])]);
    let confirmed = cross(&received, &mut alice, Path::Direct, at(4));
    assert_eq!(
        status_in(&confirmed[0], &alice.chat().conversation, &id).unwrap().state,
        OutgoingState::Delivered
    );
    assert!(alice.unconfirmed().next().is_none());
    let (reply, step) = send(&mut bob, "pong", at(1), &rng);
    let [msg] = msgs(&step).try_into().unwrap();
    assert!(msg.clock > (T0 + 2) as u64, "a reply is ordered after what it answers");
    cross(&step, &mut alice, Path::Direct, at(5));
    assert_ne!(reply, id);
}

/// That a message was taken back, or that nobody vouches for it, only this
/// phone writes into its archive.
#[test]
fn the_peer_cannot_mark_a_message_in_this_archive() {
    let rng = SeededRng::new(28);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    let mut content = text("I wrote this");
    content.insert("org.usir.recalled".to_owned(), json!("operator"));
    content.insert("org.usir.unproven".to_owned(), json!("old_backup"));
    let (id, step) = alice.send(content, None, at(1), &rng).expect("it goes out");
    let (_, _, content) = posts(&step).remove(0);
    let step = bob.on_msg(from_room(content, "$e1", "ALICEPHONE"), Path::Server, at(2));
    let [stored] = inserted(&step).try_into().expect("stored");
    let fields = json!({ "v": 1, "id": id, "clock": T0 + 1 });
    assert_eq!(
        stored.content,
        json!({ "msgtype": "m.text", "body": "I wrote this", "org.usir.dm": fields })
    );
}

#[test]
fn every_copy_is_confirmed_and_stored_once_per_path() {
    let rng = SeededRng::new(8);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    bob.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "twice", at(1), &rng);
    let (_, _, content) = posts(&step).remove(0);
    let from_server = from_room(content, "$e1", "ALICEPHONE");
    let step = bob.on_msg(from_server.clone(), Path::Server, at(2));
    assert_eq!(inserted(&step)[0].event_id, Some(EventId::new("$e1")));
    let [ack] = to_device_acks(&step)
        .try_into()
        .expect("a to-device receipt without a channel");
    assert_eq!(
        ack_from_content(&bob.chat().room_id, &ack).unwrap(),
        ack_for(T0 as u64, &[1])
    );
    // The same message again, as if a channel delivered it too: the archive
    // keeps the first copy (InsertMessage), the path is recorded, the copy is
    // confirmed.
    bob.channel_opened(Path::Direct);
    let mut copy = from_server;
    copy.event_id = None;
    let step = bob.on_msg(copy, Path::Direct, at(3));
    assert_eq!(inserted(&step).len(), 1, "InsertMessage keeps the first");
    assert!(
        record(
            &step,
            &Delivery::incoming_key(&bob.chat().conversation, &id, Path::Direct)
        )
        .is_some()
    );
    assert_eq!(acks(&step), [ack_for(T0 as u64, &[1])]);
}

#[test]
fn receipts_wait_for_a_channel_when_the_server_is_off_limits() {
    let rng = SeededRng::new(9);
    let (mut alice, mut bob) = (alice(), bob());
    alice.channel_opened(Path::Direct);
    let (_, step) = send(&mut alice, "x", at(1), &rng);
    // Bob's channel closed just before the frame was handled.
    let msg = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("ALICEPHONE")).unwrap();
    let step = bob.on_msg(msg, Path::Direct, at(2));
    assert!(step.actions.is_empty(), "no channel, and the server may not be used");
    let step = bob.channel_opened(Path::Direct);
    assert_eq!(
        hellos(&step)[0].received,
        Some(ack_for(T0 as u64, &[1])),
        "the summary carries the receipt"
    );
    let steps = cross(&step, &mut alice, Path::Direct, at(3));
    assert!(alice.unconfirmed().next().is_none(), "confirmed by the summary");
    assert_eq!(steps.len(), 1);
}

#[test]
fn clocks_merge_unless_far_ahead() {
    let rng = SeededRng::new(10);
    let (mut alice, mut bob) = (alice(), bob());
    alice.channel_opened(Path::Direct);
    bob.channel_opened(Path::Direct);
    // Alice's phone is an hour ahead.
    let (_, step) = send(&mut alice, "from the future", at(60 * 60 * 1000), &rng);
    let [stored] = cross(&step, &mut bob, Path::Direct, at(1)).try_into().unwrap();
    assert_eq!(inserted(&stored)[0].timestamp, at(1), "ordered by its arrival instead");
    let (_, step) = send(&mut bob, "reply", at(2), &rng);
    assert_eq!(
        msgs(&step)[0].clock,
        (T0 + 2) as u64,
        "the clock far ahead is not merged"
    );
    // Four minutes ahead is within the limit.
    let (_, step) = send(&mut alice, "close", at(60 * 60 * 1000 + 1), &rng);
    let mut msg = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("ALICEPHONE")).unwrap();
    msg.clock = (T0 + 4 * 60 * 1000) as u64;
    let stored = bob.on_msg(msg, Path::Direct, at(3));
    assert_eq!(inserted(&stored)[0].timestamp, at(4 * 60 * 1000));
    let (_, step) = send(&mut bob, "after", at(4), &rng);
    assert_eq!(msgs(&step)[0].clock, (T0 + 4 * 60 * 1000 + 1) as u64, "merged");
    // One that is too far ahead comes behind both.
    let (_, step) = send(&mut alice, "still ahead", at(60 * 60 * 1000 + 2), &rng);
    let [stored] = cross(&step, &mut bob, Path::Direct, at(5)).try_into().unwrap();
    assert_eq!(inserted(&stored)[0].timestamp, at(4 * 60 * 1000 + 2));
}

const HOUR: i64 = 60 * 60 * 1000;

/// What a phone knows of the time whose clock is ahead by `ahead`
/// milliseconds, `at(ms)`.
fn ahead_by(ahead: i64, ms: i64) -> Moment {
    Moment {
        phone: at(ms + ahead),
        server: Some(at(ms)),
    }
}

#[test]
fn a_phone_that_is_ahead_takes_the_time_of_its_server() {
    let config = DeliveryConfig::default();
    let lead = 60 * 1000;
    assert_eq!(config.time(ahead_by(lead, 0)), at(lead), "clocks never agree exactly");
    assert_eq!(config.time(ahead_by(lead + 1, 0)), at(0));
    // The server can be the one whose clock is wrong. An early message does
    // little harm, a late one does.
    assert_eq!(config.time(ahead_by(-HOUR, 0)), at(-HOUR));
    assert_eq!(config.time(at(HOUR).into()), at(HOUR), "it knows no other");
}

#[test]
fn the_order_is_the_same_whatever_the_clocks_say() {
    let rng = SeededRng::new(11);
    for (hers, his) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)] {
        let (mut alice, mut bob) = (alice(), bob());
        alice.channel_opened(Path::Direct);
        bob.channel_opened(Path::Direct);
        let (mut at_hers, mut at_his) = (Vec::new(), Vec::new());
        for ms in 0..8 {
            let (hers, his) = (ahead_by(hers * HOUR, ms), ahead_by(his * HOUR, ms));
            // Each writes twice in a row.
            let (writer, reader, wrote, read) = match ms / 2 % 2 {
                0 => ((&mut alice, hers), (&mut bob, his), &mut at_hers, &mut at_his),
                _ => ((&mut bob, his), (&mut alice, hers), &mut at_his, &mut at_hers),
            };
            let (_, step) = send(writer.0, "text", writer.1, &rng);
            wrote.extend(inserted(&step));
            for step in cross(&step, reader.0, Path::Direct, reader.1) {
                read.extend(inserted(&step));
            }
        }
        let places = |messages: &[MessageRecord]| -> Vec<_> {
            let place = |message: &MessageRecord| (message.timestamp, message.id.clone());
            messages.iter().map(place).collect()
        };
        assert_eq!(places(&at_hers), places(&at_his), "{hers} {his}");
        assert!(places(&at_hers).is_sorted(), "{hers} {his}");
        assert_eq!(at_hers.len(), 8);
    }
}

#[test]
fn a_clock_that_is_ahead_of_both_does_not_count() {
    let rng = SeededRng::new(12);
    let (mut alice, mut bob) = (alice(), bob());
    alice.channel_opened(Path::Direct);
    bob.channel_opened(Path::Direct);
    let mut place = |sent: i64, now: Moment| {
        let (_, step) = send(&mut alice, "from the future", at(sent), &rng);
        let [stored] = cross(&step, &mut bob, Path::Direct, now).try_into().unwrap();
        inserted(&stored)[0].timestamp
    };
    let lead = 5 * 60 * 1000;
    // Bob's phone is an hour behind, then an hour ahead.
    assert_eq!(place(lead, ahead_by(-HOUR, 0)), at(lead));
    assert_eq!(place(HOUR + lead + 2, ahead_by(HOUR, 2)), at(HOUR + lead + 2));
    // The time at which it comes takes its place: that of the server when
    // the phone is ahead.
    let (mut alice, mut bob) = (self::alice(), self::bob());
    alice.channel_opened(Path::Direct);
    bob.channel_opened(Path::Direct);
    let mut place = |sent: i64, now: Moment| {
        let (_, step) = send(&mut alice, "from the future", at(sent), &rng);
        let [stored] = cross(&step, &mut bob, Path::Direct, now).try_into().unwrap();
        inserted(&stored)[0].timestamp
    };
    assert_eq!(place(lead + 1, ahead_by(-HOUR, 0)), at(-HOUR));
    assert_eq!(place(HOUR + lead + 3, ahead_by(HOUR, 2)), at(2));
}

fn note(clock: Timestamp, rng: &SeededRng) -> Note {
    Note {
        id: MessageId::generate(clock, rng),
        clock,
        text: "Hello".to_owned(),
    }
}

#[test]
fn the_note_is_the_first_message_on_both_phones() {
    let rng = SeededRng::new(70);
    let note = note(at(1), &rng);
    let conversation = alice_chat().conversation;
    let (mut alice, mut bob) = (alice(), bob());
    let sent = alice.begin(&note, true, at(1));
    let came = bob.begin(&note, false, at(5));
    assert_eq!(inserted(&came), inserted(&sent));
    let [record] = inserted(&sent).try_into().unwrap();
    assert_eq!((&record.id, record.timestamp), (&note.id, at(1)));
    assert_eq!(
        (&record.sender, &record.content["body"]),
        (&alice_chat().me, &json!("Hello"))
    );
    assert_eq!(record.content[DM_KEY]["id"], json!(note.id.as_str()));

    // The peer has it: nothing goes out, and nothing waits for a receipt.
    let delivered = status_with(OutgoingState::Delivered, &[Path::Server]);
    assert_eq!(status_in(&sent, &conversation, &note.id), Some(delivered));
    let came_on = Delivery::incoming_key(&conversation, &note.id, Path::Server);
    assert_eq!(self::record(&came, &came_on), Some(Some(Vec::new())));
    for (phone, step) in [(&alice, &sent), (&bob, &came)] {
        assert!(step.actions.is_empty());
        assert_eq!(phone.unconfirmed().count(), 0);
    }
    // What either side writes comes after it, whatever its clock says.
    for (phone, me) in [(&mut alice, &alice_chat().me), (&mut bob, &bob_chat().me)] {
        let (_, step) = send(phone, "x", at(0), &rng);
        let [next] = inserted(&step).try_into().unwrap();
        assert_eq!((&next.sender, next.timestamp), (me, at(2)));
    }
}

#[test]
fn nothing_comes_before_the_note() {
    let rng = SeededRng::new(71);
    let (mut alice, mut bob) = (alice(), bob());
    alice.channel_opened(Path::Direct);
    let (_, step) = send(&mut alice, "earlier", at(1), &rng);
    let earlier = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("ALICEPHONE")).unwrap();
    bob.begin(&note(at(100), &rng), false, at(100));
    let stored = bob.on_msg(earlier, Path::Direct, at(200));
    assert_eq!(inserted(&stored)[0].timestamp, at(101));

    // A note from the future is where it came, and the answer behind it.
    let mut bob = self::bob();
    let step = bob.begin(&note(at(60 * 60 * 1000), &rng), false, at(7));
    assert_eq!(inserted(&step)[0].timestamp, at(7));
    let (_, step) = send(&mut bob, "answer", at(7), &rng);
    assert_eq!(inserted(&step)[0].timestamp, at(8));
}

#[test]
fn the_start_makes_way_for_the_messages_behind_it() {
    let rng = SeededRng::new(72);
    let (mut alice, mut bob) = (alice(), bob());
    alice.channel_opened(Path::Direct);
    let start_in = |step: &Step| {
        let time = |mutation: &Mutation| match mutation {
            Mutation::PutMessage(record) if record.note() == Some(TimelineNote::ChatStarted) => Some(record.timestamp),
            _ => None,
        };
        step.mutations.iter().find_map(time)
    };
    assert_eq!(start_in(&bob.note_started(&bob_chat().me, at(5))), Some(at(5)));
    // A line comes behind a message of the same time.
    for (sent, moves_to) in [(at(6), None), (at(5), Some(at(4))), (at(3), Some(at(2))), (at(3), None)] {
        let (_, step) = send(&mut alice, "Hello", at(0), &rng);
        let mut frame = msgs(&step).remove(0);
        frame.clock = millis(sent);
        let hello = IncomingMsg::from_frame(&frame, &DeviceId::new("ALICEPHONE")).unwrap();
        let stored = bob.on_msg(hello, Path::Direct, at(7));
        assert_eq!(inserted(&stored)[0].timestamp, sent);
        assert_eq!(start_in(&stored), moves_to);
    }
}

#[test]
fn a_record_says_which_message_it_is_about() {
    let (chat, id) = (ConversationId::new("dm/!room/1:example.org"), MessageId::new("m"));
    let it = Some((chat.clone(), id.clone()));
    assert_eq!(Delivery::message_of(&Delivery::outgoing_key(&chat, &id)), it);
    for path in [Path::Direct, Path::Relayed, Path::Server] {
        assert_eq!(Delivery::message_of(&Delivery::incoming_key(&chat, &id, path)), it);
        assert_eq!(Path::named(path.as_str()), Some(path));
    }
    for other in ["", "out/m", "in/m/direct", "delivery/dm/!room", "block/@a:example.org"] {
        assert_eq!(Delivery::message_of(other), None, "{other}");
    }
    assert_eq!(Path::named("pigeon"), None);
}

#[test]
fn a_closed_channel_hands_its_messages_to_the_server() {
    let rng = SeededRng::new(11);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let (id, _) = send(&mut alice, "x", at(1), &rng);
    let step = alice.channel_closed();
    assert!(step.actions.is_empty(), "the server may not be used: it waits");
    assert_eq!(status(&alice, &id).unwrap().state, OutgoingState::Pending);
    let step = alice.set_server_use(ServerUse::Everything);
    let [(posted, attempt, content)] = posts(&step).try_into().unwrap();
    assert_eq!(posted, id);
    assert_eq!(content[DM_KEY]["seq"], json!(1), "the same assignment");
    assert_eq!(status(&alice, &id).unwrap().paths, paths(&[Path::Direct]));
    alice.post_begins(attempt);
    assert_eq!(status(&alice, &id).unwrap().paths, paths(&[Path::Direct, Path::Server]));
    assert!(alice.channel_closed().mutations.is_empty(), "no channel to close");
}

#[test]
fn a_new_channel_replaces_the_old_one() {
    let rng = SeededRng::new(12);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let (id, _) = send(&mut alice, "x", at(1), &rng);
    let step = alice.channel_opened(Path::Relayed);
    assert_eq!(msgs(&step).len(), 1, "what was on the old channel goes on the new one");
    assert_eq!(
        status(&alice, &id).unwrap().paths,
        paths(&[Path::Direct, Path::Relayed])
    );
    assert_eq!(alice.channel(), Some(Path::Relayed));
}

#[test]
fn failed_posts_are_tried_again() {
    let rng = SeededRng::new(13);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let [(_, attempt, _)] = posts(&step).try_into().unwrap();
    // Nothing left the phone, then the answer got lost.
    let pending = |on: &[Path]| Some(status_with(OutgoingState::Pending, on));
    for (reached, shown) in [
        (false, pending(&[])),
        (true, pending(&[Path::Server])),
        (false, pending(&[Path::Server])),
    ] {
        alice.post_begins(attempt);
        assert_eq!(status(&alice, &id), pending(&[Path::Server]));
        let step = alice.post_failed(attempt, reached);
        assert!(step.actions.is_empty(), "the caller tries the same post again");
        assert_eq!(status(&alice, &id), shown);
        assert_eq!(alice.posting().expect("the same post").attempt, attempt);
        assert!(!alice.has_begun(attempt));
        assert!(alice.retry().actions.is_empty());
    }
    // A channel comes up while a try is under way. When it fails, the
    // message goes there at once.
    alice.post_begins(attempt);
    let step = alice.channel_opened(Path::Direct);
    assert!(msgs(&step).is_empty(), "the post is under way");
    let step = alice.post_failed(attempt, true);
    assert_eq!(msgs(&step).len(), 1);
    assert_eq!(alice.posting(), None);
    assert_eq!(alice.post_begins(attempt), Step::default(), "it is over");
}

#[test]
fn a_post_that_did_not_begin_takes_a_better_way() {
    let rng = SeededRng::new(45);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let [(_, attempt, _)] = posts(&step).try_into().unwrap();
    let step = alice.channel_opened(Path::Direct);
    let [msg] = msgs(&step).try_into().expect("on the channel");
    assert_eq!((msg.message_id, msg.seq), (id.to_string(), 1));
    assert_eq!(alice.post_begins(attempt), Step::default());
    assert_eq!(
        status(&alice, &id),
        Some(status_with(OutgoingState::Sent, &[Path::Direct])),
        "without a trace of the server"
    );

    // Nor does it begin while the server may not be used, or sending waits
    // for the user.
    alice.channel_closed();
    assert!(alice.posting().is_some());
    alice.set_server_use(ServerUse::Receipts);
    assert_eq!(alice.posting(), None);
    alice.set_server_use(ServerUse::Everything);
    assert!(alice.posting().is_some());
    alice.peer_identity_changed();
    assert_eq!(alice.posting(), None);
}

#[test]
fn the_server_drops_messages_after_its_retention() {
    let rng = SeededRng::new(14);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let _ = took(&mut alice, posts(&step)[0].1, at(2));
    let _ = alice.check_retention(at(3 * DAY));
    assert_eq!(
        status(&alice, &id).unwrap().state,
        OutgoingState::Sent,
        "within the retention"
    );
    let step = alice.check_retention(at(3 * DAY + 3));
    assert_eq!(
        status_in(&step, &alice.chat().conversation, &id).unwrap().state,
        OutgoingState::NotReceived
    );
    assert!(
        alice.retry().actions.is_empty(),
        "sent again only when the peer shows up"
    );
    // A receipt through the server shows the peer.
    let step = alice.on_ack(&ack_for(T0 as u64, &[]), Path::Server, at(3 * DAY + 4));
    let [(posted, attempt, _)] = posts(&step).try_into().unwrap();
    assert_eq!(posted, id);

    // So does a message through the server.
    took(&mut alice, attempt, at(3 * DAY + 5));
    alice.check_retention(at(7 * DAY));
    let mut bob = bob();
    bob.set_server_use(ServerUse::Everything);
    let (_, step) = send(&mut bob, "back", at(7 * DAY), &rng);
    let back = from_room(posts(&step)[0].2.clone(), "$back", "BOBPHONE");
    let step = alice.on_msg(back, Path::Server, at(7 * DAY + 1));
    assert_eq!(posts(&step)[0].0, id);
}

#[test]
fn a_channel_brings_back_what_the_server_dropped() {
    let rng = SeededRng::new(15);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let _ = took(&mut alice, posts(&step)[0].1, at(2));
    let _ = alice.check_retention(at(4 * DAY));
    let step = alice.channel_opened(Path::Direct);
    assert_eq!(msgs(&step)[0].message_id, id.to_string());
    assert_eq!(status(&alice, &id).unwrap().paths, paths(&[Path::Direct, Path::Server]));

    // Dropped while the channel was coming up: the peer's summary shows it
    // online, so it goes on the channel.
    let step = alice.channel_closed();
    took(&mut alice, posts(&step)[0].1, at(4 * DAY));
    let (late, step) = send(&mut alice, "late", at(4 * DAY), &rng);
    took(&mut alice, posts(&step)[0].1, at(4 * DAY));
    alice.channel_opened(Path::Direct);
    alice.check_retention(at(8 * DAY));
    let step = alice.on_summary(&Summary::default(), at(8 * DAY));
    assert!(msgs(&step).iter().any(|msg| msg.message_id == late.to_string()));
}

#[test]
fn a_new_peer_device_starts_an_epoch_and_sends_again() {
    let rng = SeededRng::new(16);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    assert!(
        alice
            .set_peer_device(DeviceId::new("BOBPHONE"), at(0))
            .actions
            .is_empty()
    );
    let (_, step) = send(&mut alice, "one", at(1), &rng);
    let _ = took(&mut alice, posts(&step)[0].1, at(2));
    let (second, step) = send(&mut alice, "two", at(3), &rng);
    let _ = took(&mut alice, posts(&step)[0].1, at(4));
    let _ = alice.on_ack(&ack_for(T0 as u64, &[1]), Path::Server, at(5));
    assert!(
        alice
            .set_peer_device(DeviceId::new("BOBPHONE"), at(6))
            .mutations
            .is_empty(),
        "the same device"
    );
    let step = alice.set_peer_device(DeviceId::new("BOBTABLET"), at(10));
    assert_eq!(
        alice.epoch(),
        (T0 + 10) as u64,
        "the current time is larger than the old epoch plus one"
    );
    let [(posted, _, content)] = posts(&step).try_into().expect("only the unconfirmed one");
    assert_eq!(posted, second);
    assert_eq!(content[DM_KEY]["seq"], json!(1), "numbered again");
    assert_eq!(content[DM_KEY]["epoch"], json!(T0 + 10));
    assert_eq!(content[DM_KEY]["clock"], json!(T0 + 3), "the original clock");
    let _ = alice.on_ack(&ack_for(T0 as u64, &[1, 2]), Path::Server, at(11));
    assert!(
        status(&alice, &second).is_some(),
        "a receipt of the old epoch does not count"
    );
    let _ = alice.on_ack(&ack_for((T0 + 10) as u64, &[1]), Path::Server, at(12));
    assert!(alice.unconfirmed().next().is_none());
}

#[test]
fn a_new_peer_device_closes_the_channel_to_the_old_one() {
    let rng = SeededRng::new(17);
    let mut alice = alice();
    let _ = alice.set_peer_device(DeviceId::new("BOBPHONE"), at(0));
    alice.channel_opened(Path::Direct);
    let (id, _) = send(&mut alice, "x", at(1), &rng);
    let step = alice.set_peer_device(DeviceId::new("BOBTABLET"), at(2));
    assert_eq!(alice.channel(), None);
    assert!(step.actions.is_empty(), "no path to the new device yet");
    assert_eq!(status(&alice, &id).unwrap().state, OutgoingState::Pending);
}

#[test]
fn a_changed_identity_holds_everything_until_confirmed() {
    let rng = SeededRng::new(18);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    bob.set_server_use(ServerUse::Everything);
    let (_, step) = send(&mut bob, "before", at(1), &rng);
    let incoming = from_room(posts(&step)[0].2.clone(), "$b1", "BOBPHONE");
    let _ = alice.peer_identity_changed();
    assert!(alice.is_held());
    let (id, step) = send(&mut alice, "held", at(2), &rng);
    assert!(step.actions.is_empty());
    let step = alice.on_msg(incoming, Path::Server, at(3));
    assert_eq!(inserted(&step).len(), 1, "kept");
    assert!(step.actions.is_empty(), "not even a receipt");
    let step = alice.peer_identity_confirmed(at(4));
    assert!(!alice.is_held());
    assert_eq!(alice.epoch(), (T0 + 4) as u64);
    assert_eq!(posts(&step)[0].0, id);
    assert_eq!(to_device_acks(&step).len(), 1, "the receipt goes too");
    assert!(alice.peer_identity_confirmed(at(5)).actions.is_empty(), "only once");
}

#[test]
fn a_changed_identity_ends_the_channel() {
    let rng = SeededRng::new(32);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    alice.channel_opened(Path::Direct);
    alice.on_summary(&Summary::default(), at(1));
    let (id, _) = send(&mut alice, "x", at(2), &rng);
    bob.channel_opened(Path::Direct);
    let (_, step) = send(&mut bob, "y", at(3), &rng);
    let late = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("BOBPHONE")).unwrap();
    let step = alice.peer_identity_changed();
    assert!(step.actions.is_empty());
    assert_eq!(alice.channel(), None);
    assert_eq!(
        status_in(&step, &alice.chat().conversation, &id).unwrap().state,
        OutgoingState::Pending,
        "it waits again"
    );
    // The caller learns of it later: what still comes on the channel is
    // kept, and gets no answer there.
    let step = alice.on_msg(late, Path::Direct, at(4));
    assert_eq!(inserted(&step).len(), 1);
    assert!(step.actions.is_empty());
    assert!(alice.on_summary(&Summary::default(), at(5)).actions.is_empty());
    assert!(alice.channel_closed().actions.is_empty());
    // Nor does a channel count that comes up before the user confirms.
    assert!(
        alice.channel_opened(Path::Relayed).actions.is_empty(),
        "not even a summary"
    );
    assert_eq!(alice.channel(), None);
    let step = alice.peer_identity_confirmed(at(6));
    assert!(frames(&step).is_empty());
    assert_eq!(posts(&step)[0].0, id);
    assert_eq!(to_device_acks(&step).len(), 1);
    // The next one does.
    alice.post_begins(posts(&step)[0].1);
    assert_eq!(alice.channel_opened(Path::Relayed).actions.len(), 1);
    assert_eq!(alice.channel(), Some(Path::Relayed));
}

#[test]
fn what_the_server_dropped_waits_for_the_peer_under_its_confirmed_identity() {
    let rng = SeededRng::new(33);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    took(&mut alice, posts(&step)[0].1, at(2));
    alice.check_retention(at(4 * DAY));
    // No sign of the peer counts before the user confirms its new identity.
    alice.peer_identity_changed();
    let epoch = alice.epoch();
    for step in [
        alice.channel_opened(Path::Direct),
        alice.on_summary(&Summary::default(), at(4 * DAY + 1)),
        alice.on_ack(&ack_for(epoch, &[]), Path::Server, at(4 * DAY + 1)),
        alice.peer_online(),
    ] {
        assert!(step.actions.is_empty());
    }
    assert!(posts(&alice.peer_identity_confirmed(at(4 * DAY + 2))).is_empty());
    assert_eq!(status(&alice, &id).unwrap().state, OutgoingState::NotReceived);
    // It goes once the peer shows up after that.
    let mut online = alice.clone();
    let [(posted, _, _)] = posts(&online.peer_online()).try_into().expect("through the server");
    assert_eq!(posted, id);
    let step = alice.channel_opened(Path::Direct);
    let [msg] = msgs(&step).try_into().expect("on the channel");
    assert_eq!(msg.message_id, id.to_string());
    assert_eq!((msg.epoch, msg.seq), ((T0 + 4 * DAY + 2) as u64, 1), "in the new epoch");
    assert!(posts(&step).is_empty());
}

#[test]
fn a_new_device_under_the_new_identity_gets_what_waited() {
    let rng = SeededRng::new(39);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    alice.set_peer_device(DeviceId::new("BOBPHONE"), at(0));
    let (dropped, step) = send(&mut alice, "dropped", at(1), &rng);
    took(&mut alice, posts(&step)[0].1, at(2));
    alice.check_retention(at(4 * DAY));
    alice.peer_identity_changed();
    let (held, step) = send(&mut alice, "held", at(4 * DAY + 1), &rng);
    assert!(step.actions.is_empty());
    let step = alice.set_peer_device(DeviceId::new("BOBNEW"), at(4 * DAY + 2));
    assert!(step.actions.is_empty(), "still held");
    let step = alice.peer_identity_confirmed(at(4 * DAY + 3));
    let [(posted, _, _)] = posts(&step).try_into().expect("only what waited");
    assert_eq!(posted, held);
    assert_eq!(status(&alice, &dropped).unwrap().state, OutgoingState::NotReceived);
}

#[test]
fn a_restore_on_another_device_starts_an_epoch() {
    let rng = SeededRng::new(19);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let saved = state_bytes(&step, &alice.chat().conversation);

    // A restart on the same phone: the message on the channel waits again.
    let (restarted, step) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved, at(2)).unwrap();
    assert_eq!(restarted.epoch(), T0 as u64);
    assert_eq!(restarted.channel(), None);
    assert_eq!(
        status_in(&step, &alice.chat().conversation, &id).unwrap().state,
        OutgoingState::Pending
    );

    // The backup restored on a new phone.
    let mut new_phone = alice_chat();
    new_phone.device = DeviceId::new("ALICENEWPHONE");
    let (mut restored, step) = Delivery::load(new_phone, DeliveryConfig::default(), &saved, at(5)).unwrap();
    assert_eq!(restored.epoch(), (T0 + 5) as u64);
    let saved_again = state_bytes(&step, &alice.chat().conversation);
    let step = restored.channel_opened(Path::Direct);
    let [msg] = msgs(&step).try_into().unwrap();
    assert_eq!(
        (msg.message_id.as_str(), msg.epoch, msg.seq),
        (id.as_str(), (T0 + 5) as u64, 1)
    );
    let mut again = alice_chat();
    again.device = DeviceId::new("ALICENEWPHONE");
    let (reloaded, _) = Delivery::load(again, DeliveryConfig::default(), &saved_again, at(6)).unwrap();
    assert_eq!(
        reloaded.epoch(),
        (T0 + 5) as u64,
        "the new phone's own restart keeps its epoch"
    );

    assert!(Delivery::load(alice_chat(), DeliveryConfig::default(), b"{", at(0)).is_err());
}

/// What Alice's phone has saved after `step`.
fn saved(step: &Step) -> Saved {
    Saved::from_bytes(&state_bytes(step, &alice_chat().conversation)).expect("a state")
}

/// Alice's phone once it has loaded `saved`.
fn loaded(saved: &Saved, now: Timestamp) -> Delivery {
    let (alice, _) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved.to_bytes(), now).unwrap();
    alice
}

/// Alice's phone, which had `ours` of the chat, after it took in the backup
/// `theirs`, and the statuses that it wrote.
fn imported(
    ours: Option<&Saved>,
    theirs: &Saved,
    from: ImportSource,
    now: Timestamp,
) -> (Delivery, BTreeMap<MessageId, OutgoingStatus>) {
    let (merged, statuses) = Saved::merge(ours.cloned(), theirs.clone(), &BTreeSet::new(), from, now);
    (loaded(&merged, now), statuses)
}

#[test]
fn a_phone_with_the_state_of_a_backup_counts_anew() {
    let rng = SeededRng::new(90);
    let (_, step) = send(&mut alice(), "x", at(1), &rng);
    let backup = saved(&step);
    let epoch = |ours| imported(ours, &backup, ImportSource::File, at(2)).0.epoch();
    // Also the one that wrote the backup, once it has forgotten the chat.
    assert_eq!(epoch(None), millis(at(2)));
    // Its own state goes on.
    assert_eq!(epoch(Some(&backup)), millis(at(0)));
}

#[test]
fn a_backup_and_the_state_of_this_phone_come_together() {
    let rng = SeededRng::new(91);
    let written = |ms| saved(&send(&mut alice(), "x", at(ms), &rng).1);
    let (early, middle, late) = (written(5), written(6), written(7));
    let both = |ours: &Saved, theirs: &Saved| {
        let nothing = BTreeSet::new();
        Saved::merge(Some(ours.clone()), theirs.clone(), &nothing, ImportSource::File, at(3)).0
    };
    for (ours, backup, written_at, newest) in [
        (None, &middle, 6, 6),
        (Some(&early), &late, 7, 7),
        (Some(&late), &early, 5, 7),
        // Nobody has compared the first one yet, on this phone or on the one
        // that wrote the backup.
        (Some(&both(&early, &middle)), &late, 6, 7),
        (Some(&both(&early, &late)), &middle, 6, 7),
        (Some(&early), &both(&late, &middle), 6, 7),
    ] {
        let (merged, _) = Saved::merge(
            ours.cloned(),
            backup.clone(),
            &BTreeSet::new(),
            ImportSource::File,
            at(3),
        );
        let mut marked = merged.clone();
        marked.compare_later();
        assert_eq!(marked, merged);
        let mut alice = loaded(&merged, at(3));
        assert_eq!(alice.backup_written_at(), Some(at(written_at)));
        // What the user writes next comes after everything.
        let (_, step) = send(&mut alice, "y", at(3), &rng);
        assert_eq!(inserted(&step)[0].timestamp, at(newest + 1));
    }

    // Nothing comes before the note, also when only the backup had it.
    let start = saved(&alice().begin(&note(at(100), &rng), true, at(100)));
    let mut bob = bob();
    bob.channel_opened(Path::Direct);
    let (_, step) = send(&mut bob, "earlier", at(1), &rng);
    let earlier = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("BOBPHONE")).unwrap();
    let (mut alice, _) = imported(Some(&early), &start, ImportSource::File, at(200));
    let stored = alice.on_msg(earlier, Path::Direct, at(200));
    assert_eq!(inserted(&stored)[0].timestamp, at(101));
}

/// Both ends of the messages, as `step` writes them, and whether it takes the
/// last line away.
fn ends_in(step: &Step) -> (Option<Timestamp>, Option<Timestamp>, bool) {
    let line = |note: TimelineNote| {
        let mut lines = step.mutations.iter().filter_map(|mutation| match mutation {
            Mutation::PutMessage(record) if record.note().as_ref() == Some(&note) => Some(record.timestamp),
            _ => None,
        });
        lines.next_back()
    };
    let is_deleted = |mutation: &Mutation| matches!(mutation, Mutation::DeleteMessage { .. });
    (
        line(TimelineNote::ChatStarted),
        line(TimelineNote::PeerLeft),
        step.mutations.iter().any(is_deleted),
    )
}

#[test]
fn the_lines_of_a_backup_fit_what_this_phone_has() {
    let rng = SeededRng::new(89);
    let mut old = alice();
    let _ = old.begin(&note(at(100), &rng), true, at(100));
    let active = saved(&old.note_started(&bob_chat().me, at(150)));
    let over = saved(&old.note_over(TimelineNote::PeerLeft, &bob_chat().me, at(160)));
    // This phone found the chat on the server and has no line.
    let found = saved(&send(&mut alice(), "x", at(120), &rng).1);
    let fit = |ours: &Saved, theirs: &Saved, places: &[Timestamp], is_over| {
        let (mut alice, _) = imported(Some(ours), theirs, ImportSource::File, at(200));
        let step = alice.fit_lines(places, is_over);
        (ends_in(&step), saved(&step))
    };
    // They are where the archive has them, unless a message is in the way.
    assert_eq!(fit(&found, &over, &[], true).0, (None, None, false));
    assert_eq!(fit(&found, &over, &[at(151), at(160)], true).0, (None, None, false));
    let (moved, now) = fit(&found, &over, &[at(120), at(170)], true);
    assert_eq!(moved, (Some(at(119)), Some(at(170)), false));
    // Its own lines stay where they are.
    assert_eq!(fit(&now, &over, &[at(120), at(170)], true).0, (None, None, false));

    // The chat goes on: the end that the backup has is none.
    let (moved, now) = fit(&active, &over, &[at(151), at(170)], false);
    assert_eq!(moved, (None, None, true));
    assert_eq!(fit(&now, &active, &[at(151), at(170)], false).0, (None, None, false));
}

/// The new phone deletes what the old one still had to.
#[test]
fn the_copies_of_what_the_user_took_back_come_with_a_backup() {
    let rng = SeededRng::new(92);
    let mut old = alice();
    old.set_server_use(ServerUse::Everything);
    let (record, step) = sent(&mut old, at(1), &rng);
    let attempt = posts(&step)[0].1;
    let posted = saved(&took(&mut old, attempt, at(2)));
    let recalled = saved(&take_back(&mut old, &record));
    for ours in [None, Some(&recalled), Some(&posted)] {
        let (mut alice, _) = imported(ours, &recalled, ImportSource::File, at(3));
        assert_eq!(alice.owed_redaction(), Some(&copy(attempt)));
        alice.redacted(&copy(attempt));
        assert_eq!(alice.owed_redaction(), None, "once");
    }
    // The same backup once more changes nothing.
    let once_more = recalled.clone();
    let (merged, _) = Saved::merge(
        Some(recalled.clone()),
        once_more,
        &BTreeSet::new(),
        ImportSource::File,
        at(3),
    );
    let (twice, _) = Saved::merge(
        Some(merged.clone()),
        recalled,
        &BTreeSet::new(),
        ImportSource::File,
        at(4),
    );
    assert_eq!(twice, merged);
}

/// The peer gets those anyway, also when a channel came and went since.
#[test]
fn what_the_server_took_lately_does_not_wait_for_the_user() {
    let rng = SeededRng::new(93);
    let mut old = alice();
    old.set_server_use(ServerUse::Everything);
    let record = posted(&mut old, at(1), &rng);
    old.set_server_use(ServerUse::Nothing);
    old.channel_opened(Path::Direct);
    old.on_summary(&bob().summary(), at(2));
    assert_eq!(status(&old, &record.id).unwrap().state, OutgoingState::Sent);
    let backup = saved(&old.channel_closed());
    for (later, goes) in [(2 * DAY, true), (4 * DAY, false)] {
        let (alice, _) = imported(None, &backup, ImportSource::File, at(1 + later));
        let state = status(&alice, &record.id).unwrap().state;
        assert_eq!(state == OutgoingState::Pending, goes);
        assert_eq!(state == OutgoingState::FromBackup, !goes);
        // Nobody has to be there for one that waits for the user.
        assert_eq!((alice.has_waiting(), alice.waits_for_peer()), (goes, goes));
    }
}

#[test]
fn what_comes_with_a_backup_gets_a_number_of_this_phone() {
    let rng = SeededRng::new(94);
    let (mut old, mut this) = (alice(), alice());
    this.channel_opened(Path::Direct);
    let (_, ours) = send(&mut this, "ours", at(1), &rng);
    old.set_server_use(ServerUse::Everything);
    let (_, step) = send(&mut old, "theirs", at(2), &rng);
    took(&mut old, posts(&step)[0].1, at(2));
    old.set_server_use(ServerUse::Nothing);
    let (waits, theirs) = sent(&mut old, at(3), &rng);
    let (mut alice, _) = imported(Some(&saved(&ours)), &saved(&theirs), ImportSource::File, at(4));
    let step = alice.channel_opened(Path::Direct);
    let sent: Vec<_> = msgs(&step).into_iter().map(|msg| (msg.seq, msg.clock)).collect();
    assert_eq!(sent, [(1, millis(at(1))), (2, millis(at(2)))]);
    // The other phone may have sent it since, so the peer has to hear of it.
    take_back(&mut alice, &waits);
    assert_eq!(alice.unconfirmed_recalls().collect::<Vec<_>>(), [&waits.id]);
}

/// Two phones of Alice had the same message, and each did something with it.
#[test]
fn what_two_phones_know_of_a_message_comes_together() {
    let rng = SeededRng::new(95);
    let (record, step) = sent(&mut alice(), at(1), &rng);
    let id = &record.id;
    let written = saved(&step);
    let mut one = loaded(&written, at(2));
    one.set_server_use(ServerUse::Everything);
    let on_server = saved(&took(&mut one, 1, at(2)));
    let mut other = loaded(&written, at(2));
    other.set_exception(id, true);
    other.channel_opened(Path::Direct);
    other.channel_closed();
    let elsewhere = saved(&other.on_copy(&record, None, &copy(7)));

    let ways = |status: &OutgoingStatus| (status.paths.clone(), status.events.iter().cloned().collect());
    let both = (paths(&[Path::Direct, Path::Server]), BTreeSet::from([copy(1), copy(7)]));
    for (ours, theirs, state) in [
        (&on_server, &elsewhere, OutgoingState::Sent),
        (&elsewhere, &on_server, OutgoingState::Pending),
    ] {
        // What waits in an old file does not stop what goes on here.
        let (alice, statuses) = imported(Some(ours), theirs, ImportSource::File, at(4 * DAY));
        let now = alice.unconfirmed().next().unwrap();
        assert_eq!((now.status.state, now.exception), (state, Some(true)));
        assert_eq!(ways(&now.status), both);
        assert_eq!(statuses, BTreeMap::from([(id.clone(), now.status)]));
    }

    // One that waits for the user goes once the old phone hands it over.
    let (waits, _) = Saved::merge(None, written.clone(), &BTreeSet::new(), ImportSource::File, at(3));
    for (from, state) in [
        (ImportSource::File, OutgoingState::FromBackup),
        (ImportSource::OldPhone, OutgoingState::Pending),
    ] {
        let (alice, _) = imported(Some(&waits), &written, from, at(4));
        assert_eq!(status(&alice, id).unwrap().state, state);
    }

    // The other phone may have sent it since, so the peer hears that the user
    // took it back.
    let (mut alice, _) = imported(Some(&written), &written, ImportSource::File, at(3));
    take_back(&mut alice, &record);
    assert!(alice.owes_recall());

    // Taken back on either of them, it is taken back, with all its copies.
    let mut taken_back = loaded(&on_server, at(3));
    let taken_back = saved(&take_back(&mut taken_back, &record));
    for (ours, theirs) in [(&elsewhere, &taken_back), (&taken_back, &elsewhere)] {
        let (mut alice, statuses) = imported(Some(ours), theirs, ImportSource::File, at(4));
        assert!(alice.owes_recall());
        for copies in [2, 1] {
            let event = alice.owed_redaction().cloned().expect("a copy");
            assert!([copy(1), copy(7)].contains(&event), "{copies} left");
            alice.redacted(&event);
        }
        assert_eq!(alice.owed_redaction(), None);
        assert!(statuses.values().all(|status| status.events.is_empty()));
        assert_eq!(statuses.contains_key(id), ours == &elsewhere);
    }
}

#[test]
fn what_the_peer_confirmed_to_the_other_phone_has_arrived() {
    let rng = SeededRng::new(96);
    let (record, step) = sent(&mut alice(), at(1), &rng);
    let theirs = OutgoingStatus {
        events: vec![copy(7)],
        ..status_with(OutgoingState::Delivered, &[Path::Direct])
    };
    let mut waits = saved(&step);
    let ours = status_in(&step, &alice_chat().conversation, &record.id).unwrap();
    let arrived = OutgoingStatus {
        paths: paths(&[Path::Direct, Path::Server]),
        ..theirs.clone()
    };
    let now = waits.confirm(&record.id, ours.clone(), theirs.clone());
    assert_eq!(now, Some(arrived.clone()));
    assert!(!waits.has(&record.id));
    assert_eq!(waits.confirm(&record.id, arrived.clone(), theirs.clone()), None);
    // This phone has it from the server.
    let from_server = status_with(OutgoingState::Sent, &[Path::Server]);
    let now = waits.confirm(&record.id, from_server, theirs.clone());
    assert_eq!(now, Some(arrived));

    // One that has a number here goes on: the peer would wait for the number.
    let mut phone = loaded(&saved(&step), at(2));
    phone.channel_opened(Path::Direct);
    let mut under_way = saved(&phone.channel_closed());
    assert_eq!(under_way.confirm(&record.id, ours, theirs), None);
    assert!(under_way.has(&record.id));
}

/// What the archive has of a message, for [`Delivery::compare`].
fn found(message: &MessageRecord, status: Option<OutgoingStatus>) -> Found {
    Found {
        id: message.id.clone(),
        message: Some(message.clone()),
        status,
    }
}

#[test]
fn messages_beside_the_state_of_a_backup_wait_for_the_user() {
    let rng = SeededRng::new(97);
    let mut old = alice();
    let [first, second, third] = [1, 2, 3].map(|ms| sent(&mut old, at(ms), &rng).0);
    let mut later = alice();
    let (waits, step) = sent(&mut later, at(4), &rng);
    let (mut alice, _) = imported(None, &saved(&step), ImportSource::File, at(5));
    let mut taken_back = third.clone();
    taken_back.recall(RecalledBy::Sender);
    let sent = OutgoingStatus {
        events: vec![copy(7)],
        ..status_with(OutgoingState::Sent, &[Path::Server])
    };
    let step = alice.compare(vec![
        found(&waits, status(&alice, &waits.id)),
        found(&second, None),
        found(&taken_back, Some(status_with(OutgoingState::Sent, &[]))),
        found(&first, Some(sent.clone())),
    ]);
    // What the user took back does not come up again.
    let ids = [&first.id, &second.id, &waits.id];
    assert_eq!(
        alice.unconfirmed().map(|message| message.id).collect::<Vec<_>>(),
        ids.map(Clone::clone)
    );
    let from_backup = |status| OutgoingStatus {
        state: OutgoingState::FromBackup,
        ..status
    };
    let conversation = alice.chat().conversation.clone();
    for (id, expected) in [
        (&first.id, from_backup(sent)),
        (&second.id, status_with(OutgoingState::FromBackup, &[])),
    ] {
        assert_eq!(status_in(&step, &conversation, id).as_ref(), Some(&expected));
        assert_eq!(status(&alice, id).as_ref(), Some(&expected));
    }
    // They go in the order in which they were written.
    let step = alice.let_go(&waits.id);
    let now = status_in(&step, &conversation, &waits.id);
    assert_eq!(now, Some(status_with(OutgoingState::Pending, &[])));
    alice.let_go(&first.id);
    let step = alice.channel_opened(Path::Direct);
    assert_eq!(
        msgs(&step).iter().map(|msg| msg.clock).collect::<Vec<_>>(),
        [&first, &waits].map(|message| millis(message.timestamp))
    );
    // The old phone may have sent it since.
    take_back(&mut alice, &second);
    assert_eq!(alice.unconfirmed_recalls().next(), Some(&second.id));
}

#[test]
fn what_the_user_took_back_while_the_app_wrote_the_backup_is_taken_back() {
    let rng = SeededRng::new(98);
    let mut old = alice();
    old.set_server_use(ServerUse::Everything);
    let mut record = posted(&mut old, at(1), &rng);
    let on_server = saved(&old.retry());
    let recalled = saved(&take_back(&mut old, &record));

    // The file has the recall, but not what the phone was to do about it.
    let (mut alice, _) = imported(None, &on_server, ImportSource::File, at(2));
    let unchanged = record.clone();
    record.recall(RecalledBy::Sender);
    let status = status(&alice, &record.id);
    alice.compare(vec![found(&record, status)]);
    assert!(alice.owes_recall());
    assert_eq!(alice.owed_redaction(), Some(&copy(1)));

    // The other way round, the message is out of date.
    let (mut alice, _) = imported(None, &recalled, ImportSource::File, at(2));
    let step = alice.compare(vec![found(&unchanged, None)]);
    assert!(step.mutations.contains(&Mutation::PutMessage(record.clone())));
    assert!(alice.owes_recall());

    // An import that ended early has not brought the message.
    let missing = |id: &MessageId| Found {
        id: id.clone(),
        message: None,
        status: None,
    };
    for (backup, goes_on) in [(&on_server, false), (&recalled, true)] {
        let (mut alice, _) = imported(None, backup, ImportSource::File, at(2));
        alice.compare(vec![missing(&record.id)]);
        assert_eq!(alice.unconfirmed().count(), 0);
        assert_eq!(alice.owes_recall(), goes_on);
    }
}

#[test]
fn a_restart_during_a_post_sends_it_again() {
    let rng = SeededRng::new(20);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let [(_, attempt, _)] = posts(&step).try_into().unwrap();
    let conversation = alice.chat().conversation.clone();
    let waiting = state_bytes(&step, &conversation);
    let under_way = state_bytes(&alice.post_begins(attempt), &conversation);
    // Only of a post that had begun nobody knows whether the server has it.
    for (saved, on) in [(waiting, &[][..]), (under_way, &[Path::Server])] {
        let (mut restarted, step) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved, at(2)).unwrap();
        let pending = Some(status_with(OutgoingState::Pending, on));
        assert_eq!(status_in(&step, &conversation, &id), pending);
        assert_eq!(status(&restarted, &id), pending);
        let [(posted, again, content)] = posts(&restarted.set_server_use(ServerUse::Everything))
            .try_into()
            .unwrap();
        assert_eq!(posted, id);
        assert_ne!(again, attempt, "the first one is not taken for this");
        assert_eq!(content[DM_KEY]["seq"], json!(1), "the same number");
    }
}

#[test]
fn a_peer_that_forgot_its_receipts_gets_a_new_epoch() {
    let rng = SeededRng::new(21);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    for n in 0..3 {
        send(&mut alice, "x", at(n), &rng);
    }
    let _ = alice.on_ack(&ack_for(T0 as u64, &[1, 2]), Path::Direct, at(5));
    let third = alice.unconfirmed().next().expect("the third message").id;
    alice.channel_closed();
    alice.channel_opened(Path::Direct);
    // Bob restored an older backup: he remembers only the first message.
    let summary = Summary {
        epoch: 42,
        sent_max_seq: 0,
        received: Some(ack_for(T0 as u64, &[1])),
    };
    let step = alice.on_summary(&summary, at(10));
    assert_eq!(alice.epoch(), (T0 + 10) as u64);
    let [msg] = msgs(&step).try_into().expect("the unconfirmed one goes again");
    assert_eq!((msg.message_id, msg.seq), (third.to_string(), 1));

    // A summary that knows nothing of this phone after a receipt: the same.
    let _ = alice.on_ack(&ack_for((T0 + 10) as u64, &[1]), Path::Direct, at(11));
    send(&mut alice, "y", at(12), &rng);
    let forgotten = Summary {
        epoch: 43,
        sent_max_seq: 0,
        received: None,
    };
    let _ = alice.on_summary(&forgotten, at(20));
    assert_eq!(alice.epoch(), (T0 + 20) as u64);
}

#[test]
fn an_up_to_date_summary_confirms_and_sends_nothing_twice() {
    let rng = SeededRng::new(22);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let (id, _) = send(&mut alice, "x", at(1), &rng);
    let step = alice.on_summary(
        &Summary {
            epoch: 7,
            sent_max_seq: 0,
            received: Some(ack_for(T0 as u64, &[1])),
        },
        at(2),
    );
    assert!(step.actions.is_empty());
    assert_eq!(
        status_in(&step, &alice.chat().conversation, &id).unwrap().state,
        OutgoingState::Delivered
    );
    assert_eq!(alice.epoch(), T0 as u64);
    assert_eq!(alice.peer_epoch(), Some(7));
}

#[test]
fn receipts_beyond_what_was_sent_heal_the_numbering() {
    let rng = SeededRng::new(23);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let (id, _) = send(&mut alice, "x", at(1), &rng);
    // Bob confirms numbers this phone never sent in this epoch.
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 2, 3]), Path::Direct, at(2));
    assert_eq!(alice.epoch(), (T0 + 2) as u64);
    assert_eq!(
        msgs(&step)[0].message_id,
        id.to_string(),
        "sent again, not taken as confirmed"
    );
    // Bob confirms an epoch this phone never started.
    let far = (T0 + 1_000_000) as u64;
    let step = alice.on_ack(&ack_for(far, &[1]), Path::Direct, at(3));
    assert_eq!(alice.epoch(), far + 1, "above what the peer saw");
    assert_eq!(msgs(&step)[0].seq, 1);
    assert!(status(&alice, &id).is_some());
}

#[test]
fn copies_from_an_older_epoch_are_kept_but_not_counted() {
    let rng = SeededRng::new(24);
    let (mut alice, mut bob) = (alice(), bob());
    bob.channel_opened(Path::Direct);
    alice.channel_opened(Path::Direct);
    let (_, step) = send(&mut alice, "newer", at(1), &rng);
    let mut newer = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("ALICEPHONE")).unwrap();
    newer.epoch += 5;
    let (_, step) = send(&mut alice, "old", at(2), &rng);
    let old = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("ALICEPHONE")).unwrap();
    assert_eq!(old.seq, 2);
    bob.on_msg(newer, Path::Direct, at(3));
    let step = bob.on_msg(old, Path::Direct, at(4));
    assert_eq!(inserted(&step).len(), 1, "kept");
    assert_eq!(
        acks(&step),
        [ack_for(T0 as u64 + 5, &[1])],
        "the receipt names the newer epoch"
    );
}

#[test]
fn a_summary_of_a_newer_peer_epoch_starts_counting_afresh() {
    let rng = SeededRng::new(25);
    let (mut alice, mut bob) = (alice(), bob());
    bob.channel_opened(Path::Direct);
    alice.channel_opened(Path::Direct);
    let (_, step) = send(&mut alice, "x", at(1), &rng);
    cross(&step, &mut bob, Path::Direct, at(2));
    assert_eq!(bob.summary().received, Some(ack_for(T0 as u64, &[1])));
    let _ = bob.on_summary(
        &Summary {
            epoch: T0 as u64 + 9,
            sent_max_seq: 0,
            received: None,
        },
        at(3),
    );
    assert_eq!(bob.summary().received, Some(ack_for(T0 as u64 + 9, &[])));
    let _ = bob.on_summary(
        &Summary {
            epoch: T0 as u64,
            sent_max_seq: 1,
            received: None,
        },
        at(4),
    );
    assert_eq!(bob.peer_epoch(), Some(T0 as u64 + 9), "an older summary is ignored");
}

#[test]
fn content_is_checked_before_sending() {
    let rng = SeededRng::new(26);
    let mut alice = alice();
    let object = |value: Value| match value {
        Value::Object(map) => map,
        _ => unreachable!(),
    };
    for (content, why) in [
        (json!({ "msgtype": "m.location", "body": "x" }), "msgtype"),
        (json!({ "msgtype": "m.text" }), "no body"),
        (json!({ "msgtype": "m.text", "body": 5 }), "body not a string"),
        (
            json!({ "msgtype": "m.text", "body": "x", "org.usir.dm": {} }),
            "delivery fields",
        ),
        (
            json!({ "msgtype": "m.text", "body": "x".repeat(MAX_CONTENT_LEN) }),
            "too long",
        ),
    ] {
        let err = alice.send(object(content), None, at(1), &rng).expect_err(why);
        assert_eq!(err.code, usir_types::error::codes::INVALID_INPUT, "{why}");
    }
    let bad_reply = Some(MessageId::new("not-an-id"));
    assert!(alice.send(text("x"), bad_reply, at(1), &rng).is_err());
    assert_eq!(alice.summary().sent_max_seq, 0, "nothing was numbered");
    let quoted = MessageId::generate(at(0), &rng);
    let (_, step) = alice.send(text("re"), Some(quoted.clone()), at(2), &rng).unwrap();
    assert_eq!(inserted(&step)[0].content[DM_KEY]["reply_to"], json!(quoted));
}

#[test]
fn the_longest_message_fits_every_path() {
    let rng = SeededRng::new(34);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let empty = serde_json::to_vec(&text("")).unwrap().len();
    let longest = "x".repeat(MAX_CONTENT_LEN - empty);
    assert!(alice.send(text(&format!("{longest}x")), None, at(1), &rng).is_err());
    let quoted = MessageId::generate(at(0), &rng);
    let (_, step) = alice.send(text(&longest), Some(quoted), at(1), &rng).unwrap();
    let event = json!({ "type": MSG, "room_id": "!".repeat(255), "content": posts(&step)[0].2 });
    // Megolm adds less than 128 bytes, base64 a third; the fields outside
    // the ciphertext take less than 4 KiB.
    let encrypted = (event.to_string().len() + 128) * 4 / 3 + 4 * 1024;
    assert!(encrypted <= 65_536, "{encrypted} bytes in the room");
    let step = alice.channel_opened(Path::Direct);
    let [msg] = msgs(&step).try_into().expect("one frame");
    let frame = frame::encode(Body::Msg(msg)).len();
    assert!(frame <= MAX_FRAME_LEN, "{frame} bytes on the channel");
}

#[test]
fn the_server_gets_one_message_at_a_time() {
    let rng = SeededRng::new(35);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (first, step) = send(&mut alice, "one", at(1), &rng);
    let [(posted, attempt, content)] = posts(&step).try_into().unwrap();
    assert_eq!(posted, first);
    assert_eq!(
        alice.posting(),
        Some(Post {
            id: first.clone(),
            attempt,
            content
        })
    );
    let (second, step) = send(&mut alice, "two", at(2), &rng);
    let (third, more) = send(&mut alice, "three", at(3), &rng);
    assert!(
        step.actions.is_empty() && more.actions.is_empty(),
        "they wait their turn"
    );
    assert!(alice.retry().actions.is_empty());
    let step = took(&mut alice, attempt, at(4));
    let [(posted, attempt, _)] = posts(&step).try_into().expect("the next one");
    assert_eq!(posted, second);

    // What the server has not been given goes on a channel without a trace
    // of the server.
    alice.post_begins(attempt);
    let step = alice.channel_opened(Path::Direct);
    let [msg] = msgs(&step).try_into().expect("the one that waited");
    assert_eq!(msg.message_id, third.to_string());
    assert_eq!(status(&alice, &third).unwrap().paths, paths(&[Path::Direct]));
    let step = alice.post_failed(attempt, true);
    assert_eq!(msgs(&step)[0].message_id, second.to_string());
    assert_eq!(
        status(&alice, &second).unwrap().paths,
        paths(&[Path::Direct, Path::Server]),
        "the server may have seen this one"
    );
    assert_eq!(alice.posting(), None);
}

#[test]
fn what_the_server_dropped_comes_back_one_at_a_time_too() {
    let rng = SeededRng::new(36);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let mut ids = Vec::new();
    for n in 0..3 {
        let (id, step) = send(&mut alice, "x", at(n), &rng);
        took(&mut alice, posts(&step)[0].1, at(n));
        ids.push(id);
    }
    alice.check_retention(at(4 * DAY));
    let mut step = alice.peer_online();
    for id in &ids {
        assert_ne!(status(&alice, id).unwrap().state, OutgoingState::NotReceived);
        let [(posted, attempt, _)] = posts(&step).try_into().expect("one at a time");
        assert_eq!(posted, *id);
        step = took(&mut alice, attempt, at(4 * DAY));
    }
    assert!(step.actions.is_empty());

    // Without a path nothing changes: they wait for the peer again.
    alice.set_server_use(ServerUse::Nothing);
    alice.check_retention(at(8 * DAY));
    alice.peer_online();
    for id in &ids {
        assert_eq!(status(&alice, id).unwrap().state, OutgoingState::NotReceived);
    }
}

#[test]
fn a_receipt_is_owed_until_it_went() {
    let rng = SeededRng::new(37);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    let message = |alice: &mut Delivery, body: &str, now: Timestamp| {
        let (_, step) = send(alice, body, now, &rng);
        let [(_, attempt, content)] = posts(&step).try_into().unwrap();
        took(alice, attempt, now);
        from_room(content, "$event", "ALICEPHONE")
    };
    let first = message(&mut alice, "one", at(1));
    let second = message(&mut alice, "two", at(2));
    assert_eq!(bob.owed_receipt(), None, "nothing came yet");

    // It waits for the server, also after a restart.
    let step = bob.on_msg(first, Path::Server, at(3));
    assert!(step.actions.is_empty());
    assert_eq!(bob.owed_receipt(), None, "the server may not be used");
    let saved = state_bytes(&step, &bob.chat().conversation);
    let (mut bob, _) = Delivery::load(bob_chat(), DeliveryConfig::default(), &saved, at(4)).unwrap();
    let [receipt] = to_device_acks(&bob.set_server_use(ServerUse::Everything))
        .try_into()
        .unwrap();
    assert_eq!(bob.owed_receipt(), Some(receipt.clone()));

    // One that goes while another message comes in does not cover it.
    bob.on_msg(second.clone(), Path::Server, at(5));
    bob.receipt_sent(&receipt);
    let newer = bob.owed_receipt().expect("for the second message");
    assert_eq!(
        ack_from_content(&bob.chat().room_id, &newer).unwrap(),
        ack_for(T0 as u64, &[1, 2])
    );
    let step = bob.receipt_sent(&newer);
    assert_eq!(bob.owed_receipt(), None);
    let saved = state_bytes(&step, &bob.chat().conversation);
    let (mut restarted, _) = Delivery::load(bob_chat(), DeliveryConfig::default(), &saved, at(6)).unwrap();
    assert!(
        restarted.set_server_use(ServerUse::Everything).actions.is_empty(),
        "it went"
    );

    // A copy that comes again shows that the receipt got lost.
    bob.on_msg(second.clone(), Path::Server, at(7));
    assert_eq!(bob.owed_receipt().as_ref(), Some(&newer));
    // A channel begins with one, which gets lost when the channel closes too
    // soon.
    bob.channel_opened(Path::Direct);
    assert_eq!(bob.owed_receipt(), None);
    bob.channel_closed();
    assert_eq!(bob.owed_receipt(), Some(newer));
    // Then every message gets its own there.
    bob.channel_opened(Path::Direct);
    bob.on_msg(second, Path::Direct, at(8));
    bob.channel_closed();
    assert_eq!(bob.owed_receipt(), None);
}

fn exceptions(delivery: &Delivery) -> Vec<Option<bool>> {
    delivery.unconfirmed().map(|message| message.exception).collect()
}

fn states(delivery: &Delivery) -> Vec<OutgoingState> {
    delivery.unconfirmed().map(|message| message.status.state).collect()
}

#[test]
fn only_exceptions_go_to_the_server_while_this_side_keeps_off_it() {
    let rng = SeededRng::new(41);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Exceptions);
    let [one, two, three] = [1, 2, 3].map(|n| {
        let (id, step) = send(&mut alice, "x", at(n), &rng);
        assert!(step.actions.is_empty(), "the user is asked first");
        id
    });
    assert!(alice.retry().actions.is_empty());
    assert!(alice.set_exception(&one, false).actions.is_empty());
    let [(posted, attempt, _)] = posts(&alice.set_exception(&two, true)).try_into().unwrap();
    assert_eq!(posted, two);
    assert!(
        alice.set_exception(&three, true).actions.is_empty(),
        "one post at a time"
    );
    let [(posted, last, _)] = posts(&took(&mut alice, attempt, at(4))).try_into().unwrap();
    assert_eq!(posted, three);
    assert!(took(&mut alice, last, at(5)).actions.is_empty());
    assert_eq!(exceptions(&alice), [Some(false), Some(true), Some(true)]);
    assert_eq!(
        states(&alice),
        [OutgoingState::Pending, OutgoingState::Sent, OutgoingState::Sent]
    );
    assert!(alice.waits_for_peer(), "for the first one");
    assert_eq!(status(&alice, &one).unwrap().paths, paths(&[]));

    // The user may still change the answer.
    let [(posted, attempt, _)] = posts(&alice.set_exception(&one, true)).try_into().unwrap();
    assert_eq!(posted, one);
    assert!(!alice.waits_for_peer());
    // A post that has not begun is given up when the answer changes again;
    // one that is under way ends as it does.
    alice.set_exception(&one, false);
    assert_eq!(alice.posting(), None);
    assert_eq!(alice.post_begins(attempt), Step::default());
    let [(_, attempt, _)] = posts(&alice.set_exception(&one, true)).try_into().unwrap();
    alice.post_begins(attempt);
    alice.set_exception(&one, false);
    assert_eq!(alice.posting().expect("under way").attempt, attempt);
    alice.post_failed(attempt, false);
    assert_eq!(alice.posting(), None);
    // Without the setting nobody has to ask.
    assert_eq!(posts(&alice.set_server_use(ServerUse::Everything))[0].0, one);
}

#[test]
fn an_exception_is_only_from_the_choice_of_this_side() {
    let rng = SeededRng::new(42);
    let mut alice = alice();
    let (id, _) = send(&mut alice, "x", at(1), &rng);
    for server in [ServerUse::Nothing, ServerUse::Receipts] {
        alice.set_server_use(server);
        assert!(alice.set_exception(&id, true).actions.is_empty(), "{server:?}");
        assert!(alice.waits_for_peer());
    }
    // It holds once the peer lets messages through.
    assert_eq!(posts(&alice.set_server_use(ServerUse::Exceptions))[0].0, id);
    // An answer about a message that the peer has changes nothing.
    alice.on_ack(&ack_for(T0 as u64, &[1]), Path::Server, at(2));
    assert_eq!(alice.set_exception(&id, false), Step::default());
}

#[test]
fn an_exception_lasts_until_the_peer_has_the_message() {
    let rng = SeededRng::new(43);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (first, step) = send(&mut alice, "x", at(1), &rng);
    let (second, _) = send(&mut alice, "x", at(2), &rng);
    let step = took(&mut alice, posts(&step)[0].1, at(3));
    took(&mut alice, posts(&step)[0].1, at(3));
    // From now on the user keeps the messages off the server, except the
    // second one.
    alice.set_server_use(ServerUse::Exceptions);
    let step = alice.set_exception(&second, true);
    let saved = state_bytes(&step, &alice.chat().conversation);
    let (mut alice, _) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved, at(4)).unwrap();
    alice.set_server_use(ServerUse::Exceptions);
    alice.check_retention(at(4 * DAY));
    assert_eq!(states(&alice), [OutgoingState::NotReceived; 2]);
    let [(posted, _, _)] = posts(&alice.peer_online()).try_into().unwrap();
    assert_eq!(posted, second);
    assert_eq!(states(&alice), [OutgoingState::NotReceived, OutgoingState::Pending]);
    // The first one goes on the next channel.
    assert_eq!(
        msgs(&alice.channel_opened(Path::Direct))[0].message_id,
        first.to_string()
    );
}

#[test]
fn what_came_through_the_server_gets_its_receipt_there() {
    let rng = SeededRng::new(44);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    let (_, step) = send(&mut alice, "one", at(1), &rng);
    let [(_, attempt, content)] = posts(&step).try_into().unwrap();
    took(&mut alice, attempt, at(1));
    let by_server = from_room(content, "$event", "ALICEPHONE");
    alice.channel_opened(Path::Direct);
    let (_, step) = send(&mut alice, "two", at(2), &rng);
    let by_channel = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("ALICEPHONE")).unwrap();

    // A side keeps the messages off the server. One that came over a channel
    // which is gone by now has its receipt wait for the next one.
    bob.set_server_use(ServerUse::Receipts);
    assert!(bob.on_msg(by_channel, Path::Direct, at(3)).actions.is_empty());
    assert_eq!(bob.owed_receipt(), None);
    // The one that came through the server all the same has not.
    for server in [ServerUse::Receipts, ServerUse::Exceptions] {
        bob.set_server_use(server);
        let [receipt] = to_device_acks(&bob.on_msg(by_server.clone(), Path::Server, at(4)))
            .try_into()
            .unwrap();
        assert_eq!(
            ack_from_content(&bob.chat().room_id, &receipt).unwrap(),
            ack_for(T0 as u64, &[1, 2])
        );
        bob.set_server_use(ServerUse::Nothing);
        assert_eq!(bob.owed_receipt(), None, "there is no way now");
        let again = to_device_acks(&bob.set_server_use(server));
        assert_eq!(again, std::slice::from_ref(&receipt));
        bob.receipt_sent(&receipt);
        assert_eq!(bob.owed_receipt(), None);
    }
    // It went, so the next one is not for the server again.
    let (_, step) = send(&mut alice, "three", at(5), &rng);
    let by_channel = IncomingMsg::from_frame(&msgs(&step)[0], &DeviceId::new("ALICEPHONE")).unwrap();
    assert!(bob.on_msg(by_channel.clone(), Path::Direct, at(6)).actions.is_empty());
    assert_eq!(to_device_acks(&bob.set_server_use(ServerUse::Everything)).len(), 1);

    // Nor when it went on a channel.
    bob.set_server_use(ServerUse::Nothing);
    bob.on_msg(by_server, Path::Server, at(7));
    bob.channel_opened(Path::Direct);
    assert_eq!(acks(&bob.on_msg(by_channel.clone(), Path::Direct, at(8))).len(), 1);
    bob.channel_closed();
    bob.on_msg(by_channel, Path::Direct, at(9));
    assert!(bob.set_server_use(ServerUse::Receipts).actions.is_empty());
}

#[test]
fn a_receipt_waits_for_the_new_identity() {
    let rng = SeededRng::new(38);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    let (_, step) = send(&mut alice, "x", at(1), &rng);
    let message = from_room(posts(&step)[0].2.clone(), "$event", "ALICEPHONE");
    bob.peer_identity_changed();
    bob.on_msg(message, Path::Server, at(2));
    assert!(bob.set_server_use(ServerUse::Everything).actions.is_empty(), "held");
    assert_eq!(bob.owed_receipt(), None);
    let step = bob.peer_identity_confirmed(at(3));
    assert_eq!(to_device_acks(&step).len(), 1);
    assert!(bob.owed_receipt().is_some());
}

#[test]
fn copies_from_a_device_the_peer_left_are_kept_but_not_confirmed() {
    let rng = SeededRng::new(27);
    let (mut alice, mut bob) = (alice(), bob());
    let _ = alice.set_peer_device(DeviceId::new("BOBPHONE"), at(0));
    alice.set_server_use(ServerUse::Everything);
    bob.set_server_use(ServerUse::Everything);
    let (_, step) = send(&mut bob, "first from the old phone", at(1), &rng);
    let first = from_room(posts(&step)[0].2.clone(), "$first", "BOBPHONE");
    took(&mut bob, posts(&step)[0].1, at(1));
    alice.on_msg(first, Path::Server, at(1));
    assert_eq!(alice.peer_epoch(), Some(T0 as u64));
    let (_, step) = send(&mut bob, "from the old phone", at(1), &rng);
    let old_copy = posts(&step)[0].2.clone();
    // Bob moves to a tablet that happens to start the same epoch.
    let _ = alice.set_peer_device(DeviceId::new("BOBTABLET"), at(2));
    assert_eq!(alice.peer_epoch(), None, "the tablet numbers afresh");
    let old = from_room(old_copy, "$old", "BOBPHONE");
    let step = alice.on_msg(old, Path::Server, at(3));
    assert_eq!(inserted(&step).len(), 1, "kept");
    assert!(
        step.actions.is_empty(),
        "not confirmed: its numbers are the old phone's"
    );
    assert_eq!(alice.peer_epoch(), None);
    let mut tablet = bob_chat();
    tablet.device = DeviceId::new("BOBTABLET");
    let mut bob = Delivery::new(tablet, DeliveryConfig::default(), at(0));
    bob.set_server_use(ServerUse::Everything);
    let (_, step) = send(&mut bob, "from the tablet", at(4), &rng);
    let new = from_room(posts(&step)[0].2.clone(), "$new", "BOBTABLET");
    let step = alice.on_msg(new, Path::Server, at(5));
    let [ack] = to_device_acks(&step).try_into().expect("confirmed");
    assert_eq!(
        ack_from_content(&alice.chat().room_id, &ack).unwrap(),
        ack_for(T0 as u64, &[1])
    );
}

#[test]
fn a_summary_brings_server_copies_the_peer_lacks_onto_the_channel() {
    let rng = SeededRng::new(28);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (first, step) = send(&mut alice, "one", at(1), &rng);
    took(&mut alice, posts(&step)[0].1, at(2));
    let (second, step) = send(&mut alice, "two", at(3), &rng);
    took(&mut alice, posts(&step)[0].1, at(4));
    alice.channel_opened(Path::Direct);
    // Bob got the first through the server, not the second.
    let step = alice.on_summary(
        &Summary {
            epoch: 9,
            sent_max_seq: 0,
            received: Some(ack_for(T0 as u64, &[1])),
        },
        at(5),
    );
    let [msg] = msgs(&step).try_into().expect("the missing one goes on the channel");
    assert_eq!(msg.message_id, second.to_string());
    assert_eq!(
        status(&alice, &second).unwrap().paths,
        paths(&[Path::Direct, Path::Server])
    );
    assert!(status(&alice, &first).is_none(), "confirmed by the summary");
}

#[test]
fn a_post_that_lands_after_the_summary_goes_on_the_channel_too() {
    let rng = SeededRng::new(31);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (before, step) = send(&mut alice, "before", at(1), &rng);
    let before_post = posts(&step)[0].1;
    alice.post_begins(before_post);
    // A post that lands before the peer's summary waits for the summary.
    alice.channel_opened(Path::Direct);
    let step = took(&mut alice, before_post, at(3));
    assert!(msgs(&step).is_empty(), "the summary decides");
    // Bob's summary does not have it: it goes on the channel.
    let step = alice.on_summary(&Summary::default(), at(4));
    let [msg] = msgs(&step).try_into().expect("the one on the server");
    assert_eq!(msg.message_id, before.to_string());
    // Another one lands on the server only after the summary, which did not
    // have it.
    let received = Summary {
        received: Some(ack_for(T0 as u64, &[1])),
        ..Summary::default()
    };
    alice.on_summary(&received, at(4));
    alice.channel_closed();
    let (late, step) = send(&mut alice, "late", at(5), &rng);
    let late_post = posts(&step)[0].1;
    alice.post_begins(late_post);
    alice.channel_opened(Path::Direct);
    let step = alice.on_summary(&received, at(5));
    assert!(msgs(&step).is_empty(), "it is under way");
    let step = took(&mut alice, late_post, at(5));
    let [msg] = msgs(&step).try_into().expect("the late one goes on the channel too");
    assert_eq!(msg.message_id, late.to_string());
    assert_eq!(
        status(&alice, &late).unwrap(),
        OutgoingStatus {
            events: vec![copy(late_post)],
            ..status_with(OutgoingState::Sent, &[Path::Direct, Path::Server])
        }
    );
    // A new channel waits for its own summary again.
    let received = Summary {
        received: Some(ack_for(T0 as u64, &[1, 2])),
        ..Summary::default()
    };
    alice.on_summary(&received, at(5));
    alice.channel_closed();
    let (_, step) = send(&mut alice, "third", at(6), &rng);
    let third_post = posts(&step)[0].1;
    alice.post_begins(third_post);
    alice.channel_opened(Path::Relayed);
    let step = took(&mut alice, third_post, at(7));
    assert!(msgs(&step).is_empty(), "no summary on the new channel yet");
    // While the user has not confirmed the peer's new identity, nothing goes.
    alice.channel_closed();
    let (fourth, step) = send(&mut alice, "fourth", at(8), &rng);
    let fourth_post = posts(&step)[0].1;
    alice.post_begins(fourth_post);
    alice.channel_opened(Path::Direct);
    alice.on_summary(&received, at(9));
    alice.peer_identity_changed();
    let step = took(&mut alice, fourth_post, at(10));
    assert!(msgs(&step).is_empty(), "held for the new identity");
    assert_eq!(
        status(&alice, &fourth).unwrap(),
        OutgoingStatus {
            events: vec![copy(fourth_post)],
            ..status_with(OutgoingState::Sent, &[Path::Server])
        }
    );
}

#[test]
fn a_receipt_that_skips_a_server_copy_brings_it_again_after_a_minute() {
    let rng = SeededRng::new(29);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let mut ids = Vec::new();
    for n in 0..3 {
        let (id, step) = send(&mut alice, "x", at(n), &rng);
        took(&mut alice, posts(&step)[0].1, at(10));
        ids.push(id);
    }
    // Bob confirms the first and the third: the second is missing.
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 3]), Path::Server, at(30_000));
    assert!(posts(&step).is_empty(), "too early: the copy may still be on its way");
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 3]), Path::Server, at(60_010));
    let [(posted, attempt, _)] = posts(&step).try_into().expect("sent again");
    assert_eq!(posted, ids[1]);
    took(&mut alice, attempt, at(60_015));
    // Nothing above the highest confirmed number counts as missing.
    let (fourth, step) = send(&mut alice, "y", at(60_020), &rng);
    took(&mut alice, posts(&step)[0].1, at(60_030));
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 3]), Path::Server, at(200_000));
    assert!(posts(&step).iter().all(|(id, _, _)| *id != fourth));
}

#[test]
fn an_online_peer_gets_what_the_server_dropped() {
    let rng = SeededRng::new(30);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    took(&mut alice, posts(&step)[0].1, at(2));
    assert!(alice.peer_online().actions.is_empty(), "on its way still");
    alice.check_retention(at(4 * DAY));
    let step = alice.peer_online();
    assert_eq!(posts(&step)[0].0, id);
}

// --- Taking messages back --------------------------------------------------

fn recalls(step: &Step) -> Vec<Recall> {
    frames(step)
        .into_iter()
        .filter_map(|body| match body {
            Body::Recall(recall) => Some(recall),
            _ => None,
        })
        .collect()
}

fn recall_posts(step: &Step) -> Vec<RecallPost> {
    step.actions
        .iter()
        .filter_map(|action| match action {
            Action::SendRecall(post) => Some(post.clone()),
            _ => None,
        })
        .collect()
}

/// The message that the step replaces in the archive, if it does.
fn replaced(step: &Step) -> Option<MessageRecord> {
    step.mutations.iter().find_map(|mutation| match mutation {
        Mutation::PutMessage(record) => Some(record.clone()),
        _ => None,
    })
}

/// Sends a message and gives what the archive has of it as well.
fn sent(delivery: &mut Delivery, now: Timestamp, rng: &SeededRng) -> (MessageRecord, Step) {
    let (_, step) = send(delivery, "a slip", now, rng);
    (inserted(&step).remove(0), step)
}

/// The same for one that the server has right away.
fn posted(delivery: &mut Delivery, now: Timestamp, rng: &SeededRng) -> MessageRecord {
    let (record, step) = sent(delivery, now, rng);
    let [(_, attempt, _)] = posts(&step).try_into().expect("a post");
    took(delivery, attempt, now);
    record
}

/// The user takes back the message `record`.
fn take_back(delivery: &mut Delivery, record: &MessageRecord) -> Step {
    let status = status(delivery, &record.id);
    delivery.recall(record, status)
}

/// The recall that the peer's phone sent as `content` through the server.
fn from_to_device(to: &Delivery, content: &Value) -> IncomingRecall {
    IncomingRecall::from_content(&to.chat().room_id, content, &peer_device(to)).expect("a valid recall")
}

fn from_frame(to: &Delivery, recall: &Recall) -> IncomingRecall {
    IncomingRecall::from_frame(recall, &peer_device(to)).expect("a valid recall")
}

#[test]
fn a_message_that_never_left_goes_without_a_trace() {
    let rng = SeededRng::new(50);
    let mut alice = alice();
    let conversation = alice.chat().conversation.clone();
    let gone = |step: &Step, record: &MessageRecord| {
        let id = record.id.clone();
        let deleted = Mutation::DeleteMessage {
            conversation: conversation.clone(),
            id: id.clone(),
        };
        step.mutations.contains(&deleted)
            && replaced(step).is_none()
            && self::record(step, &Delivery::outgoing_key(&conversation, &id)) == Some(None)
    };
    // Without a path.
    let (record, _) = sent(&mut alice, at(1), &rng);
    let step = take_back(&mut alice, &record);
    assert!(gone(&step, &record) && step.actions.is_empty());
    assert_eq!(alice.unconfirmed().count(), 0);

    // It was to go to the server: before the post began, and after tries
    // that did not get there. The next message takes its place and number.
    alice.set_server_use(ServerUse::Everything);
    let (mut record, step) = sent(&mut alice, at(2), &rng);
    let [(_, mut attempt, _)] = posts(&step).try_into().unwrap();
    for tries in 0..3 {
        for _ in 0..tries {
            alice.post_begins(attempt);
            alice.post_failed(attempt, false);
        }
        let (next, step) = sent(&mut alice, at(3), &rng);
        assert!(step.actions.is_empty(), "one at a time");
        let step = take_back(&mut alice, &record);
        assert!(gone(&step, &record), "{tries} tries");
        assert!(recall_posts(&step).is_empty() && alice.owed_redaction().is_none());
        let [(posted, post, content)] = posts(&step).try_into().unwrap();
        assert_eq!((posted, &content[DM_KEY]["seq"]), (next.id.clone(), &json!(1)));
        (record, attempt) = (next, post);
    }

    // Two messages went on a channel while the first one waited: only its
    // number is left for the next.
    alice.post_begins(attempt);
    alice.channel_opened(Path::Direct);
    let seqs = |step: &Step| msgs(step).iter().map(|msg| msg.seq).collect::<Vec<_>>();
    assert_eq!(seqs(&sent(&mut alice, at(4), &rng).1), [2]);
    assert_eq!(seqs(&sent(&mut alice, at(5), &rng).1), [3]);
    alice.channel_closed();
    alice.post_failed(attempt, false);
    assert!(gone(&take_back(&mut alice, &record), &record));
    alice.channel_opened(Path::Direct);
    assert_eq!(seqs(&sent(&mut alice, at(6), &rng).1), [1]);
    assert_eq!(alice.summary().sent_max_seq, 3);
}

#[test]
fn a_recall_takes_the_place_of_the_message() {
    let rng = SeededRng::new(51);
    for arrives in [true, false] {
        let (mut alice, mut bob) = (alice(), bob());
        alice.channel_opened(Path::Direct);
        bob.channel_opened(Path::Direct);
        let (record, message) = sent(&mut alice, at(1), &rng);
        let known = arrives.then(|| {
            let [step] = cross(&message, &mut bob, Path::Direct, at(2)).try_into().unwrap();
            inserted(&step).remove(0)
        });
        let step = take_back(&mut alice, &record);
        let recalled = replaced(&step).expect("the archive keeps that it was recalled");
        assert_eq!(recalled.recalled_by(), Some(RecalledBy::Sender));
        assert_eq!((&recalled.id, recalled.timestamp), (&record.id, at(1)));
        assert!(
            !format!("{:?}", step.mutations).contains("a slip"),
            "nothing is left of it"
        );
        assert_eq!(
            status_in(&step, &alice.chat().conversation, &record.id),
            Some(status_with(OutgoingState::Sent, &[Path::Direct])),
            "as before"
        );
        let [recall] = recalls(&step).try_into().expect("one frame");
        assert_eq!(
            recall,
            Recall {
                message_id: record.id.to_string(),
                seq: 2,
                epoch: T0 as u64,
                clock: (T0 + 1) as u64,
                message_seq: 1,
            }
        );
        assert_eq!(alice.unconfirmed().count(), 0);
        assert_eq!(alice.unconfirmed_recalls().collect::<Vec<_>>(), [&record.id]);
        assert!(!alice.has_waiting() && !alice.waits_for_peer());
        assert_eq!(take_back(&mut alice, &recalled), Step::default(), "only once");

        let step = bob.on_recall(&from_frame(&bob, &recall), Path::Direct, known.as_ref(), at(3));
        assert_eq!(replaced(&step), Some(recalled), "arrives: {arrives}");
        assert_eq!(acks(&step), [ack_for(T0 as u64, &[1, 2])], "of both");
        let confirmed = cross(&step, &mut alice, Path::Direct, at(4));
        assert_eq!(alice.unconfirmed_recalls().count(), 0);
        let status = status_in(&confirmed[0], &alice.chat().conversation, &record.id);
        assert_eq!(status, None, "the status stays as it was");
        // A receipt for the message alone does not confirm the recall.
    }
}

#[test]
fn a_receipt_for_the_message_does_not_confirm_its_recall() {
    let rng = SeededRng::new(52);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let (record, _) = sent(&mut alice, at(1), &rng);
    take_back(&mut alice, &record);
    alice.on_ack(&ack_for(T0 as u64, &[1]), Path::Direct, at(2));
    assert_eq!(alice.unconfirmed_recalls().count(), 1);
    alice.on_ack(&ack_for(T0 as u64, &[1, 2]), Path::Direct, at(3));
    assert_eq!(alice.unconfirmed_recalls().count(), 0);
}

#[test]
fn recalls_go_through_the_server_whatever_the_settings_say() {
    let rng = SeededRng::new(53);
    let (mut alice, mut bob) = (alice(), bob());
    alice.channel_opened(Path::Direct);
    let (one, _) = sent(&mut alice, at(1), &rng);
    let (two, _) = sent(&mut alice, at(2), &rng);
    alice.on_ack(&ack_for(T0 as u64, &[1, 2]), Path::Direct, at(3));
    alice.channel_closed();
    // Long after they were confirmed.
    assert!(take_back(&mut alice, &one).actions.is_empty(), "no path");
    assert!(take_back(&mut alice, &two).actions.is_empty());
    assert!(alice.owes_recall());
    let (waits, _) = sent(&mut alice, at(4), &rng);
    let [post] = recall_posts(&alice.set_server_use(ServerUse::Recalls))
        .try_into()
        .unwrap();
    assert_eq!(
        post.content,
        json!({
            "v": 1,
            "room_id": "!dm:example.org",
            "message_id": one.id,
            "seq": 3,
            "epoch": T0,
            "clock": T0 + 1,
        })
    );
    assert_eq!(alice.recalling(), Some(post.clone()));
    assert_eq!(alice.posting(), None, "messages do not go");
    alice.post_begins(post.attempt);
    alice.post_failed(post.attempt, true);
    assert_eq!(alice.recalling(), Some(post.clone()), "tried again");
    let step = alice.recall_sent(post.attempt, at(5));
    let [next] = recall_posts(&step).try_into().expect("one at a time");
    assert_eq!(next.content["message_id"], json!(two.id));
    alice.recall_sent(next.attempt, at(6));
    assert!(!alice.owes_recall());

    // A receipt that skips one brings it again after a minute.
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 2, 4]), Path::Server, at(65_005));
    let [again] = recall_posts(&step).try_into().unwrap();
    assert_eq!(again.content, post.content);
    assert_eq!(
        alice.unconfirmed().map(|message| message.id).collect::<Vec<_>>(),
        [waits.id]
    );

    // The peer confirms it there, although nothing else goes there.
    bob.set_server_use(ServerUse::Receipts);
    let step = bob.on_recall(&from_to_device(&bob, &next.content), Path::Server, None, at(7));
    assert_eq!(to_device_acks(&step).len(), 1);
}

#[test]
fn a_recall_does_not_wait_for_the_messages() {
    let rng = SeededRng::new(54);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (first, step) = sent(&mut alice, at(1), &rng);
    let [(_, attempt, _)] = posts(&step).try_into().unwrap();
    alice.post_begins(attempt);
    let (_, step) = sent(&mut alice, at(2), &rng);
    assert!(step.actions.is_empty(), "the server gets one at a time");
    // The post that is under way ends as it does.
    let step = take_back(&mut alice, &first);
    let [recall] = recall_posts(&step).try_into().expect("the recall goes");
    assert_eq!(
        (&recall.content["seq"], &recall.content["message_seq"]),
        (&json!(2), &json!(1))
    );
    let [(_, _, next)] = posts(&step).try_into().expect("and the next message");
    assert_eq!(next[DM_KEY]["seq"], json!(3));
    let recalled = replaced(&step).unwrap();
    let status = status_in(&step, &alice.chat().conversation, &first.id).unwrap();
    assert_eq!(status, status_with(OutgoingState::Pending, &[Path::Server]));
    // It went through: the copy is to be deleted.
    assert_eq!(took(&mut alice, attempt, at(3)), Step::default());
    alice.on_copy(&recalled, Some(status), &copy(attempt));
    assert_eq!(alice.owed_redaction(), Some(&copy(attempt)));
}

#[test]
fn every_copy_on_the_server_is_to_be_deleted() {
    let rng = SeededRng::new(55);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    alice.set_peer_device(DeviceId::new("BOBPHONE"), at(0));
    let (record, step) = sent(&mut alice, at(1), &rng);
    let first = posts(&step)[0].1;
    took(&mut alice, first, at(2));
    // The same message goes to another phone, and the answer gets lost.
    let step = alice.set_peer_device(DeviceId::new("BOBTABLET"), at(3));
    let second = posts(&step)[0].1;
    alice.post_begins(second);
    alice.post_failed(second, true);
    let seen = EventId::new("$seen");
    for (event, new) in [(&seen, true), (&seen, false), (&copy(first), false)] {
        let known = status(&alice, &record.id);
        let step = alice.on_copy(&record, known, event);
        assert_eq!(step != Step::default(), new, "{event}");
    }
    assert_eq!(status(&alice, &record.id).unwrap().events, [copy(first), seen.clone()]);
    took(&mut alice, second, at(4));
    alice.on_ack(&ack_for(alice.epoch(), &[1]), Path::Server, at(5));
    assert_eq!(alice.unconfirmed().count(), 0);

    // This phone still learns of one after the message was confirmed.
    let mut confirmed = status_with(OutgoingState::Delivered, &[Path::Server]);
    confirmed.events = vec![copy(first), seen.clone(), copy(second)];
    let late = EventId::new("$late");
    let step = alice.on_copy(&record, Some(confirmed.clone()), &late);
    confirmed.events.push(late.clone());
    let conversation = alice.chat().conversation.clone();
    assert_eq!(status_in(&step, &conversation, &record.id), Some(confirmed.clone()));
    assert_eq!(alice.on_copy(&record, Some(confirmed.clone()), &late), Step::default());

    let step = alice.recall(&record, Some(confirmed));
    let status = status_in(&step, &conversation, &record.id).unwrap();
    assert_eq!(status, status_with(OutgoingState::Delivered, &[Path::Server]));
    let recalled = replaced(&step).unwrap();
    // One that comes when the user took the message back goes as well, and
    // all of them after a restart.
    let last = EventId::new("$last");
    let step = alice.on_copy(&recalled, Some(status.clone()), &last);
    assert_eq!(alice.on_copy(&recalled, Some(status), &last), Step::default());
    let saved = state_bytes(&step, &conversation);
    let (mut alice, _) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved, at(6)).unwrap();
    for event in [copy(first), seen, copy(second), late, last] {
        assert_eq!(alice.owed_redaction(), Some(&event));
        alice.redacted(&event);
    }
    assert_eq!(alice.owed_redaction(), None);
}

#[test]
fn recalls_are_sent_again_like_messages() {
    let rng = SeededRng::new(56);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (record, _) = sent(&mut alice, at(1), &rng);
    alice.channel_opened(Path::Direct);
    let [recall] = recalls(&take_back(&mut alice, &record)).try_into().unwrap();
    assert_eq!((recall.seq, recall.message_seq), (2, 1));
    // The channel closes before the receipt.
    let [post] = recall_posts(&alice.channel_closed())
        .try_into()
        .expect("through the server");
    assert_eq!(
        (&post.content["seq"], &post.content["message_seq"]),
        (&json!(2), &json!(1))
    );
    let step = alice.recall_sent(post.attempt, at(2));

    // A restart changes nothing; another phone of the peer starts an epoch
    // in which the message has no number.
    let saved = state_bytes(&step, &alice.chat().conversation);
    let (mut alice, _) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved, at(3)).unwrap();
    assert!(alice.set_server_use(ServerUse::Everything).actions.is_empty());
    alice.set_peer_device(DeviceId::new("BOBPHONE"), at(4));
    let step = alice.set_peer_device(DeviceId::new("BOBTABLET"), at(5));
    let [post] = recall_posts(&step).try_into().unwrap();
    assert_eq!(
        (&post.content["seq"], &post.content["epoch"]),
        (&json!(1), &json!(T0 + 5))
    );
    assert_eq!(post.content.get("message_seq"), None);
    alice.recall_sent(post.attempt, at(6));

    // The peer does not fetch it for days, then shows up.
    alice.check_retention(at(4 * DAY));
    assert!(alice.retry().actions.is_empty());
    assert_eq!(recall_posts(&alice.peer_online()).len(), 1);

    // Nothing goes while the user has not confirmed the peer's identity.
    alice.peer_identity_changed();
    assert_eq!(alice.recalling(), None);
    assert!(alice.channel_opened(Path::Direct).actions.is_empty());
    assert_eq!(recall_posts(&alice.peer_identity_confirmed(at(4 * DAY + 1))).len(), 1);

    // What is on the server and missing from the peer's summary goes on the
    // channel too.
    let post = alice.recalling().unwrap();
    alice.recall_sent(post.attempt, at(4 * DAY + 2));
    alice.channel_opened(Path::Direct);
    let step = alice.on_summary(&Summary::default(), at(4 * DAY + 3));
    assert_eq!(recalls(&step).len(), 1);
}

/// Its user has just stopped blocking this account, or it was only away.
#[test]
fn a_peer_that_tells_its_settings_gets_the_recalls_again() {
    let rng = SeededRng::new(63);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let record = posted(&mut alice, at(1), &rng);
    posted(&mut alice, at(2), &rng);
    let [post] = recall_posts(&take_back(&mut alice, &record)).try_into().unwrap();
    alice.recall_sent(post.attempt, at(3));
    assert!(alice.peer_online().actions.is_empty(), "the server has both for it");
    let step = alice.peer_told_settings();
    let [again] = recall_posts(&step).try_into().unwrap();
    assert_eq!(again.content, post.content);
    assert!(posts(&step).is_empty(), "the message is in the room");

    // One that has not left goes to that phone anyway. When the server has it
    // already, but not answered, it may have come there too early.
    assert!(alice.peer_told_settings().actions.is_empty());
    alice.post_begins(again.attempt);
    let [once_more] = recall_posts(&alice.peer_told_settings()).try_into().unwrap();
    assert_eq!(once_more.content, post.content);
    assert_eq!(alice.recall_sent(again.attempt, at(4)), Step::default());
    assert_eq!(alice.recalling().map(|post| post.attempt), Some(once_more.attempt));
    alice.recall_sent(once_more.attempt, at(4));
    assert_eq!(alice.recalling(), None);

    // A receipt ends that.
    alice.on_ack(&ack_for(T0 as u64, &[1, 2, 3]), Path::Server, at(5));
    assert!(alice.peer_told_settings().actions.is_empty());
}

#[test]
fn the_next_phone_of_the_peer_gets_a_recall_at_once() {
    let rng = SeededRng::new(62);
    let mut alice = alice();
    alice.set_peer_device(DeviceId::new("BOBPHONE"), at(0));
    alice.set_server_use(ServerUse::Everything);
    let record = posted(&mut alice, at(1), &rng);
    posted(&mut alice, at(2), &rng);
    let [post] = recall_posts(&take_back(&mut alice, &record)).try_into().unwrap();
    alice.recall_sent(post.attempt, at(2));
    alice.check_retention(at(4 * DAY));
    // The old one never fetched it, and it does not wait for the new one.
    let step = alice.set_peer_device(DeviceId::new("BOBTABLET"), at(4 * DAY));
    assert_eq!(recall_posts(&step).len(), 1);
    assert!(posts(&step).is_empty(), "a message does");
}

#[test]
fn recalls_can_be_given_up_and_taken_up() {
    let rng = SeededRng::new(63);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let records = [1, 2, 3].map(|ms| posted(&mut alice, at(ms), &rng));
    let [first] = recall_posts(&take_back(&mut alice, &records[0])).try_into().unwrap();
    alice.recall_sent(first.attempt, at(5));
    // One is on its way when that fails, and one waits its turn.
    let [second] = recall_posts(&take_back(&mut alice, &records[1])).try_into().unwrap();
    alice.post_begins(second.attempt);
    assert_eq!(recall_posts(&take_back(&mut alice, &records[2])), []);
    let step = alice.give_up_recalls();
    assert!(step.actions.is_empty() && !alice.owes_recall());
    assert_eq!(alice.unconfirmed_recalls().count(), 3);

    let saved = state_bytes(&step, &alice.chat().conversation);
    let (mut alice, _) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved, at(6)).unwrap();
    assert!(alice.set_server_use(ServerUse::Everything).actions.is_empty());
    assert!(!alice.owes_recall());
    let [again] = recall_posts(&alice.take_up_recalls()).try_into().unwrap();
    assert_eq!(again.content["message_id"], json!(records[1].id));
    let [last] = recall_posts(&alice.recall_sent(again.attempt, at(7)))
        .try_into()
        .unwrap();
    assert_eq!(last.content["message_id"], json!(records[2].id));
    alice.recall_sent(last.attempt, at(8));
    assert!(!alice.owes_recall());
}

#[test]
fn a_chat_that_ends_says_what_is_left_to_do() {
    let rng = SeededRng::new(64);
    let mut alice = alice();
    assert_eq!(alice.clone().end(), Unfinished::default());
    alice.set_server_use(ServerUse::Everything);
    let records = [1, 2, 3].map(|ms| posted(&mut alice, at(ms), &rng));
    alice.set_server_use(ServerUse::Nothing);
    let copies: Vec<_> = alice.unconfirmed().flat_map(|sent| sent.status.events).collect();
    assert_eq!(copies.len(), 3);
    for record in &records {
        take_back(&mut alice, record);
    }
    // The first one is told and deleted by the time that the chat ends.
    let [first] = recall_posts(&alice.set_server_use(ServerUse::Recalls))
        .try_into()
        .unwrap();
    alice.recall_sent(first.attempt, at(5));
    assert_eq!(alice.owed_redaction(), Some(&copies[0]));
    alice.redacted(&copies[0]);
    let left = alice.end();
    assert_eq!(left.redactions, copies[1..]);
    let recalls: Vec<_> = left
        .recalls
        .iter()
        .map(|content| from_to_device(&bob(), content))
        .collect();
    let named: Vec<_> = recalls
        .iter()
        .map(|recall| (&recall.id, recall.seq, recall.message_seq))
        .collect();
    assert_eq!(named, [(&records[1].id, 5, Some(2)), (&records[2].id, 6, Some(3))]);
}

#[test]
fn a_recall_on_the_channel_is_left_to_do_until_the_peer_confirms_it() {
    let rng = SeededRng::new(65);
    let mut alice = alice();
    alice.channel_opened(Path::Direct);
    let (record, _) = sent(&mut alice, at(1), &rng);
    alice.on_ack(&ack_for(T0 as u64, &[1]), Path::Direct, at(2));
    let step = take_back(&mut alice, &record);
    assert_eq!(recalls(&step).len(), 1);
    assert!(!alice.owes_recall(), "it is on its way");
    let [left] = alice.clone().end().recalls.try_into().unwrap();
    assert_eq!(from_to_device(&bob(), &left).id, record.id);
    alice.on_ack(&ack_for(T0 as u64, &[1, 2]), Path::Direct, at(3));
    assert_eq!(alice.end(), Unfinished::default());
}

#[test]
fn a_message_of_an_earlier_phone_may_have_left() {
    let rng = SeededRng::new(57);
    let mut alice = alice();
    let (record, step) = sent(&mut alice, at(1), &rng);
    let saved = state_bytes(&step, &alice.chat().conversation);
    let mut new_phone = alice_chat();
    new_phone.device = DeviceId::new("ALICENEWPHONE");
    // The old one may have sent it after this backup.
    let (mut moved, step) = Delivery::load(new_phone.clone(), DeliveryConfig::default(), &saved, at(2)).unwrap();
    let saved = state_bytes(&step, &alice.chat().conversation);
    let (again, _) = Delivery::load(new_phone, DeliveryConfig::default(), &saved, at(3)).unwrap();
    for alice in [&mut moved, &mut again.clone()] {
        let step = take_back(alice, &record);
        assert!(replaced(&step).is_some());
        let [post] = recall_posts(&alice.set_server_use(ServerUse::Recalls))
            .try_into()
            .unwrap();
        assert_eq!(post.content.get("message_seq"), None);
        // One that this phone wrote is its own.
        let (own, _) = sent(alice, at(4), &rng);
        assert!(replaced(&take_back(alice, &own)).is_none());
    }
}

#[test]
fn a_recall_counts_only_for_the_messages_of_its_sender() {
    let rng = SeededRng::new(58);
    let (mut alice, mut bob) = (alice(), bob());
    alice.channel_opened(Path::Direct);
    bob.channel_opened(Path::Direct);
    let (own, _) = sent(&mut bob, at(1), &rng);
    let (record, _) = sent(&mut alice, at(2), &rng);
    let [mut recall] = recalls(&take_back(&mut alice, &record)).try_into().unwrap();
    // Alice names a message of Bob.
    recall.message_id = own.id.to_string();
    let recall = from_frame(&bob, &recall);
    assert_eq!(bob.on_recall(&recall, Path::Direct, Some(&own), at(3)), Step::default());
    assert_eq!(bob.peer_epoch(), None, "nothing of it counts");
    // Nor can anybody take back a message of the peer here.
    let theirs = MessageRecord {
        sender: bob.chat().peer.clone(),
        ..own
    };
    assert_eq!(bob.recall(&theirs, None), Step::default());
}

#[test]
fn a_recall_of_a_phone_that_the_peer_left_counts_without_a_receipt() {
    let rng = SeededRng::new(59);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    bob.set_server_use(ServerUse::Everything);
    let (record, step) = sent(&mut alice, at(1), &rng);
    took(&mut alice, posts(&step)[0].1, at(1));
    let post = recall_posts(&take_back(&mut alice, &record)).remove(0);
    bob.set_peer_device(DeviceId::new("ALICENEWPHONE"), at(2));
    let recall = from_to_device(&bob, &post.content);
    let step = bob.on_recall(&recall, Path::Server, None, at(3));
    let recalled = replaced(&step).expect("it is recalled");
    assert!(step.actions.is_empty());
    assert_eq!(bob.peer_epoch(), None);
    // When it comes again, only the receipt is new.
    bob.set_peer_device(DeviceId::new("ALICEPHONE"), at(4));
    let step = bob.on_recall(&recall, Path::Server, Some(&recalled), at(5));
    assert_eq!(replaced(&step), None);
    assert_eq!(to_device_acks(&step).len(), 1);
}

#[test]
fn a_recall_of_an_unknown_message_is_placed_like_a_message() {
    let rng = SeededRng::new(60);
    let (mut alice, mut bob) = (alice(), bob());
    alice.channel_opened(Path::Direct);
    let far = at(60 * 60 * 1000);
    let (record, _) = sent(&mut alice, far, &rng);
    let [recall] = recalls(&take_back(&mut alice, &record)).try_into().unwrap();
    let recall = from_frame(&bob, &recall);
    let place = |step: Step| replaced(&step).unwrap().timestamp;
    let mut later = bob.clone();
    assert_eq!(place(later.on_recall(&recall, Path::Direct, None, far)), far);
    assert_eq!(
        place(bob.on_recall(&recall, Path::Direct, None, at(1))),
        at(1),
        "too far ahead"
    );
    // The clock is merged as well, unless it is.
    for (bob, clock) in [(&mut later, 60 * 60 * 1000 + 1), (&mut bob, 2)] {
        bob.channel_opened(Path::Direct);
        assert_eq!(msgs(&send(bob, "x", at(2), &rng).1)[0].clock, (T0 + clock) as u64);
    }
}

/// A message with this clock that the server has from before this phone.
fn from_then(clock: Timestamp, rng: &SeededRng) -> IncomingMsg {
    let id = MessageId::generate(clock, rng);
    let fields = json!({ "v": 1, "id": id, "seq": 9, "epoch": T0, "clock": millis(clock) });
    let content = json!({ "msgtype": "m.text", "body": "earlier", "org.usir.recalled": "sender", DM_KEY: fields });
    from_room(content, "$then", "EARLIERPHONE")
}

#[test]
fn what_was_written_before_this_phone_counts_for_nothing() {
    let rng = SeededRng::new(100);
    let mut alice = alice();
    let before = alice.summary();
    let conversation = alice.chat().conversation.clone();
    let mut own = Vec::new();
    for (is_own, chat) in [(true, alice_chat()), (false, bob_chat())] {
        let msg = from_then(at(5), &rng);
        let id = msg.id.clone();
        let step = alice.on_past(msg, is_own, at(6));
        assert!(step.actions.is_empty(), "{:?}", step.actions);
        let [message] = inserted(&step).try_into().expect("one message");
        let marks = Marks {
            doubt: Some(Doubt::HandedOver),
            ..Marks::default()
        };
        assert_eq!((&message.sender, message.timestamp), (&chat.me, at(5)));
        assert_eq!((message.marks(), message.recalled_by()), (marks, None));
        assert_eq!(message.content["body"], "earlier");
        // Of its own messages a phone knows the copies from the status.
        assert_eq!(message.event_id.is_none(), is_own);
        let status = OutgoingStatus {
            events: vec![EventId::new("$then")],
            ..status_with(OutgoingState::Sent, &[Path::Server])
        };
        assert_eq!(status_in(&step, &conversation, &id), is_own.then_some(status.clone()));
        let came_on = record(&step, &Delivery::incoming_key(&conversation, &id, Path::Server));
        assert_eq!(came_on.is_some(), !is_own);
        own.extend(is_own.then(|| found(&message, Some(status))));
    }
    // The peer hears of none of them, and none goes out again: not on a
    // channel, and not after an import either.
    assert_eq!(alice.summary(), before);
    let step = alice.compare(own);
    assert_eq!((step.mutations.len(), alice.unconfirmed().count()), (1, 0));
    alice.set_server_use(ServerUse::Everything);
    let step = alice.channel_opened(Path::Direct);
    assert_eq!((step.actions.len(), hellos(&step)), (1, vec![before]));
    // What the user writes next comes behind them.
    let (_, step) = send(&mut alice, "x", at(1), &rng);
    assert_eq!(inserted(&step)[0].timestamp, at(6));
}

#[test]
fn what_was_written_before_this_phone_goes_where_it_belongs() {
    const LEAD: i64 = 5 * 60 * 1000;
    let rng = SeededRng::new(101);
    let mut alice = alice();
    alice.begin(&note(at(100), &rng), true, at(100));
    for (clock, came, place) in [
        (at(200), at(DAY), at(200)),
        (at(200 + LEAD), at(200), at(200 + LEAD)),
        // The server had it before its clock says that it was written.
        (at(201 + LEAD), at(200), at(200)),
        // Nothing comes before the note.
        (at(50), at(200), at(101)),
        (at(201 + LEAD), at(50), at(101)),
    ] {
        let step = alice.on_past(from_then(clock, &rng), false, came);
        assert_eq!(inserted(&step)[0].timestamp, place, "{clock:?} {came:?}");
    }
}
