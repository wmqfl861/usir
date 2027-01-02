// SPDX-License-Identifier: AGPL-3.0-only

//! Channels between the phones: when there is one, what goes over it, and
//! what becomes of the messages while there is none.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use usir_dm::delivery::{OutgoingState, OutgoingStatus, Path};
use usir_dm::engine::{ChatAlert, ChatState, HIDE_IP, NEVER_SERVER, OpenChat};
use usir_dm::frame::{self, Body};
use usir_p2p::MatrixSignaling;
use usir_testkit::transport::{FakeConnector, FakeP2pConfig, FakeRoute};
use usir_types::matrix::{MatrixGateway, SyncItem, ToDeviceEvent};
use usir_types::signaling::{SignalBody, SignalingConfig};
use usir_types::transport::{ConnectRequest, Connector};
use usir_types::{ConnectionKind, ConversationId, Transport, UsirError};

use crate::clock::FAR;
use crate::network::{Call, Fault};
use crate::world::{
    NOTICED, Phone, World, raw_answer, raw_offer, room_of, said, status_of, talking, through_server, waiting,
};

pub const SECOND: Duration = Duration::from_secs(1);
pub const MINUTE: Duration = Duration::from_secs(60);
pub const HOUR: Duration = Duration::from_secs(60 * 60);

/// Alice and Bob in a chat, both with the app open.
pub fn apps_open() -> (World, Phone, Phone, ConversationId) {
    let (mut world, alice, bob, chat) = talking();
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    clear(&[&alice, &bob]);
    (world, alice, bob, chat)
}

/// The same while Alice has the chat on her screen, with the channel that
/// comes of it.
pub fn connected() -> (World, Phone, Phone, ConversationId, OpenChat) {
    let (mut world, alice, bob, chat) = apps_open();
    let shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    clear(&[&alice, &bob]);
    (world, alice, bob, chat, shown)
}

pub fn is_connected(world: &World, phone: &Phone) -> bool {
    !world.channels(phone).is_empty()
}

/// Forgets what the phones sent so far.
pub fn clear(phones: &[&Phone]) {
    for phone in phones {
        phone.network.take_in_rooms();
        phone.network.take_to_devices();
        phone.network.take_posts();
    }
}

/// The signals that `phone` sent since the last time.
pub fn sent_signals(phone: &Phone) -> Vec<(String, Value)> {
    let sent = phone.network.take_to_devices().into_iter();
    sent.filter_map(|(kind, content)| Some((kind.strip_prefix("org.usir.p2p.")?.to_owned(), content)))
        .collect()
}

/// Their kinds.
pub fn signals(phone: &Phone) -> Vec<String> {
    sent_signals(phone).into_iter().map(|(kind, _)| kind).collect()
}

/// How far a message is that only went over a channel.
pub fn over(path: Path, state: OutgoingState) -> OutgoingStatus {
    status_of(state, [path].into())
}

/// When `phone` sends offers while `time` passes, in seconds from now.
pub fn offers_in(world: &mut World, phone: &Phone, time: Duration) -> Vec<u64> {
    let mut offers = Vec::new();
    for second in 0..=time.as_secs() {
        if signals(phone).iter().any(|kind| kind == "offer") {
            offers.push(second);
        }
        world.pass(SECOND);
    }
    offers
}

/// The end of a channel that a test has in place of an app.
pub struct RawEnd {
    pub transport: Arc<dyn Transport>,
    _connector: FakeConnector,
}

impl RawEnd {
    /// `phone` sets up a channel to the app of `peer`. Its own app is closed.
    pub fn new(world: &mut World, phone: &mut Phone, peer: &Phone, chat: &ConversationId) -> Self {
        world.close(phone);
        let (client, clock) = (phone.client(), Arc::new(world.clock.clone()));
        let signaling = MatrixSignaling::new(client.clone(), clock, SignalingConfig::default());
        let connector = world.p2p.connector(phone.target(), Arc::new(signaling));
        let request = ConnectRequest {
            room_id: room_of(chat),
            peer: peer.target(),
            master_key: world.master_key(&peer.user),
            relay_only: false,
        };
        let connects = connector.clone();
        let attempt = world.call(async move { connects.connect(request).await.unwrap() });
        for _ in 0..2 {
            world.sync(peer);
            let client = client.clone();
            world.call(async move { client.sync_once(Duration::ZERO).await.unwrap() });
        }
        world.sync(peer);
        Self {
            transport: world.call(async move { attempt.connected().await.unwrap() }),
            _connector: connector,
        }
    }

