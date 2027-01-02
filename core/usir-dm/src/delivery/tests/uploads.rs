// SPDX-License-Identifier: AGPL-3.0-only

//! Messages with files that go through the server: it has to have the files
//! first.

use super::files::{image, send_image, state_of};
use super::*;

/// Alice, whose messages may go through the server, with a picture to send.
fn with_a_picture(rng: &SeededRng) -> (Delivery, MessageRecord) {
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (_, step) = send_image(&mut alice, 1000, at(1), rng);
    assert!(step.actions.is_empty(), "its files go first");
    let [record] = inserted(&step).try_into().expect("the picture");
    (alice, record)
}

/// The content of a message whose files the server has as `name`.
pub(super) fn there(record: &MessageRecord, name: &str) -> Value {
    let mut content = record.content.clone();
    content["file"] = json!({ "url": format!("mxc://hs/{name}") });
    content["info"]["thumbnail_file"] = json!({ "url": format!("mxc://hs/{name}-small") });
    content
}

/// The server has the files of a message as `name`.
fn upload(delivery: &mut Delivery, record: &MessageRecord, name: &str) -> Step {
    delivery.uploaded(&record.id, &there(record, name))
}

/// Those that wait for the server to have their files, if it may have any.
fn to_upload(delivery: &Delivery) -> Vec<&MessageId> {
    delivery.to_upload(ServerUse::Everything).collect()
}

fn needs_upload(delivery: &Delivery, id: &MessageId) -> bool {
    let mut unconfirmed = delivery.unconfirmed();
    unconfirmed.any(|message| message.id == *id && message.needs_upload)
}

/// The only post in `step`, which has to be of the message `id`, with its
/// files as `name`.
fn post_of(step: &Step, id: &MessageId, name: &str) -> (u64, Value) {
    let [(posted, attempt, content)] = posts(step).try_into().expect("one post");
    assert_eq!(posted, *id);
    assert_eq!(content["file"]["url"], format!("mxc://hs/{name}"));
    (attempt, content)
}

/// The server has the message with its files as `name`, since `now`.
fn put_there(delivery: &mut Delivery, record: &MessageRecord, name: &str, now: Timestamp) {
    let step = upload(delivery, record, name);
    let (attempt, _) = post_of(&step, &record.id, name);
    delivery.post_begins(attempt);
    took(delivery, attempt, now);
    assert_eq!(state_of(delivery, &record.id), OutgoingState::Sent);
}

/// Sets up a channel that takes files up to `limit` bytes, whose peer has
/// received nothing.
fn on_a_channel(delivery: &mut Delivery, limit: u64, now: Timestamp) -> Step {
    delivery.channel_opened(Path::Relayed);
    let mut step = delivery.set_file_limit(limit);
    let summary = delivery.on_summary(&Summary::default(), now);
    step.mutations.extend(summary.mutations);
    step.actions.extend(summary.actions);
    step
}

#[test]
fn the_server_gets_the_files_first() {
    let rng = SeededRng::new(60);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    assert_eq!(to_upload(&alice), [id]);
    assert!(needs_upload(&alice, id));
    assert!(!alice.waits_for_peer(), "the server helps");
    // The next one need not wait for that.
    let (text, step) = send(&mut alice, "look at this", at(2), &rng);
    let [(posted, first, content)] = posts(&step).try_into().expect("one post");
    assert_eq!((&posted, &content[DM_KEY]["seq"]), (&text, &json!(1)));
    assert!(!needs_upload(&alice, &text));
    alice.post_begins(first);

    // That does not hurry the one before it.
    let step = upload(&mut alice, &picture, "one");
    assert!(posts(&step).is_empty() && to_upload(&alice).is_empty());
    assert_eq!(replaced(&step), None, "nobody sees them yet");
    assert!(!needs_upload(&alice, id));
    let step = took(&mut alice, first, at(3));
    let (attempt, content) = post_of(&step, id, "one");
    assert_eq!(content[DM_KEY]["seq"], json!(2));
    alice.post_begins(attempt);
    took(&mut alice, attempt, at(4));
    assert_eq!(state_of(&alice, id), OutgoingState::Sent);
    assert!(to_upload(&alice).is_empty(), "it has them");
    assert!(needs_upload(&alice, id), "but not those of another copy");
}

