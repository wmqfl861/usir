// SPDX-License-Identifier: AGPL-3.0-only

//! What the app hears about a file before it goes, which is the way that it
//! would take, and how far it is on a channel.

use futures::{FutureExt, StreamExt};
use usir_dm::delivery::Path;
use usir_dm::engine::{FileRoute, Transfer};
use usir_dm::frame::{self, Body, Hello};
use usir_testkit::transport::FakeRoute;
use usir_types::archive::FileRole;
use usir_types::{ConversationId, ErrorKind, MessageId, Result};

use crate::channels::{MINUTE, RawEnd, SECOND, apps_open, connected};
use crate::files::{
    Attached, KIB, MIB, WAY, break_off, cancel, connect, download, far_apart, here, keep_off_the_server, part, send,
    set_route,
};
use crate::world::{Begun, Phone, World, talking};

/// The app of `phone` asks which way a file would go.
fn asks(world: &mut World, phone: &Phone, chat: &ConversationId) -> Begun<Result<FileRoute>> {
    let (engine, chat) = (phone.engine(), chat.clone());
    world.begin(async move { engine.file_route(&chat).await })
}

/// The same when its phone can tell at once: the way, and how large the file
/// can be.
fn route(world: &mut World, phone: &Phone, chat: &ConversationId) -> (Option<Path>, Option<usize>) {
    let answer = asks(world, phone, chat).answer().expect("it can tell");
    let FileRoute { path, limit } = answer.unwrap();
    (path, limit.map(|limit| usize::try_from(limit).unwrap()))
}

/// How far the file of a message is on the channel of `phone`: how much has
/// arrived as far as it knows, and how much there is.
fn transfer(phone: &Phone, chat: &ConversationId, message: &MessageId) -> Option<(u64, u64)> {
    let mut transfer = phone.engine().transfer(chat, message);
    let now = transfer.next().now_or_never().flatten().expect("how it is now");
    let Transfer { done, total, leaves } = now?;
    assert_eq!(leaves, phone.user.as_str().starts_with("@alice"), "she sent it");
    assert!(done <= total);
    Some((done, total))
}

// --- Which way ----------------------------------------------------------------

#[test]
fn a_direct_channel_takes_every_file() {
    let (mut world, alice, bob, chat, _shown) = connected();
    world.set_file_limit(100 * KIB as u64);
    for phone in [&alice, &bob] {
        world.set_relay_limit(phone, 0);
        assert_eq!(route(&mut world, phone, &chat), (Some(Path::Direct), None));
    }
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    assert_eq!(route(&mut world, &alice, &chat), (Some(Path::Direct), None));
}

#[test]
fn what_the_relays_do_not_take_goes_through_the_server() {
    // What Alice's relay takes and what Bob's does, the server, and the
    // largest file.
    let table = [
        (9, 7, 5, (Path::Relayed, 7)),
        (7, 9, 5, (Path::Relayed, 7)),
        (9, 7, 8, (Path::Relayed, 8)),
        (9, 0, 8, (Path::Server, 8)),
        (0, 7, 8, (Path::Server, 8)),
    ];
    for (own, peer, server, (path, largest)) in table {
        let (mut world, alice, bob, chat) = apps_open();
        set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
        world.set_relay_limit(&alice, own * MIB as u64);
        world.set_relay_limit(&bob, peer * MIB as u64);
        world.set_file_limit(server * MIB as u64);
        let _shown = world.show(&alice, &chat);
        connect(&mut world, &alice, &bob);
        let expected = (Some(path), Some(largest * MIB));
        assert_eq!(route(&mut world, &alice, &chat), expected);
        // The larger of the two ways is what it says: such a file goes.
        let largest = Attached::document(largest * MIB);
        let message = send(&mut world, &alice, &chat, &largest).unwrap();
        world.sync_all(&[&alice, &bob]);
        download(&mut world, &bob, &chat, &message).unwrap();
        assert_eq!(here(&mut world, &bob, &chat, &message), largest.files);

        keep_off_the_server(&mut world, &alice, &bob, &chat);
        let relays = usize::try_from(own.min(peer)).unwrap() * MIB;
        assert_eq!(route(&mut world, &alice, &chat), (Some(Path::Relayed), Some(relays)));
    }
}

