// SPDX-License-Identifier: AGPL-3.0-only

//! Messages with files: when they go, and when they have arrived.

use super::*;

const MIB: u64 = 1 << 20;

/// How many bytes the small version of an image has here.
const SMALL: u64 = 100;

/// The content of an image of `size` bytes, with a small version.
fn image(size: u64) -> Map<String, Value> {
    let hash = "n4bQgYhMfWWaL+qgxVrQFaO/TxsrC4Is0V1sFbDwCgg";
    let Value::Object(content) = json!({
        "msgtype": "m.image",
        "body": "a.jpg",
        "info": {
            "size": size,
            "org.usir.sha256": hash,
            "thumbnail_info": { "size": SMALL, "org.usir.sha256": hash },
        },
    }) else {
        unreachable!()
    };
    content
}

fn send_image(delivery: &mut Delivery, size: u64, now: Timestamp, rng: &SeededRng) -> (MessageId, Step) {
    delivery.send(image(size), None, now, rng).expect("valid content")
}

/// The messages whose files the peer has, by `step`.
fn arrived(step: &Step) -> Vec<&MessageId> {
    let arrived = step.actions.iter().filter_map(|action| match action {
        Action::FilesArrived(id) => Some(id),
        _ => None,
    });
    arrived.collect()
}

/// The only message in `step`, as it comes to `to`.
fn message_in(step: &Step, to: &Delivery) -> IncomingMsg {
    let [msg] = msgs(step).try_into().expect("one message");
    IncomingMsg::from_frame(&msg, &peer_device(to)).expect("a valid Msg")
}

fn state_of(delivery: &Delivery, id: &MessageId) -> OutgoingState {
    status(delivery, id).expect("nobody has confirmed it").state
}

/// Two phones with a channel between them that takes any file.
fn on_a_channel() -> (Delivery, Delivery) {
    let (mut alice, mut bob) = (alice(), bob());
    let (from_alice, from_bob) = (alice.channel_opened(Path::Direct), bob.channel_opened(Path::Direct));
    cross(&from_alice, &mut bob, Path::Direct, at(1));
    cross(&from_bob, &mut alice, Path::Direct, at(1));
    alice.set_file_limit(u64::MAX);
    bob.set_file_limit(u64::MAX);
    (alice, bob)
}

#[test]
fn a_message_waits_for_a_channel_that_takes_its_files() {
    let rng = SeededRng::new(40);
    let mut alice = alice();
    let (picture, _) = send_image(&mut alice, 5 * MIB, at(1), &rng);
    let largest = alice.unconfirmed().next().expect("the picture").largest_file;
    assert_eq!(largest, Some(5 * MIB), "not the small version");
    assert!(alice.set_file_limit(u64::MAX).actions.is_empty(), "there is no channel");
    // Nobody has said yet what the relays take. The others need not wait.
    let step = alice.channel_opened(Path::Relayed);
    assert_eq!((alice.file_limit(), msgs(&step)), (None, vec![]));
    let (text, step) = send(&mut alice, "look at this", at(2), &rng);
    assert_eq!(msgs(&step).len(), 1);
    assert_eq!(state_of(&alice, &text), OutgoingState::Sent);
    // Too large for this one: it waits, but not for the peer to be there.
    assert!(msgs(&alice.set_file_limit(5 * MIB - 1)).is_empty());
    assert_eq!(state_of(&alice, &picture), OutgoingState::Pending);
    assert!(alice.has_waiting() && !alice.waits_for_peer());
    // The next one takes it.
    alice.channel_closed();
    assert!(alice.waits_for_peer());
    alice.channel_opened(Path::Relayed);
    let step = alice.set_file_limit(5 * MIB);
    let [msg] = msgs(&step).try_into().expect("the picture");
    assert_eq!((msg.message_id, msg.seq), (picture.to_string(), 2));
    assert_eq!(
        status(&alice, &picture),
        Some(status_with(OutgoingState::Transferring, &[Path::Relayed]))
    );
    assert!(!alice.has_waiting());
}

#[test]
fn messages_with_files_keep_off_the_server() {
    let rng = SeededRng::new(41);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (picture, step) = send_image(&mut alice, 1, at(1), &rng);
    assert!(step.actions.is_empty());
    assert!(alice.waits_for_peer(), "only a channel helps");
    let step = alice.set_exception(&picture, true);
    assert!(step.actions.is_empty());
    // It does not hold up the others.
    let (text, step) = send(&mut alice, "later", at(2), &rng);
    let [(posted, ..)] = posts(&step).try_into().expect("one post");
    assert_eq!(posted, text);
}

