// SPDX-License-Identifier: AGPL-3.0-only

use std::future::Future;

use futures::FutureExt;
use usir_types::signaling::{SignalingConfig, event_types};
use usir_types::{DeviceId, UserId};

use super::*;
use crate::clock::ManualClock;
use crate::platform::SeededRng;
use crate::signaling::{FakeSignaling, FakeSignalingNetwork, SentRecord, fake_device_key, fake_master_key};

fn target(user: &str, device: &str) -> DeviceTarget {
    DeviceTarget {
        user_id: UserId::new(format!("@{user}:hs1.usir.test")),
        device_id: DeviceId::new(device),
    }
}

fn room() -> RoomId {
    RoomId::new("!dm:hs1.usir.test")
}

fn request(peer: &DeviceTarget, relay_only: bool) -> ConnectRequest {
    ConnectRequest {
        room_id: room(),
        peer: peer.clone(),
        master_key: fake_master_key(&peer.user_id),
        relay_only,
    }
}

/// One phone: its signaling, its connector, and the signals its direct-chat
/// engine would see.
struct Phone {
    device: DeviceTarget,
    signaling: FakeSignaling,
    connector: FakeConnector,
    inbox: BoxStream<'static, IncomingSignal>,
}

impl Phone {
    fn new(network: &FakeSignalingNetwork, p2p: &FakeP2p, device: DeviceTarget) -> Self {
        let signaling = network.device(device.clone());
        let inbox = signaling.subscribe();
        let connector = p2p.connector(device.clone(), Arc::new(signaling.clone()));
        Self {
            device,
            signaling,
            connector,
            inbox,
        }
    }

    /// The next offer that arrives.
    async fn next_offer(&mut self) -> IncomingSignal {
        loop {
            let incoming = soon(self.inbox.next()).await.expect("the inbox stays open");
            if matches!(incoming.signal.body, SignalBody::Offer(_)) {
                return incoming;
            }
        }
    }
}

struct Setup {
    clock: ManualClock,
    signaling: FakeSignalingNetwork,
    p2p: FakeP2p,
    alice: Phone,
    bob: Phone,
}

fn setup() -> Setup {
    let clock = ManualClock::default();
    let signaling = FakeSignalingNetwork::new(Arc::new(clock.clone()), SignalingConfig::default());
    let p2p = FakeP2p::new(Arc::new(clock.clone()), Arc::new(SeededRng::new(5)));
    let alice = Phone::new(&signaling, &p2p, target("alice", "A1"));
    let bob = Phone::new(&signaling, &p2p, target("bob", "B1"));
    Setup {
        clock,
        signaling,
        p2p,
        alice,
        bob,
    }
}

/// Alice offers, Bob accepts what arrives.
async fn connect(
    s: &mut Setup,
    alice_relay_only: bool,
    bob_relay_only: bool,
) -> (Arc<dyn ConnectAttempt>, Arc<dyn ConnectAttempt>) {
    let offering = s
        .alice
        .connector
        .connect(request(&s.bob.device, alice_relay_only))
        .await
        .expect("the offer goes out");
    let offer = s.bob.next_offer().await;
    let answering = s
        .bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), bob_relay_only)
        .await
        .expect("the answer goes out");
    (offering, answering)
}

/// Lets the other tasks run until `future` completes; the clock stands
/// still.
async fn soon<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    for _ in 0..1_000 {
        if let Some(output) = future.as_mut().now_or_never() {
            return output;
        }
        tokio::task::yield_now().await;
    }
    panic!("did not complete while the other tasks ran");
}

/// Lets the other tasks run, then tells whether `future` is still pending.
async fn still_pending<F: Future + Unpin>(future: &mut F) -> bool {
    for _ in 0..100 {
        tokio::task::yield_now().await;
    }
    future.now_or_never().is_none()
}