#[test]
fn the_phone_looks_for_the_other_one_first() {
    let (mut world, alice, bob, chat) = apps_open();
    world.set_file_limit(5 * MIB as u64);
    let asked = asks(&mut world, &alice, &chat);
    world.pass(SECOND);
    assert_eq!(asked.answer(), None);
    connect(&mut world, &alice, &bob);
    let direct = FileRoute {
        path: Some(Path::Direct),
        limit: None,
    };
    assert_eq!(asked.answer(), Some(Ok(direct)));
}

#[test]
fn the_phone_hears_first_what_the_other_relay_takes() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
    world.set_file_limit(2 * MIB as u64);
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    let asked = asks(&mut world, &alice, &chat);
    assert_eq!(asked.answer(), None);
    let hello = Hello {
        relay_file_limit: Some(5 * MIB as u64),
        ..Hello::default()
    };
    end.send(&mut world, frame::encode(Body::Hello(hello)));
    let relayed = FileRoute {
        path: Some(Path::Relayed),
        limit: Some(5 * MIB as u64),
    };
    assert_eq!(asked.answer(), Some(Ok(relayed)));
}

#[test]
fn a_file_would_go_through_the_server_when_the_other_phone_is_away() {
    let (mut world, alice, bob, chat) = apps_open();
    world.set_file_limit(5 * MIB as u64);
    world.show_app(&bob, false);
    let asked = asks(&mut world, &alice, &chat);
    world.pass(SECOND);
    assert_eq!(asked.answer(), None);
    world.pass(SECOND * 2);
    let server = FileRoute {
        path: Some(Path::Server),
        limit: Some(5 * MIB as u64),
    };
    assert_eq!(asked.answer(), Some(Ok(server)));
    // Nobody waits again soon.
    assert_eq!(route(&mut world, &alice, &chat), (Some(Path::Server), Some(5 * MIB)));
}

#[test]
fn a_file_would_wait_when_nothing_goes_through_the_server() {
    // Whose choice it is.
    for of_peer in [true, false] {
        let (mut world, alice, bob, chat) = apps_open();
        let who = if of_peer { &bob } else { &alice };
        world.set_never_server(who, &chat, Some(true)).unwrap();
        world.sync_all(&[&alice, &bob]);
        world.show_app(&bob, false);
        let asked = asks(&mut world, &alice, &chat);
        world.pass(SECOND * 3);
        assert_eq!(asked.answer(), Some(Ok(FileRoute::default())));
        // Only relays are left when Alice hides her address.
        world.set_relay_limit(&alice, 7 * MIB as u64);
        world.set_hide_ip(&alice, &chat, Some(true)).unwrap();
        let asked = asks(&mut world, &alice, &chat);
        world.pass(SECOND * 3);
        let waits = FileRoute {
            path: None,
            limit: Some(7 * MIB as u64),
        };
        assert_eq!(asked.answer(), Some(Ok(waits)));
    }
}

#[test]
fn a_file_waits_for_the_network() {
    let (mut world, alice, _bob, chat, _shown) = connected();
    world.set_online(&alice, false);
    assert_eq!(route(&mut world, &alice, &chat), (None, None));
}

#[test]
fn no_file_goes_in_a_chat_that_is_not_active() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    for phone in [&alice, &bob] {
        assert_eq!(route(&mut world, phone, &chat), (None, None));
    }
    let nowhere = ConversationId::new("dm/!nowhere:hs1.test");
    let error = asks(&mut world, &alice, &nowhere).answer().unwrap().unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotFound);
}

#[test]
fn a_route_that_nobody_waits_for_is_forgotten() {
    let (mut world, alice, bob, chat) = talking();
    for phone in [&alice, &bob] {
        world.show_app(phone, true);
    }
    drop(asks(&mut world, &alice, &chat));
    world.pass(MINUTE);
    let sent = alice.network.take_to_devices().len();
    world.pass(MINUTE * 10);
    assert_eq!(alice.network.take_to_devices().len(), 0, "after {sent}");
}

