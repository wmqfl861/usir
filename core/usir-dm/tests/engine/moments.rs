// SPDX-License-Identifier: AGPL-3.0-only

//! Channels at awkward moments: what crosses, what comes too late, and what
//! comes while the phone still looks something up.

use std::time::Duration;

use serde_json::json;
use usir_dm::delivery::{OutgoingState, OutgoingStatus, Path};
use usir_dm::engine::{ChatState, HIDE_IP, NEVER_SERVER};
use usir_dm::events::POLICY;
use usir_dm::frame::{self, Body};
use usir_testkit::transport::{FakeP2pConfig, FakeRoute};
use usir_types::matrix::{SyncItem, ToDeviceEvent};
use usir_types::signaling::{Bye, ByeReason, Candidates, SessionId, Signal, SignalBody, SignalingConfig};
use usir_types::{Clock, ConversationId, DeviceId, DeviceKey, MasterKey, UserId, UsirError};

use crate::channels::{
    HOUR, MINUTE, RawEnd, SECOND, apps_open, clear, connected, is_connected, no_address_shows, over, sent_signals,
    signals,
};
use crate::network::{Call, Fault};
use crate::trust::{from_unknown, no_server};
use crate::world::{Phone, World, raw_answer, raw_offer, room_of, said, start, talking, through_server};

/// What `device` sends about `chat` in the name of `user`. The gateway knows
/// that `identity` vouches for the device, or cannot tell.
fn from(
    world: &World,
    (user, device, identity): (&UserId, &DeviceKey, Option<&MasterKey>),
    chat: &ConversationId,
    body: SignalBody,
) -> SyncItem {
    let config = SignalingConfig::default();
    let signal = Signal::stamp(room_of(chat), world.clock.now(), &config, body);
    SyncItem::ToDevice(ToDeviceEvent {
        sender: user.clone(),
        sender_device: Some(DeviceId::new("ANOTHER")),
        sender_key: Some(device.clone()),
        sender_master_key: identity.cloned(),
        event_type: signal.event_type().to_owned(),
        content: signal.to_content(),
    })
}

/// Channels take that long to come up.
fn slow(world: &World, time: Duration) {
    world.p2p.set_config(FakeP2pConfig {
        direct_time: time,
        relay_time: time,
        ..FakeP2pConfig::default()
    });
}

// --- What a channel depends on ------------------------------------------------

#[test]
fn a_channel_ends_as_soon_as_the_check_finds_another_identity() {
    let (mut world, alice, bob, _chat, _shown) = connected();
    world.reset_identity(&bob.client());
    // The phone does not know yet which devices that one vouches for.
    let gate = alice.network.hold(Call::Devices);
    alice.identity.devices_changed(&bob.user);
    world.run();
    assert!(!is_connected(&world, &alice));
    gate.open();
    world.run();
    assert!(!is_connected(&world, &alice));
}

#[test]
fn there_is_no_channel_while_the_settings_cannot_be_read() {
    let (mut world, alice, bob, chat, _shown) = connected();
    alice.disk.lose_settings(true);
    world.set_default(&alice, HIDE_IP, true);
    assert!(!is_connected(&world, &alice), "it shows the address");
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    assert!(signals(&alice).is_empty());
    alice.disk.lose_settings(false);
    world.pass(MINUTE);
    world.sync_all(&[&alice, &bob]);
    no_address_shows(&[&alice, &bob]);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Relayed, OutgoingState::Delivered)
    );
}

#[test]
fn a_device_that_is_not_known_yet_can_ask_to_hide_the_addresses() {
    let (mut world, alice, bob, chat) = apps_open();
    let told = no_server(&world, &chat);
    let note = from_unknown(&bob.user, &DeviceKey::new("made up"), POLICY, told);
    alice.network.make_up(&note);
    world.run();
    let _shown = world.show(&alice, &chat);
    let (kind, offer) = sent_signals(&alice).remove(0);
    assert_eq!((kind.as_str(), &offer["relay_only"]), ("offer", &json!(true)));
}

#[test]
fn a_chat_that_is_open_twice_stays_on_the_screen_when_one_closes() {
    let (mut world, alice, _bob, chat) = talking();
    world.show_app(&alice, true);
    let first = world.show(&alice, &chat);
    let second = world.show(&alice, &chat);
    drop(first);
    world.run();
    clear(&[&alice]);
    world.pass(SECOND * 30);
    assert_eq!(signals(&alice), ["offer"]);
    drop(second);
    world.pass(HOUR);
    assert!(signals(&alice).is_empty());
}