    pub fn send(&self, world: &mut World, frame: Vec<u8>) {
        let transport = self.transport.clone();
        world.call(async move { transport.send(frame).await.unwrap() });
    }

    pub fn recv(&self, world: &mut World) -> Body {
        let transport = self.transport.clone();
        let frame = world.call(async move { transport.recv().await.unwrap() });
        frame::decode(&frame.expect("the channel is up")).unwrap()
    }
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
    // The other app is open, so nobody has to tell of that.
    assert!(signals(&alice).iter().all(|kind| kind != "watch"));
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
        status_of(OutgoingState::Delivered, [Path::Server, Path::Direct].into())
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
fn a_receipt_or_a_message_of_the_peer_brings_the_next_offer_forward() {
    for (alice_writes, bob_writes) in [(true, false), (false, true), (false, false)] {
        let (mut world, alice, bob, chat) = talking();
        world.show_app(&alice, true);
        let _shown = world.show(&alice, &chat);
        if alice_writes {
            world.send(&alice, &chat, "Hello").unwrap();
        }
        // There were offers after 0, 30 and 90 seconds.
        world.pass(SECOND * 140);
        if bob_writes {
            world.send(&bob, &chat, "Hello").unwrap();
        }
        world.show_app(&bob, true);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(is_connected(&world, &alice), alice_writes || bob_writes);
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
    // Also when she sets the clock meanwhile.
    for minutes in [0, FAR, -FAR] {
        let (mut world, alice, mut bob, chat) = apps_open();
        let _alices = world.show(&alice, &chat);
        // Bob's app ends with Alice's offer in its hands.
        world.lose_sync(&mut bob);
        world.pass(SECOND * 5);
        let _bobs = world.show(&bob, &chat);
        world.sync_all(&[&alice, &bob]);
        assert!(!is_connected(&world, &alice));
        world.set_clock(&alice, minutes);
        world.pass(SECOND * 6);
        world.sync_all(&[&alice, &bob]);
        assert!(is_connected(&world, &alice), "{minutes}");
    }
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
    let both = status_of(OutgoingState::Sent, [Path::Server, Path::Direct].into());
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
        world.change_network(phone);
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
fn a_new_network_brings_a_new_offer_at_once() {
    let (mut world, alice, _bob, chat) = talking();
    world.show_app(&alice, true);
    let _shown = world.show(&alice, &chat);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(SECOND);
    clear(&[&alice]);
    // The peer cannot reach the phone where the last one says.
    world.change_network(&alice);
    assert_eq!(signals(&alice), ["bye", "offer"]);
    world.pass(SECOND);
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
    world.pass(SECOND);
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
}

#[test]
fn without_a_network_the_phone_does_not_try() {
    let (mut world, alice, bob, chat, _shown) = connected();
    world.set_online(&alice, false);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(HOUR);
    assert!(signals(&alice).is_empty());
    assert_eq!(world.outgoing(&alice, &chat, &id).state, OutgoingState::Pending);
    alice.network.take_posts();
    world.set_online(&alice, true);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    assert!(alice.network.take_posts().is_empty(), "the channel is faster");
}

#[test]
fn an_app_that_opens_again_need_not_wait_until_its_old_channel_breaks() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    world.close(&mut bob);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.open(&mut bob);
    let _bobs = world.show(&bob, &chat);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
}

#[test]
fn an_app_that_quits_tells_the_peer() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    world.quit(&mut bob);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &id), through_server(OutgoingState::Sent));
}

#[test]
fn an_attempt_ends_on_both_sides_when_the_app_of_one_closes() {
    let (mut world, alice, bob, chat) = apps_open();
    let config = FakeP2pConfig {
        direct_time: SECOND * 2,
        ..FakeP2pConfig::default()
    };
    world.p2p.set_config(config);
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    world.show_app(&alice, false);
    world.sync_all(&[&alice, &bob]);
    let id = world.send(&bob, &chat, "Hello").unwrap();
    assert_eq!(
        world.outgoing(&bob, &chat, &id),
        through_server(OutgoingState::Sent),
        "it does not wait"
    );
    world.pass(SECOND * 2);
    assert!(!is_connected(&world, &alice));
}

