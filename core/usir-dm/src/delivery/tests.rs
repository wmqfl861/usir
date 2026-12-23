// SPDX-License-Identifier: AGPL-3.0-only

// The tests drive the state machine without an archive: the steps they do
// not look at are dropped.
#![allow(unused_must_use)]

use serde_json::json;
use usir_testkit::platform::SeededRng;
use usir_types::EventId;
use usir_types::matrix::{EventEncryption, RoomEvent};
use usir_types::transport::MAX_FRAME_LEN;

use super::*;
use crate::frame::{self, Gap, Msg, MsgKind};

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

fn send(delivery: &mut Delivery, body: &str, now: Timestamp, rng: &SeededRng) -> (MessageId, Step) {
    delivery.send(text(body), None, now, rng).expect("valid content")
}

/// The message in `content` as it comes from the room, where `device` sent
/// it.
fn from_room(content: Value, event_id: &str, device: &str) -> IncomingMsg {
    let event = RoomEvent {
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
        },
        replaces: None,
    };
    IncomingMsg::from_room_event(&event).expect("a valid message")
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

/// The device of the phone at the other end of `to`'s chat.
fn peer_device(to: &Delivery) -> DeviceId {
    if to.chat().me.as_str().starts_with("@alice") {
        DeviceId::new("BOBPHONE")
    } else {
        DeviceId::new("ALICEPHONE")
    }
}