#[test]
fn offers_begin_afresh_when_the_app_opens_and_on_another_network() {
    type Begins = fn(&mut World, &Phone);
    let opens = |world: &mut World, alice: &Phone| {
        world.show_app(alice, false);
        world.show_app(alice, true);
    };
    let moves = |world: &mut World, alice: &Phone| world.change_network(alice);
    for begins in [opens as Begins, moves] {
        let (mut world, alice, _bob, chat) = talking();
        world.show_app(&alice, true);
        let _shown = world.show(&alice, &chat);
        // The next one would go after 1410 seconds.
        world.pass(SECOND * 1000);
        clear(&[&alice]);
        begins(&mut world, &alice);
        assert_eq!(signals(&alice), ["offer"]);
        world.pass(SECOND * 30);
        assert_eq!(signals(&alice), ["offer"]);
    }
}

#[test]
fn a_message_that_the_user_sends_just_when_the_app_opens_waits_for_the_channel() {
    let (mut world, mut alice, bob, chat) = apps_open();
    world.close(&mut alice);
    world.begin_app(&mut alice);
    let id = world.begin(alice.sending(&chat, "Hello")).answer().unwrap().unwrap();
    world.sync_all(&[&alice, &bob]);
    assert_eq!(
        world.outgoing(&alice, &chat, &id),
        over(Path::Direct, OutgoingState::Delivered)
    );
}

#[test]
fn an_app_that_opens_with_something_to_send_asks_once() {
    let (mut world, mut alice, _bob, chat) = talking();
    world.set_default(&alice, NEVER_SERVER, true);
    world.show_app(&alice, true);
    world.send(&alice, &chat, "Hello").unwrap();
    world.pass(MINUTE);
    clear(&[&alice]);
    world.restart(&mut alice);
    assert_eq!(signals(&alice), ["offer"]);
}

#[test]
fn a_channel_that_was_renewed_is_not_owed_any_more() {
    let (mut world, alice, bob, _chat, shown) = connected();
    world.change_network(&alice);
    world.sync_all(&[&alice, &bob]);
    let channels = world.channels(&alice);
    assert_eq!(channels.len(), 1);
    drop(shown);
    world.run();
    clear(&[&alice, &bob]);
    channels[0].disconnect();
    world.pass(HOUR);
    assert!(signals(&alice).is_empty());
    assert!(signals(&bob).is_empty());
}

// --- What comes at the same time -----------------------------------------------

#[test]
fn an_offer_that_is_on_its_way_when_the_app_closes_is_taken_back() {
    let (mut world, alice, bob, chat) = apps_open();
    let gate = alice.network.hold_answer(Call::SendToDevice);
    let _shown = world.show(&alice, &chat);
    world.show_app(&alice, false);
    assert_eq!(signals(&alice), ["offer"]);
    gate.open();
    world.run();
    assert_eq!(signals(&alice), ["bye"]);
    world.sync_all(&[&alice, &bob]);
    assert!(!is_connected(&world, &bob));
}

#[test]
fn a_channel_that_comes_up_just_when_the_user_blocks_the_peer_closes() {
    let (mut world, alice, bob, chat) = apps_open();
    slow(&world, SECOND);
    let _shown = world.show(&alice, &chat);
    world.sync_all(&[&alice, &bob]);
    // Alice's phone is busy with something else when it comes up.
    let gate = alice.disk.hold();
    world.begin(alice.sending(&chat, "Hello"));
    world.pass(SECOND);
    assert!(is_connected(&world, &bob));
    let (engine, user) = (alice.engine(), bob.user.clone());
    world.begin(async move { engine.block(user, None, true).await });
    gate.open();
    world.run();
    assert!(!is_connected(&world, &bob));
}

#[test]
fn the_phone_that_yields_takes_its_own_offer_back() {
    let (mut world, alice, bob, chat) = apps_open();
    let _alices = world.show(&alice, &chat);
    let _bobs = world.show(&bob, &chat);
    let (_, own) = sent_signals(&bob).remove(0);
    world.sync(&bob);
    let sent = sent_signals(&bob);
    let byes: Vec<_> = sent.iter().filter(|(kind, _)| kind == "bye").collect();
    let [(_, bye)] = &byes[..] else {
        panic!("one offer, one goodbye: {sent:?}");
    };
    assert_eq!(bye["session_id"], own["session_id"]);
    assert_eq!(bye["reason"], json!("superseded"));
}

