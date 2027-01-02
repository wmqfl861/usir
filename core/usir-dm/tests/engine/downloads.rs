// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages that come from the server: when the phones do not
//! meet, or the other one does not have them any more.

use serde_json::json;
use usir_dm::delivery::{MSG, OutgoingState, Path};
use usir_dm::engine::{ChatState, FileState, OpenChat};
use usir_dm::frame::{self, Body, FilePart, FileStop, Msg, MsgKind};
use usir_testkit::transport::FakeRoute;
use usir_types::archive::{FileRole, Mutation};
use usir_types::content::MAX_SMALL_BYTES;
use usir_types::{Archive, Clock, ConversationId, ErrorKind, MessageId, Result, UsirError};

use crate::channels::{HOUR, MINUTE, RawEnd, SECOND, apps_open, connected};
use crate::files::{
    Attached, KIB, MIB, WAY, about_files, break_off, cancel, clear, clear_only, coming, complete, connect, download,
    far_apart, frame_of, here, lose, part, records, send, set_route,
};
use crate::network::{Call, Gate};
use crate::restored::restored;
use crate::trust;
use crate::uploads::{asked, noted, on_its_way, place, uri_in};
use crate::world::{Begun, Phone, World, room_of, status_of, talking, through_server};

/// What the app of `phone` shows for one file that is not here.
fn state(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Option<FileState> {
    let mut files = coming(world, phone, chat);
    let state = files.remove(message);
    assert!(files.is_empty(), "{files:?}");
    state
}

/// How often somebody asked the server for a file.
fn downloads(world: &World) -> usize {
    asked(world, 0)
        .into_iter()
        .filter(|request| *request == "download")
        .count()
}

/// The server has the files of a message no longer.
fn lose_on_server(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) {
    let place = place(world, phone, chat, message).expect("the message says where the file is");
    world.server.lose_file(&uri_in(&place));
}

/// Bob has a message of Alice from the server, and its file is there.
fn on_the_server(attached: &Attached) -> (World, Phone, Phone, ConversationId, MessageId) {
    let (mut world, alice, bob, chat) = talking();
    let message = send(&mut world, &alice, &chat, attached).unwrap();
    world.sync_all(&[&bob, &alice]);
    let delivered = through_server(OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered);
    assert_eq!(world.unread(&bob, &chat), 1);
    (world, alice, bob, chat, message)
}

/// Both apps are open, with a channel between them.
fn meet(world: &mut World, alice: &Phone, bob: &Phone, chat: &ConversationId) -> OpenChat {
    for phone in [alice, bob] {
        world.show_app(phone, true);
    }
    let shown = world.show(alice, chat);
    connect(world, alice, bob);
    shown
}

// --- When the user asks -----------------------------------------------------------

#[test]
fn a_file_comes_from_the_server_when_the_user_asks() {
    let document = Attached::document(300 * KIB);
    let (mut world, _alice, bob, chat, message) = on_the_server(&document);
    world.pass(HOUR);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert_eq!(downloads(&world), 0, "it does not come by itself");

    world.server.stop_files_after(Some(1));
    let mut files = world.follow_files(&bob, &chat);
    download(&mut world, &bob, &chat, &message).unwrap();
    // Once more while it is on its way.
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(files.files(), [(message.clone(), FileState::Coming)].into());
    world.server.stop_files_after(None);
    world.run();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert!(files.files().is_empty());
    assert_eq!(downloads(&world), 1);
    assert!(world.kept(&bob, "files/").is_empty());
}

#[test]
fn a_channel_brings_what_the_server_has_as_well() {
    let mut image = Attached::image(300 * KIB, 5 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&image);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    download(&mut world, &bob, &chat, &message).unwrap();
    // The small version comes from the server to whoever wants to see it.
    image.files.remove(&FileRole::Small);
    assert_eq!(here(&mut world, &bob, &chat, &message), image.files);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert_eq!(downloads(&world), 0);
}

#[test]
fn a_file_waits_for_a_channel_that_may_come() {
    // The other phone answers, or it does not.
    for answers in [true, false] {
        let document = Attached::document(300 * KIB);
        let (mut world, alice, bob, chat, message) = on_the_server(&document);
        for phone in [&alice, &bob] {
            world.show_app(phone, answers || phone.user == bob.user);
        }
        download(&mut world, &bob, &chat, &message).unwrap();
        world.pass(SECOND);
        assert_eq!(downloads(&world), 0);
        assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
        if answers {
            connect(&mut world, &alice, &bob);
        } else {
            world.pass(SECOND);
        }
        assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
        assert_eq!(downloads(&world), usize::from(!answers));
    }
}

#[test]
fn a_file_too_large_for_the_relays_comes_from_the_server() {
    let document = Attached::document(4 * MIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&document);
    set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
    for phone in [&alice, &bob] {
        world.set_relay_limit(phone, 3 * MIB as u64);
    }
    let _shown = meet(&mut world, &alice, &bob, &chat);
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(downloads(&world), 1);
}

#[test]
fn a_file_comes_once_there_is_a_network() {
    // The phones meet then, or they do not.
    for meets in [true, false] {
        let document = Attached::document(300 * KIB);
        let (mut world, alice, bob, chat, message) = on_the_server(&document);
        world.show_app(&alice, meets);
        world.show_app(&bob, true);
        world.set_online(&bob, false);
        download(&mut world, &bob, &chat, &message).unwrap();
        world.pass(HOUR);
        assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
        world.set_online(&bob, true);
        if meets {
            connect(&mut world, &alice, &bob);
        }
        world.pass(SECOND * 5);
        assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
        assert_eq!(downloads(&world), usize::from(!meets));
    }
}

#[test]
fn what_the_user_asked_for_outlives_the_app() {
    let document = Attached::document(300 * KIB);
    let (mut world, _alice, mut bob, chat, message) = on_the_server(&document);
    world.server.stop_files_after(Some(1));
    download(&mut world, &bob, &chat, &message).unwrap();
    world.close(&mut bob);
    world.server.stop_files_after(None);
    world.open(&mut bob);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert!(world.kept(&bob, "files/").is_empty());
}

#[test]
fn a_download_that_failed_can_be_tried_again() {
    let document = Attached::document(300 * KIB);
    let (mut world, _alice, mut bob, chat, message) = on_the_server(&document);
    let broken = UsirError::new(ErrorKind::Internal, "M_UNKNOWN", "the disk of the server is broken");
    world.server.fail_files(Some(broken.clone()));
    for restarts in [false, true] {
        download(&mut world, &bob, &chat, &message).unwrap();
        world.pass(HOUR);
        let failed = Some(FileState::Failed(broken.clone()));
        assert_eq!(state(&mut world, &bob, &chat, &message), failed);
        let before = downloads(&world);
        world.pass(HOUR);
        assert_eq!(downloads(&world), before, "it is not asked for all the time");
        if restarts {
            world.server.fail_files(None);
            world.restart(&mut bob);
        }
    }
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn the_user_stops_a_download() {
    let document = Attached::document(300 * KIB);
    let (mut world, _alice, mut bob, chat, message) = on_the_server(&document);
    world.server.stop_files_after(Some(1));
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(downloads(&world), 1);
    cancel(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert!(world.kept(&bob, "files/").is_empty());
    world.server.stop_files_after(None);
    world.restart(&mut bob);
    world.pass(MINUTE);
    assert!(records(&mut world, &bob, &chat, &message).is_empty());
    assert_eq!(downloads(&world), 1);
    // Stopped and wanted again at once.
    world.server.stop_files_after(Some(1));
    download(&mut world, &bob, &chat, &message).unwrap();
    cancel(&mut world, &bob, &chat, &message).unwrap();
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
    world.server.stop_files_after(None);
    world.run();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
}

#[test]
fn a_download_that_is_over_leaves_the_next_one_alone() {
    let document = Attached::document(300 * KIB);
    let (mut world, _alice, bob, chat, message) = on_the_server(&document);
    world.server.stop_files_after(Some(1));
    download(&mut world, &bob, &chat, &message).unwrap();
    // The archive takes its time: the engine hears that the first one is over
    // when the user has already asked for the file again.
    let gate = bob.disk.hold_lists();
    let (engine, of_chat, which) = (bob.engine(), chat.clone(), message.clone());
    let stops = world.begin(async move { engine.cancel_download(&of_chat, &which).await });
    let (engine, of_chat, which) = (bob.engine(), chat.clone(), message.clone());
    let asks = world.begin(async move { engine.download(&of_chat, &which).await });
    gate.open();
    world.run();
    assert_eq!([stops.answer(), asks.answer()], [Some(Ok(())), Some(Ok(()))]);
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
    world.server.stop_files_after(None);
    world.run();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn a_download_that_somebody_else_stops_is_over() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&document);
    world.server.stop_files_after(Some(1));
    download(&mut world, &bob, &chat, &message).unwrap();
    bob.media().cancel(&chat, &message);
    world.run();
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert!(world.kept(&bob, "files/").is_empty());
    let _shown = meet(&mut world, &alice, &bob, &chat);
    assert!(records(&mut world, &bob, &chat, &message).is_empty());
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn a_full_phone_does_not_ask_the_server_either() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&document);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    bob.disk.archive.fill_up();
    download(&mut world, &bob, &chat, &message).unwrap();
    let shown = state(&mut world, &bob, &chat, &message);
    assert!(matches!(shown, Some(FileState::Failed(_))), "{shown:?}");
    bob.disk.archive.make_room();
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(downloads(&world), 0);
}

// --- When one of the two has it no more ------------------------------------------------

#[test]
fn what_the_server_has_no_more_comes_from_the_other_phone() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&document);
    lose_on_server(&mut world, &alice, &chat, &message);
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Paused));
    let _shown = meet(&mut world, &alice, &bob, &chat);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(downloads(&world), 1);
}