#[test]
fn files_keep_off_the_server_like_their_message() {
    let rng = SeededRng::new(61);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    alice.set_server_use(ServerUse::Exceptions);
    let under = |alice: &Delivery, server| alice.to_upload(server).count();
    assert_eq!(under(&alice, ServerUse::Exceptions), 0);
    assert!(alice.waits_for_peer());
    alice.set_exception(id, true);
    assert_eq!(under(&alice, ServerUse::Exceptions), 1);
    assert_eq!(under(&alice, ServerUse::Receipts), 0);
    assert!(!alice.waits_for_peer());
    // Also when the user thinks better of it before the message goes.
    let step = upload(&mut alice, &picture, "one");
    let (attempt, _) = post_of(&step, id, "one");
    alice.set_exception(id, false);
    assert!(!alice.has_begun(attempt) && alice.posting().is_none());
    assert_eq!(under(&alice, ServerUse::Exceptions), 0);
    // The server still has them when the user does not mind after all.
    post_of(&alice.set_exception(id, true), id, "one");

    alice.peer_identity_changed();
    assert_eq!(alice.posting(), None);
    alice.not_uploaded(id);
    assert!(to_upload(&alice).is_empty(), "nothing goes at all");
    alice.peer_identity_confirmed(at(2));
    assert_eq!(to_upload(&alice), [id]);
}

#[test]
fn files_go_on_a_channel_that_takes_them_and_not_to_the_server() {
    let rng = SeededRng::new(62);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    // Nobody has said yet what the relays take.
    alice.channel_opened(Path::Relayed);
    assert!(to_upload(&alice).is_empty());
    let step = alice.set_file_limit(999);
    assert_eq!((msgs(&step), to_upload(&alice)), (vec![], vec![id]));
    // Neither does one that is ready begin in that moment.
    post_of(&upload(&mut alice, &picture, "one"), id, "one");
    alice.channel_opened(Path::Relayed);
    assert_eq!(alice.posting(), None);
    assert!(posts(&alice.retry()).is_empty());
    post_of(&alice.set_file_limit(999), id, "one");

    let step = alice.channel_opened(Path::Relayed);
    assert!(msgs(&step).is_empty());
    let step = alice.set_file_limit(1000);
    let [msg] = msgs(&step).try_into().expect("the picture");
    let body: Value = serde_json::from_slice(&msg.body).unwrap();
    assert_eq!(
        body,
        Value::Object(image(1000)),
        "the peer gets the files from this phone"
    );
    assert_eq!(state_of(&alice, id), OutgoingState::Transferring);
    assert_eq!(alice.posting(), None);
    // When the channel breaks the server has them already.
    post_of(&alice.channel_closed(), id, "one");
}

/// Otherwise a file that the relays do not take would begin anew each time
/// that a channel comes.
#[test]
fn files_on_their_way_go_on_until_a_channel_takes_them() {
    let rng = SeededRng::new(66);
    let (mut alice, picture) = with_a_picture(&rng);
    let goes_on = |alice: &Delivery| alice.is_to_upload(&picture.id, ServerUse::Everything);
    assert!(goes_on(&alice));
    assert!(!alice.is_to_upload(&picture.id, ServerUse::Exceptions));
    alice.channel_opened(Path::Relayed);
    assert!(to_upload(&alice).is_empty() && goes_on(&alice), "none begins");
    alice.set_file_limit(999);
    assert!(goes_on(&alice));

    alice.channel_opened(Path::Relayed);
    alice.set_file_limit(1000);
    assert!(!goes_on(&alice), "the channel has it");
    alice.channel_closed();
    assert!(goes_on(&alice));
    upload(&mut alice, &picture, "one");
    assert!(!goes_on(&alice), "all of them are there");
    alice.not_uploaded(&picture.id);
    assert!(goes_on(&alice));
    take_back(&mut alice, &picture);
    assert!(!goes_on(&alice), "nobody wants them any more");
}