/// Lets the other tasks run until `condition` holds.
async fn until(condition: impl Fn() -> bool) {
    for _ in 0..1_000 {
        if condition() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the condition did not come true while the other tasks ran");
}

fn error_of<T>(result: Result<T>) -> UsirError {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(err) => err,
    }
}

/// The type and direction of every signal sent so far.
fn signal_log(s: &Setup) -> Vec<(&'static str, String)> {
    s.signaling
        .sent()
        .into_iter()
        .map(|record| (record.signal.event_type(), record.from.user_id.as_str().to_owned()))
        .collect()
}

#[tokio::test]
async fn connects_directly_and_carries_frames() {
    let mut s = setup();
    let start = s.clock.now();
    let (offering, answering) = connect(&mut s, false, false).await;
    assert_eq!(offering.session_id(), answering.session_id());
    assert_eq!(offering.peer(), s.bob.device);
    assert_eq!(answering.peer(), s.alice.device);

    soon(offering.answered()).await.unwrap();
    soon(answering.answered()).await.unwrap();
    let a = soon(offering.connected()).await.unwrap();
    let b = soon(answering.connected()).await.unwrap();
    assert_eq!(a.connection_kind(), ConnectionKind::Direct);
    assert_eq!(b.connection_kind(), ConnectionKind::Direct);
    a.send(b"hello".to_vec()).await.unwrap();
    assert_eq!(soon(b.recv()).await.unwrap().unwrap(), b"hello");
    b.send(b"back".to_vec()).await.unwrap();
    assert_eq!(soon(a.recv()).await.unwrap().unwrap(), b"back");

    let expected = ConnectTimings {
        started: start,
        answered: Some(start),
        gathered: Some(start),
        connected: Some(start),
        kind: Some(ConnectionKind::Direct),
    };
    assert_eq!(offering.timings(), expected);
    assert_eq!(answering.timings(), expected);
    assert_eq!(s.p2p.sessions(), vec![offering.session_id()]);
    assert!(s.p2p.link(&offering.session_id()).unwrap().is_open());
    // Awaiting again gives the same channel.
    assert!(soon(offering.connected()).await.unwrap().is_open());
}

#[tokio::test]
async fn the_offering_side_sends_candidates_only_after_the_answer() {
    let mut s = setup();
    let (offering, _answering) = connect(&mut s, false, false).await;
    soon(offering.connected()).await.unwrap();
    let alice = s.alice.device.user_id.as_str().to_owned();
    let bob = s.bob.device.user_id.as_str().to_owned();
    assert_eq!(
        signal_log(&s),
        [
            ("org.usir.p2p.offer", alice.clone()),
            ("org.usir.p2p.answer", bob.clone()),
            ("org.usir.p2p.candidates", bob),
            ("org.usir.p2p.candidates", alice),
        ]
    );
}

/// As the real connector does (`usir-p2p`, `webrtc/tests.rs`).
#[tokio::test]
async fn relays_only_needs_a_relay_on_both_sides() {
    let mut s = setup();
    let (alice, bob) = (s.alice.device.clone(), s.bob.device.clone());
    s.p2p.set_relay(&alice, false);
    let refused = error_of(s.alice.connector.connect(request(&bob, true)).await);
    assert_eq!(refused.code, codes::CONNECT_FAILED);
    assert_eq!(signal_log(&s), [], "no offer goes out");

    // Only the peer asks for relays, in its answer. Alice gives up without
    // a candidate that would show where she is.
    let (offering, answering) = connect(&mut s, false, true).await;
    let failed = error_of(soon(offering.connected()).await);
    assert_eq!(failed.code, codes::CONNECT_FAILED);
    let left = error_of(soon(answering.connected()).await);
    assert_eq!(left.code, codes::PEER_LEFT);
    assert!(left.message.contains("failed"), "{}", left.message);
    let by_alice = |record: &SentRecord| record.from == alice;
    let of_alice = s.signaling.sent().into_iter().filter(by_alice);
    let types: Vec<_> = of_alice.map(|record| record.signal.event_type()).collect();
    assert_eq!(types, [event_types::OFFER, event_types::BYE]);

    // The one who answers has none: it says so with a bye.
    s.p2p.set_relay(&alice, true);
    s.p2p.set_relay(&bob, false);
    let offering = s.alice.connector.connect(request(&bob, true)).await.unwrap();
    let offer = s.bob.next_offer().await;
    let signed_by = fake_master_key(&offer.sender);
    let refused = error_of(s.bob.connector.accept(&offer, &signed_by, false).await);
    assert_eq!(refused.code, codes::CONNECT_FAILED);
    assert_eq!(error_of(soon(offering.connected()).await).code, codes::PEER_LEFT);
}