#[test]
fn what_the_other_phone_has_no_more_comes_from_the_server() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&document);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    clear(&mut world, &alice, &chat);
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(downloads(&world), 1);
}

/// A message comes to Bob again over a channel. Alice has another phone by
/// now, which does not give him the file, whether it is `gone` or not.
fn from_a_phone_without_it(attached: &Attached, gone: bool) -> (World, Phone, ConversationId, MessageId, RawEnd) {
    let (mut world, mut alice, bob, chat, message) = on_the_server(attached);
    world.pass(HOUR);
    world.show_app(&bob, true);
    let end = RawEnd::new(&mut world, &mut alice, &bob, &chat);
    let again = frame_of(&world, &message, 1, attached);
    world.server.stop_files_after(Some(1));
    end.send(&mut world, again);
    let Body::FileGet(get) = about_files(&mut world, &end) else {
        panic!("he does not ask for it");
    };
    assert_eq!((get.message_id.as_str(), downloads(&world)), (message.as_str(), 0));
    let stop = FileStop {
        message_id: get.message_id,
        part: get.part,
        gone,
    };
    end.send(&mut world, frame::encode(Body::FileStop(stop)));
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
    assert_eq!(downloads(&world), 1);
    (world, bob, chat, message, end)
}

#[test]
fn what_only_the_server_can_give_comes_from_there() {
    for gone in [true, false] {
        let document = Attached::document(300 * KIB);
        let (mut world, bob, chat, message, _end) = from_a_phone_without_it(&document, gone);
        world.server.stop_files_after(None);
        world.run();
        assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
        assert_eq!(state(&mut world, &bob, &chat, &message), None);
        assert_eq!(downloads(&world), 1);
    }
}

