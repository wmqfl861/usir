// SPDX-License-Identifier: AGPL-3.0-only

//! Channels between the phones: when there is one, what goes over it, and
//! what becomes of the messages while there is none.

use std::time::Duration;

use serde_json::Value;
use usir_dm::delivery::{OutgoingState, OutgoingStatus, Path};
use usir_dm::engine::{HIDE_IP, NEVER_SERVER, OpenChat};
use usir_testkit::transport::{FakeP2pConfig, FakeRoute};
use usir_types::ConversationId;

use crate::world::{NOTICED, Phone, World, said, talking, through_server, waiting};

const SECOND: Duration = Duration::from_secs(1);
const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(60 * 60);

/// Alice and Bob in a chat, both with the app open.
fn apps_open() -> (World, Phone, Phone, ConversationId) {
    let (mut world, alice, bob, chat) = talking();
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    clear(&[&alice, &bob]);
    (world, alice, bob, chat)
}

/// The same while Alice has the chat on her screen, with the channel that
/// comes of it.
fn connected() -> (World, Phone, Phone, ConversationId, OpenChat) {
    let (mut world, alice, bob, chat) = apps_open();
    let shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    clear(&[&alice, &bob]);
    (world, alice, bob, chat, shown)
}

fn is_connected(world: &World, phone: &Phone) -> bool {
    let links = world.p2p.links_of(&phone.target());
    links.iter().any(|link| link.is_open())
}

/// Forgets what the phones sent so far.
fn clear(phones: &[&Phone]) {
    for phone in phones {
        phone.network.take_in_rooms();
        phone.network.take_to_devices();
        phone.network.take_posts();
    }
}

/// The signals that `phone` sent since the last time.
fn sent_signals(phone: &Phone) -> Vec<(String, Value)> {
    let sent = phone.network.take_to_devices().into_iter();
    sent.filter_map(|(kind, content)| Some((kind.strip_prefix("org.usir.p2p.")?.to_owned(), content)))
        .collect()
}

/// Their kinds.
fn signals(phone: &Phone) -> Vec<String> {
    sent_signals(phone).into_iter().map(|(kind, _)| kind).collect()
}

/// How far a message is that only went over a channel.
fn over(path: Path, state: OutgoingState) -> OutgoingStatus {
    OutgoingStatus {
        state,
        paths: [path].into(),
    }
}

/// When `phone` sends offers while `time` passes, in seconds from now.
fn offers_in(world: &mut World, phone: &Phone, time: Duration) -> Vec<u64> {
    let mut offers = Vec::new();
    for second in 0..=time.as_secs() {
        if signals(phone).iter().any(|kind| kind == "offer") {
            offers.push(second);
        }
        world.pass(SECOND);
    }
    offers
}

// --- When there is a channel ------------------------------------------------

#[test]
fn the_messages_of_a_chat_on_the_screen_go_straight_to_the_peer() {
    let (mut world, alice, bob, chat, _shown) = connected();
    // Nobody syncs from now on.
    let first = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    assert_eq!(world.unread(&bob, &chat), 1);
    let second = world.send(&bob, &chat, "Hi!").unwrap();
    for phone in [&alice, &bob] {
        assert_eq!(
            world.messages(phone, &chat),
            said(&[("alice", "Hello"), ("bob", "Hi!")])
        );
        assert!(phone.network.take_in_rooms().is_empty());
        assert!(phone.network.take_to_devices().is_empty(), "not even a receipt");
    }
    let delivered = over(Path::Direct, OutgoingState::Delivered);
    assert_eq!(world.outgoing(&alice, &chat, &first), delivered);
    assert_eq!(world.outgoing(&bob, &chat, &second), delivered);
}

#[test]
fn a_message_brings_about_the_channel_that_it_goes_over() {
    let (mut world, alice, bob, chat) = apps_open();
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
    assert!(alice.network.take_posts().is_empty());
}