#[tokio::test]
async fn one_relay_is_enough_unless_both_hide() {
    for (without, kind) in [(1, Some(ConnectionKind::Relayed)), (2, None)] {
        let mut s = setup();
        let devices = [s.alice.device.clone(), s.bob.device.clone()];
        s.p2p.set_route(&devices[0], &devices[1], FakeRoute::RelayOnly);
        for device in &devices[..without] {
            s.p2p.set_relay(device, false);
        }
        let (offering, answering) = connect(&mut s, false, false).await;
        for side in [offering, answering] {
            let channel = soon(side.connected()).await.ok();
            assert_eq!(channel.map(|channel| channel.connection_kind()), kind, "{without}");
        }
    }
}

#[tokio::test]
async fn an_offer_without_an_answer_times_out_when_it_expires() {
    let mut s = setup();
    let offering = s.alice.connector.connect(request(&s.bob.device, false)).await.unwrap();
    // Bob's phone gets the offer and does not answer it.
    let _ignored = s.bob.next_offer().await;
    let mut answered = offering.answered();
    s.clock.advance(Duration::from_secs(10));
    assert!(still_pending(&mut answered).await, "the offer is valid for 10 s");
    s.clock.advance(Duration::from_millis(1));
    let err = error_of(soon(answered).await);
    assert_eq!(
        (err.kind, err.code.as_str()),
        (ErrorKind::Network, common_codes::TIMEOUT)
    );
    assert_eq!(error_of(soon(offering.connected()).await).code, common_codes::TIMEOUT);
    // A peer that did not answer never learns Alice's candidates.
    assert_eq!(signal_log(&s).len(), 1);
}

#[tokio::test]
async fn a_late_answer_is_refused_with_a_bye() {
    let mut s = setup();
    s.signaling.set_delay(Duration::from_secs(6));
    let offering = s.alice.connector.connect(request(&s.bob.device, false)).await.unwrap();
    s.clock.advance(Duration::from_secs(6));
    let offer = s.bob.next_offer().await;
    let answering = s
        .bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    // The answer arrives 12 s after the offer, which expired after 10 s.
    s.clock.advance(Duration::from_secs(6));
    assert_eq!(error_of(soon(offering.answered()).await).code, common_codes::TIMEOUT);
    until(|| {
        s.signaling
            .sent()
            .iter()
            .any(|r| matches!(r.signal.body, SignalBody::Bye(_)))
    })
    .await;
    s.clock.advance(Duration::from_secs(6));
    let err = error_of(soon(answering.connected()).await);
    assert_eq!(
        (err.kind, err.code.as_str()),
        (ErrorKind::Unavailable, codes::PEER_LEFT)
    );
    assert!(err.message.ends_with(": timeout"), "{}", err.message);
    // Alice sent no candidates for the session.
    assert!(
        s.signaling
            .sent()
            .iter()
            .all(|r| r.from != s.alice.device || !matches!(r.signal.body, SignalBody::Candidates(_)))
    );
}

