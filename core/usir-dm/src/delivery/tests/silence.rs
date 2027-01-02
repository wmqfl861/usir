// SPDX-License-Identifier: AGPL-3.0-only

//! Channels on which the peer confirms nothing: what the server gets too, and
//! when that ends.

use std::slice;

use super::files::send_image;
use super::*;

/// Alice, who may use the server, on a channel whose peer has greeted her.
fn on_a_channel() -> Delivery {
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    alice.channel_opened(Path::Direct);
    alice.on_summary(&bob().summary(), at(0));
    alice
}

/// The messages that `step` puts on the channel, and those that it gives to
/// the server.
fn ways(step: &Step) -> (Vec<String>, Vec<String>) {
    let on_channel = msgs(step).into_iter().map(|msg| msg.message_id).collect();
    let on_server = posts(step).into_iter().map(|(id, _, _)| id.to_string()).collect();
    (on_channel, on_server)
}

#[test]
fn what_is_on_a_silent_channel_goes_through_the_server_too() {
    let rng = SeededRng::new(60);
    let mut alice = on_a_channel();
    assert!(!alice.awaits_receipt(), "nothing is on it");
    let (first, _) = send(&mut alice, "1", at(1), &rng);
    let (second, step) = send(&mut alice, "2", at(2), &rng);
    assert_eq!(ways(&step), (vec![second.to_string()], vec![]));
    assert!(alice.awaits_receipt());
    let step = alice.channel_silent();
    assert!(!alice.awaits_receipt(), "nobody has to report that again");
    // One after the other, under the same numbers.
    assert_eq!(ways(&step), (vec![], vec![first.to_string()]));
    let (_, attempt, content) = posts(&step).remove(0);
    assert_eq!(content[DM_KEY]["seq"], json!(1));
    let sent = |on: &[Path]| Some(status_with(OutgoingState::Sent, on));
    assert_eq!(status(&alice, &second), sent(&[Path::Direct]));
    alice.post_begins(attempt);
    let step = took(&mut alice, attempt, at(3));
    assert_eq!(ways(&step), (vec![], vec![second.to_string()]), "the channel has it");
    assert_eq!(
        status(&alice, &first).unwrap().paths,
        paths(&[Path::Direct, Path::Server])
    );
    // What follows takes both ways at once, as soon as it is its turn there.
    let (third, step) = send(&mut alice, "3", at(4), &rng);
    assert_eq!(ways(&step), (vec![third.to_string()], vec![]));
    let attempt = alice.posting().expect("the second").attempt;
    alice.post_begins(attempt);
    let step = took(&mut alice, attempt, at(5));
    assert_eq!(ways(&step), (vec![], vec![third.to_string()]));
    // The channel breaks: the server has them, or is about to.
    assert_eq!(ways(&alice.channel_closed()), (vec![], vec![]));
    assert!(!alice.has_waiting());
}

#[test]
fn a_receipt_on_the_channel_ends_the_silence() {
    let rng = SeededRng::new(61);
    let mut alice = on_a_channel();
    let epoch = alice.epoch();
    send(&mut alice, "1", at(1), &rng);
    let [(_, attempt, _)] = posts(&alice.channel_silent()).try_into().unwrap();
    alice.post_begins(attempt);
    took(&mut alice, attempt, at(3));
    // One that comes through the server says nothing about the channel.
    alice.on_ack(&ack_for(epoch, &[1]), Path::Server, at(4));
    let (second, step) = send(&mut alice, "2", at(5), &rng);
    assert_eq!(ways(&step), (vec![second.to_string()], vec![second.to_string()]));
    // The post has not begun, and the channel has it.
    alice.on_ack(&ack_for(epoch, &[1]), Path::Direct, at(6));
    assert_eq!(alice.posting(), None);
    assert_eq!(
        status(&alice, &second),
        Some(status_with(OutgoingState::Sent, &[Path::Direct]))
    );
    assert!(alice.awaits_receipt());
    let (third, step) = send(&mut alice, "3", at(7), &rng);
    assert_eq!(ways(&step), (vec![third.to_string()], vec![]));
    // A new channel begins without a doubt as well.
    alice.channel_silent();
    alice.channel_opened(Path::Direct);
    assert!(alice.awaits_receipt());
    assert_eq!(alice.posting(), None);
}

#[test]
fn what_the_server_may_not_have_stays_on_a_silent_channel() {
    let rng = SeededRng::new(62);
    let mut alice = on_a_channel();
    alice.set_file_limit(u64::MAX);
    let (picture, step) = send_image(&mut alice, 1000, at(1), &rng);
    let [record] = inserted(&step).try_into().unwrap();
    assert!(!alice.awaits_receipt(), "its files take as long as they take");
    let (text, _) = send(&mut alice, "1", at(2), &rng);
    assert!(alice.awaits_receipt());
    let step = alice.channel_silent();
    assert_eq!(ways(&step), (vec![], vec![text.to_string()]));
    assert_eq!(alice.to_upload(ServerUse::Everything).next(), None);
    assert_eq!(status(&alice, &picture).unwrap().state, OutgoingState::Transferring);
    // The server may have its files all the same, from before the channel.
    assert_eq!(alice.uploaded(&picture, &record.content).actions, []);
    let attempt = alice.posting().expect("the text").attempt;
    alice.post_begins(attempt);
    let step = took(&mut alice, attempt, at(3));
    assert_eq!(ways(&step), (vec![], vec![picture.to_string()]));

    let mut alice = on_a_channel();
    alice.set_server_use(ServerUse::Recalls);
    let (id, step) = send(&mut alice, "1", at(1), &rng);
    assert!(!alice.awaits_receipt());
    assert_eq!(ways(&alice.channel_silent()), (vec![], vec![]));
    assert!(alice.channel_silent().actions.is_empty());
    // The settings do not keep it from taking a message back.
    alice.recall(&inserted(&step)[0], status(&alice, &id));
    assert!(alice.awaits_receipt() || alice.recalling().is_some());
}

#[test]
fn a_copy_from_the_server_is_confirmed_there_beside_a_channel() {
    let rng = SeededRng::new(63);
    let (mut alice, mut bob) = (alice(), bob());
    alice.set_server_use(ServerUse::Everything);
    bob.set_server_use(ServerUse::Everything);
    bob.channel_opened(Path::Direct);
    let (_, step) = send(&mut alice, "1", at(1), &rng);
    let (_, attempt, content) = posts(&step).remove(0);
    alice.post_begins(attempt);
    took(&mut alice, attempt, at(2));
    let step = bob.on_msg(from_room(content, "$e1", "ALICEPHONE"), Path::Server, at(2));
    let receipt = ack_for(alice.epoch(), &[1]);
    assert_eq!(acks(&step), slice::from_ref(&receipt));
    let [there] = to_device_acks(&step).try_into().expect("through the server too");
    assert_eq!(ack_from_content(&bob.chat().room_id, &there).unwrap(), receipt);
    bob.receipt_sent(&there);
    assert_eq!(bob.owed_receipt(), None);
    // What comes over the channel is confirmed on it alone.
    alice.on_ack(&receipt, Path::Server, at(3));
    alice.channel_opened(Path::Direct);
    let (_, step) = send(&mut alice, "2", at(4), &rng);
    let [step] = cross(&step, &mut bob, Path::Direct, at(5)).try_into().unwrap();
    assert_eq!(acks(&step), [ack_for(alice.epoch(), &[1, 2])]);
    assert!(to_device_acks(&step).is_empty());
}