/// An offer that crosses Alice's own waits until hers has come to nothing.
#[test]
fn an_offer_that_crossed_counts_no_more_once_the_peer_answers_or_takes_it_back() {
    type Then = fn(SessionId, SignalBody) -> Option<SignalBody>;
    let nothing: Then = |_, _| None;
    let answers: Then = |_, answer| Some(answer);
    let takes_back: Then = |session_id, _| {
        let reason = ByeReason::SUPERSEDED;
        Some(SignalBody::Bye(Bye { session_id, reason }))
    };
    for (then, next) in [(nothing, "answer"), (answers, "offer"), (takes_back, "offer")] {
        let (mut world, alice, bob, chat) = talking();
        clear(&[&alice]);
        world.show_app(&alice, true);
        let _shown = world.show(&alice, &chat);
        let (_, own) = sent_signals(&alice).remove(0);
        let crosses = raw_offer(&world, 1);
        let session = crosses.session_id().unwrap().clone();
        world.signal(&bob, &alice, &chat, crosses);
        if let Some(body) = then(session, raw_answer(&own)) {
            world.signal(&bob, &alice, &chat, body);
        }
        world.sync(&alice);
        let sent = signals(&alice);
        assert!(!sent.contains(&"answer".to_owned()), "{sent:?}");
        clear(&[&alice]);
        // Hers comes to nothing.
        world.change_network(&alice);
        let sent = signals(&alice).into_iter();
        let begun: Vec<_> = sent.filter(|kind| kind == "offer" || kind == "answer").collect();
        assert_eq!(begun, [next]);
    }
}

#[test]
fn an_attempt_through_relays_goes_on_when_the_peer_tells_that_it_wants_them() {
    let (mut world, alice, bob, chat) = apps_open();
    slow(&world, SECOND * 20);
    let down = Fault::Refused(UsirError::network("down"));
    bob.network.fault(Call::SendToDevice, down);
    world.set_default(&bob, HIDE_IP, true);
    let _shown = world.show(&bob, &chat);
    world.sync_all(&[&alice, &bob]);
    clear(&[&bob]);
    for _ in 0..20 {
        world.pass(SECOND);
        world.sync_all(&[&alice, &bob]);
    }
    let told = bob.network.take_to_devices();
    assert!(told.iter().any(|(kind, _)| kind == POLICY), "only now");
    assert!(is_connected(&world, &alice));
    assert_eq!(world.p2p.sessions().len(), 1);
}

#[test]
fn an_offer_that_comes_while_the_phone_still_joins_is_answered() {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.request(&alice, &bob);
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    let gate = bob.network.hold_answer(Call::Join);
    let accepting = world.begin(bob.accepting(&chat));
    world.sync(&alice);
    let _shown = world.show(&alice, &chat);
    clear(&[&bob]);
    world.sync(&bob);
    assert!(signals(&bob).is_empty());
    gate.open();
    world.run();
    accepting.answer().unwrap().unwrap();
    assert_eq!(signals(&bob), ["answer", "candidates"]);
}

// --- Phones that are gone, and new ones ----------------------------------------

#[test]
fn an_offer_to_a_phone_that_is_gone_brings_a_look_for_the_new_one() {
    for is_gone in [true, false] {
        let (mut world, alice, mut bob, chat) = apps_open();
        if is_gone {
            let backup = bob.disk.copy();
            bob = world.replace_phone(bob, backup, &[]);
            world.show_app(&bob, true);
            world.sync(&bob);
        } else {
            let down = Fault::Refused(UsirError::network("down"));
            alice.network.fault(Call::SendToDevice, down);
        }
        alice.network.take_calls();
        let _shown = world.show(&alice, &chat);
        assert_eq!(alice.network.take_calls().contains(&Call::Devices), is_gone);
        world.sync_all(&[&alice, &bob]);
        assert_eq!(is_connected(&world, &bob), is_gone);
    }
}