#[test]
fn a_copy_on_the_server_does_when_the_channel_breaks() {
    let rng = SeededRng::new(63);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    put_there(&mut alice, &picture, "one", at(10));
    let (text, step) = send(&mut alice, "nice?", at(11), &rng);
    took(&mut alice, posts(&step)[0].1, at(12));

    // The peer is there and has neither: both go on the channel too.
    let step = on_a_channel(&mut alice, 1000, at(20));
    let sent: Vec<_> = msgs(&step).into_iter().map(|msg| msg.message_id).collect();
    assert_eq!(sent, [id.to_string(), text.to_string()]);
    assert_eq!(
        state_of(&alice, id),
        OutgoingState::Sent,
        "it left this phone before, all of its files too"
    );
    // A new copy of the text costs nothing. That of the picture is there.
    let step = alice.channel_closed();
    let [(posted, attempt, _)] = posts(&step).try_into().expect("one post");
    assert_eq!(posted, text);
    took(&mut alice, attempt, at(21));
    assert_eq!(state_of(&alice, id), OutgoingState::Sent);
    assert!(to_upload(&alice).is_empty());

    // A channel that does not take it leaves it there.
    let step = on_a_channel(&mut alice, 999, at(30));
    assert_eq!(msgs(&step).len(), 1);
    assert_eq!(state_of(&alice, id), OutgoingState::Sent);
    // Neither does one before it said so.
    alice.channel_opened(Path::Relayed);
    assert!(
        msgs(&alice.on_summary(&Summary::default(), at(31)))
            .iter()
            .all(|msg| msg.message_id != id.as_str())
    );
    let step = alice.set_file_limit(1000);
    assert_eq!(msgs(&step)[0].message_id, id.to_string());
    // The server drops it meanwhile, so this has to begin anew.
    let step = alice.check_retention(at(10 + 3 * DAY + 1));
    assert!(step.actions.is_empty());
    alice.channel_closed();
    assert_eq!(state_of(&alice, id), OutgoingState::Pending);
    assert_eq!(to_upload(&alice), [id]);
}

#[test]
fn a_copy_that_is_lost_needs_the_files_again() {
    let rng = SeededRng::new(64);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    put_there(&mut alice, &picture, "one", at(10));
    // The server dropped it. It waits for the peer, whatever else there is.
    alice.check_retention(at(10 + 3 * DAY));
    assert_eq!(state_of(&alice, id), OutgoingState::Sent);
    alice.check_retention(at(11 + 3 * DAY));
    assert_eq!(state_of(&alice, id), OutgoingState::NotReceived);
    alice.retry();
    assert!(to_upload(&alice).is_empty());
    assert!(alice.peer_online().actions.is_empty());
    assert_eq!(to_upload(&alice), [id]);
    put_there(&mut alice, &picture, "two", at(3 * DAY));

    // The peer got what came later, but not this.
    let (_, step) = send(&mut alice, "nice?", at(3 * DAY), &rng);
    took(&mut alice, posts(&step)[0].1, at(3 * DAY));
    let skips = ack_for(T0 as u64, &[2]);
    alice.on_ack(&skips, Path::Server, at(3 * DAY + 59_999));
    assert!(to_upload(&alice).is_empty());
    alice.on_ack(&skips, Path::Server, at(3 * DAY + 60_000));
    assert_eq!(to_upload(&alice), [id]);
    // Also when it was on a channel since.
    assert_eq!(msgs(&on_a_channel(&mut alice, 1000, at(3 * DAY + 60_000))).len(), 1);
    alice.channel_closed();
    assert_eq!(to_upload(&alice), [id]);
    put_there(&mut alice, &picture, "three", at(3 * DAY + 60_000));

    // Another phone cannot read that one.
    alice.set_peer_device(DeviceId::new("BOBPHONE"), at(4 * DAY));
    assert!(to_upload(&alice).is_empty(), "nobody knew of the first one");
    alice.set_peer_device(DeviceId::new("NEWPHONE"), at(4 * DAY));
    assert_eq!(to_upload(&alice), [id]);
    let (attempt, _) = post_of(&upload(&mut alice, &picture, "four"), id, "four");
    // What no copy has yet goes with the next one, whatever its number.
    let step = alice.set_peer_device(DeviceId::new("NEWERPHONE"), at(4 * DAY));
    let (anew, content) = post_of(&step, id, "four");
    assert_ne!(anew, attempt);
    assert_eq!(content[DM_KEY]["epoch"], json!(alice.epoch()));
}