#[test]
fn a_message_counts_once_its_files_are_there() {
    let rng = SeededRng::new(42);
    let (mut alice, mut bob) = on_a_channel();
    let (picture, step) = send_image(&mut alice, 1, at(10), &rng);
    let came = bob.on_msg_without_files(message_in(&step, &bob), Path::Direct, at(11));
    let [stored] = inserted(&came).try_into().expect("he sees it at once");
    assert_eq!(stored.id, picture);
    assert!(came.actions.is_empty(), "and confirms nothing");
    assert_eq!(bob.coming().collect::<Vec<_>>(), [&picture]);

    // What comes behind it is confirmed without it.
    let (_, step) = send(&mut alice, "nice?", at(12), &rng);
    let came = bob.on_msg(message_in(&step, &bob), Path::Direct, at(13));
    assert_eq!(acks(&came), [ack_for(T0 as u64, &[2])]);
    let step = cross(&came, &mut alice, Path::Direct, at(14)).remove(0);
    assert!(arrived(&step).is_empty());
    assert_eq!(state_of(&alice, &picture), OutgoingState::Transferring);

    let came = bob.on_files(&picture);
    assert_eq!(acks(&came), [ack_for(T0 as u64, &[1, 2])]);
    assert_eq!(bob.coming().count(), 0);
    assert_eq!(bob.on_files(&picture), Step::default(), "once is enough");
    let step = cross(&came, &mut alice, Path::Direct, at(15)).remove(0);
    assert_eq!(arrived(&step), [&picture]);
    let conversation = alice.chat().conversation.clone();
    assert_eq!(
        status_in(&step, &conversation, &picture),
        Some(status_with(OutgoingState::Delivered, &[Path::Direct]))
    );
    assert!(arrived(&cross(&came, &mut alice, Path::Direct, at(16)).remove(0)).is_empty());
}

#[test]
fn a_message_comes_again_until_its_files_are_there() {
    let rng = SeededRng::new(43);
    let (mut alice, mut bob) = on_a_channel();
    let (picture, step) = send_image(&mut alice, 1, at(10), &rng);
    bob.on_msg_without_files(message_in(&step, &bob), Path::Direct, at(11));
    let reopen = |alice: &mut Delivery, bob: &mut Delivery| {
        alice.channel_closed();
        bob.channel_closed();
        let (from_alice, from_bob) = (alice.channel_opened(Path::Direct), bob.channel_opened(Path::Direct));
        cross(&from_alice, bob, Path::Direct, at(20));
        let heard = cross(&from_bob, alice, Path::Direct, at(20)).remove(0);
        (heard, alice.set_file_limit(u64::MAX))
    };
    // The channel broke, and what is not here is not in the summary.
    let (heard, step) = reopen(&mut alice, &mut bob);
    assert!(arrived(&heard).is_empty());
    let again = message_in(&step, &bob);
    assert_eq!((&again.id, again.seq), (&picture, 1));
    assert!(
        bob.on_msg_without_files(again.clone(), Path::Direct, at(21))
            .actions
            .is_empty()
    );

    // The last piece comes with the end of the channel.
    bob.channel_closed();
    assert!(
        bob.on_files(&picture).actions.is_empty(),
        "there is no way for the receipt"
    );
    // A copy that was on its way says nothing new.
    bob.channel_opened(Path::Direct);
    let came = bob.on_msg_without_files(again, Path::Direct, at(22));
    assert_eq!(acks(&came), [ack_for(T0 as u64, &[1])]);
    assert_eq!(bob.coming().count(), 0);
    let (heard, step) = reopen(&mut alice, &mut bob);
    assert_eq!(arrived(&heard), [&picture]);
    assert!(msgs(&step).is_empty());
}

#[test]
fn a_message_that_waits_for_its_files_survives_a_restart() {
    let rng = SeededRng::new(44);
    let (mut alice, mut bob) = on_a_channel();
    let (picture, step) = send_image(&mut alice, 1, at(10), &rng);
    let conversation = bob.chat().conversation.clone();
    let came = bob.on_msg_without_files(message_in(&step, &bob), Path::Direct, at(11));
    let saved = state_bytes(&came, &conversation);
    let (mut bob, _) = Delivery::load(bob_chat(), DeliveryConfig::default(), &saved, at(12)).unwrap();
    assert_eq!(bob.coming().collect::<Vec<_>>(), [&picture]);
    bob.on_files(&picture);
    assert_eq!(bob.summary().received, Some(ack_for(T0 as u64, &[1])));
    // The sender knows after one how large the files are, the small one too.
    let saved = state_bytes(&step, &conversation);
    let (mut alice, _) = Delivery::load(alice_chat(), DeliveryConfig::default(), &saved, at(12)).unwrap();
    assert!(msgs(&alice.channel_opened(Path::Direct)).is_empty());
    assert!(msgs(&alice.set_file_limit(SMALL - 1)).is_empty());
    assert_eq!(msgs(&alice.set_file_limit(SMALL)).len(), 1);
}