#[test]
fn a_channel_that_comes_too_late_for_the_app_closes() {
    let (mut world, alice, bob, chat) = apps_open();
    // Bob has her answer, and the channel is up, before the server tells her
    // that the answer went.
    let gate = alice.network.hold_answer(Call::SendToDevice);
    let _shown = world.show(&bob, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    world.show_app(&alice, false);
    gate.open();
    world.run();
    assert!(!is_connected(&world, &alice));
}

#[test]
fn chats_that_are_not_on_the_screen_take_turns() {
    let mut world = World::new();
    let alice = world.phone("alice");
    let mut chats = Vec::new();
    for n in 0..10 {
        let peer = world.phone(&format!("peer{n}"));
        chats.push(world.chat(&alice, &peer));
    }
    chats.sort();
    world.set_default(&alice, NEVER_SERVER, true);
    for chat in &chats {
        world.send(&alice, chat, "Hello").unwrap();
    }
    clear(&[&alice]);
    let offers = |phone: &Phone| signals(phone).into_iter().filter(|kind| kind == "offer").count();
    world.show_app(&alice, true);
    assert_eq!(offers(&alice), 8);
    let _shown = world.show(&alice, &chats[9]);
    assert_eq!(offers(&alice), 1, "it does not wait for its turn");
    world.pass(SECOND * 2);
    assert_eq!(offers(&alice), 1);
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
pub fn no_address_shows(phones: &[&Phone]) {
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
    assert!(candidates >= phones.len(), "each side sent some");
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
fn an_attempt_gives_way_as_well() {
    for hides_alice in [true, false] {
        let (mut world, alice, bob, chat) = apps_open();
        let config = FakeP2pConfig {
            direct_time: SECOND * 2,
            ..FakeP2pConfig::default()
        };
        world.p2p.set_config(config);
        let _shown = world.show(&alice, &chat);
        world.sync_all(&[&alice, &bob]);
        let hides = if hides_alice { &alice } else { &bob };
        world.set_default(hides, HIDE_IP, true);
        clear(&[&alice, &bob]);
        world.sync_all(&[&alice, &bob]);
        world.pass(SECOND * 2);
        world.sync_all(&[&alice, &bob]);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        assert_eq!(
            world.outgoing(&alice, &chat, &id),
            over(Path::Relayed, OutgoingState::Delivered)
        );
    }
}

#[test]
fn an_answer_that_is_on_its_way_brings_no_address_after_it() {
    let (mut world, alice, bob, chat) = apps_open();
    let _shown = world.show(&alice, &chat);
    clear(&[&alice]);
    let gate = bob.network.hold(Call::SendToDevice);
    world.sync(&bob);
    assert_eq!(signals(&bob), ["answer"]);
    world.set_default(&bob, HIDE_IP, true);
    gate.open();
    world.run();
    world.sync_all(&[&alice, &bob]);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Relayed, OutgoingState::Delivered)
    );
    no_address_shows(&[&bob]);
}

#[test]
fn a_channel_through_relays_stays_when_the_peer_tells_that_it_wants_them() {
    let (mut world, alice, bob, chat) = apps_open();
    let down = Fault::Refused(UsirError::network("down"));
    bob.network.fault(Call::SendToDevice, down);
    world.set_default(&bob, HIDE_IP, true);
    let _shown = world.show(&alice, &chat);
    clear(&[&alice, &bob]);
    world.sync_all(&[&alice, &bob]);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Relayed, OutgoingState::Delivered)
    );
    no_address_shows(&[&alice, &bob]);
    assert_eq!(world.p2p.sessions().len(), 1);
}

/// How the channel between two phones goes, if there is one.
fn kind_between(world: &World, alice: &Phone, bob: &Phone) -> Option<ConnectionKind> {
    let mut channels = world.channels_between(alice, bob).into_iter();
    let kind = channels.next().map(|channel| channel.connection_kind());
    assert!(channels.next().is_none(), "one is enough");
    kind
}