#[test]
fn the_server_may_have_let_go_of_the_files() {
    let rng = SeededRng::new(65);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    let step = upload(&mut alice, &picture, "one");
    post_of(&step, id, "one");
    let (text, step) = send(&mut alice, "nice?", at(2), &rng);
    assert!(posts(&step).is_empty());
    // The others do not wait for that either.
    let step = alice.not_uploaded(id);
    let [(posted, ..)] = posts(&step).try_into().expect("the next one");
    assert_eq!(posted, text);
    assert_eq!(to_upload(&alice), [id]);
    upload(&mut alice, &picture, "two");
    assert!(!needs_upload(&alice, id));
    // Of what is not there any more, or never was, nothing is known.
    let other = MessageRecord {
        id: MessageId::generate(at(3), &rng),
        ..picture.clone()
    };
    assert_eq!(upload(&mut alice, &other, "three"), Step::default());
    assert_eq!(alice.not_uploaded(&other.id), Step::default());
    take_back(&mut alice, &picture);
    assert_eq!(upload(&mut alice, &picture, "three"), Step::default());
}

#[test]
fn a_sync_makes_up_for_a_lost_answer() {
    let rng = SeededRng::new(66);
    let (alice, picture) = with_a_picture(&rng);
    let lost = |alice: &mut Delivery| {
        let (attempt, content) = post_of(&upload(alice, &picture, "one"), &picture.id, "one");
        alice.post_begins(attempt);
        (attempt, content)
    };
    let own = |content: Value, event: &str| from_room(content, event, "ALICEPHONE");
    let is_there = |alice: &Delivery, event: &str| {
        let status = status(alice, &picture.id).expect("nobody has confirmed it");
        assert_eq!(status.events, [EventId::new(event)]);
        assert_eq!((status.state, alice.posting()), (OutgoingState::Sent, None));
        assert!(to_upload(alice).is_empty());
    };

    // Before the answer, which says nothing new then, or after an error.
    let mut before = alice.clone();
    let (attempt, content) = lost(&mut before);
    before.on_own_msg(&own(content, "$1"), at(5));
    is_there(&before, "$1");
    assert_eq!(took(&mut before, attempt, at(6)), Step::default());
    assert_eq!(before.post_failed(attempt, true), Step::default());
    assert_eq!(before.next_expiry(), Some(at(5 + 3 * DAY + 1)), "since then");

    let mut after = alice.clone();
    let (attempt, content) = lost(&mut after);
    after.post_failed(attempt, true);
    assert!(after.posting().is_some());
    let copy = own(content.clone(), "$1");
    after.on_own_msg(&copy, at(5));
    is_there(&after, "$1");
    assert_eq!(after.on_own_msg(&copy, at(5)), Step::default(), "once is enough");

    // The app ended in between.
    let mut ended = alice.clone();
    let (attempt, content) = lost(&mut ended);
    let saved = state_bytes(&ended.post_failed(attempt, true), &ended.chat().conversation.clone());
    let load = |saved: &[u8]| {
        Delivery::load(alice_chat(), DeliveryConfig::default(), saved, at(9))
            .unwrap()
            .0
    };
    let mut ended = load(&saved);
    ended.on_own_msg(&own(content.clone(), "$1"), at(5));
    is_there(&ended, "$1");
    // What the server has counts after a restart as well, on a channel too.
    let step = on_a_channel(&mut ended, 1000, at(10));
    assert_eq!(msgs(&step).len(), 1);
    is_there(&load(&state_bytes(&step, &ended.chat().conversation.clone())), "$1");

    // On a channel meanwhile, which breaks.
    let mut channel = alice.clone();
    let (attempt, content) = lost(&mut channel);
    channel.post_failed(attempt, true);
    assert_eq!(msgs(&on_a_channel(&mut channel, 1000, at(4))).len(), 1);
    assert_eq!(state_of(&channel, &picture.id), OutgoingState::Transferring);
    channel.on_own_msg(&own(content, "$1"), at(5));
    assert!(needs_upload(&channel, &picture.id), "they go with that copy");
    channel.channel_closed();
    is_there(&channel, "$1");
}

