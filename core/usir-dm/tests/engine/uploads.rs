// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages that go through the server: there before the message,
//! and until they get there nothing else waits for them. How the other phone
//! gets them from there is in [`crate::downloads`].

use std::time::Duration;

use serde_json::Value;
use usir_dm::delivery::{OutgoingState, Path};
use usir_dm::engine::{FileState, OpenChat, Progress, WaitsFor};
use usir_media::State;
use usir_testkit::matrix::FileRequest;
use usir_testkit::transport::FakeRoute;
use usir_types::archive::MessageRecord;
use usir_types::error_codes::{USIR_MEDIA_QUOTA_EXCEEDED, USIR_MEDIA_TOO_LARGE};
use usir_types::matrix::{MatrixGateway, SyncItem};
use usir_types::media::MediaUri;
use usir_types::{Archive, ConversationId, ErrorKind, MessageId, Timestamp, UsirError};

use crate::channels::{HOUR, MINUTE, SECOND, apps_open, signals};
use crate::files::{
    Attached, KIB, MIB, clear, coming, connect, delivered, here, lose, records, send, set_route, too_large,
};
use crate::network::{Call, Fault, Gate};
use crate::world::{Phone, World, body_of, room_of, said, talking, through_server, waiting};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// What a phone that sends a message with one file asks the server for.
const ONE_FILE: [Call; 5] = [
    Call::ReserveFile,
    Call::DeclareFile,
    Call::UploadFile,
    Call::SendMessage,
    Call::ConfirmFile,
];