/// Unlike one that expired, an offer that Alice took back herself, and one
/// of a chat that is over.
#[tokio::test]
async fn an_answer_to_an_offer_that_does_not_count_any_more_gets_nothing() {
    for blocks in [false, true] {
        let mut s = setup();
        s.signaling.set_delay(Duration::from_secs(6));
        let offering = s.alice.connector.connect(request(&s.bob.device, false)).await.unwrap();
        s.clock.advance(Duration::from_secs(6));
        let offer = s.bob.next_offer().await;
        if blocks {
            s.alice.connector.forget(&room());
        } else {
            offering.cancel(ByeReason::CANCELLED).await;
        }
        s.bob
            .connector
            .accept(&offer, &fake_master_key(&offer.sender), false)
            .await
            .unwrap();
        s.clock.advance(Duration::from_secs(6));
        assert!(soon(offering.answered()).await.is_err());
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        let sent = s.signaling.sent().into_iter().filter(|r| r.from == s.alice.device);
        // The offer, and the bye of the one that Alice took back.
        assert_eq!(sent.count(), if blocks { 1 } else { 2 });
    }
}

#[tokio::test]
async fn once_the_chat_is_over_an_attempt_says_nothing_more() {
    let mut s = setup();
    let offering = s.alice.connector.connect(request(&s.bob.device, false)).await.unwrap();
    let elsewhere = ConnectRequest {
        room_id: RoomId::new("!other:hs1.usir.test"),
        ..request(&s.bob.device, false)
    };
    let other = s.alice.connector.connect(elsewhere).await.unwrap();
    s.alice.connector.forget(&room());
    offering.cancel(ByeReason::CANCELLED).await;
    other.cancel(ByeReason::CANCELLED).await;
    let bye = |r: &SentRecord| matches!(r.signal.body, SignalBody::Bye(_)).then(|| r.signal.room_id.clone());
    let byes: Vec<_> = s.signaling.sent().iter().filter_map(bye).collect();
    assert_eq!(byes, [RoomId::new("!other:hs1.usir.test")]);

    // The chat begins anew.
    for _ in 0..2 {
        s.bob.next_offer().await;
    }
    let (offering, _answering) = connect(&mut s, false, false).await;
    s.clock.advance(Duration::from_secs(1));
    soon(offering.connected()).await.expect("the channel comes up");
}

#[tokio::test]
async fn relays_only_when_either_side_asks() {
    for (alice_relay_only, bob_relay_only) in [(true, false), (false, true)] {
        let mut s = setup();
        let (offering, answering) = connect(&mut s, alice_relay_only, bob_relay_only).await;
        let a = soon(offering.connected()).await.unwrap();
        let b = soon(answering.connected()).await.unwrap();
        assert_eq!(a.connection_kind(), ConnectionKind::Relayed);
        assert_eq!(b.connection_kind(), ConnectionKind::Relayed);
        assert_eq!(offering.timings().kind, Some(ConnectionKind::Relayed));
        // Neither side gave away a direct candidate.
        let mut candidates = 0;
        for record in s.signaling.sent() {
            match &record.signal.body {
                SignalBody::Candidates(sent) => {
                    assert_eq!(sent.candidates, [FAKE_RELAY_CANDIDATE]);
                    candidates += 1;
                }
                SignalBody::Answer(answer) => assert!(answer.relay_only),
                _ => {}
            }
        }
        assert_eq!(candidates, 2);
    }
}