/// Alice's phone has nothing to keep for him then, so it hears that he has the
/// message, whatever becomes of the file.
#[test]
fn a_message_counts_whose_file_only_the_server_can_have() {
    for gone in [true, false] {
        let document = Attached::document(300 * KIB);
        let (mut world, bob, chat, message, end) = from_a_phone_without_it(&document, gone);
        let clock = world.clock.now().as_millis() as u64;
        let next = Msg {
            message_id: "0193c6b8-5c00-7000-8000-000000000002".to_owned(),
            seq: 2,
            epoch: clock,
            clock,
            kind: MsgKind::Text.into(),
            body: serde_json::to_vec(&json!({ "msgtype": "m.text", "body": "Did you get it?" })).unwrap(),
            reply_to: String::new(),
        };
        end.send(&mut world, frame::encode(Body::Msg(next)));
        let receipt = loop {
            match end.recv(&mut world) {
                Body::Ack(ack) if ack.max_seq == 2 => break ack,
                _ => {}
            }
        };
        assert_eq!(receipt.gaps.is_empty(), gone, "{receipt:?}");
        // The server does not give it for now.
        world.pass(HOUR);
        let state = state(&mut world, &bob, &chat, &message);
        assert!(matches!(state, Some(FileState::Failed(_))), "{state:?}");
    }
}

#[test]
fn a_message_counts_that_lacks_only_what_lists_have_from_the_server() {
    let image = Attached::image(300 * KIB, 5 * KIB);
    let (mut world, mut alice, bob, chat, message) = on_the_server(&image);
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(roles(&mut world, &bob, &chat, &message), [FileRole::Picture]);
    world.pass(HOUR);
    world.show_app(&bob, true);
    let end = RawEnd::new(&mut world, &mut alice, &bob, &chat);
    let again = frame_of(&world, &message, 1, &image);
    end.send(&mut world, again);
    let receipt = loop {
        match end.recv(&mut world) {
            Body::Hello(_) => {}
            Body::Ack(ack) => break ack,
            body => panic!("{body:?}"),
        }
    };
    assert_eq!((receipt.max_seq, receipt.gaps), (1, vec![]));
    assert!(world.kept(&bob, "files/").is_empty());
}

/// Alice's phone does not have the receipt yet.
#[test]
fn the_user_stops_a_file_of_a_message_that_has_just_come() {
    let document = Attached::document(300 * KIB);
    let (mut world, bob, chat, message, _end) = from_a_phone_without_it(&document, true);
    cancel(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert_eq!(on_its_way(&bob, &chat, &message), None);
    world.server.stop_files_after(None);
    world.run();
    assert!(here(&mut world, &bob, &chat, &message).is_empty());
}

/// The server of Bob is slow. His phone has the message from Alice's by the
/// time that it comes from there, and Alice's has lost the file.
#[test]
fn what_is_gone_can_be_had_once_the_server_brings_the_message() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat) = talking();
    let room = room_of(&chat);
    bob.network.hide(room.clone());
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    lose(&mut world, &alice, &chat, &message);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Gone));
    bob.network.show(&room);
    world.sync(&bob);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