#[test]
fn only_an_app_that_is_open_has_channels() {
    let (mut world, alice, bob, chat) = talking();
    // Neither the one that asks,
    let shown = world.show(&alice, &chat);
    let id = world.send(&alice, &chat, "1").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        through_server(OutgoingState::Sent),
        "it does not wait"
    );
    assert!(signals(&alice).is_empty());
    // nor the one that is asked.
    world.show_app(&alice, true);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(signals(&alice), ["offer"]);
    assert!(signals(&bob).is_empty());

    // The other side hears at once that the app closes.
    world.show_app(&bob, true);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    world.show_app(&alice, false);
    assert!(!is_connected(&world, &alice));
    let id = world.send(&bob, &chat, "2").unwrap();
    assert_eq!(
        world.outgoing(&bob, &chat, &id),
        through_server(OutgoingState::Sent),
        "it does not wait"
    );
    drop(shown);
}

#[test]
fn an_offer_that_comes_shortly_before_the_app_opens_is_answered() {
    for (seconds, answered) in [(9, true), (10, false)] {
        let (mut world, alice, bob, chat) = talking();
        world.show_app(&alice, true);
        let _shown = world.show(&alice, &chat);
        world.sync(&bob);
        world.pass(SECOND * seconds);
        clear(&[&bob]);
        world.show_app(&bob, true);
        assert_eq!(signals(&bob).contains(&"answer".to_owned()), answered, "{seconds}");
        world.sync_all(&[&alice, &bob]);
        assert_eq!(is_connected(&world, &alice), answered, "{seconds}");
    }
}

#[test]
fn a_chat_that_nobody_looks_at_has_no_channel() {
    let (mut world, alice, bob, chat) = talking();
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    clear(&[&alice, &bob]);
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    world.pass(HOUR);
    world.sync_all(&[&alice, &bob]);
    assert!(signals(&alice).is_empty());
    assert!(signals(&bob).is_empty());
}

// --- How long messages wait --------------------------------------------------

#[test]
fn a_message_waits_two_seconds_for_an_answer_and_the_next_ones_do_not() {
    let (mut world, alice, bob, chat) = talking();
    world.show_app(&alice, true);
    let first = world.send(&alice, &chat, "1").unwrap();
    world.pass(Duration::from_millis(1_999));
    assert_eq!(world.outgoing(&alice, &chat, &first), waiting());
    world.pass(Duration::from_millis(1));
    let sent = through_server(OutgoingState::Sent);
    assert_eq!(world.outgoing(&alice, &chat, &first), sent);
    let second = world.send(&alice, &chat, "2").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &second), sent);
    world.pass(HOUR);
    let third = world.send(&alice, &chat, "3").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &third), sent);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(
        world.messages(&bob, &chat),
        said(&[("alice", "1"), ("alice", "2"), ("alice", "3")])
    );
}

#[test]
fn a_message_waits_three_seconds_for_the_channel_which_comes_all_the_same() {
    let (mut world, alice, bob, chat) = apps_open();
    let config = FakeP2pConfig {
        direct_time: SECOND * 5,
        ..FakeP2pConfig::default()
    };
    world.p2p.set_config(config);
    let first = world.send(&alice, &chat, "1").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.pass(Duration::from_millis(2_999));
    assert_eq!(world.outgoing(&alice, &chat, &first), waiting());
    world.pass(Duration::from_millis(1));
    assert_eq!(
        world.outgoing(&alice, &chat, &first),
        through_server(OutgoingState::Sent)
    );
    assert!(world.messages(&bob, &chat).is_empty());

    // Bob gets it over the channel, whatever comes first.
    world.pass(SECOND * 2);
    assert!(is_connected(&world, &alice));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "1")]));
    assert_eq!(
        world.outgoing(&alice, &chat, &first),
        OutgoingStatus {
            state: OutgoingState::Delivered,
            paths: [Path::Server, Path::Direct].into()
        }
    );
    let second = world.send(&alice, &chat, "2").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &second),
        over(Path::Direct, OutgoingState::Delivered)
    );
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "1"), ("alice", "2")]));
}