/// A message as `phone` has it.
fn record(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> MessageRecord {
    let (disk, chat, message) = (phone.disk.clone(), chat.clone(), message.clone());
    let record = world.call(async move { disk.message(&chat, &message).await.unwrap() });
    record.expect("the message is there")
}

/// Where the file of a message is, as `phone` has it, and how to open it.
pub fn place(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Option<Value> {
    let content = record(world, phone, chat, message).content;
    content.get("file").cloned()
}

pub fn uri_in(place: &Value) -> MediaUri {
    MediaUri::parse(place["url"].as_str().expect("an address")).unwrap()
}

/// Whether the server gives out what is there.
pub fn is_there(world: &World, place: &Value) -> bool {
    world.server.file_at(&uri_in(place)).is_some()
}

/// Has `phone` get the file of a message from the server.
fn fetch(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) {
    let (media, chat, message) = (phone.media(), chat.clone(), message.clone());
    world.call(async move { media.fetch(&chat, &message).await.unwrap() });
    world.run();
}

/// How many files of `phone` something is still to be done with.
pub fn noted(world: &mut World, phone: &Phone) -> [usize; 2] {
    let disk = phone.disk.clone();
    world.call(async move {
        [
            disk.noted_files("dm").await.unwrap().len(),
            disk.noted_files("media").await.unwrap().len(),
        ]
    })
}

/// What the phones asked the server about files after the first `seen`
/// requests, but for the addresses.
pub fn asked(world: &World, seen: usize) -> Vec<&'static str> {
    let requests = world.server.file_requests();
    let kinds = requests[seen..].iter().map(|request| match request {
        FileRequest::Reserve => "reserve",
        FileRequest::Declare(_) => "declare",
        FileRequest::Upload(_) => "upload",
        FileRequest::Download(_) => "download",
        FileRequest::Confirm(..) => "confirm",
        FileRequest::Release(_) => "release",
    });
    kinds.collect()
}

/// The last thing that `phone` wrote in a chat, as a sync brings it.
fn own_copy(world: &mut World, phone: &Phone, chat: &ConversationId) -> SyncItem {
    let (client, room) = (phone.client(), room_of(chat));
    let (_, event) = phone.network.copies_in(&room).pop().expect("a copy");
    SyncItem::Timeline(world.call(async move { client.event(&room, &event).await.unwrap() }))
}

/// Whether the file of a message is on its way to the server, also when the
/// message itself has gone.
pub fn is_leaving(phone: &Phone, chat: &ConversationId, message: &MessageId) -> bool {
    on_its_way(phone, chat, message) == Some(State::Leaving)
}

/// How it is on its way to the server or from there.
pub fn on_its_way(phone: &Phone, chat: &ConversationId, message: &MessageId) -> Option<State> {
    let message = MessageRecord {
        conversation: chat.clone(),
        id: message.clone(),
        sender: phone.user.clone(),
        timestamp: Timestamp::UNIX_EPOCH,
        event_id: None,
        content: Value::Null,
    };
    phone.media().state(&message)
}

// --- The way through the server -------------------------------------------------

#[test]
fn a_file_is_on_the_server_before_its_message() {
    let (mut world, alice, bob, chat) = talking();
    alice.network.take_calls();
    let document = Attached::document(100 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    assert_eq!(alice.network.take_calls(), ONE_FILE);
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        through_server(OutgoingState::Sent)
    );
    let own = place(&mut world, &alice, &chat, &message).expect("where it is");
    assert!(is_there(&world, &own));

    // The message alone comes to Bob, and that he has it is all that Alice
    // waits for.
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.unread(&bob, &chat), 1);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
    assert_eq!(place(&mut world, &bob, &chat, &message), Some(own.clone()));
    assert!(records(&mut world, &bob, &chat, &message).is_empty());
    assert!(coming(&mut world, &bob, &chat).is_empty());
    assert_eq!(noted(&mut world, &alice), [0, 0]);

    // The server keeps the file for as long as the message.
    world.pass(DAY * 2);
    fetch(&mut world, &bob, &chat, &message);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn an_image_goes_with_its_small_version() {
    let (mut world, alice, bob, chat) = talking();
    let image = Attached::image(70 * KIB, 3 * KIB);
    let message = send(&mut world, &alice, &chat, &image).unwrap();
    world.sync_all(&[&alice, &bob]);
    let content = record(&mut world, &bob, &chat, &message).content;
    assert_eq!(content, record(&mut world, &alice, &chat, &message).content);
    for place in [&content["file"], &content["info"]["thumbnail_file"]] {
        assert!(is_there(&world, place));
    }
    assert_eq!(world.space_of(&alice), 73 * KIB as u64);
    world.pass(DAY * 2);
    assert_eq!(world.space_of(&alice), 73 * KIB as u64, "it knows of both");
}

#[test]
fn nothing_waits_for_a_file_on_its_way_to_the_server() {
    let (mut world, alice, bob, chat) = talking();
    world.server.stop_files_after(Some(1));
    let document = Attached::document(300 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    let text = world.send(&alice, &chat, "Look!").unwrap();
    assert!(is_leaving(&alice, &chat, &message));
    assert_eq!(world.outgoing(&alice, &chat, &message), waiting());
    assert_eq!(
        world.outgoing(&alice, &chat, &text),
        through_server(OutgoingState::Sent)
    );
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving, Progress::Sent]);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Look!")]));

    // Nor does it begin again when the user cannot wait.
    world.send_now(&alice, &chat, &message).unwrap();
    world.server.stop_files_after(None);
    world.run();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
    assert_eq!(asked(&world, 0), ["reserve", "declare", "upload", "confirm"]);
    let messages = world.archived(&bob, &chat);
    let bodies: Vec<_> = messages.iter().map(body_of).collect();
    assert_eq!(bodies, ["a file", "Look!"], "in the order in which Alice wrote them");
}

/// Both open their apps, and Alice looks at the chat.
fn meet(world: &mut World, alice: &Phone, bob: &Phone, chat: &ConversationId) -> OpenChat {
    for phone in [alice, bob] {
        world.show_app(phone, true);
    }
    let shown = world.show(alice, chat);
    connect(world, alice, bob);
    shown
}

/// Alice's phone gets a file ready for its message, which waits for another
/// one that is just going there. That one waits for the gate.
fn waits_behind_another(world: &mut World, alice: &Phone, chat: &ConversationId, file: &Attached) -> (MessageId, Gate) {
    let gate = alice.network.hold(Call::SendMessage);
    world.send(alice, chat, "Look!").unwrap();
    let message = send(world, alice, chat, file).unwrap();
    assert_eq!(asked(world, 0), ["reserve", "declare", "upload"]);
    assert_eq!(world.space_of(alice), file.largest());
    assert_eq!(world.outgoing(alice, chat, &message), waiting());
    (message, gate)
}

// --- Between the ways -----------------------------------------------------------