/// What came from the server while Bob blocked Alice counts once he unblocks
/// her. Otherwise a message whose file waits for him on a channel would never
/// count as received.
#[test]
fn a_copy_from_while_the_peer_was_blocked_confirms_the_message() {
    let (mut world, alice, bob, chat) = talking();
    world.block(&bob, &alice.user).unwrap();
    let message = send(&mut world, &alice, &chat, &Attached::document(20 * MIB + 1)).unwrap();
    world.sync_all(&[&alice, &bob]);
    let sent = through_server(OutgoingState::Sent);
    assert_eq!(world.outgoing(&alice, &chat, &message), sent);
    assert!(world.archived(&bob, &chat).is_empty());

    // The channel is faster than the server.
    let gate = bob.network.hold(Call::FillGap);
    world.unblock(&bob, &alice.user).unwrap();
    let _shown = meet(&mut world, &alice, &bob, &chat);
    world.pass(SECOND);
    assert_eq!(world.archived(&bob, &chat).len(), 1);
    assert!(here(&mut world, &bob, &chat, &message).is_empty());
    assert_eq!(state(&mut world, &bob, &chat, &message), None, "it waits for the user");
    for phone in [&alice, &bob] {
        world.show_app(phone, false);
    }
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    let both_ways = |state| status_of(state, [Path::Direct, Path::Server].into());
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        both_ways(OutgoingState::Sent)
    );
    gate.open();
    world.sync_all(&[&bob, &alice]);
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        both_ways(OutgoingState::Delivered)
    );
}

/// The copy from the server says as little about where the files are as the
/// one that came over the channel.
#[test]
fn a_copy_without_a_place_leaves_the_files_to_the_channel() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let image = Attached::image(300 * KIB, 5 * KIB);
    let message = send(&mut world, &alice, &chat, &image).unwrap();
    world.pass(WAY);
    assert!(here(&mut world, &bob, &chat, &message).is_empty());
    let mut content = world.archived(&alice, &chat).remove(0).content;
    content["org.usir.dm"] = trust::message("", 1)["org.usir.dm"].clone();
    content["org.usir.dm"]["id"] = message.as_str().into();
    world.write(&alice.client(), &chat, &bob.user, MSG, content);
    world.sync(&bob);
    assert_eq!(world.archived(&bob, &chat).len(), 1);
    world.pass(WAY * 5);
    assert_eq!(here(&mut world, &bob, &chat, &message), image.files);
}

#[test]
fn what_failed_before_counts_no_more_when_the_server_is_asked_again() {
    let (mut world, alice, bob, chat, message) = on_the_server(&Attached::document(300 * KIB));
    let broken = UsirError::new(ErrorKind::Internal, "M_UNKNOWN", "the disk of the server is broken");
    world.server.fail_files(Some(broken.clone()));
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(
        state(&mut world, &bob, &chat, &message),
        Some(FileState::Failed(broken))
    );
    world.server.fail_files(None);
    lose_on_server(&mut world, &alice, &chat, &message);
    world.block(&bob, &alice.user).unwrap();
    world.unblock(&bob, &alice.user).unwrap();
    // Alice's phone may have it.
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Paused));
    assert_eq!(downloads(&world), 2);
}

/// Nobody vouches for who wrote what Bob's new phone has from the server. The
/// old one never said that it got the message, so Alice's phone sends it
/// again, and that copy takes the place of the other one.
#[test]
fn a_message_whose_writer_is_certain_brings_its_own_file() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat) = talking();
    world.back_up_keys(&bob);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    bob.network.hold(Call::SendToDevice);
    world.sync(&bob);
    let bob = restored(&mut world, bob, &[]);
    world.restore_keys(&bob);
    let is_certain = |world: &mut World| {
        let messages = world.archived(&bob, &chat);
        let copy = messages.into_iter().find(|copy| copy.id == message);
        !copy.expect("the message").is_unproven()
    };
    assert!(!is_certain(&mut world));
    world.server.stop_files_after(Some(2));
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
    assert_eq!(bob.disk.archive.files_of_nobody(), 1);

    alice.identity.devices_changed(&bob.user);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    assert!(is_certain(&mut world));
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert_eq!(bob.disk.archive.files_of_nobody(), 0);
    assert_eq!(world.progress(&alice, &chat), []);
    assert_eq!(downloads(&world), 1);
}

#[test]
fn what_the_server_could_not_give_is_not_gone() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&document);
    let broken = UsirError::new(ErrorKind::Internal, "M_UNKNOWN", "the disk of the server is broken");
    world.server.fail_files(Some(broken.clone()));
    download(&mut world, &bob, &chat, &message).unwrap();
    clear(&mut world, &alice, &chat);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    let failed = Some(FileState::Failed(broken));
    assert_eq!(state(&mut world, &bob, &chat, &message), failed);
    world.server.fail_files(None);
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn what_nobody_has_any_more_is_gone() {
    for with_channel in [true, false] {
        let (mut world, alice, bob, chat, message) = on_the_server(&Attached::document(300 * KIB));
        clear(&mut world, &alice, &chat);
        lose_on_server(&mut world, &alice, &chat, &message);
        let shown = with_channel.then(|| meet(&mut world, &alice, &bob, &chat));
        download(&mut world, &bob, &chat, &message).unwrap();
        if shown.is_none() {
            assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Paused));
            // Alice's phone may still have it, for all that Bob's knows.
            drop(meet(&mut world, &alice, &bob, &chat));
        }
        assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Gone));
        assert_eq!(downloads(&world), 1);
        assert!(world.kept(&bob, "files/").is_empty());
    }
}