#[tokio::test]
async fn the_route_decides_the_path() {
    let mut s = setup();
    s.p2p.set_route(&s.bob.device, &s.alice.device, FakeRoute::RelayOnly);
    let (offering, answering) = connect(&mut s, false, false).await;
    assert_eq!(
        soon(offering.connected()).await.unwrap().connection_kind(),
        ConnectionKind::Relayed
    );
    assert_eq!(
        soon(answering.connected()).await.unwrap().connection_kind(),
        ConnectionKind::Relayed
    );
    // Both sides offered direct candidates; only the relays worked.
    let direct = s.signaling.sent().iter().any(|r| match &r.signal.body {
        SignalBody::Candidates(sent) => sent.candidates.iter().any(|c| c == FAKE_HOST_CANDIDATE),
        _ => false,
    });
    assert!(direct);

    s.p2p.set_route(&s.alice.device, &s.bob.device, FakeRoute::Blocked);
    let (offering, answering) = connect(&mut s, false, false).await;
    soon(offering.answered()).await.unwrap();
    for attempt in [&offering, &answering] {
        let err = error_of(soon(attempt.connected()).await);
        assert_eq!(
            (err.kind, err.code.as_str()),
            (ErrorKind::Network, codes::CONNECT_FAILED)
        );
    }
    assert_eq!(offering.timings().connected, None);
}

#[tokio::test]
async fn paths_take_their_time_on_the_clock() {
    let mut s = setup();
    s.p2p.set_config(FakeP2pConfig {
        direct_time: Duration::from_millis(800),
        ..FakeP2pConfig::default()
    });
    let start = s.clock.now();
    let (offering, answering) = connect(&mut s, false, false).await;
    let mut connected = offering.connected();
    assert!(still_pending(&mut connected).await);
    s.clock.advance(Duration::from_millis(799));
    assert!(still_pending(&mut connected).await);
    s.clock.advance(Duration::from_millis(1));
    soon(connected).await.unwrap();
    soon(answering.connected()).await.unwrap();
    assert_eq!(offering.timings().connected, Some(start + Duration::from_millis(800)));
}

#[tokio::test]
async fn a_bye_from_the_peer_ends_the_attempt() {
    let mut s = setup();
    s.p2p.set_config(FakeP2pConfig {
        direct_time: Duration::from_secs(5),
        ..FakeP2pConfig::default()
    });
    let (offering, answering) = connect(&mut s, false, false).await;
    let session = offering.session_id();
    until(|| s.p2p.link(&session).is_some()).await;

    answering.cancel(ByeReason::CANCELLED).await;
    let err = error_of(soon(answering.connected()).await);
    assert_eq!(
        (err.kind, err.code.as_str()),
        (ErrorKind::Cancelled, common_codes::CANCELLED)
    );
    let err = error_of(soon(offering.connected()).await);
    assert_eq!(
        (err.kind, err.code.as_str()),
        (ErrorKind::Unavailable, codes::PEER_LEFT)
    );
    assert!(err.message.ends_with(": cancelled"), "{}", err.message);
    // The channel that was on its way is closed, and stays closed.
    assert!(!s.p2p.link(&session).unwrap().is_open());
    s.clock.advance(Duration::from_secs(5));
    assert_eq!(error_of(soon(offering.connected()).await).code, codes::PEER_LEFT);

    // Cancelling an attempt that is over sends nothing.
    let sent = s.signaling.sent().len();
    answering.cancel(ByeReason::CANCELLED).await;
    offering.cancel(ByeReason::CANCELLED).await;
    assert_eq!(s.signaling.sent().len(), sent);
}

#[tokio::test]
async fn cancelling_an_offer_tells_the_peer() {
    let mut s = setup();
    let offering = s.alice.connector.connect(request(&s.bob.device, false)).await.unwrap();
    offering.cancel(ByeReason::SUPERSEDED).await;
    let err = error_of(soon(offering.answered()).await);
    assert_eq!(err.code, common_codes::CANCELLED);
    let bye = s.signaling.sent().pop().unwrap();
    assert_eq!(bye.to, s.bob.device);
    assert_eq!(
        bye.signal.body,
        SignalBody::Bye(Bye {
            session_id: offering.session_id(),
            reason: ByeReason::SUPERSEDED,
        })
    );

    // Bob's phone had the offer already and answers it anyway: Alice's side
    // ends his attempt as well.
    let offer = s.bob.next_offer().await;
    let answering = s
        .bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    let err = error_of(soon(answering.connected()).await);
    assert_eq!(err.code, codes::PEER_LEFT);
}