#[test]
fn a_channel_takes_over_from_the_server() {
    let (mut world, alice, bob, chat) = talking();
    world.server.stop_files_after(Some(1));
    let document = Attached::document(300 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    assert!(is_leaving(&alice, &chat, &message));
    let _shown = meet(&mut world, &alice, &bob, &chat);
    assert!(!is_leaving(&alice, &chat, &message));
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
    assert!(alice.network.take_posts().is_empty());
    // Nobody will ever see what is there.
    assert_eq!(asked(&world, 0), ["reserve", "declare", "upload", "release"]);
    assert_eq!(world.space_of(&alice), 0);
    assert_eq!(noted(&mut world, &alice), [0, 0]);
    assert_eq!(place(&mut world, &alice, &chat, &message), None);
}

#[test]
fn a_file_that_no_message_shows_goes_from_the_server() {
    let (mut world, alice, bob, chat) = talking();
    let document = Attached::document(300 * KIB);
    let (message, gate) = waits_behind_another(&mut world, &alice, &chat, &document);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
    assert_eq!(asked(&world, 3), ["release"]);
    assert_eq!(world.space_of(&alice), 0);
    gate.open();
    world.run();
    assert_eq!(alice.network.take_posts().len(), 1, "the text");
    assert_eq!(noted(&mut world, &alice), [0, 0]);
}

#[test]
fn a_file_waits_for_a_channel_that_may_come() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat) = apps_open();
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(SECOND);
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    connect(&mut world, &alice, &bob);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
    assert!(asked(&world, 0).is_empty());

    let (mut world, alice, mut bob, chat) = apps_open();
    world.close(&mut bob);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(SECOND);
    assert!(asked(&world, 0).is_empty());
    world.pass(SECOND);
    assert_eq!(asked(&world, 0), ["reserve", "declare", "upload", "confirm"]);
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        through_server(OutgoingState::Sent)
    );
}

#[test]
fn an_upload_goes_on_while_a_channel_may_come() {
    let (mut world, alice, mut bob, chat) = apps_open();
    world.close(&mut bob);
    world.server.stop_files_after(Some(1));
    let document = Attached::document(300 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(SECOND * 3);
    assert!(is_leaving(&alice, &chat, &message));
    // When she comes back to the app, what she writes waits a moment for
    // Bob's phone.
    world.show_app(&alice, false);
    world.pass(SECOND * 35);
    world.show_app(&alice, true);
    let text = world.send(&alice, &chat, "Look!").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &text), waiting());
    world.pass(SECOND * 3);
    assert_eq!(
        world.outgoing(&alice, &chat, &text),
        through_server(OutgoingState::Sent)
    );
    world.server.stop_files_after(None);
    world.run();
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        through_server(OutgoingState::Sent)
    );
    assert_eq!(asked(&world, 0), ["reserve", "declare", "upload", "confirm"]);
}

#[test]
fn what_is_too_large_for_the_relays_goes_through_the_server() {
    let (mut world, alice, bob, chat) = apps_open();
    set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
    for phone in [&alice, &bob] {
        world.set_relay_limit(phone, 3 * MIB as u64);
    }
    world.set_file_limit(4 * MIB as u64);
    let _shown = world.show(&alice, &chat);
    connect(&mut world, &alice, &bob);
    let relayed = send(&mut world, &alice, &chat, &Attached::document(3 * MIB)).unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &relayed), delivered(Path::Relayed));
    world.server.stop_files_after(Some(1));
    let document = Attached::document(4 * MIB);
    let stored = send(&mut world, &alice, &chat, &document).unwrap();
    assert!(is_leaving(&alice, &chat, &stored));
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    world.server.stop_files_after(None);
    world.run();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &stored), delivered(Path::Server));
    fetch(&mut world, &bob, &chat, &stored);
    assert_eq!(here(&mut world, &bob, &chat, &stored), document.files);

    // What neither takes does not even begin, and the user hears how large
    // it can be.
    let larger = Attached::document(4 * MIB + 1);
    assert_eq!(send(&mut world, &alice, &chat, &larger), Err(too_large(4 * MIB)));
    world.set_file_limit(2 * MIB as u64);
    assert_eq!(send(&mut world, &alice, &chat, &document), Err(too_large(3 * MIB)));
}