#[test]
fn what_the_server_dropped_goes_on_a_channel_that_takes_it() {
    let rng = SeededRng::new(72);
    let (mut alice, picture) = with_a_picture(&rng);
    put_there(&mut alice, &picture, "one", at(10));
    alice.check_retention(at(11 + 3 * DAY));
    // Nobody lets it go to the server any more, but the peer is there now.
    alice.set_server_use(ServerUse::Nothing);
    assert!(msgs(&alice.channel_opened(Path::Direct)).is_empty());
    let step = alice.set_file_limit(1000);
    assert_eq!(msgs(&step)[0].message_id, picture.id.to_string());
}

#[test]
fn only_what_the_phone_would_post_now_counts() {
    let rng = SeededRng::new(67);
    let (mut alice, picture) = with_a_picture(&rng);
    let (attempt, content) = post_of(&upload(&mut alice, &picture, "one"), &picture.id, "one");
    alice.post_begins(attempt);
    let own = |content: &Value| from_room(content.clone(), "$1", "ALICEPHONE");
    let others: [fn(&mut Value); 3] = [
        |fields| fields["seq"] = json!(2),
        |fields| fields["epoch"] = json!(T0 - 1),
        |fields| fields["id"] = json!("019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e"),
    ];
    // Its files went there once more since, as the server let go of these.
    let mut elsewhere = content.clone();
    elsewhere["file"] = json!({ "url": "mxc://hs/before" });
    assert_eq!(alice.on_own_msg(&own(&elsewhere), at(5)), Step::default());
    for change in others {
        let mut content = content.clone();
        change(&mut content[DM_KEY]);
        assert_eq!(alice.on_own_msg(&own(&content), at(5)), Step::default());
    }
    // A new epoch began while it was on its way.
    alice.set_peer_device(DeviceId::new("BOBPHONE"), at(3));
    alice.set_peer_device(DeviceId::new("NEWPHONE"), at(4));
    assert_eq!(alice.on_own_msg(&own(&content), at(5)), Step::default());
    // It is only one more to know of. The next one takes the files along.
    alice.on_copy(&picture, None, &EventId::new("$1"));
    let attempt = alice.posting().expect("the next one").attempt;
    alice.post_begins(attempt);
    took(&mut alice, attempt, at(6));
    let status = status(&alice, &picture.id).unwrap();
    assert_eq!(status.events, [EventId::new("$1"), copy(attempt)]);
    assert!(needs_upload(&alice, &picture.id));
}