#[test]
fn a_watch_for_a_phone_that_is_gone_goes_to_the_new_one() {
    let (mut world, alice, bob, chat) = talking();
    world.set_default(&alice, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.send(&alice, &chat, "Hello").unwrap();
    world.pass(SECOND * 5);
    world.sync(&bob);
    clear(&[&bob]);
    world.show_app(&bob, true);
    assert_eq!(signals(&bob), ["online"]);

    // The other way round: the phone that waits is gone when the app opens.
    world.show_app(&bob, false);
    let backup = alice.disk.copy();
    world.replace_phone(alice, backup, &[]);
    bob.network.take_calls();
    world.show_app(&bob, true);
    assert!(bob.network.take_calls().contains(&Call::Devices));
}

#[test]
fn a_new_phone_is_a_reason_to_look_at_the_devices_once() {
    let (mut world, alice, bob, chat) = apps_open();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    alice.network.take_calls();
    for looks in [1, 0] {
        world.signal(&bob, &alice, &chat, SignalBody::Online);
        world.sync(&alice);
        let calls = alice.network.take_calls().into_iter();
        assert_eq!(calls.filter(|call| *call == Call::Devices).count(), looks);
    }
}

#[test]
fn an_offer_is_as_old_as_its_way_to_the_phone_that_answers() {
    // Alice's phone has to look for the device that sent it.
    for seconds in [9, 10] {
        let (mut world, alice, bob, chat) = apps_open();
        let backup = bob.disk.copy();
        let bob = world.replace_phone(bob, backup, &[]);
        let device = world.device_key(&bob.client());
        let gate = alice.network.hold(Call::Devices);
        let offer = from(&world, (&bob.user, &device, None), &chat, raw_offer(&world, 1));
        alice.network.make_up(&offer);
        world.run();
        world.pass(SECOND * seconds);
        gate.open();
        world.run();
        let answers = signals(&alice).contains(&"answer".to_owned());
        assert_eq!(answers, seconds < 10, "after {seconds} seconds");
    }
}

#[test]
fn a_new_phone_that_nobody_announced_is_answered_at_once() {
    let (mut world, alice, bob, chat) = apps_open();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    world.show_app(&bob, true);
    let _shown = world.show(&bob, &chat);
    world.sync_all(&[&alice, &bob]);
    assert!(is_connected(&world, &bob));
}

#[test]
fn what_else_a_new_phone_sends_does_not_push_its_offer_out() {
    let (mut world, alice, bob, chat) = apps_open();
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[]);
    let device = world.device_key(&bob.client());
    alice.network.list_late(device.clone(), 2);
    let offer = raw_offer(&world, 1);
    let session_id = offer.session_id().unwrap().clone();
    let more = SignalBody::Candidates(Candidates {
        session_id,
        candidates: Vec::new(),
        end: false,
    });
    for body in std::iter::once(offer).chain(vec![more; 10]) {
        let note = from(&world, (&bob.user, &device, None), &chat, body);
        alice.network.make_up(&note);
    }
    world.run();
    assert!(signals(&alice).is_empty());
    for _ in 0..3 {
        world.sync(&alice);
    }
    assert!(signals(&alice).contains(&"answer".to_owned()));
}

#[test]
fn the_phone_looks_for_no_device_that_cannot_be_the_peers() {
    let (mut world, alice, bob, chat) = apps_open();
    let carol = world.phone("carol");
    world.chat(&alice, &carol);
    alice.network.take_calls();
    let (made_up, another) = (DeviceKey::new("made up"), MasterKey::new("another"));
    // One of Carol's, and one that another identity than Bob's vouches for.
    for sender in [(&carol.user, &made_up, None), (&bob.user, &made_up, Some(&another))] {
        let watch = from(&world, sender, &chat, SignalBody::Watch);
        alice.network.make_up(&watch);
        world.run();
        assert_eq!(alice.network.take_calls(), []);
    }
}

#[test]
fn what_a_new_phone_sent_counts_for_nothing_once_the_chat_is_over() {
    // Both asked at the same time, so there are two chats.
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let alices = world.start(&alice, start(&bob.user)).unwrap();
    let bobs = world.start(&bob, start(&alice.user)).unwrap();
    world.sync_all(&[&alice, &bob]);
    world.accept(&bob, &alices).unwrap();
    world.accept(&alice, &bobs).unwrap();
    world.sync_all(&[&alice, &bob]);

    let gate = alice.network.hold(Call::Devices);
    let new = DeviceKey::new("new");
    let watch = from(&world, (&bob.user, &new, None), &alices, SignalBody::Watch);
    alice.network.make_up(&watch);
    world.run();
    // The other chat keeps the phone looking.
    world.delete(&alice, &alices).unwrap();
    alice.network.list_late(new, 9);
    gate.open();
    world.run();
    assert_eq!(alice.state(&bobs), Some(ChatState::Active));
    let id = world.send(&alice, &bobs, "Hello").unwrap();
    assert_eq!(world.outgoing(&alice, &bobs, &id), through_server(OutgoingState::Sent));
}

// --- Messages that only the peer can help on -----------------------------------

#[test]
fn a_message_that_waits_after_the_two_met_brings_another_watch() {
    let (mut world, alice, bob, chat) = talking();
    world.set_default(&alice, NEVER_SERVER, true);
    world.sync_all(&[&alice, &bob]);
    world.show_app(&alice, true);
    world.send(&alice, &chat, "1").unwrap();
    world.pass(SECOND * 2);
    world.sync(&bob);
    world.show_app(&bob, true);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "1")]));
    world.show_app(&bob, false);
    clear(&[&alice]);
    world.send(&alice, &chat, "2").unwrap();
    assert_eq!(signals(&alice), ["watch"]);
}