// --- How far ------------------------------------------------------------------------

#[test]
fn both_sides_see_how_far_a_file_is() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let size = 9 * MIB as u64;
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    assert_eq!(transfer(&alice, &chat, &message), None);
    world.pass(WAY);
    assert_eq!(transfer(&bob, &chat, &message), Some((0, size)));
    let mut before = 0;
    for _ in 0..2 {
        world.pass(WAY * 3);
        let (arrived, _) = transfer(&alice, &chat, &message).unwrap();
        let (taken, _) = transfer(&bob, &chat, &message).unwrap();
        assert!(before < arrived && arrived <= taken, "{before} {arrived} {taken}");
        assert_eq!(part(&mut world, &bob, &chat, &message), taken);
        before = taken;

        break_off(&mut world, &alice);
        assert_eq!(transfer(&alice, &chat, &message), None);
        assert_eq!(transfer(&bob, &chat, &message), None);
        let here = part(&mut world, &bob, &chat, &message);
        connect(&mut world, &alice, &bob);
        world.pass(WAY);
        // It goes on from there on both sides.
        let (arrived, _) = transfer(&alice, &chat, &message).unwrap();
        let (taken, _) = transfer(&bob, &chat, &message).unwrap();
        assert!(here <= arrived && arrived <= taken, "{here} {arrived} {taken}");
    }
    world.pass(WAY * 10);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(transfer(&alice, &chat, &message), None);
    assert_eq!(transfer(&bob, &chat, &message), None);
}

#[test]
fn an_image_counts_without_its_small_version() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let image = Attached::image(300 * KIB, 50 * KIB);
    let message = send(&mut world, &alice, &chat, &image).unwrap();
    let mut seen = 0;
    while transfer(&bob, &chat, &message).is_some() || seen == 0 {
        for phone in [&alice, &bob] {
            if let Some((_, total)) = transfer(phone, &chat, &message) {
                assert_eq!(total, 300 * KIB as u64);
                seen += 1;
            }
        }
        world.pass(WAY / 2);
    }
    assert_eq!(here(&mut world, &bob, &chat, &message), image.files);
}

#[test]
fn nothing_moves_when_only_the_small_version_does() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    // The small version is larger than what goes before Bob's phone says that
    // it takes it.
    let image = Attached::image(20 * MIB + 1, 5 * MIB / 2);
    let message = send(&mut world, &alice, &chat, &image).unwrap();
    for _ in 0..28 {
        for phone in [&alice, &bob] {
            assert_eq!(transfer(phone, &chat, &message), None);
        }
        world.pass(WAY / 4);
    }
    let small = here(&mut world, &bob, &chat, &message);
    assert_eq!(small.into_keys().collect::<Vec<_>>(), [FileRole::Small]);
}

#[test]
fn a_file_that_the_user_stops_moves_no_more() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let message = send(&mut world, &alice, &chat, &Attached::document(9 * MIB)).unwrap();
    world.pass(WAY * 4);
    assert!(transfer(&alice, &chat, &message).is_some());
    cancel(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(transfer(&bob, &chat, &message), None);
    world.pass(WAY);
    assert_eq!(transfer(&alice, &chat, &message), None);
    download(&mut world, &bob, &chat, &message).unwrap();
    let before = part(&mut world, &bob, &chat, &message);
    assert_eq!(transfer(&bob, &chat, &message), Some((before, 9 * MIB as u64)));
}

#[test]
fn a_file_that_a_phone_cannot_keep_moves_no_more() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let message = send(&mut world, &alice, &chat, &Attached::document(9 * MIB)).unwrap();
    world.pass(WAY * 4);
    bob.disk.archive.fill_up();
    world.pass(WAY * 3);
    assert_eq!(transfer(&bob, &chat, &message), None);
    assert_eq!(transfer(&alice, &chat, &message), None);
}