#[tokio::test]
async fn answers_from_other_devices_and_rooms_are_ignored() {
    let mut s = setup();
    let offering = s.alice.connector.connect(request(&s.bob.device, false)).await.unwrap();
    let offer = s.bob.next_offer().await;
    let SignalBody::Offer(description) = &offer.signal.body else {
        unreachable!("next_offer returns offers");
    };
    let answer = SignalBody::Answer(SessionDescription {
        session_id: description.session_id.clone(),
        sdp: FAKE_SDP.to_owned(),
        nonce: HandshakeNonce::generate(&SeededRng::new(9)),
        relay_only: false,
    });
    // Another device of Bob's answers the offer meant for B1.
    let other = s.signaling.device(target("bob", "B2"));
    let key = fake_master_key(&s.alice.device.user_id);
    other
        .send(&[s.alice.device.clone()], &key, &room(), answer.clone())
        .await
        .unwrap();
    // B1 answers for another room.
    let elsewhere = RoomId::new("!other:hs1.usir.test");
    s.bob
        .signaling
        .send(&[s.alice.device.clone()], &key, &elsewhere, answer)
        .await
        .unwrap();
    let mut answered = offering.answered();
    assert!(still_pending(&mut answered).await);

    let answering = s
        .bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    soon(answered).await.unwrap();
    soon(offering.connected()).await.unwrap();
    soon(answering.connected()).await.unwrap();
}

#[tokio::test]
async fn an_attempt_gives_up_after_its_lifetime() {
    let mut s = setup();
    // Alice's candidates never arrive.
    let alice = s.alice.device.clone();
    s.signaling
        .set_filter(move |record| record.from != alice || !matches!(record.signal.body, SignalBody::Candidates(_)));
    let (offering, answering) = connect(&mut s, false, false).await;
    soon(offering.answered()).await.unwrap();
    let mut connected = answering.connected();
    s.clock.advance(Duration::from_millis(29_999));
    assert!(still_pending(&mut connected).await);
    s.clock.advance(Duration::from_millis(1));
    assert_eq!(error_of(soon(connected).await).code, common_codes::TIMEOUT);
    assert_eq!(error_of(soon(offering.connected()).await).code, common_codes::TIMEOUT);
    assert!(s.p2p.link(&offering.session_id()).is_none());
}

#[tokio::test]
async fn unreachable_devices_fail_at_once() {
    let s = setup();
    let unknown = target("bob", "B9");
    let err = error_of(s.alice.connector.connect(request(&unknown, false)).await);
    assert_eq!(
        (err.kind, err.code.as_str()),
        (ErrorKind::Unavailable, codes::UNREACHABLE)
    );
    assert!(s.p2p.sessions().is_empty());
}

/// Every signal of an attempt names the peer's registered master key, so a
/// server that shows another identity under the same device ID gets none.
#[tokio::test]
async fn devices_of_another_identity_get_nothing() {
    let mut s = setup();
    let another = MasterKey::new("fakemasterkey-another");
    let calling = s.alice.connector.connect(request(&s.bob.device, false)).await.unwrap();
    let offer = s.bob.next_offer().await;
    let registered = fake_master_key(&offer.sender);
    // Alice has another identity by the time bob answers.
    s.signaling.set_master_key(&s.alice.device.user_id, another.clone());
    let refused = s.bob.connector.accept(&offer, &registered, false).await;
    assert_eq!(error_of(refused).code, codes::UNREACHABLE);
    s.signaling.set_master_key(&s.alice.device.user_id, registered.clone());

    // Bob has another one while his answer is on its way: it counts, and
    // he gets no candidates.
    s.signaling.set_delay(Duration::from_secs(1));
    let answering = s.bob.connector.accept(&offer, &registered, false).await.unwrap();
    s.signaling.set_master_key(&s.bob.device.user_id, another);
    s.clock.advance(Duration::from_secs(1));
    soon(calling.answered()).await.unwrap();
    assert_eq!(error_of(soon(calling.connected()).await).code, codes::UNREACHABLE);
    assert!(still_pending(&mut answering.connected()).await);
    let refused = s.alice.connector.connect(request(&s.bob.device, false)).await;
    assert_eq!(error_of(refused).code, codes::UNREACHABLE);
    let sent: Vec<_> = signal_log(&s).into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(sent, [event_types::OFFER, event_types::ANSWER, event_types::CANDIDATES]);
}