#[test]
fn the_phones_connect_directly_once_nobody_hides_the_address_any_more() {
    for hide in [[true, false], [false, true], [true, true]] {
        let (mut world, alice, bob, chat) = apps_open();
        let mut hiding = Vec::new();
        for (phone, hides) in [&alice, &bob].into_iter().zip(hide) {
            if hides {
                world.set_hide_ip(phone, &chat, Some(true)).unwrap();
                hiding.push(phone);
            }
        }
        world.sync_all(&[&alice, &bob]);
        let _shown = world.show(&alice, &chat);
        world.sync_all(&[&alice, &bob]);
        while let Some(phone) = hiding.pop() {
            assert_eq!(kind_between(&world, &alice, &bob), Some(ConnectionKind::Relayed));
            assert_eq!(world.p2p.sessions().len(), 1, "one side is enough to stay with it");
            world.set_hide_ip(phone, &chat, None).unwrap();
            world.sync_all(&[&alice, &bob]);
            world.pass(SECOND);
        }
        assert_eq!(
            kind_between(&world, &alice, &bob),
            Some(ConnectionKind::Direct),
            "{hide:?}"
        );
        let sessions = world.p2p.sessions().len();
        world.pass(HOUR);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.p2p.sessions().len(), sessions, "that one stays");
        assert_eq!(kind_between(&world, &alice, &bob), Some(ConnectionKind::Direct));
    }
}

#[test]
fn whoever_insisted_on_relays_connects_directly_once_the_peer_knows() {
    let (mut world, alice, bob, chat) = apps_open();
    let refuse = |phone: &Phone| {
        let down = Fault::Refused(UsirError::network("down"));
        phone.network.fault(Call::SendToDevice, down);
    };
    refuse(&bob);
    world.set_hide_ip(&bob, &chat, Some(true)).unwrap();
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(kind_between(&world, &alice, &bob), Some(ConnectionKind::Relayed));

    // Only his phone knows why: hers would have gone directly. And it takes
    // a moment until his server passes on that he does not insist any more.
    refuse(&bob);
    world.set_hide_ip(&bob, &chat, None).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(kind_between(&world, &alice, &bob), Some(ConnectionKind::Relayed));
    world.pass(SECOND * 5);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(kind_between(&world, &alice, &bob), Some(ConnectionKind::Direct));
    assert_eq!(world.p2p.sessions().len(), 2);
}

#[test]
fn an_offer_that_insists_on_relays_for_the_peer_is_answered_all_the_same() {
    let (mut world, alice, bob, chat) = apps_open();
    world.set_hide_ip(&bob, &chat, Some(true)).unwrap();
    world.sync_all(&[&alice, &bob]);
    // Alice's phone has not heard that he does not hide any more.
    world.set_hide_ip(&bob, &chat, None).unwrap();
    let _shown = world.show(&alice, &chat);
    clear(&[&alice, &bob]);
    world.sync(&bob);
    assert_eq!(signals(&bob), ["answer", "candidates"]);
    world.sync_all(&[&alice, &bob]);
    world.pass(SECOND);
    assert_eq!(kind_between(&world, &alice, &bob), Some(ConnectionKind::Direct));
    assert_eq!(world.p2p.sessions().len(), 2);
}