#[test]
fn the_user_lets_a_file_go_to_the_server_that_the_relays_do_not_take() {
    let (mut world, alice, bob, chat) = apps_open();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
    world.set_relay_limit(&alice, 3 * MIB as u64);
    // Nobody knows yet that there are only relays.
    let document = Attached::document(3 * MIB + 1);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    connect(&mut world, &alice, &bob);
    let failed = Progress::Failed(too_large(3 * MIB));
    assert_eq!(world.progress(&alice, &chat), [failed]);
    world.server.stop_files_after(Some(1));
    world.allow(&alice, &chat, &message, true).unwrap();
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    world.server.stop_files_after(None);
    world.run();
    world.sync_all(&[&bob, &alice]);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
}

// --- What the server does not take ------------------------------------------------

/// Alice's phone hears that her file does not go to the server.
fn refused(world: &mut World, alice: &Phone, chat: &ConversationId) -> UsirError {
    match world.progress(alice, chat).first() {
        Some(Progress::Failed(error)) => error.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_file_too_large_for_the_server_waits_for_the_other_phone() {
    let (mut world, alice, mut bob, chat) = apps_open();
    world.close(&mut bob);
    world.set_file_limit(100 * KIB as u64);
    // A direct channel has no limit.
    world.set_relay_limit(&alice, 0);
    let document = Attached::document(100 * KIB + 1);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(SECOND * 3);
    let large = [Progress::Waits(WaitsFor::LargeFile)];
    assert_eq!(world.progress(&alice, &chat), large);
    assert!(
        signals(&alice).contains(&"watch".to_owned()),
        "Bob's phone is to say when it is there"
    );
    // What the user writes next goes.
    let text = world.send(&alice, &chat, "Look!").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &text),
        through_server(OutgoingState::Sent)
    );
    world.send_now(&alice, &chat, &message).unwrap();
    assert_eq!(world.progress(&alice, &chat)[..1], large);
    assert!(!asked(&world, 0).contains(&"upload"));

    world.open(&mut bob);
    connect(&mut world, &alice, &bob);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
}

#[test]
fn the_user_is_not_asked_about_a_server_that_does_not_take_the_file() {
    let (mut world, alice, _bob, chat) = talking();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    let message = send(&mut world, &alice, &chat, &Attached::document(200 * KIB)).unwrap();
    for (choice, obstacle) in [
        (None, Progress::AsksForServer),
        (Some(false), Progress::Waits(WaitsFor::MyChoice)),
    ] {
        if let Some(choice) = choice {
            world.allow(&alice, &chat, &message, choice).unwrap();
        }
        assert_eq!(world.progress(&alice, &chat), [obstacle]);
        world.set_file_limit(100 * KIB as u64);
        let large = Progress::Waits(WaitsFor::LargeFile);
        assert_eq!(world.progress(&alice, &chat), [large]);
        world.set_file_limit(200 * KIB as u64);
    }
}

#[test]
fn a_phone_that_does_not_know_the_limit_hears_it_from_the_server() {
    let (mut world, alice, _bob, chat) = talking();
    let limit = Some(100 * KIB as u64);
    world.modules.set_info(|info| info.limits.file_bytes = limit);
    send(&mut world, &alice, &chat, &Attached::document(200 * KIB)).unwrap();
    let large = [Progress::Waits(WaitsFor::LargeFile)];
    assert_eq!(world.progress(&alice, &chat), large);
    // Alice hides her address: only relays are left, which take it or not.
    world.set_hide_ip(&alice, &chat, Some(true)).unwrap();
    assert_eq!(world.progress(&alice, &chat), large);
    world.set_relay_limit(&alice, 100 * KIB as u64);
    assert_eq!(refused(&mut world, &alice, &chat).code, USIR_MEDIA_TOO_LARGE);
}

#[test]
fn what_the_server_refused_goes_there_once_it_may() {
    for asks in [false, true] {
        let (mut world, alice, _bob, chat) = talking();
        world.set_file_limit(100 * KIB as u64);
        let message = send(&mut world, &alice, &chat, &Attached::document(200 * KIB)).unwrap();
        let large = Progress::Waits(WaitsFor::LargeFile);
        assert_eq!(world.progress(&alice, &chat), [large]);
        world.set_file_limit(200 * KIB as u64);
        match asks {
            true => world.send_now(&alice, &chat, &message).unwrap(),
            false => world.pass(HOUR),
        }
        assert_eq!(
            world.outgoing(&alice, &chat, &message),
            through_server(OutgoingState::Sent)
        );
    }
}