/// Hands every frame of `step` to `to`, as if it crossed the open channel.
fn cross(step: &Step, to: &mut Delivery, path: Path, now: Timestamp) -> Vec<Step> {
    step.actions
        .iter()
        .filter_map(|action| match action {
            Action::Hello(summary) => Some(to.on_summary(summary, now)),
            Action::Frame(Body::Msg(msg)) => Some(to.on_msg(
                IncomingMsg::from_frame(msg, &peer_device(to)).expect("a valid Msg"),
                path,
                now,
            )),
            Action::Frame(Body::Ack(ack)) => Some(to.on_ack(ack, path, now)),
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
    assert_eq!(stored.content[DM_KEY]["seq"], json!(1));
    assert_eq!(stored.content[DM_KEY]["epoch"], json!(T0));
    let pending = OutgoingStatus {
        state: OutgoingState::Pending,
        paths: BTreeSet::new(),
    };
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
            sent_max_seq: 1,
            received: None,
        }]
    );
    assert!(
        matches!(step.actions.first(), Some(Action::Hello(_))),
        "the summary goes first"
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
    let posting = status(&alice, &id).unwrap();
    assert_eq!(posting.state, OutgoingState::Pending, "until the post completes");
    assert_eq!(
        posting.paths,
        paths(&[Path::Server]),
        "the server may have seen it already"
    );
    let _ = alice.server_sent(&id, attempt + 1, at(20));
    assert_eq!(
        status(&alice, &id).unwrap().state,
        OutgoingState::Pending,
        "another post's report"
    );
    let step = alice.server_sent(&id, attempt, at(20));
    assert_eq!(
        status_in(&step, &alice.chat().conversation, &id).unwrap().state,
        OutgoingState::Sent
    );
    assert!(
        alice.retry().actions.is_empty(),
        "what is on the server is not sent again"
    );
    assert!(
        alice.channel_opened(Path::Direct).actions.len() == 1,
        "only the summary: the copy is on its way"
    );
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
        let expected = (index != 1).then(|| OutgoingStatus {
            state: OutgoingState::Delivered,
            paths: paths(&[Path::Relayed]),
        });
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
    assert_eq!(stored.content[DM_KEY]["seq"], json!(1));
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
    let [(posted, _, content)] = posts(&step).try_into().unwrap();
    assert_eq!(posted, id);
    assert_eq!(content[DM_KEY]["seq"], json!(1), "the same assignment");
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
fn failed_posts_wait_for_a_retry() {
    let rng = SeededRng::new(13);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let attempt = posts(&step)[0].1;
    let step = alice.server_send_failed(&id, attempt);
    assert!(step.actions.is_empty(), "no immediate retry");
    assert_eq!(status(&alice, &id).unwrap().state, OutgoingState::Pending);
    let step = alice.retry();
    let [(_, second, _)] = posts(&step).try_into().unwrap();
    assert_ne!(second, attempt);
    let _ = alice.server_send_failed(&id, attempt);
    assert_eq!(
        status(&alice, &id).unwrap().state,
        OutgoingState::Pending,
        "still posting the second time"
    );
    assert!(alice.retry().actions.is_empty(), "the second post is under way");
    alice.channel_opened(Path::Direct);
    let step = alice.server_send_failed(&id, second);
    assert_eq!(msgs(&step).len(), 1, "with a channel up it goes there at once");
}

#[test]
fn the_server_drops_messages_after_its_retention() {
    let rng = SeededRng::new(14);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let _ = alice.server_sent(&id, posts(&step)[0].1, at(2));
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
    alice.server_sent(&id, attempt, at(3 * DAY + 5));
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
    let _ = alice.server_sent(&id, posts(&step)[0].1, at(2));
    let _ = alice.check_retention(at(4 * DAY));
    let step = alice.channel_opened(Path::Direct);
    assert_eq!(msgs(&step)[0].message_id, id.to_string());
    assert_eq!(status(&alice, &id).unwrap().paths, paths(&[Path::Direct, Path::Server]));

    // Dropped while the channel was coming up: the peer's summary shows it
    // online, so it goes on the channel.
    let step = alice.channel_closed();
    alice.server_sent(&id, posts(&step)[0].1, at(4 * DAY));
    let (late, step) = send(&mut alice, "late", at(4 * DAY), &rng);
    alice.server_sent(&late, posts(&step)[0].1, at(4 * DAY));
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
    let (first, step) = send(&mut alice, "one", at(1), &rng);
    let _ = alice.server_sent(&first, posts(&step)[0].1, at(2));
    let (second, step) = send(&mut alice, "two", at(3), &rng);
    let _ = alice.server_sent(&second, posts(&step)[0].1, at(4));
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
    assert_eq!(alice.channel_opened(Path::Relayed).actions.len(), 1);
    assert_eq!(alice.channel(), Some(Path::Relayed));
}

#[test]
fn what_the_server_dropped_waits_for_the_peer_under_its_confirmed_identity() {
    let rng = SeededRng::new(33);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    alice.server_sent(&id, posts(&step)[0].1, at(2));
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
    alice.server_sent(&dropped, posts(&step)[0].1, at(2));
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

#[test]
fn a_restart_during_a_post_sends_it_again() {
    let rng = SeededRng::new(20);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    let saved = state_bytes(&step, &alice.chat().conversation);
    let (mut restarted, _) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved, at(2)).unwrap();
    let step = restarted.set_server_use(ServerUse::Everything);
    assert_eq!(posts(&step)[0].0, id);
    assert_eq!(status(&restarted, &id).unwrap().paths, paths(&[Path::Server]));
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
    let (id, step) = alice.send(text(&longest), Some(quoted), at(1), &rng).unwrap();
    let event = json!({ "type": MSG, "room_id": "!".repeat(255), "content": posts(&step)[0].2 });
    // Megolm adds less than 128 bytes, base64 a third; the fields outside
    // the ciphertext take less than 4 KiB.
    let encrypted = (event.to_string().len() + 128) * 4 / 3 + 4 * 1024;
    assert!(encrypted <= 65_536, "{encrypted} bytes in the room");
    alice.server_send_failed(&id, posts(&step)[0].1);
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
            exception: false,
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
    let step = alice.server_sent(&first, attempt, at(4));
    let [(posted, attempt, _)] = posts(&step).try_into().expect("the next one");
    assert_eq!(posted, second);

    // What the server has not been given goes on a channel without a trace
    // of the server.
    let step = alice.channel_opened(Path::Direct);
    let [msg] = msgs(&step).try_into().expect("the one that waited");
    assert_eq!(msg.message_id, third.to_string());
    assert_eq!(status(&alice, &third).unwrap().paths, paths(&[Path::Direct]));
    let step = alice.server_send_failed(&second, attempt);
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
        alice.server_sent(&id, posts(&step)[0].1, at(n));
        ids.push(id);
    }
    alice.check_retention(at(4 * DAY));
    let mut step = alice.peer_online();
    for id in &ids {
        assert_ne!(status(&alice, id).unwrap().state, OutgoingState::NotReceived);
        let [(posted, attempt, _)] = posts(&step).try_into().expect("one at a time");
        assert_eq!(posted, *id);
        step = alice.server_sent(id, attempt, at(4 * DAY));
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
        let (id, step) = send(alice, body, now, &rng);
        let [(_, attempt, content)] = posts(&step).try_into().unwrap();
        alice.server_sent(&id, attempt, now);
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
    assert!(alice.posting().expect("the post").exception);
    assert!(
        alice.set_exception(&three, true).actions.is_empty(),
        "one post at a time"
    );
    let [(posted, last, _)] = posts(&alice.server_sent(&two, attempt, at(4))).try_into().unwrap();
    assert_eq!(posted, three);
    assert!(alice.server_sent(&three, last, at(5)).actions.is_empty());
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
    // A post that has not begun is given up when the answer changes again.
    alice.set_exception(&one, false);
    alice.server_send_failed(&one, attempt);
    assert!(alice.retry().actions.is_empty());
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
    let step = alice.server_sent(&first, posts(&step)[0].1, at(3));
    alice.server_sent(&second, posts(&step)[0].1, at(3));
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
    let (id, step) = send(&mut alice, "one", at(1), &rng);
    let [(_, attempt, content)] = posts(&step).try_into().unwrap();
    alice.server_sent(&id, attempt, at(1));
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
    let (id, step) = send(&mut bob, "first from the old phone", at(1), &rng);
    let first = from_room(posts(&step)[0].2.clone(), "$first", "BOBPHONE");
    bob.server_sent(&id, posts(&step)[0].1, at(1));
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
    alice.server_sent(&first, posts(&step)[0].1, at(2));
    let (second, step) = send(&mut alice, "two", at(3), &rng);
    alice.server_sent(&second, posts(&step)[0].1, at(4));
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
    // A post that lands before the peer's summary waits for the summary.
    alice.channel_opened(Path::Direct);
    let step = alice.server_sent(&before, before_post, at(3));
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
    alice.channel_opened(Path::Direct);
    let step = alice.on_summary(&received, at(5));
    assert!(msgs(&step).is_empty(), "it is under way");
    let step = alice.server_sent(&late, late_post, at(5));
    let [msg] = msgs(&step).try_into().expect("the late one goes on the channel too");
    assert_eq!(msg.message_id, late.to_string());
    assert_eq!(
        status(&alice, &late).unwrap(),
        OutgoingStatus {
            state: OutgoingState::Sent,
            paths: paths(&[Path::Direct, Path::Server]),
        }
    );
    // A new channel waits for its own summary again.
    let received = Summary {
        received: Some(ack_for(T0 as u64, &[1, 2])),
        ..Summary::default()
    };
    alice.on_summary(&received, at(5));
    alice.channel_closed();
    let (third, step) = send(&mut alice, "third", at(6), &rng);
    let third_post = posts(&step)[0].1;
    alice.channel_opened(Path::Relayed);
    let step = alice.server_sent(&third, third_post, at(7));
    assert!(msgs(&step).is_empty(), "no summary on the new channel yet");
    // While the user has not confirmed the peer's new identity, nothing goes.
    alice.channel_closed();
    let (fourth, step) = send(&mut alice, "fourth", at(8), &rng);
    let fourth_post = posts(&step)[0].1;
    alice.channel_opened(Path::Direct);
    alice.on_summary(&received, at(9));
    alice.peer_identity_changed();
    let step = alice.server_sent(&fourth, fourth_post, at(10));
    assert!(msgs(&step).is_empty(), "held for the new identity");
    assert_eq!(
        status(&alice, &fourth).unwrap(),
        OutgoingStatus {
            state: OutgoingState::Sent,
            paths: paths(&[Path::Server]),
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
        alice.server_sent(&id, posts(&step)[0].1, at(10));
        ids.push(id);
    }
    // Bob confirms the first and the third: the second is missing.
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 3]), Path::Server, at(30_000));
    assert!(posts(&step).is_empty(), "too early: the copy may still be on its way");
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 3]), Path::Server, at(60_010));
    let [(posted, attempt, _)] = posts(&step).try_into().expect("sent again");
    assert_eq!(posted, ids[1]);
    alice.server_sent(&posted, attempt, at(60_015));
    // Nothing above the highest confirmed number counts as missing.
    let (fourth, step) = send(&mut alice, "y", at(60_020), &rng);
    alice.server_sent(&fourth, posts(&step)[0].1, at(60_030));
    let step = alice.on_ack(&ack_for(T0 as u64, &[1, 3]), Path::Server, at(200_000));
    assert!(posts(&step).iter().all(|(id, _, _)| *id != fourth));
}

#[test]
fn an_online_peer_gets_what_the_server_dropped() {
    let rng = SeededRng::new(30);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send(&mut alice, "x", at(1), &rng);
    alice.server_sent(&id, posts(&step)[0].1, at(2));
    assert!(alice.peer_online().actions.is_empty(), "on its way still");
    alice.check_retention(at(4 * DAY));
    let step = alice.peer_online();
    assert_eq!(posts(&step)[0].0, id);
}
