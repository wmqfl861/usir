// SPDX-License-Identifier: AGPL-3.0-only

//! Messages whose files take long on the channel: the server gets them too.

use super::files::{send_image, state_of};
use super::uploads::there;
use super::*;

/// Alice, who may use the server, on a channel that takes any file, and a
/// picture there.
fn with_a_picture(rng: &SeededRng) -> (Delivery, MessageRecord) {
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    alice.channel_opened(Path::Direct);
    alice.set_file_limit(u64::MAX);
    alice.on_summary(&bob().summary(), at(0));
    let (_, step) = send_image(&mut alice, 1000, at(1), rng);
    assert_eq!(msgs(&step).len(), 1);
    let [record] = inserted(&step).try_into().expect("the picture");
    (alice, record)
}

/// The messages whose files the server is to get now.
fn to_upload(delivery: &Delivery) -> Vec<MessageId> {
    let server = delivery.server_use();
    let ids: Vec<_> = delivery.to_upload(server).cloned().collect();
    assert!(ids.iter().all(|id| delivery.is_to_upload(id, server)));
    ids
}

fn posted(step: &Step) -> Vec<MessageId> {
    posts(step).into_iter().map(|(id, _, _)| id).collect()
}

#[test]
fn a_message_goes_to_the_server_beside_its_channel() {
    let rng = SeededRng::new(70);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    assert_eq!(to_upload(&alice), []);
    let step = alice.go_beside(id, true);
    assert!(step.actions.is_empty(), "the files go first");
    assert_eq!(to_upload(&alice), [id.clone()]);
    let step = alice.uploaded(id, &there(&picture, "one"));
    assert_eq!(posted(&step), [id.clone()]);
    assert_eq!(to_upload(&alice), []);
    // It is still on its way for the app, whatever happens to the copy.
    assert_eq!(state_of(&alice, id), OutgoingState::Transferring);
    let (_, attempt, _) = posts(&step).remove(0);
    alice.post_begins(attempt);
    assert_eq!(state_of(&alice, id), OutgoingState::Transferring);
    took(&mut alice, attempt, at(2));
    let both = OutgoingStatus {
        events: vec![copy(attempt)],
        ..status_with(OutgoingState::Sent, &[Path::Direct, Path::Server])
    };
    assert_eq!(status(&alice, id), Some(both.clone()));
    // Once is enough.
    assert!(alice.go_beside(id, true).actions.is_empty());
    assert_eq!(to_upload(&alice), []);
    assert_eq!(status(&alice, id), Some(both));
}

#[test]
fn the_channel_may_do_after_all() {
    let rng = SeededRng::new(71);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    alice.go_beside(id, true);
    alice.go_beside(id, false);
    assert_eq!(to_upload(&alice), []);
    // The files had got there before anybody could stop them: the copy costs
    // nothing more.
    alice.go_beside(id, true);
    let step = alice.uploaded(id, &there(&picture, "one"));
    assert_eq!(posted(&step), [id.clone()]);
    assert!(alice.go_beside(id, false).actions.is_empty());
    assert_eq!(alice.posting().map(|post| post.id), Some(id.clone()));
}

#[test]
fn a_message_follows_its_files_when_its_turn_comes() {
    let rng = SeededRng::new(75);
    let (mut alice, first) = with_a_picture(&rng);
    let (_, step) = send_image(&mut alice, 1000, at(2), &rng);
    let [second] = inserted(&step).try_into().expect("the picture");
    let mut go = |picture: &MessageRecord, name| {
        alice.go_beside(&picture.id, true);
        alice.uploaded(&picture.id, &there(picture, name))
    };
    let step = go(&first, "one");
    let (_, attempt, _) = posts(&step).remove(0);
    assert!(posts(&go(&second, "two")).is_empty(), "one goes after the other");
    alice.post_begins(attempt);
    // Its files are there, so it need not stay on the channel alone.
    alice.go_beside(&second.id, false);
    assert_eq!(posted(&took(&mut alice, attempt, at(3))), [second.id]);
}