#[test]
fn a_file_for_which_the_account_has_no_space_goes_once_it_has() {
    let (mut world, alice, _bob, chat) = talking();
    let most = |world: &World, bytes: usize| world.modules.set_file_limits(bytes as u64, 0);
    most(&world, 300 * KIB);
    send(&mut world, &alice, &chat, &Attached::document(200 * KIB)).unwrap();
    let message = send(&mut world, &alice, &chat, &Attached::document(101 * KIB)).unwrap();
    let Some(Progress::Failed(error)) = world.progress(&alice, &chat).pop() else {
        panic!("the server takes no more");
    };
    assert_eq!(error.code, USIR_MEDIA_QUOTA_EXCEEDED);
    let params = error.params.unwrap();
    let bytes = |bytes: usize| Some(bytes as i64);
    assert_eq!(params.limit_bytes, bytes(300 * KIB));
    assert_eq!(params.used_bytes, bytes(200 * KIB));
    most(&world, 301 * KIB);
    world.pass(HOUR);
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        through_server(OutgoingState::Sent)
    );
}

#[test]
fn a_file_that_is_not_there_any_more_does_not_go() {
    let (mut world, mut alice, bob, chat) = talking();
    world.set_online(&alice, false);
    let message = send(&mut world, &alice, &chat, &Attached::document(KIB)).unwrap();
    lose(&mut world, &alice, &chat, &message);
    world.restart(&mut alice);
    world.set_online(&alice, true);
    world.pass(MINUTE);
    assert_eq!(refused(&mut world, &alice, &chat).kind, ErrorKind::NotFound);
    // Bob hears all the same that there was one.
    let _shown = meet(&mut world, &alice, &bob, &chat);
    let gone = [(message.clone(), FileState::Gone)].into();
    assert_eq!(coming(&mut world, &bob, &chat), gone);
}

#[test]
fn a_file_that_got_lost_stops_nothing_else() {
    let (mut world, alice, bob, chat) = talking();
    alice.network.fault(Call::SendMessage, Fault::AnswerLost);
    let message = send(&mut world, &alice, &chat, &Attached::document(KIB)).unwrap();
    lose(&mut world, &alice, &chat, &message);
    // Alice's phone hears of it from Bob's alone.
    world.sync(&bob);
    alice.network.expire_messages(true);
    world.sync(&alice);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
    let text = world.send(&alice, &chat, "Did you get it?").unwrap();
    world.pass(SECOND * 10);
    assert_eq!(
        world.outgoing(&alice, &chat, &text),
        through_server(OutgoingState::Sent)
    );
}

// --- When something breaks ----------------------------------------------------------

#[test]
fn an_upload_waits_for_the_network() {
    let (mut world, alice, _bob, chat) = talking();
    let broken = UsirError::network("the way broke off");
    alice.network.fault(Call::UploadFile, Fault::Refused(broken));
    let message = send(&mut world, &alice, &chat, &Attached::document(KIB)).unwrap();
    assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::Network)]);
    world.set_online(&alice, false);
    world.pass(HOUR);
    assert_eq!(world.outgoing(&alice, &chat, &message), waiting());
    world.set_online(&alice, true);
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        through_server(OutgoingState::Sent)
    );
    // It went on with the same address.
    let requests = asked(&world, 0);
    assert_eq!(requests.iter().filter(|request| **request == "reserve").count(), 1);
}

#[test]
fn an_upload_goes_on_when_the_app_was_closed() {
    let (mut world, mut alice, bob, chat) = talking();
    world.server.stop_files_after(Some(1));
    let document = Attached::document(300 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.restart(&mut alice);
    assert!(is_leaving(&alice, &chat, &message));
    world.server.stop_files_after(None);
    // The app ends once more when the server may have the message.
    let gate = alice.network.hold_answer(Call::SendMessage);
    world.run();
    let own = place(&mut world, &alice, &chat, &message);
    assert!(own.is_some());
    world.restart(&mut alice);
    drop(gate);
    assert_eq!(
        asked(&world, 0),
        ["reserve", "declare", "upload", "download", "upload", "confirm"]
    );
    assert_eq!(
        world.copies(&alice, &chat, &message).len(),
        1,
        "it knows of the second one"
    );
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.copies(&alice, &chat, &message).len(), 2);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
    assert_eq!(place(&mut world, &bob, &chat, &message), own);
    assert_eq!(world.messages(&bob, &chat).len(), 1);
    assert_eq!(noted(&mut world, &alice), [0, 0]);
}