/// A server can make up a phone under the ID of the peer's. It can neither
/// answer for the peer nor end the attempt, and its offer gets nothing.
#[tokio::test]
async fn a_phone_made_up_under_the_peers_id_has_no_say() {
    let mut s = setup();
    let calling = s.alice.connector.connect(request(&s.bob.device, false)).await.unwrap();
    let offer = s.bob.next_offer().await;
    let SignalBody::Offer(description) = &offer.signal.body else {
        unreachable!("next_offer gives offers");
    };
    let bye = Bye {
        session_id: calling.session_id(),
        reason: ByeReason::FAILED,
    };
    let room = &offer.signal.room_id;
    for body in [SignalBody::Answer(description.clone()), SignalBody::Bye(bye)] {
        s.signaling.forge(&s.bob.device, &s.alice.device, room, body);
    }
    assert!(still_pending(&mut calling.answered()).await);
    s.signaling
        .forge(&s.alice.device, &s.bob.device, room, offer.signal.body.clone());
    let forged = s.bob.next_offer().await;
    let registered = fake_master_key(&offer.sender);
    let refused = s.bob.connector.accept(&forged, &registered, false).await;
    assert_eq!(error_of(refused).code, codes::UNREACHABLE);
    assert_eq!(s.signaling.sent().len(), 1, "nothing but alice's offer");

    let answering = s.bob.connector.accept(&offer, &registered, false).await.unwrap();
    soon(calling.connected()).await.unwrap();
    soon(answering.connected()).await.unwrap();
}

#[tokio::test]
async fn only_offers_are_accepted_and_only_once() {
    let mut s = setup();
    let (offering, _answering) = connect(&mut s, false, false).await;
    let session = offering.session_id();
    until(|| s.p2p.link(&session).is_some()).await;
    let offer = s.signaling.sent().remove(0);
    let incoming = IncomingSignal {
        sender: offer.from.user_id.clone(),
        sender_device: offer.from.device_id.clone(),
        sender_key: fake_device_key(&offer.from),
        sender_master_key: Some(fake_master_key(&offer.from.user_id)),
        signal: offer.signal,
    };
    let err = error_of(
        s.bob
            .connector
            .accept(&incoming, &fake_master_key(&incoming.sender), false)
            .await,
    );
    assert_eq!(err.kind, ErrorKind::InvalidInput);

    let mut watch = incoming.clone();
    watch.signal.body = SignalBody::Watch;
    let err = error_of(
        s.bob
            .connector
            .accept(&watch, &fake_master_key(&watch.sender), false)
            .await,
    );
    assert_eq!(err.kind, ErrorKind::InvalidInput);
}

#[tokio::test]
async fn breaking_the_link_closes_both_ends() {
    let mut s = setup();
    let (offering, answering) = connect(&mut s, false, false).await;
    let a = soon(offering.connected()).await.unwrap();
    let b = soon(answering.connected()).await.unwrap();
    s.p2p.link(&offering.session_id()).unwrap().disconnect();
    assert!(!a.is_open());
    assert!(!b.is_open());
    assert_eq!(soon(b.recv()).await.unwrap(), None);
    assert_eq!(error_of(a.send(b"late".to_vec()).await).code, common_codes::CLOSED);
}