#[test]
fn offers_to_a_peer_that_is_away_become_rarer() {
    // Of two phones whose offers cross each time, one waits a little longer.
    let alices = [0, 30, 90, 210, 450, 930, 1410, 1890, 2370, 2850, 3330];
    let bobs = [0, 35, 100, 225, 470, 955, 1440, 1925, 2410, 2895, 3380];
    for (first, times) in [(true, alices), (false, bobs)] {
        let (mut world, alice, bob, chat) = talking();
        let phone = if first { &alice } else { &bob };
        world.show_app(phone, true);
        clear(&[phone]);
        let shown = world.show(phone, &chat);
        assert_eq!(offers_in(&mut world, phone, HOUR), times);

        // Opening the chat again is like the first time.
        drop(shown);
        let _shown = world.show(phone, &chat);
        assert_eq!(signals(phone), ["offer"]);
        let id = world.send(phone, &chat, "Hello").unwrap();
        assert_eq!(world.outgoing(phone, &chat, &id), waiting());
    }
}

#[test]
fn a_peer_that_answers_too_late_is_asked_again_at_once() {
    let (mut world, alice, bob, chat) = talking();
    world.show_app(&alice, true);
    let _shown = world.show(&alice, &chat);
    // By the clocks of two phones the offer may still be valid.
    world.pass(SECOND * 20);
    world.show_app(&bob, true);
    clear(&[&alice, &bob]);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    assert_eq!(signals(&bob), ["answer", "candidates", "answer", "candidates"]);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
}

#[test]
fn a_receipt_of_the_peer_brings_the_next_offer_forward() {
    for writes in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        world.show_app(&alice, true);
        let _shown = world.show(&alice, &chat);
        if writes {
            world.send(&alice, &chat, "Hello").unwrap();
        }
        // There were offers after 0, 30 and 90 seconds.
        world.pass(SECOND * 140);
        world.show_app(&bob, true);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(is_connected(&world, &alice), writes);
        world.pass(SECOND * 70);
        world.sync_all(&[&alice, &bob]);
        assert!(is_connected(&world, &alice));
    }
}

// --- Offers that meet --------------------------------------------------------

#[test]
fn of_two_offers_that_cross_one_counts() {
    for bob_first in [false, true] {
        let (mut world, alice, bob, chat) = apps_open();
        let (from_alice, from_bob) = (
            world.send(&alice, &chat, "A").unwrap(),
            world.send(&bob, &chat, "B").unwrap(),
        );
        let order = if bob_first { [&bob, &alice] } else { [&alice, &bob] };
        world.sync_all(&order);
        assert!(is_connected(&world, &alice));
        assert_eq!(world.p2p.sessions().len(), 1);
        assert_eq!(signals(&alice), ["offer", "candidates"]);
        let delivered = over(Path::Direct, OutgoingState::Delivered);
        assert_eq!(world.outgoing(&alice, &chat, &from_alice), delivered);
        assert_eq!(world.outgoing(&bob, &chat, &from_bob), delivered);
    }
}