#[test]
fn own_files_come_back_from_the_server_alone() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&document);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    download(&mut world, &bob, &chat, &message).unwrap();
    clear(&mut world, &alice, &chat);
    download(&mut world, &alice, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &alice, &chat, &message), document.files);
    assert_eq!(downloads(&world), 1);
    clear(&mut world, &alice, &chat);
    lose_on_server(&mut world, &alice, &chat, &message);
    download(&mut world, &alice, &chat, &message).unwrap();
    world.pass(MINUTE);
    assert_eq!(state(&mut world, &alice, &chat, &message), Some(FileState::Gone));
}

#[test]
fn an_own_file_does_not_wait_for_somebody_who_is_blocked() {
    let (mut world, mut alice, bob, chat, message) = on_the_server(&Attached::document(300 * KIB));
    clear(&mut world, &alice, &chat);
    world.server.stop_files_after(Some(1));
    download(&mut world, &alice, &chat, &message).unwrap();
    world.block(&alice, &bob.user).unwrap();
    assert_eq!(state(&mut world, &alice, &chat, &message), Some(FileState::Coming));
    // It does not go on by itself, and nobody else brings it.
    world.restart(&mut alice);
    assert_eq!(state(&mut world, &alice, &chat, &message), None);
    assert!(world.kept(&alice, "files/").is_empty());
}

#[test]
fn a_message_taken_back_stops_the_download_of_its_file() {
    let (mut world, alice, _bob, chat, message) = on_the_server(&Attached::document(300 * KIB));
    clear(&mut world, &alice, &chat);
    world.server.stop_files_after(Some(1));
    download(&mut world, &alice, &chat, &message).unwrap();
    world.recall(&alice, &chat, &message).unwrap();
    assert_eq!(state(&mut world, &alice, &chat, &message), None);
    assert_eq!(on_its_way(&alice, &chat, &message), None);
    assert!(world.kept(&alice, "files/").is_empty());
    assert_eq!(alice.disk.archive.files_of_nobody(), 0);
}

// --- When the chat is over -----------------------------------------------------------------

#[test]
fn files_of_a_chat_that_is_over_come_from_the_server() {
    let (first, second) = (Attached::document(300 * KIB), Attached::document(200 * KIB));
    let (mut world, alice, mut bob, chat, message) = on_the_server(&first);
    let other = send(&mut world, &alice, &chat, &second).unwrap();
    world.sync_all(&[&bob, &alice]);
    world.server.stop_files_after(Some(1));
    download(&mut world, &bob, &chat, &message).unwrap();
    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&bob]);
    assert_eq!(bob.state(&chat), Some(ChatState::PeerLeft));
    // What was on its way still comes, also when the app opens anew.
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
    world.close(&mut bob);
    world.server.stop_files_after(None);
    world.open(&mut bob);
    assert_eq!(here(&mut world, &bob, &chat, &message), first.files);

    download(&mut world, &bob, &chat, &other).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &other), second.files);
    clear(&mut world, &bob, &chat);
    lose_on_server(&mut world, &bob, &chat, &other);
    download(&mut world, &bob, &chat, &other).unwrap();
    assert_eq!(state(&mut world, &bob, &chat, &other), Some(FileState::Gone));
    assert!(world.kept(&bob, "files/").is_empty());
}

#[test]
fn a_file_that_waits_for_its_user_is_nothing_to_wait_for_when_the_chat_is_over() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let message = send(&mut world, &alice, &chat, &Attached::document(20 * MIB + 1)).unwrap();
    world.show_app(&bob, false);
    world.pass(SECOND * 5);
    world.sync_all(&[&alice, &bob]);
    assert!(place(&mut world, &bob, &chat, &message).is_some());
    assert_eq!(world.kept(&bob, "files/").len(), 1);
    world.delete(&alice, &chat).unwrap();
    world.sync(&bob);
    assert!(world.kept(&bob, "files/").is_empty());
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert_eq!(downloads(&world), 0);
}

#[test]
fn a_chat_that_the_user_deletes_stops_its_downloads() {
    let (mut world, _alice, bob, chat, message) = on_the_server(&Attached::document(300 * KIB));
    world.server.stop_files_after(Some(1));
    download(&mut world, &bob, &chat, &message).unwrap();
    world.delete(&bob, &chat).unwrap();
    world.server.stop_files_after(None);
    world.pass(MINUTE);
    assert!(world.kept(&bob, "files/").is_empty());
    assert_eq!(bob.disk.archive.files_of_nobody(), 0);
    assert_eq!(on_its_way(&bob, &chat, &message), None);
}

#[test]
fn nothing_comes_by_itself_from_the_server_of_somebody_who_is_blocked() {
    for asks in [true, false] {
        let document = Attached::document(300 * KIB);
        let (mut world, alice, mut bob, chat, message) = on_the_server(&document);
        world.server.stop_files_after(Some(1));
        download(&mut world, &bob, &chat, &message).unwrap();
        world.close(&mut bob);
        world.server.stop_files_after(None);
        // Bob blocks her while his app opens, before it has a network.
        world.set_online(&bob, false);
        world.open(&mut bob);
        world.block(&bob, &alice.user).unwrap();
        world.restart(&mut bob);
        let before = downloads(&world);
        world.set_online(&bob, true);
        world.pass(HOUR);
        assert_eq!(downloads(&world), before);
        assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Paused));
        // He can ask for it all the same, or hear from her again.
        match asks {
            true => download(&mut world, &bob, &chat, &message).unwrap(),
            false => world.unblock(&bob, &alice.user).unwrap(),
        }
        assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    }
}