#[test]
fn the_server_hears_of_a_copy_that_only_a_sync_tells_of() {
    let (mut world, alice, _bob, chat) = talking();
    alice.network.fault(Call::SendMessage, Fault::AnswerLost);
    let message = send(&mut world, &alice, &chat, &Attached::document(KIB)).unwrap();
    assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::Network)]);
    assert_eq!(asked(&world, 0), ["reserve", "declare", "upload"]);
    world.sync(&alice);
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        through_server(OutgoingState::Sent)
    );
    assert_eq!(asked(&world, 3), ["confirm"]);
    world.pass(DAY * 2);
    assert_eq!(world.space_of(&alice), KIB as u64);
    assert_eq!(alice.network.take_posts().len(), 1);
}

#[test]
fn nobody_can_tell_from_a_receipt_which_copy_shows_the_file() {
    for hears_of_it in [true, false] {
        let (mut world, mut alice, bob, chat) = talking();
        alice.network.fault(Call::SendMessage, Fault::AnswerLost);
        let message = send(&mut world, &alice, &chat, &Attached::document(KIB)).unwrap();
        // Bob gets it, and says so before Alice's phone knows more.
        world.sync(&bob);
        alice.network.expire_messages(true);
        world.sync(&alice);
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
        clear(&mut world, &alice, &chat);
        world.restart(&mut alice);
        assert_eq!(noted(&mut world, &alice), [1, 1]);
        assert_eq!(asked(&world, 0), ["reserve", "declare", "upload"]);
        if hears_of_it {
            // The page of messages that a sync left out, for example, has it.
            let copy = own_copy(&mut world, &alice, &chat);
            alice.network.make_up(&copy);
            world.run();
            assert_eq!(asked(&world, 3), ["confirm"]);
        } else {
            // The server deletes what nobody told it about.
            world.pass(DAY);
            assert_eq!(noted(&mut world, &alice), [1, 1]);
            world.restart(&mut alice);
        }
        assert_eq!(noted(&mut world, &alice), [0, 0]);
        clear(&mut world, &alice, &chat);
        assert!(records(&mut world, &alice, &chat, &message).is_empty());
        world.pass(DAY);
        assert_eq!(world.space_of(&alice), if hears_of_it { KIB as u64 } else { 0 });
    }
}

#[test]
fn a_file_goes_to_the_server_again_when_it_waited_there_for_too_long() {
    let (mut world, alice, bob, chat) = talking();
    let document = Attached::document(300 * KIB);
    let (message, gate) = waits_behind_another(&mut world, &alice, &chat, &document);
    world.set_online(&alice, false);
    gate.open();
    world.pass(DAY - HOUR / 2);
    world.set_online(&alice, true);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
    let mut requests = asked(&world, 3);
    requests.sort_unstable();
    assert_eq!(requests, ["confirm", "declare", "release", "reserve", "upload"]);
    world.pass(DAY * 2);
    fetch(&mut world, &bob, &chat, &message);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);

    // And it does so at once, when the message before it goes at last.
    let (mut world, alice, _bob, chat) = talking();
    let (message, gate) = waits_behind_another(&mut world, &alice, &chat, &document);
    world.pass(DAY);
    let seen = asked(&world, 0).len();
    gate.open();
    world.run();
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        through_server(OutgoingState::Sent)
    );
    assert_eq!(asked(&world, seen), ["reserve", "declare", "upload", "confirm"]);
}

#[test]
fn a_message_that_may_be_there_keeps_its_file_for_as_long_as_it_can() {
    let (mut world, alice, bob, chat) = talking();
    alice.network.fault(Call::SendMessage, Fault::AnswerLost);
    let message = send(&mut world, &alice, &chat, &Attached::document(KIB)).unwrap();
    let own = place(&mut world, &alice, &chat, &message);
    world.set_online(&alice, false);
    world.pass(DAY - HOUR / 2);
    world.set_online(&alice, true);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(asked(&world, 3), ["confirm"]);
    assert_eq!(place(&mut world, &alice, &chat, &message), own);
    assert_eq!(place(&mut world, &bob, &chat, &message), own);
}