#[test]
fn the_offer_that_crossed_counts_when_the_other_one_comes_to_nothing() {
    let (mut world, alice, mut bob, chat) = apps_open();
    let _alices = world.show(&alice, &chat);
    // Bob's app ends with Alice's offer in its hands.
    world.lose_sync(&mut bob);
    world.pass(SECOND * 5);
    let _bobs = world.show(&bob, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(!is_connected(&world, &alice));
    world.pass(SECOND * 6);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
}

#[test]
fn what_waited_on_the_server_for_the_app_to_come_back_sets_up_nothing() {
    let (mut world, alice, mut bob, chat) = apps_open();
    let shown = world.show(&alice, &chat);
    world.close(&mut bob);
    world.pass(MINUTE);
    drop(shown);
    world.show_app(&alice, false);
    world.pass(MINUTE);
    clear(&[&alice, &bob]);
    world.open(&mut bob);
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    assert!(signals(&bob).is_empty());
    assert!(world.p2p.sessions().is_empty());
}

// --- Channels that end -------------------------------------------------------

#[test]
fn what_was_on_a_channel_that_broke_goes_through_the_server() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    world.pass(MINUTE);
    world.close(&mut bob);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Sent)
    );
    // It is noticed after a while, and then nobody answers.
    world.pass(NOTICED);
    assert_eq!(world.outgoing(&alice, &chat, &id).state, OutgoingState::Pending);
    world.pass(SECOND * 2);
    let both = OutgoingStatus {
        state: OutgoingState::Sent,
        paths: [Path::Server, Path::Direct].into(),
    };
    assert_eq!(world.outgoing(&alice, &chat, &id), both);
    world.open(&mut bob);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
}

#[test]
fn a_new_network_brings_a_new_channel_at_once() {
    for moves_alice in [true, false] {
        let (mut world, alice, bob, chat, _shown) = connected();
        // Also when the chat is only on the peer's screen.
        let phone = if moves_alice { &alice } else { &bob };
        world.move_to_wifi(phone);
        assert!(!is_connected(&world, &alice));
        world.sync_all(&[&alice, &bob]);
        assert!(is_connected(&world, &alice));
        assert_eq!(world.p2p.sessions().len(), 2);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        assert_eq!(
            world.outgoing(&alice, &chat, &id),
            over(Path::Direct, OutgoingState::Delivered)
        );
    }
}

#[test]
fn there_is_no_channel_after_the_user_left_the_chat_or_blocked_the_peer() {
    for blocks in [true, false] {
        let (mut world, alice, bob, chat, _shown) = connected();
        if blocks {
            world.block(&alice, &bob.user).unwrap();
        } else {
            world.delete(&alice, &chat).unwrap();
        }
        assert!(!is_connected(&world, &alice));
        clear(&[&alice, &bob]);
        let _bobs = world.show(&bob, &chat);
        world.pass(MINUTE);
        world.sync_all(&[&alice, &bob]);
        assert!(signals(&alice).is_empty(), "no answer");
    }
}

// --- Settings ----------------------------------------------------------------

#[test]
fn when_one_side_hides_its_address_only_relays_are_used() {
    for hides_alice in [true, false] {
        let (mut world, alice, bob, chat) = apps_open();
        let hides = if hides_alice { &alice } else { &bob };
        world.set_default(hides, HIDE_IP, true);
        world.sync_all(&[&alice, &bob]);
        clear(&[&alice, &bob]);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.sync_all(&[&alice, &bob]);
        assert_eq!(
            world.outgoing(&alice, &chat, &id),
            over(Path::Relayed, OutgoingState::Delivered)
        );
        no_address_shows(&[&alice, &bob]);
    }
}

/// Checks that the phones told each other no address but those of relays
/// since the last time.
fn no_address_shows(phones: &[&Phone]) {
    let mut candidates = 0;
    for phone in phones {
        for (kind, content) in sent_signals(phone) {
            if kind == "candidates" {
                for candidate in content["candidates"].as_array().unwrap() {
                    assert!(candidate.as_str().unwrap().contains(" typ relay "), "{candidate}");
                    candidates += 1;
                }
            }
        }
    }
    assert!(candidates > 1, "both sides sent some");
}

#[test]
fn a_direct_channel_gives_way_to_relays_when_one_side_hides_its_address() {
    for hides_alice in [true, false] {
        let (mut world, alice, bob, chat, _shown) = connected();
        let hides = if hides_alice { &alice } else { &bob };
        world.set_default(hides, HIDE_IP, true);
        assert!(!is_connected(&world, &alice));
        world.sync_all(&[&alice, &bob]);
        no_address_shows(&[&alice, &bob]);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        assert_eq!(
            world.outgoing(&alice, &chat, &id),
            over(Path::Relayed, OutgoingState::Delivered)
        );
    }
}