#[test]
fn what_the_other_phone_has_yet_to_get_stays_while_the_rest_comes_back() {
    let image = Attached::image(300 * KIB, 5 * KIB);
    let (mut world, alice, _bob, chat) = talking();
    let message = send(&mut world, &alice, &chat, &image).unwrap();
    assert_eq!(noted(&mut world, &alice), [2, 0]);
    // The image itself is gone, as it is in a backup without large files.
    let files = complete(&mut world, &alice, &chat, &message);
    let (disk, id) = (alice.disk.clone(), files[&FileRole::Picture].clone());
    world.call(async move { disk.commit(vec![Mutation::DeleteFile { id }]).await.unwrap() });
    download(&mut world, &alice, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &alice, &chat, &message), image.files);
    clear_only(&mut world, &alice, &chat, &[FileRole::Small]);
    assert_eq!(
        roles(&mut world, &alice, &chat, &message),
        [FileRole::Picture, FileRole::Small]
    );
}

#[test]
fn what_came_back_stays_until_the_other_phone_has_it() {
    let document = Attached::document(300 * KIB);
    let (mut world, alice, bob, chat) = talking();
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    let backup = alice.disk.copy();
    let alice = world.replace_phone(alice, backup, &[&bob]);
    download(&mut world, &alice, &chat, &message).unwrap();
    assert_eq!(noted(&mut world, &alice), [1, 0]);
    clear(&mut world, &alice, &chat);
    assert_eq!(here(&mut world, &alice, &chat, &message), document.files);
    // Only her phone has it by the time that Bob is back.
    lose_on_server(&mut world, &alice, &chat, &message);
    bob.network.expire_messages(true);
    let _shown = meet(&mut world, &alice, &bob, &chat);
    world.pass(SECOND);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(noted(&mut world, &alice), [0, 0]);
    clear(&mut world, &alice, &chat);
    assert!(complete(&mut world, &alice, &chat, &message).is_empty());
}

// --- What broke off -------------------------------------------------------------------------

/// Bob has a part of Alice's file when the phones do not find each other any
/// more, and the message comes to him through the server. What his phone asks
/// for there waits for the gate.
fn breaks_off() -> (World, Phone, Phone, ConversationId, MessageId, Attached, OpenChat, Gate) {
    let (mut world, alice, bob, chat, shown) = far_apart();
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    set_route(&world, &alice, &bob, FakeRoute::Blocked);
    set_route(&world, &bob, &alice, FakeRoute::Blocked);
    let gate = bob.network.hold(Call::DownloadFile);
    break_off(&mut world, &alice);
    let before = part(&mut world, &bob, &chat, &message);
    assert!(before > 0);
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Paused));
    for _ in 0..10 {
        world.pass(SECOND);
        world.sync_all(&[&alice, &bob]);
    }
    let both = status_of(OutgoingState::Delivered, [Path::Direct, Path::Server].into());
    assert_eq!(world.outgoing(&alice, &chat, &message), both);
    assert_eq!(world.unread(&bob, &chat), 1);
    // Bob's phone knows where the file is now, and keeps what it has of it
    // meanwhile.
    let own = place(&mut world, &alice, &chat, &message);
    assert!(own.is_some());
    assert_eq!(place(&mut world, &bob, &chat, &message), own);
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
    assert_eq!(part(&mut world, &bob, &chat, &message), before);
    (world, alice, bob, chat, message, document, shown, gate)
}

#[test]
fn a_file_that_broke_off_comes_from_the_server() {
    let (mut world, alice, bob, chat, message, document, _shown, gate) = breaks_off();
    gate.open();
    world.run();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(downloads(&world), 1);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert!(world.kept(&bob, "files/").is_empty());
    assert_eq!(bob.disk.archive.files_of_nobody(), 0);
    assert_eq!(noted(&mut world, &alice), [0, 0]);
}

#[test]
fn a_file_that_broke_off_still_goes_on_over_the_next_channel() {
    let (mut world, alice, bob, chat, message, document, _shown, gate) = breaks_off();
    let before = part(&mut world, &bob, &chat, &message);
    lose_on_server(&mut world, &alice, &chat, &message);
    gate.open();
    world.run();
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Paused));
    set_route(&world, &alice, &bob, FakeRoute::Open);
    set_route(&world, &bob, &alice, FakeRoute::Open);
    connect(&mut world, &alice, &bob);
    world.pass(WAY * 10);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    let frames = break_off(&mut world, &alice);
    let left = 9 * 64 - before / (16 * KIB as u64);
    assert!(frames < left + 60, "{frames} frames for {left} pieces");
}

// --- What a list shows ----------------------------------------------------------------------