#[test]
fn a_channel_through_relays_stays_when_there_is_no_other_way() {
    let (mut world, alice, bob, chat) = apps_open();
    world
        .p2p
        .set_route(&alice.target(), &bob.target(), FakeRoute::RelayOnly);
    world.set_hide_ip(&bob, &chat, Some(true)).unwrap();
    world.sync_all(&[&alice, &bob]);
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(kind_between(&world, &alice, &bob), Some(ConnectionKind::Relayed));
    // The phones look for a direct way once, and take what they find.
    world.set_hide_ip(&bob, &chat, None).unwrap();
    for _ in 0..60 {
        world.sync_all(&[&alice, &bob]);
        world.pass(MINUTE);
    }
    assert_eq!(kind_between(&world, &alice, &bob), Some(ConnectionKind::Relayed));
    assert_eq!(world.p2p.sessions().len(), 2);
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

/// The offers that could not go say nothing about Bob, so the next one comes
/// as soon as ever.
#[test]
fn a_server_that_was_away_does_not_make_offers_rarer() {
    let (mut world, alice, bob, chat) = apps_open();
    world.set_default(&bob, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    alice.network.set_online(false);
    let _shown = world.show(&alice, &chat);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(MINUTE * 10);
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());
    alice.network.set_online(true);
    world.sync(&alice);
    world.pass(SECOND * 30);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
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

#[test]
fn the_phone_says_each_time_that_its_app_opens_until_the_two_meet() {
    let (mut world, alice, bob, chat) = talking();
    world.set_default(&alice, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    world.send(&alice, &chat, "Hello").unwrap();
    world.sync(&bob);
    clear(&[&bob]);
    for _ in 0..3 {
        world.show_app(&bob, true);
        assert_eq!(signals(&bob), ["online"]);
        world.pass(MINUTE);
        world.show_app(&bob, false);
        assert!(signals(&bob).is_empty());
    }
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    world.show_app(&bob, false);
    clear(&[&bob]);
    world.show_app(&bob, true);
    assert!(signals(&bob).is_empty());
}

#[test]
fn a_watch_goes_from_the_phone_of_now_to_the_phone_of_now() {
    for replaces_alice in [true, false] {
        let (mut world, mut alice, mut bob, chat) = talking();
        world.set_default(&alice, NEVER_SERVER, true);
        world.sync_all(&[&alice, &bob]);
        let id = world.send(&alice, &chat, "Hello").unwrap();
        world.sync(&bob);
        clear(&[&alice]);
        if replaces_alice {
            let backup = alice.disk.copy();
            alice = world.replace_phone(alice, backup, &[&bob]);
            world.sync(&alice);
        } else {
            let backup = bob.disk.copy();
            bob = world.replace_phone(bob, backup, &[&alice]);
        }
        assert_eq!(signals(&alice), ["watch"]);
        world.sync_all(&[&alice, &bob]);
        world.show_app(&alice, true);
        world.show_app(&bob, true);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
        assert_eq!(
            world.outgoing(&alice, &chat, &id),
            over(Path::Direct, OutgoingState::Delivered)
        );
    }
}

// --- Whom a phone answers ----------------------------------------------------

#[test]
fn before_the_user_accepts_the_phone_answers_nothing() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.show_app(&bob, true);
    clear(&[&bob]);
    bob.network.take_calls();
    let offer = raw_offer(&world, 1);
    world.signal(&alice, &bob, &chat, offer);
    world.signal(&alice, &bob, &chat, SignalBody::Watch);
    world.sync(&bob);
    assert_eq!(bob.network.take_calls(), [], "nor does it ask for anything");
    // They do not count later either.
    world.accept(&bob, &chat).unwrap();
    world.sync(&bob);
    assert_eq!(bob.state(&chat), Some(ChatState::Active));
    assert!(signals(&bob).is_empty());
}

#[test]
fn a_blocked_peer_gets_no_answer() {
    let (mut world, alice, bob, chat) = apps_open();
    world.block(&bob, &alice.user).unwrap();
    bob.network.take_calls();
    let offer = raw_offer(&world, 1);
    world.signal(&alice, &bob, &chat, offer);
    world.signal(&alice, &bob, &chat, SignalBody::Watch);
    world.sync(&bob);
    assert_eq!(bob.network.take_calls(), []);
    world.unblock(&bob, &alice.user).unwrap();
    assert!(signals(&bob).is_empty());
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
}

/// The phones go by the clocks of their servers then. Nothing waits for
/// something that is hours away by the clock of one of them.
#[test]
fn phones_connect_directly_whatever_their_clocks_say() {
    for ahead in [(60, 0), (0, 60), (-60, 0), (0, -60), (-60, 60)] {
        let (mut world, alice, bob, chat) = talking();
        for (phone, minutes) in [(&alice, ahead.0), (&bob, ahead.1)] {
            world.set_clock(phone, minutes);
            world.show_app(phone, true);
            world.set_never_server(phone, &chat, Some(true)).unwrap();
        }
        world.sync_all(&[&alice, &bob]);
        for (from, text) in [(&alice, "one"), (&bob, "two")] {
            let sent = world.send(from, &chat, text).unwrap();
            world.sync_all(&[&alice, &bob]);
            let delivered = over(Path::Direct, OutgoingState::Delivered);
            assert_eq!(world.outgoing(from, &chat, &sent), delivered, "{ahead:?}");
        }
        for phone in [&alice, &bob] {
            let mut messages = world.messages(phone, &chat);
            assert_eq!(
                messages.split_off(messages.len() - 2),
                said(&[("alice", "one"), ("bob", "two")])
            );
        }
        world.pass(MINUTE);
        assert!(is_connected(&world, &alice) && is_connected(&world, &bob), "{ahead:?}");
    }
}

/// An answer that comes after the offer expired gets a goodbye, but not from
/// a phone that has nothing more to do with the peer.
#[test]
fn a_late_answer_gets_no_word_once_the_chat_is_over() {
    type Ends = fn(&mut World, &Phone, &Phone, &ConversationId);
    let none = |_: &mut World, _: &Phone, _: &Phone, _: &ConversationId| {};
    let blocks = |world: &mut World, alice: &Phone, bob: &Phone, _: &ConversationId| {
        world.block(alice, &bob.user).unwrap();
    };
    let leaves = |world: &mut World, alice: &Phone, _: &Phone, chat: &ConversationId| {
        world.delete(alice, chat).unwrap();
    };
    let is_left = |world: &mut World, _: &Phone, bob: &Phone, chat: &ConversationId| {
        world.delete(bob, chat).unwrap();
    };
    let cases: [(Ends, &[&str]); 4] = [(none, &["bye"]), (blocks, &[]), (leaves, &[]), (is_left, &[])];
    for (case, (ends, answer)) in cases.into_iter().enumerate() {
        let (mut world, alice, bob, chat) = talking();
        clear(&[&alice]);
        world.show_app(&alice, true);
        drop(world.show(&alice, &chat));
        let (kind, offer) = sent_signals(&alice).remove(0);
        assert_eq!(kind, "offer");
        world.pass(SECOND * 15);
        ends(&mut world, &alice, &bob, &chat);
        world.sync(&alice);
        clear(&[&alice]);
        world.signal(&bob, &alice, &chat, raw_answer(&offer));
        world.sync(&alice);
        assert_eq!(signals(&alice), answer, "case {case}");
    }
}

#[test]
fn an_attempt_ends_without_a_word_when_the_user_blocks_the_peer() {
    let (mut world, alice, bob, chat) = apps_open();
    let _shown = world.show(&alice, &chat);
    assert_eq!(signals(&alice), ["offer"]);
    world.block(&alice, &bob.user).unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(signals(&bob), ["answer", "candidates"]);
    world.sync_all(&[&alice, &bob]);
    assert!(signals(&alice).is_empty());
    assert!(!is_connected(&world, &alice));
    // The two meet again once she changes her mind.
    world.unblock(&alice, &bob.user).unwrap();
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
}

#[test]
fn the_offer_of_a_peer_that_has_just_accepted_is_answered() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    clear(&[&alice]);
    // It can come before the news that he did.
    let early = raw_offer(&world, 1);
    world.signal(&bob, &alice, &chat, early);
    world.sync(&alice);
    assert_eq!(alice.state(&chat), Some(ChatState::Requested));
    assert!(signals(&alice).is_empty());
    world.accept(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(signals(&alice), ["answer", "candidates"]);

    // That one was not from his app.
    let _shown = world.show(&bob, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
}

#[test]
fn a_signal_about_another_chat_counts_for_nothing() {
    let (mut world, alice, bob, chat) = apps_open();
    let carol = world.phone("carol");
    let with_carol = world.chat(&alice, &carol);
    clear(&[&alice]);
    // Carol knows the room of Alice and Bob from somewhere.
    let offer = raw_offer(&world, 1);
    world.signal(&carol, &alice, &chat, offer);
    world.signal(&carol, &alice, &chat, SignalBody::Watch);
    world.sync(&alice);
    assert!(signals(&alice).is_empty());
    // Bob's phone does not know the one of Alice and Carol.
    let offer = raw_offer(&world, 2);
    world.signal(&alice, &bob, &with_carol, offer);
    world.signal(&alice, &bob, &with_carol, SignalBody::Watch);
    world.sync(&bob);
    assert!(signals(&bob).is_empty());
}

#[test]
fn a_new_phone_is_answered_once_the_server_lists_it() {
    for listed in [true, false] {
        let (mut world, alice, bob, chat) = apps_open();
        let backup = bob.disk.copy();
        let bob = world.replace_phone(bob, backup, &[]);
        world.sync(&bob);
        world.show_app(&bob, true);
        clear(&[&alice, &bob]);
        let device = world.device_key(&bob.client());
        alice.network.list_late(device.clone(), if listed { 2 } else { 9 });
        let _shown = world.show(&bob, &chat);
        let [(kind, content)] = &bob.network.take_to_devices()[..] else {
            panic!("an offer alone");
        };
        alice.network.make_up(&SyncItem::ToDevice(ToDeviceEvent {
            sender: bob.user.clone(),
            sender_device: Some(bob.target().device_id),
            sender_key: Some(device),
            sender_master_key: None,
            event_type: kind.clone(),
            content: content.clone(),
        }));
        world.run();
        assert!(signals(&alice).is_empty());
        for _ in 0..3 {
            world.pass(SECOND);
            drop(alice.engine().synced());
            alice.network.synced(&[]);
            world.run();
        }
        assert_eq!(!signals(&alice).is_empty(), listed);
    }
}

#[test]
fn a_chat_follows_the_peer_to_another_phone() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let bobs_other = world.second_phone(&bob);
    alice.identity.devices_changed(&bob.user);
    world.sync_all(&[&alice, &bobs_other]);
    assert!(is_connected(&world, &bob), "a phone that does nothing changes nothing");
    world.show_app(&bobs_other, true);
    let _bobs = world.show(&bobs_other, &chat);
    world.sync_all(&[&alice, &bobs_other]);
    assert!(is_connected(&world, &bobs_other));
    assert!(!is_connected(&world, &bob));
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(world.messages(&bobs_other, &chat), said(&[("alice", "Hello")]));
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
}

#[test]
fn a_new_identity_of_the_peer_ends_the_channel_until_the_user_confirms_it() {
    let (mut world, alice, bob, chat, _shown) = connected();
    world.reset_identity(&bob.client());
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert_eq!(alice.view(&chat).unwrap().alerts, [ChatAlert::IdentityChanged]);
    assert!(!is_connected(&world, &alice));
    clear(&[&alice, &bob]);
    let _bobs = world.show(&bob, &chat);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.sync_all(&[&alice, &bob]);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    assert!(signals(&alice).is_empty());
    assert_eq!(world.outgoing(&alice, &chat, &id), waiting());

    world.confirm(&alice, &bob.user);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
}

// --- What the frames say -----------------------------------------------------

#[test]
fn a_greeting_comes_first_and_what_makes_no_sense_is_skipped() {
    let (mut world, alice, mut bob, chat) = apps_open();
    world.set_never_server(&alice, &chat, Some(true)).unwrap();
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    let Body::Hello(hello) = end.recv(&mut world) else {
        panic!("no greeting");
    };
    assert_eq!(hello.protocol_version, frame::PROTOCOL_VERSION);
    let session = world.p2p.sessions().pop().unwrap();
    assert_eq!(hello.session_id, session.as_str());
    let policy = hello.policy.unwrap();
    assert!(policy.never_server && !policy.hide_ip);
    assert_eq!(hello.relay_file_limit, Some(200 << 20));
    assert!(hello.summary.is_some());

    for frame in [Vec::new(), b"nonsense".to_vec(), vec![0xFF; 40]] {
        end.send(&mut world, frame);
    }
    end.send(&mut world, frame::encode(Body::Ping(frame::Ping { nonce: 7 })));
    assert_eq!(end.recv(&mut world), Body::Pong(frame::Pong { nonce: 7 }));
    assert!(end.transport.is_open());

    // The peer goes. Without a word it would take a while to notice.
    let reason = "cancelled".to_owned();
    end.send(&mut world, frame::encode(Body::Bye(frame::Bye { reason })));
    assert!(!end.transport.is_open());
}

#[test]
fn many_messages_of_both_sides_arrive_once_and_in_order() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let mut all = Vec::new();
    for n in 0..40 {
        for (phone, name) in [(&alice, "alice"), (&bob, "bob")] {
            let body = format!("{n} of {name}");
            world.send(phone, &chat, &body).unwrap();
            all.push((name.to_owned(), body));
        }
    }
    for phone in [&alice, &bob] {
        assert_eq!(world.messages(phone, &chat), all);
        assert_eq!(world.unread(phone, &chat), 40);
    }
    let longest = "x".repeat(39 * 1024);
    let id = world.send(&alice, &chat, &longest).unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
}

#[test]
fn a_receipt_goes_only_once_the_message_is_saved() {
    let (mut world, alice, bob, chat, _shown) = connected();
    bob.disk.set_full(true);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Sent)
    );
    bob.disk.set_full(false);
    world.pass(MINUTE);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
}

#[test]
fn the_settings_of_a_peer_that_never_told_them_come_with_the_greeting() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    let down = Fault::Refused(UsirError::network("down"));
    bob.network.fault(Call::SendToDevice, down);
    world.accept(&bob, &chat).unwrap();
    world.sync(&alice);
    assert_eq!(alice.view(&chat).unwrap().settings.peer_never_server, None);
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &alice));
    assert_eq!(alice.view(&chat).unwrap().settings.peer_never_server, Some(false));
}