#[test]
fn the_settings_of_a_side_reach_the_other_over_the_channel() {
    let (mut world, alice, bob, chat, _shown) = connected();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    assert_eq!(
        bob.view(&chat).unwrap().settings.peer_never_server,
        Some(true),
        "before any sync"
    );
    assert!(is_connected(&world, &alice));
}

// --- Messages that only the peer can help on ---------------------------------

#[test]
fn what_may_not_go_through_the_server_goes_once_the_app_of_the_peer_opens() {
    for never_alice in [true, false] {
        let (mut world, alice, bob, chat) = talking();
        let never = if never_alice { &alice } else { &bob };
        world.set_default(never, NEVER_SERVER, true);
        world.sync_all(&[&alice, &bob]);
        world.show_app(&alice, true);
        clear(&[&alice, &bob]);

        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.pass(SECOND * 2);
        assert_eq!(signals(&alice), ["offer", "watch"]);
        world.pass(HOUR * 3);
        assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
        world.sync_all(&[&alice, &bob]);
        assert!(signals(&bob).is_empty(), "its app is not open");
        clear(&[&alice]);

        // Nobody does anything but opening the app.
        world.show_app(&bob, true);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
        assert_eq!(
            world.outgoing(&alice, &chat, &id),
            over(Path::Direct, OutgoingState::Delivered)
        );
        assert_eq!(signals(&alice), ["offer", "candidates"]);
        assert!(alice.network.take_posts().is_empty());
    }
}

#[test]
fn a_peer_that_nothing_reaches_is_asked_again_before_its_day_is_over() {
    let (mut world, alice, bob, chat) = talking();
    world.set_default(&alice, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(signals(&alice), ["watch"], "also when the app is not open");
    world.pass(HOUR * 23 - SECOND);
    assert!(signals(&alice).is_empty());
    world.pass(SECOND);
    assert_eq!(signals(&alice), ["watch"]);
}

#[test]
fn the_watch_outlives_the_apps() {
    let (mut world, mut alice, mut bob, chat) = talking();
    world.set_default(&alice, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    world.send(&alice, &chat, "Hello").unwrap();
    clear(&[&alice]);
    world.restart(&mut alice);
    world.pass(MINUTE);
    assert!(signals(&alice).is_empty(), "Bob's phone has it already");
    world.sync(&bob);
    world.restart(&mut bob);
    assert!(signals(&bob).is_empty());
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    assert_eq!(signals(&bob), ["online"]);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
}

#[test]
fn a_watch_is_over_after_a_day() {
    let (mut world, mut alice, bob, chat) = talking();
    world.set_default(&alice, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    world.close(&mut alice);
    world.pass(HOUR * 24);
    clear(&[&bob]);
    world.show_app(&bob, true);
    assert!(signals(&bob).is_empty());
}

#[test]
fn phones_that_do_not_reach_each_other_do_not_keep_asking() {
    let (mut world, alice, bob, chat) = apps_open();
    world.p2p.set_route(&alice.target(), &bob.target(), FakeRoute::Blocked);
    world.p2p.set_route(&bob.target(), &alice.target(), FakeRoute::Blocked);
    world.set_default(&alice, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    clear(&[&alice, &bob]);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    let mut sent = Vec::new();
    for second in 0..HOUR.as_secs() {
        sent.extend(signals(&alice).into_iter().map(|kind| (kind, second)));
        world.sync_all(&[&alice, &bob]);
        world.pass(SECOND);
    }
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
    let times = |kind: &str| {
        let of_kind = sent.iter().filter(|(sent, _)| sent == kind);
        of_kind.map(|(_, second)| *second).collect::<Vec<_>>()
    };
    assert_eq!(times("watch"), [1]);
    let offers = [0, 10, 40, 100, 220, 460, 940, 1420, 1900, 2380, 2860, 3340];
    assert_eq!(times("offer"), offers, "one more once it says that it is there");
}