/// The app of `phone` waits for what a list shows for a message.
pub fn small(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Begun<Result<()>> {
    let (engine, chat, message) = (phone.engine(), chat.clone(), message.clone());
    world.begin(async move { engine.small(&chat, &message).await })
}

/// Which files of a message `phone` has.
fn roles(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Vec<FileRole> {
    here(world, phone, chat, message).into_keys().collect()
}

#[test]
fn a_list_waits_for_the_small_version() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let image = Attached::image(9 * MIB, 5 * KIB);
    let message = send(&mut world, &alice, &chat, &image).unwrap();
    world.pass(WAY);
    let waits = small(&mut world, &bob, &chat, &message);
    assert_eq!(waits.answer(), None);
    world.pass(WAY * 2);
    assert_eq!(waits.answer(), Some(Ok(())));
    assert_eq!(roles(&mut world, &bob, &chat, &message), [FileRole::Small]);
    // Now it is here.
    assert_eq!(small(&mut world, &bob, &chat, &message).answer(), Some(Ok(())));
    world.pass(SECOND * 2);
    assert_eq!(here(&mut world, &bob, &chat, &message), image.files);
}

#[test]
fn a_list_shows_an_image_that_has_no_small_version() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let message = send(&mut world, &alice, &chat, &Attached::plain_image(40 * KIB)).unwrap();
    world.pass(WAY);
    let waits = small(&mut world, &bob, &chat, &message);
    assert_eq!(waits.answer(), None);
    world.pass(WAY * 2);
    assert_eq!(waits.answer(), Some(Ok(())));
    assert_eq!(roles(&mut world, &bob, &chat, &message), [FileRole::Picture]);
}

#[test]
fn a_list_gets_from_the_other_phone_what_the_server_has_no_more() {
    let image = Attached::image(300 * KIB, 5 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&image);
    let waits = small(&mut world, &bob, &chat, &message);
    world.pass(HOUR);
    assert_eq!(waits.answer(), None);
    assert_eq!(downloads(&world), 0, "whoever shows the list asks the server");
    let _shown = meet(&mut world, &alice, &bob, &chat);
    assert_eq!(waits.answer(), Some(Ok(())));
    // The image itself waits for the user.
    assert_eq!(roles(&mut world, &bob, &chat, &message), [FileRole::Small]);
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    assert!(world.kept(&bob, "files/").is_empty());
}

#[test]
fn a_list_gets_from_the_other_phone_what_the_server_does_not_give() {
    // Alice has the small version, or she has it no more.
    for has_it in [true, false] {
        let image = Attached::image(300 * KIB, 5 * KIB);
        let (mut world, alice, bob, chat, message) = on_the_server(&image);
        world.server.stop_files_after(Some(1));
        download(&mut world, &bob, &chat, &message).unwrap();
        if !has_it {
            clear(&mut world, &alice, &chat);
        }
        let waits = small(&mut world, &bob, &chat, &message);
        assert_eq!(waits.answer(), None);
        // The image itself goes on coming from the server meanwhile.
        let _shown = meet(&mut world, &alice, &bob, &chat);
        assert_eq!(waits.answer(), Some(Ok(())));
        assert_eq!(roles(&mut world, &bob, &chat, &message).len(), usize::from(has_it));
        assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
        world.server.stop_files_after(None);
        world.run();
        assert!(roles(&mut world, &bob, &chat, &message).contains(&FileRole::Picture));
        assert_eq!(downloads(&world), 1);
    }
}

#[test]
fn the_other_phone_hears_only_of_the_small_version_that_a_list_wants() {
    let image = Attached::image(300 * KIB, 5 * KIB);
    let (mut world, mut alice, bob, chat, message) = on_the_server(&image);
    download(&mut world, &bob, &chat, &message).unwrap();
    let _waits = small(&mut world, &bob, &chat, &message);
    world.show_app(&bob, true);
    let end = RawEnd::new(&mut world, &mut alice, &bob, &chat);
    let Body::FileGet(get) = about_files(&mut world, &end) else {
        panic!("he does without a file that he has");
    };
    assert_eq!(get.part(), FilePart::Small);
}

#[test]
fn a_list_waits_for_an_image_that_only_the_server_brings() {
    let image = Attached::plain_image(300 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&image);
    world.server.stop_files_after(Some(1));
    download(&mut world, &bob, &chat, &message).unwrap();
    let waits = small(&mut world, &bob, &chat, &message);
    world.delete(&alice, &chat).unwrap();
    world.sync(&bob);
    assert_eq!(waits.answer(), None);
    world.server.stop_files_after(None);
    world.run();
    assert_eq!(waits.answer(), Some(Ok(())));
    assert_eq!(here(&mut world, &bob, &chat, &message), image.files);
}