#[test]
fn the_numbers_of_an_epoch_that_is_over_count_no_more() {
    let rng = SeededRng::new(45);
    let (mut alice, mut bob) = on_a_channel();
    let (picture, step) = send_image(&mut alice, 1, at(10), &rng);
    let first = message_in(&step, &bob);
    let forgets = [
        // The summary of a new epoch, a message in one, another phone.
        |bob: &mut Delivery, _: &IncomingMsg| {
            let summary = Summary {
                epoch: T0 as u64 + 1,
                ..Summary::default()
            };
            bob.on_summary(&summary, at(20))
        },
        |bob: &mut Delivery, first: &IncomingMsg| {
            let id = MessageId::generate(at(20), &SeededRng::new(46));
            let msg = IncomingMsg {
                id,
                epoch: T0 as u64 + 1,
                ..first.clone()
            };
            bob.on_msg(msg, Path::Direct, at(20))
        },
        |bob: &mut Delivery, _: &IncomingMsg| bob.set_peer_device(DeviceId::new("NEWPHONE"), at(20)),
    ];
    for forget in forgets {
        let mut bob = bob.clone();
        bob.set_peer_device(DeviceId::new("ALICEPHONE"), at(1));
        bob.on_msg_without_files(first.clone(), Path::Direct, at(11));
        assert_eq!(bob.coming().count(), 1);
        forget(&mut bob, &first);
        assert_eq!(bob.coming().count(), 0);
        let received = bob.summary().received;
        assert_eq!(bob.on_files(&picture), Step::default());
        assert_eq!(bob.summary().received, received);
    }
    // One from before that comes late does not count either.
    bob.on_summary(
        &Summary {
            epoch: T0 as u64 + 1,
            ..Summary::default()
        },
        at(20),
    );
    let came = bob.on_msg_without_files(first, Path::Direct, at(21));
    assert_eq!((inserted(&came).len(), bob.coming().count()), (1, 0));
}

#[test]
fn a_message_of_a_phone_that_the_peer_left_waits_for_nothing() {
    let rng = SeededRng::new(47);
    let (mut alice, mut bob) = on_a_channel();
    bob.set_peer_device(DeviceId::new("NEWPHONE"), at(2));
    let (_, step) = send_image(&mut alice, 1, at(10), &rng);
    let came = bob.on_msg_without_files(message_in(&step, &bob), Path::Direct, at(11));
    assert_eq!((inserted(&came).len(), bob.coming().count()), (1, 0));
}

#[test]
fn a_whole_copy_makes_up_for_the_files() {
    let rng = SeededRng::new(48);
    let (mut alice, mut bob) = on_a_channel();
    let (picture, step) = send_image(&mut alice, 1, at(10), &rng);
    let msg = message_in(&step, &bob);
    bob.set_peer_device(DeviceId::new("ALICEPHONE"), at(2));
    bob.on_msg_without_files(msg.clone(), Path::Direct, at(11));
    // From an epoch before, or from the phone before: that number does not
    // count, but the one of the first copy does.
    for device in ["ALICEPHONE", "OLDPHONE"] {
        let earlier = IncomingMsg {
            device: Some(DeviceId::new(device)),
            epoch: msg.epoch - 1,
            seq: 7,
            ..msg.clone()
        };
        let mut bob = bob.clone();
        let came = bob.on_msg(earlier, Path::Server, at(12));
        assert_eq!(acks(&came), [ack_for(T0 as u64, &[1])]);
        assert!(!bob.coming().any(|id| *id == picture));
    }
}

#[test]
fn a_message_that_is_taken_back_needs_no_files() {
    let rng = SeededRng::new(49);
    let (mut alice, mut bob) = on_a_channel();
    let (picture, step) = send_image(&mut alice, 1, at(10), &rng);
    let [sent] = inserted(&step).try_into().expect("the picture");
    let came = bob.on_msg_without_files(message_in(&step, &bob), Path::Direct, at(11));
    let [known] = inserted(&came).try_into().expect("the picture");
    let step = take_back(&mut alice, &sent);
    let [recall] = recalls(&step).try_into().expect("a recall");
    let came = bob.on_recall(&from_frame(&bob, &recall), Path::Direct, Some(&known), at(12));
    assert_eq!(bob.coming().count(), 0);
    assert_eq!(acks(&came), [ack_for(T0 as u64, &[1, 2])]);
    assert_eq!(bob.on_files(&picture), Step::default());
    // Nobody has to give the files up: they went with the message.
    let step = cross(&came, &mut alice, Path::Direct, at(13)).remove(0);
    assert!(arrived(&step).is_empty());
}

#[test]
fn a_message_from_a_backup_knows_its_files() {
    let rng = SeededRng::new(50);
    let (_, step) = send_image(&mut alice(), 5 * MIB, at(10), &rng);
    let [picture] = inserted(&step).try_into().expect("the picture");
    // The user lets it go, or it goes by itself: the server dropped it before
    // the peer had it.
    for status in [None, Some(status_with(OutgoingState::NotReceived, &[Path::Server]))] {
        let mut delivery = Delivery::without_state(alice_chat(), DeliveryConfig::default(), at(20));
        delivery.compare(vec![found(&picture, status)]);
        delivery.let_go(&picture.id);
        delivery.channel_opened(Path::Relayed);
        assert!(msgs(&delivery.set_file_limit(MIB)).is_empty());
        assert_eq!(msgs(&delivery.set_file_limit(5 * MIB)).len(), 1);
    }
}