#[test]
fn a_sync_makes_up_for_the_lost_answer_of_a_text_too() {
    let rng = SeededRng::new(68);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (first, step) = send(&mut alice, "one", at(1), &rng);
    let [(_, attempt, content)] = posts(&step).try_into().expect("one post");
    alice.post_begins(attempt);
    let (second, _) = send(&mut alice, "two", at(2), &rng);
    alice.post_failed(attempt, true);
    let step = alice.on_own_msg(&from_room(content.clone(), "$1", "ALICEPHONE"), at(3));
    let [(posted, attempt, _)] = posts(&step).try_into().expect("the next one");
    assert_eq!(posted, second);
    assert_eq!(state_of(&alice, &first), OutgoingState::Sent);
    // On a channel it is another matter: a new copy is cheap, and may come
    // across where the first did not.
    took(&mut alice, attempt, at(4));
    let step = on_a_channel(&mut alice, 0, at(5));
    assert_eq!(msgs(&step).len(), 2);
    alice.on_own_msg(&from_room(content, "$other", "ALICEPHONE"), at(6));
    let [(posted, ..)] = posts(&alice.channel_closed()).try_into().expect("one post");
    assert_eq!(posted, first);
}

#[test]
fn a_message_goes_without_a_trace_as_long_as_only_its_files_left() {
    let rng = SeededRng::new(69);
    let (mut alice, picture) = with_a_picture(&rng);
    upload(&mut alice, &picture, "one");
    let step = take_back(&mut alice, &picture);
    let is_gone = |mutation: &Mutation| matches!(mutation, Mutation::DeleteMessage { .. });
    assert!(step.mutations.iter().any(is_gone));
    assert_eq!((alice.posting(), alice.unconfirmed().count()), (None, 0));
    assert!(!alice.owes_recall());
}

#[test]
fn a_backup_does_not_bring_what_is_on_the_server() {
    let rng = SeededRng::new(70);
    let (mut alice, picture) = with_a_picture(&rng);
    let step = upload(&mut alice, &picture, "one");
    let (attempt, _) = post_of(&step, &picture.id, "one");
    let (mut from_old_phone, _) = imported(None, &saved(&step), ImportSource::OldPhone, at(5));
    from_old_phone.set_server_use(ServerUse::Everything);
    assert_eq!(to_upload(&from_old_phone), [&picture.id], "only that phone knows");
    // The server took it lately, so it goes again by itself.
    alice.post_begins(attempt);
    let step = took(&mut alice, attempt, at(4));
    let (mut from_file, _) = imported(None, &saved(&step), ImportSource::File, at(5));
    from_file.set_server_use(ServerUse::Everything);
    assert_eq!(to_upload(&from_file), [&picture.id]);
}

#[test]
fn the_longest_message_fits_the_server_with_its_places() {
    let rng = SeededRng::new(71);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let mut content = image(1000);
    let rest = serde_json::to_vec(&content).unwrap().len() - "a.jpg".len();
    content["body"] = "x".repeat(MAX_CONTENT_LEN - rest).into();
    let quoted = MessageId::generate(at(0), &rng);
    let (_, step) = alice.send(content, Some(quoted), at(1), &rng).unwrap();
    let [picture] = inserted(&step).try_into().expect("the picture");
    // As long as they can be: an address has at most 255 bytes.
    let file = json!({
        "v": "v2",
        "url": "x".repeat(255),
        "key": { "kty": "oct", "alg": "A256CTR", "ext": true, "k": "x".repeat(43), "key_ops": ["encrypt", "decrypt"] },
        "iv": "x".repeat(22),
        "hashes": { "sha256": "x".repeat(43) },
    });
    let mut there = picture.content.clone();
    there["file"] = file.clone();
    there["info"]["thumbnail_file"] = file;
    let step = alice.uploaded(&picture.id, &there);
    let event = json!({ "type": MSG, "room_id": "!".repeat(255), "content": posts(&step)[0].2 });
    let encrypted = (event.to_string().len() + 128) * 4 / 3 + 4 * 1024;
    assert!(encrypted <= 65_536, "{encrypted} bytes in the room");
}