#[test]
fn a_message_that_the_server_deleted_goes_again_once_the_app_of_the_peer_opens() {
    let (mut world, alice, bob, chat) = talking();
    bob.network.expire_messages(true);
    clear(&[&alice]);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.pass(HOUR * 24 * 3);
    assert!(signals(&alice).is_empty(), "the server has it");
    world.pass(MINUTE);
    assert_eq!(signals(&alice), ["watch"]);
    let lost = through_server(OutgoingState::NotReceived);
    assert_eq!(world.outgoing(&alice, &chat, &id), lost);
    world.p2p.set_route(&alice.target(), &bob.target(), FakeRoute::Blocked);
    clear(&[&alice]);
    world.signal(&bob, &alice, &chat, SignalBody::Online);
    world.sync(&alice);
    assert_eq!(alice.network.take_posts().len(), 1);
}

#[test]
fn a_message_that_the_server_deleted_goes_over_a_channel_when_both_apps_are_open() {
    let (mut world, mut alice, bob, chat) = talking();
    bob.network.expire_messages(true);
    let id = world.send(&alice, &chat, "Hello").unwrap();
    world.close(&mut alice);
    world.pass(HOUR * 24 * 4);
    world.show_app(&alice, true);
    world.show_app(&bob, true);
    world.open(&mut alice);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(world.messages(&bob, &chat), said(&[("alice", "Hello")]));
    let paths = [Path::Server, Path::Direct].into();
    let state = OutgoingState::Delivered;
    assert_eq!(world.outgoing(&alice, &chat, &id), OutgoingStatus { state, paths });
    assert_eq!(signals(&alice), ["offer", "candidates"], "nobody has to wait");
}

#[test]
fn a_second_phone_that_asks_while_the_first_one_gets_its_answer_gets_its_own() {
    let (mut world, alice, bob, chat) = talking();
    let second = world.second_phone(&alice);
    world.show_app(&bob, true);
    clear(&[&bob]);
    let gate = bob.network.hold_answer(Call::SendToDevice);
    for phone in [&alice, &second] {
        world.signal(phone, &bob, &chat, SignalBody::Watch);
        world.sync(&bob);
    }
    assert_eq!(signals(&bob), ["online"]);
    gate.open();
    world.run();
    assert_eq!(signals(&bob), ["online"]);
}

// --- The other end of a channel --------------------------------------------------

#[test]
fn a_summary_counts_without_a_greeting() {
    let (mut world, alice, mut bob, chat) = apps_open();
    world.show_app(&alice, false);
    // What the server has may be lost.
    world.send(&alice, &chat, "Hello").unwrap();
    world.show_app(&alice, true);
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    assert!(matches!(end.recv(&mut world), Body::Hello(_)));
    let nothing = frame::Summary {
        epoch: 1,
        sent_max_seq: 0,
        received: None,
    };
    end.send(&mut world, frame::encode(Body::Summary(nothing)));
    assert!(matches!(end.recv(&mut world), Body::Msg(_)));
}

#[test]
fn a_peer_that_went_back_to_older_settings_hears_of_the_later_ones() {
    let (mut world, alice, mut bob, chat) = apps_open();
    world.set_never_server(&bob, &chat, Some(true)).unwrap();
    world.sync_all(&[&alice, &bob]);
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    clear(&[&alice]);
    let older = frame::Policy {
        never_server: false,
        hide_ip: false,
        clock: 1,
    };
    end.send(&mut world, frame::encode(Body::Policy(older)));
    let sent = alice.network.take_to_devices();
    let [(kind, content)] = &sent[..] else {
        panic!("one message: {sent:?}");
    };
    assert_eq!(kind, POLICY);
    assert!(content["have"].as_i64().unwrap() > 1);
    assert_eq!(alice.view(&chat).unwrap().settings.peer_never_server, Some(true));
}

#[test]
fn a_peer_that_hears_the_goodbye_has_a_second_to_close_the_channel() {
    let (mut world, alice, mut bob, chat) = apps_open();
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    assert!(matches!(end.recv(&mut world), Body::Hello(_)));
    world.show_app(&alice, false);
    assert!(matches!(end.recv(&mut world), Body::Bye(_)));
    assert!(end.transport.is_open());
    world.pass(SECOND);
    assert!(!end.transport.is_open());
}