#[test]
fn a_list_has_an_image_come_after_all() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let image = Attached::plain_image(300 * KIB);
    let message = send(&mut world, &alice, &chat, &image).unwrap();
    world.pass(WAY);
    // The user stopped it.
    cancel(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(state(&mut world, &bob, &chat, &message), None);
    let waits = small(&mut world, &bob, &chat, &message);
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Coming));
    assert_eq!(waits.answer(), None);
    world.pass(WAY * 5);
    assert_eq!(waits.answer(), Some(Ok(())));
    assert_eq!(here(&mut world, &bob, &chat, &message), image.files);

    // It was gone the last time that anybody looked.
    for phone in [&alice, &bob] {
        clear(&mut world, phone, &chat);
    }
    download(&mut world, &bob, &chat, &message).unwrap();
    world.pass(WAY * 3);
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Gone));
    world.show_app(&alice, false);
    world.pass(WAY);
    let waits = small(&mut world, &bob, &chat, &message);
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Paused));
    assert_eq!(waits.answer(), None);
    world.show_app(&alice, true);
    connect(&mut world, &alice, &bob);
    world.pass(WAY * 5);
    assert_eq!(waits.answer(), Some(Ok(())));
    assert_eq!(state(&mut world, &bob, &chat, &message), Some(FileState::Gone));
}

#[test]
fn what_a_list_waits_for_outlives_the_app() {
    // Only the other phone has it, or the server may as well: that one is
    // asked when somebody looks at the list again.
    for on_server in [false, true] {
        let image = Attached::image(300 * KIB, 5 * KIB);
        let (mut world, alice, mut bob, chat) = talking();
        if !on_server {
            drop(meet(&mut world, &alice, &bob, &chat));
        }
        let message = send(&mut world, &alice, &chat, &image).unwrap();
        world.sync_all(&[&bob, &alice]);
        assert_eq!(place(&mut world, &bob, &chat, &message).is_some(), on_server);
        download(&mut world, &bob, &chat, &message).unwrap();
        clear_only(&mut world, &bob, &chat, &[FileRole::Small]);
        world.show_app(&alice, false);
        let waits = small(&mut world, &bob, &chat, &message);
        assert_eq!(waits.answer(), None);
        assert_eq!(world.kept(&bob, "files/").len(), 1);
        world.restart(&mut bob);
        assert_eq!(world.kept(&bob, "files/").len(), usize::from(!on_server));
        let _shown = meet(&mut world, &alice, &bob, &chat);
        let has_small = roles(&mut world, &bob, &chat, &message).contains(&FileRole::Small);
        assert_eq!(has_small, !on_server);
        assert!(world.kept(&bob, "files/").is_empty());
    }
}

#[test]
fn a_list_hears_that_an_image_does_not_come() {
    let image = Attached::image(300 * KIB, 5 * KIB);
    let (mut world, alice, bob, chat, message) = on_the_server(&image);
    let waits = small(&mut world, &bob, &chat, &message);
    clear(&mut world, &alice, &chat);
    let shown = meet(&mut world, &alice, &bob, &chat);
    assert_eq!(waits.answer(), Some(Ok(())));
    assert!(records(&mut world, &bob, &chat, &message).is_empty());
    // It does not make this one a message whose image is gone.
    assert_eq!(state(&mut world, &bob, &chat, &message), None);

    drop(shown);
    world.show_app(&alice, false);
    let waits = small(&mut world, &bob, &chat, &message);
    assert_eq!(waits.answer(), None);
    world.delete(&alice, &chat).unwrap();
    world.sync_all(&[&bob]);
    assert_eq!(waits.answer(), Some(Ok(())));
    let waits = small(&mut world, &bob, &chat, &message);
    assert_eq!(waits.answer().unwrap().unwrap_err().kind, ErrorKind::NotFound);
}

#[test]
fn a_list_waits_for_nothing_that_nobody_has() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let image = Attached::image(300 * KIB, 5 * KIB);
    let own = send(&mut world, &bob, &chat, &image).unwrap();
    assert_eq!(small(&mut world, &bob, &chat, &own).answer(), Some(Ok(())));
    clear(&mut world, &bob, &chat);
    let text = world.send(&alice, &chat, "Hello").unwrap();
    let document = send(&mut world, &alice, &chat, &Attached::document(KIB)).unwrap();
    let too_large = Attached::plain_image(usize::try_from(MAX_SMALL_BYTES).unwrap() + 1);
    let too_large = send(&mut world, &alice, &chat, &too_large).unwrap();
    for (message, kind) in [
        (&own, ErrorKind::NotFound),
        (&text, ErrorKind::Unsupported),
        (&document, ErrorKind::Unsupported),
        (&too_large, ErrorKind::Unsupported),
    ] {
        let error = small(&mut world, &bob, &chat, message).answer().unwrap().unwrap_err();
        assert_eq!(error.kind, kind);
    }
}

#[test]
fn a_list_hears_that_the_phone_is_full() {
    let (mut world, alice, bob, chat) = apps_open();
    let message = send(&mut world, &alice, &chat, &Attached::image(300 * KIB, 5 * KIB)).unwrap();
    bob.disk.archive.fill_up();
    connect(&mut world, &alice, &bob);
    // It is tried again for whoever asks.
    assert_eq!(small(&mut world, &bob, &chat, &message).answer(), Some(Ok(())));
    assert!(roles(&mut world, &bob, &chat, &message).is_empty());
    bob.disk.archive.make_room();
    assert_eq!(small(&mut world, &bob, &chat, &message).answer(), Some(Ok(())));
    assert!(roles(&mut world, &bob, &chat, &message).contains(&FileRole::Small));
}