#[test]
fn a_server_that_is_no_help_gets_no_more() {
    let rng = SeededRng::new(76);
    let (mut alice, first) = with_a_picture(&rng);
    let mut another = || {
        let (_, step) = send_image(&mut alice, 1000, at(2), &rng);
        let [record] = inserted(&step).try_into().expect("the picture");
        record
    };
    let (second, third) = (another(), another());
    for picture in [&first, &second, &third] {
        alice.go_beside(&picture.id, true);
    }
    assert_eq!(to_upload(&alice).len(), 3);
    let (_, attempt, _) = posts(&alice.uploaded(&first.id, &there(&first, "one"))).remove(0);
    alice.post_begins(attempt);
    alice.uploaded(&second.id, &there(&second, "two"));
    assert!(alice.stay_on_channel().actions.is_empty());
    assert_eq!(to_upload(&alice), []);
    // What is there costs nothing more.
    assert_eq!(posted(&took(&mut alice, attempt, at(3))), [second.id]);
    // Another word is another matter.
    alice.go_beside(&third.id, true);
    assert_eq!(to_upload(&alice), [third.id]);
}

#[test]
fn files_that_the_server_has_are_no_reason_to_go_beside() {
    let rng = SeededRng::new(74);
    let mut alice = alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, step) = send_image(&mut alice, 1000, at(1), &rng);
    let [picture] = inserted(&step).try_into().expect("the picture");
    let step = alice.uploaded(&id, &there(&picture, "one"));
    assert_eq!(posted(&step), [id.clone()]);
    // The channel is there before the post has begun.
    alice.channel_opened(Path::Direct);
    alice.set_file_limit(u64::MAX);
    alice.on_summary(&bob().summary(), at(2));
    assert_eq!(state_of(&alice, &id), OutgoingState::Transferring);
    assert!(alice.go_beside(&id, false).actions.is_empty());
    assert_eq!(alice.posting(), None);
    // When they are to go there, they need not go again.
    assert_eq!(posted(&alice.go_beside(&id, true)), [id]);
}

#[test]
fn another_channel_begins_anew() {
    let rng = SeededRng::new(72);
    let (mut alice, picture) = with_a_picture(&rng);
    let id = &picture.id;
    alice.go_beside(id, true);
    alice.channel_closed();
    assert_eq!(to_upload(&alice), [id.clone()], "there is no other way now");
    let step = alice.channel_opened(Path::Direct);
    assert!(msgs(&step).is_empty(), "nobody knows yet what it takes");
    assert_eq!(msgs(&alice.set_file_limit(u64::MAX)).len(), 1);
    assert_eq!(to_upload(&alice), []);
    // The app that ends forgets it as well.
    let step = alice.go_beside(id, true);
    let mut alice = loaded(&saved(&step), at(3));
    alice.set_server_use(ServerUse::Everything);
    alice.channel_opened(Path::Direct);
    alice.set_file_limit(u64::MAX);
    alice.on_summary(&bob().summary(), at(3));
    assert_eq!(to_upload(&alice), []);
}

#[test]
fn only_what_the_channel_alone_has_goes_beside_it() {
    let rng = SeededRng::new(73);
    let (mut alice, picture) = with_a_picture(&rng);
    let (text, _) = send(&mut alice, "1", at(2), &rng);
    assert!(alice.go_beside(&text, true).actions.is_empty(), "it has no files");
    assert!(alice.go_beside(&MessageId::new("nobody's"), true).actions.is_empty());
    // The server may not have it.
    for server in [ServerUse::Recalls, ServerUse::Receipts, ServerUse::Nothing] {
        alice.set_server_use(server);
        alice.go_beside(&picture.id, true);
        assert_eq!(to_upload(&alice), [], "{server:?}");
    }
    alice.set_server_use(ServerUse::Everything);
    assert_eq!(to_upload(&alice), [picture.id]);

    // One that waits for a channel goes the usual way.
    let mut alice = super::alice();
    alice.set_server_use(ServerUse::Everything);
    let (id, _) = send_image(&mut alice, 1000, at(1), &rng);
    alice.go_beside(&id, true);
    alice.channel_opened(Path::Direct);
    alice.set_file_limit(u64::MAX);
    alice.on_summary(&bob().summary(), at(2));
    assert_eq!(state_of(&alice, &id), OutgoingState::Transferring);
    assert_eq!(to_upload(&alice), []);
}