#[test]
fn what_the_server_deleted_goes_again_with_its_file() {
    let (mut world, alice, bob, chat) = talking();
    let document = Attached::document(100 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    let first = place(&mut world, &alice, &chat, &message).expect("where it is");
    world.pass(DAY * 3 + MINUTE);
    let lost = through_server(OutgoingState::NotReceived);
    assert_eq!(world.outgoing(&alice, &chat, &message), lost);
    world.server.lose_file(&uri_in(&first));
    let deleted = own_copy(&mut world, &alice, &chat);
    bob.network.expire_messages(true);
    world.sync(&bob);
    bob.network.expire_messages(false);
    world.send(&bob, &chat, "I am back").unwrap();
    let gate = alice.network.hold(Call::SendMessage);
    world.sync_all(&[&alice, &bob]);
    // That copy shows the first file, not the second one, whoever still has it.
    let seen = asked(&world, 0).len();
    alice.network.make_up(&deleted);
    world.run();
    assert_eq!(asked(&world, seen), Vec::<&str>::new());
    gate.open();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(asked(&world, seen), ["confirm"]);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
    let second = place(&mut world, &bob, &chat, &message).expect("where it is");
    assert_ne!(first, second);
    assert_eq!(place(&mut world, &alice, &chat, &message), Some(second));
    fetch(&mut world, &bob, &chat, &message);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn a_new_phone_of_the_peer_gets_the_file_too() {
    let (mut world, alice, bob, chat) = talking();
    let document = Attached::document(100 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    let bob = world.blank_phone(bob, &[&alice]);
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
    fetch(&mut world, &bob, &chat, &message);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

// --- What the user says ----------------------------------------------------------------

#[test]
fn what_is_taken_back_takes_its_file_from_the_server() {
    // It is on its way, or there while its message waits.
    for is_there in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let document = Attached::document(300 * KIB);
        let (message, gate) = match is_there {
            true => waits_behind_another(&mut world, &alice, &chat, &document),
            false => {
                world.server.stop_files_after(Some(1));
                let message = send(&mut world, &alice, &chat, &document).unwrap();
                assert!(is_leaving(&alice, &chat, &message));
                (message, Gate::default())
            }
        };
        world.recall(&alice, &chat, &message).unwrap();
        assert!(!is_leaving(&alice, &chat, &message));
        assert_eq!(asked(&world, 3), ["release"]);
        assert_eq!(world.space_of(&alice), 0);
        assert!(records(&mut world, &alice, &chat, &message).is_empty());
        world.server.stop_files_after(None);
        gate.open();
        world.sync_all(&[&alice, &bob]);
        let texts = usize::from(is_there);
        assert_eq!(alice.network.take_posts().len(), texts);
        assert_eq!(world.unread(&bob, &chat), texts as u32);
        assert_eq!(alice.disk.archive.files_of_nobody(), 0);
    }
}

#[test]
fn a_message_taken_back_later_takes_its_file_along() {
    // Before the phone hears that the server has it, or after that.
    for is_known in [false, true] {
        let (mut world, alice, bob, chat) = talking();
        let gate = alice.network.hold_answer(Call::SendMessage);
        let message = send(&mut world, &alice, &chat, &Attached::document(100 * KIB)).unwrap();
        if is_known {
            gate.open();
            world.run();
            assert_eq!(asked(&world, 3), ["confirm"]);
        }
        world.recall(&alice, &chat, &message).unwrap();
        gate.open();
        world.sync_all(&[&alice, &bob]);
        assert!(world.on_server(&alice, &chat).is_empty());
        assert_eq!(world.space_of(&alice), 0);
        assert_eq!(noted(&mut world, &alice), [0, 0]);
        assert_eq!(world.unread(&bob, &chat), 0);
    }
}

#[test]
fn a_chat_that_ends_takes_its_uploads_along() {
    for is_own in [true, false] {
        let (mut world, mut alice, bob, chat) = talking();
        world.server.stop_files_after(Some(1));
        let message = send(&mut world, &alice, &chat, &Attached::document(300 * KIB)).unwrap();
        world.delete(if is_own { &alice } else { &bob }, &chat).unwrap();
        world.sync_all(&[&alice, &bob]);
        assert!(!is_leaving(&alice, &chat, &message));
        assert_eq!(asked(&world, 3), ["release"]);
        assert_eq!(world.space_of(&alice), 0);
        world.server.stop_files_after(None);
        for _ in 0..2 {
            world.pass(HOUR);
            assert_eq!(noted(&mut world, &alice), [0, 0]);
            assert!(alice.network.take_posts().is_empty());
            world.restart(&mut alice);
        }
        assert_eq!(asked(&world, 4), Vec::<&str>::new());
        // Alice keeps what she sent, for as long as she likes.
        assert_eq!(records(&mut world, &alice, &chat, &message).len(), usize::from(!is_own));
        clear(&mut world, &alice, &chat);
        assert!(records(&mut world, &alice, &chat, &message).is_empty());
        assert_eq!(alice.disk.archive.files_of_nobody(), 0);
    }
}

/// `stops` has an upload end in the middle, and `goes_on` has it go on.
fn is_stopped_by(
    stops: impl FnOnce(&mut World, &Phone, &Phone, &ConversationId),
    goes_on: impl FnOnce(&mut World, &Phone, &Phone, &ConversationId),
) {
    let (mut world, alice, bob, chat) = talking();
    world.server.stop_files_after(Some(1));
    let message = send(&mut world, &alice, &chat, &Attached::document(300 * KIB)).unwrap();
    assert!(is_leaving(&alice, &chat, &message));
    stops(&mut world, &alice, &bob, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(!is_leaving(&alice, &chat, &message));
    world.pass(HOUR);
    assert_eq!(asked(&world, 0), ["reserve", "declare", "upload"], "it may go on");
    goes_on(&mut world, &alice, &bob, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_leaving(&alice, &chat, &message));
    world.server.stop_files_after(None);
    world.run();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
    let requests = asked(&world, 0);
    assert_eq!(requests.iter().filter(|request| **request == "reserve").count(), 1);
}

#[test]
fn an_upload_stops_when_a_side_wants_nothing_on_the_server() {
    for is_own in [true, false] {
        let choose = |choice| {
            move |world: &mut World, alice: &Phone, bob: &Phone, chat: &ConversationId| {
                let whose = if is_own { alice } else { bob };
                world.set_never_server(whose, chat, choice).unwrap();
            }
        };
        is_stopped_by(choose(Some(true)), choose(None));
    }
}

#[test]
fn an_upload_stops_while_the_peer_is_blocked() {
    is_stopped_by(
        |world, alice, bob, _| world.block(alice, &bob.user).unwrap(),
        |world, alice, bob, _| world.unblock(alice, &bob.user).unwrap(),
    );
}

#[test]
fn an_upload_stops_while_nobody_knows_who_the_peer_is() {
    is_stopped_by(
        |world, _, bob, _| world.reset_identity(&bob.client()),
        |world, alice, bob, _| world.confirm(alice, &bob.user),
    );
}

#[test]
fn a_file_goes_to_the_server_when_the_user_lets_it() {
    let (mut world, alice, bob, chat) = talking();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    world.server.stop_files_after(Some(1));
    let message = send(&mut world, &alice, &chat, &Attached::document(300 * KIB)).unwrap();
    assert_eq!(world.progress(&alice, &chat), [Progress::AsksForServer]);
    assert!(asked(&world, 0).is_empty());
    world.allow(&alice, &chat, &message, true).unwrap();
    assert!(is_leaving(&alice, &chat, &message));
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    // The user thinks better of it.
    world.allow(&alice, &chat, &message, false).unwrap();
    assert!(!is_leaving(&alice, &chat, &message));
    assert_eq!(world.progress(&alice, &chat), [Progress::Waits(WaitsFor::MyChoice)]);
    world.server.stop_files_after(None);
    world.allow(&alice, &chat, &message, true).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
}

#[test]
fn nothing_is_uploaded_while_the_account_is_suspended() {
    let (mut world, mut alice, bob, chat) = talking();
    world.server.stop_files_after(Some(1));
    let message = send(&mut world, &alice, &chat, &Attached::document(300 * KIB)).unwrap();
    assert!(is_leaving(&alice, &chat, &message));
    world.suspend(&mut alice, true);
    world.pass(HOUR);
    assert!(!is_leaving(&alice, &chat, &message));
    world.server.stop_files_after(None);
    world.suspend(&mut alice, false);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Server));
}
