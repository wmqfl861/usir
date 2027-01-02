// SPDX-License-Identifier: AGPL-3.0-only

//! Real WebRTC between two connectors in one process, on the loopback
//! interface, with the fake signaling of the test kit. webrtc-rs runs on
//! real time, so these tests wait for real; the attempts' own deadlines
//! are on a `ManualClock` that only the tests move.

use std::future::Future;
use std::net::Ipv4Addr;
use std::pin::pin;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures::future::{Either, join, select};
use tokio::net::UdpSocket;
use tokio::sync::Notify;
use usir_testkit::clock::{ManualClock, PhoneClock};
use usir_testkit::platform::SeededRng;
use usir_testkit::signaling::{FakeSignaling, FakeSignalingNetwork, SentRecord, fake_master_key};
use usir_types::error::codes as common_codes;
use usir_types::signaling::{Bye, Candidates, SignalingConfig};
use usir_types::transport::{FILE_WINDOW, MAX_FRAME_LEN};
use usir_types::{ConnectionKind, DeviceId, Transport, UserId};
use webrtc::peer_connection::{RTCIceCandidate, RTCIceCandidateType, RTCPeerConnectionState};

use super::channel::{RawChannel, watch};
use super::peer::{hiding_related_address, kind_of, ranked, remote_candidate_allowed, without_candidates};
use super::*;
use crate::session::Fingerprint;

mod working_relay;

use working_relay::Takes;

/// Fails the test if `future` takes longer than `seconds` of real time.
pub(super) async fn within<F: Future>(seconds: u64, future: F) -> F::Output {
    match select(pin!(future), pin!(pause(Duration::from_secs(seconds)))).await {
        Either::Left((output, _)) => output,
        Either::Right(_) => panic!("took longer than {seconds} s"),
    }
}

/// Waits `duration` of real time, without a runtime timer.
async fn pause(duration: Duration) {
    let (done, wait) = tokio::sync::oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(duration);
        let _ = done.send(());
    });
    let _ = wait.await;
}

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

fn error_of<T>(result: Result<T>) -> UsirError {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(err) => err,
    }
}

/// A TURN server that answers nothing: enough for an attempt that may use
/// relays only to start, never to gather a relay candidate.
fn silent_relay() -> IceServer {
    IceServer {
        urls: vec!["turn:127.0.0.1:9?transport=udp".to_owned()],
        username: "1797465600:aaaaaaaaaaaaaaaaaaaaaa".to_owned(),
        credential: "not-a-real-password".to_owned(),
    }
}

pub(super) fn loopback_settings() -> Settings {
    Settings {
        udp_addrs: vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 0))],
        loopback: true,
        attempt_lifetime: ATTEMPT_LIFETIME,
    }
}

/// One phone: its signaling, its connector on the loopback interface, and
/// the signals its direct-chat engine would see.
struct Phone {
    device: DeviceTarget,
    clock: PhoneClock,
    connector: WebRtcConnector,
    inbox: BoxStream<'static, IncomingSignal>,
}

impl Phone {
    fn new(network: &FakeSignalingNetwork, clock: &Arc<ManualClock>, device: DeviceTarget, seed: u64) -> Self {
        Self::with_servers(network, clock, device, seed, Vec::new())
    }

    fn with_servers(
        network: &FakeSignalingNetwork,
        clock: &Arc<ManualClock>,
        device: DeviceTarget,
        seed: u64,
        servers: Vec<IceServer>,
    ) -> Self {
        Self::with_source(network, clock, device, seed, Arc::new(StaticIceServers(servers)))
    }

    fn with_source(
        network: &FakeSignalingNetwork,
        clock: &Arc<ManualClock>,
        device: DeviceTarget,
        seed: u64,
        servers: Arc<dyn IceServerSource>,
    ) -> Self {
        let signaling: FakeSignaling = network.device(device.clone());
        let inbox = signaling.subscribe();
        let clock = PhoneClock::new(clock.clone());
        let connector = WebRtcConnector::with_settings(
            device.clone(),
            Arc::new(signaling),
            servers,
            Arc::new(clock.clone()),
            Arc::new(SeededRng::new(seed)),
            loopback_settings(),
        );
        Self {
            device,
            clock,
            connector,
            inbox,
        }
    }

    fn tampering(
        signaling: Tampering,
        clock: &Arc<ManualClock>,
        device: DeviceTarget,
        seed: u64,
        servers: Vec<IceServer>,
    ) -> Self {
        let inbox = signaling.subscribe();
        let clock = PhoneClock::new(clock.clone());
        let connector = WebRtcConnector::with_settings(
            device.clone(),
            Arc::new(signaling),
            Arc::new(StaticIceServers(servers)),
            Arc::new(clock.clone()),
            Arc::new(SeededRng::new(seed)),
            loopback_settings(),
        );
        Self {
            device,
            clock,
            connector,
            inbox,
        }
    }

    /// The next offer that arrives.
    async fn next_offer(&mut self) -> IncomingSignal {
        loop {
            let incoming = within(5, self.inbox.next()).await.expect("the inbox stays open");
            if matches!(incoming.signal.body, SignalBody::Offer(_)) {
                return incoming;
            }
        }
    }
}

struct Pair {
    clock: Arc<ManualClock>,
    network: FakeSignalingNetwork,
    alice: Phone,
    bob: Phone,
}

fn pair() -> Pair {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let alice = Phone::new(&network, &clock, target("alice", "PHONE"), 1);
    let bob = Phone::new(&network, &clock, target("bob", "PHONE"), 2);
    Pair {
        clock,
        network,
        alice,
        bob,
    }
}

/// The signals `from` sent of the session, in order.
fn sent_by(network: &FakeSignalingNetwork, from: &DeviceTarget, session: &SessionId) -> Vec<SignalBody> {
    network
        .sent()
        .into_iter()
        .filter(|record: &SentRecord| &record.from == from && record.signal.body.session_id() == Some(session))
        .map(|record| record.signal.body)
        .collect()
}

fn candidate_lines(bodies: &[SignalBody]) -> Vec<String> {
    bodies
        .iter()
        .filter_map(|body| match body {
            SignalBody::Candidates(candidates) => Some(candidates.candidates.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

/// Connects alice to bob; bob accepts with `bob_relay_only`.
async fn connected(pair: &mut Pair) -> (Arc<dyn ConnectAttempt>, Arc<dyn ConnectAttempt>) {
    let calling = pair
        .alice
        .connector
        .connect(request(&pair.bob.device, false))
        .await
        .expect("the offer goes out");
    let offer = pair.bob.next_offer().await;
    let answering = pair
        .bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .expect("bob answers");
    (calling, answering)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_phones_get_an_encrypted_channel_and_frames_go_both_ways() {
    let mut pair = pair();
    let (calling, answering) = connected(&mut pair).await;
    within(10, calling.answered()).await.expect("answered");
    let (a, b) = within(10, async { (calling.connected().await, answering.connected().await) }).await;
    let (a, b) = (a.expect("alice's channel"), b.expect("bob's channel"));

    assert_eq!(a.connection_kind(), ConnectionKind::Direct);
    assert_eq!(b.connection_kind(), ConnectionKind::Direct);
    assert_eq!(a.max_frame_len(), MAX_FRAME_LEN);
    within(5, a.send(b"hello bob".to_vec())).await.unwrap();
    assert_eq!(within(5, b.recv()).await.unwrap().unwrap(), b"hello bob");
    within(5, b.send(b"hello alice".to_vec())).await.unwrap();
    assert_eq!(within(5, a.recv()).await.unwrap().unwrap(), b"hello alice");
    // The largest frame, and many in a row, in order.
    let largest = vec![0x5a; MAX_FRAME_LEN];
    within(5, a.send(largest.clone())).await.unwrap();
    for i in 0..200u32 {
        within(5, a.send(i.to_be_bytes().to_vec())).await.unwrap();
    }
    assert_eq!(within(5, b.recv()).await.unwrap().unwrap(), largest);
    for i in 0..200u32 {
        assert_eq!(within(5, b.recv()).await.unwrap().unwrap(), i.to_be_bytes());
    }
    let too_large = error_of(a.send(vec![0; MAX_FRAME_LEN + 1]).await);
    assert_eq!(too_large.code, common_codes::INVALID_INPUT);

    for attempt in [&calling, &answering] {
        let timings = attempt.timings();
        assert!(timings.answered.is_some() && timings.gathered.is_some());
        assert!(timings.connected.is_some());
        assert_eq!(timings.kind, Some(ConnectionKind::Direct));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn descriptions_carry_no_candidates_and_the_caller_sends_its_own_only_after_the_answer() {
    let mut pair = pair();
    let (calling, answering) = connected(&mut pair).await;
    within(10, calling.connected()).await.unwrap();
    within(10, answering.connected()).await.unwrap();

    let session = calling.session_id();
    let from_alice = sent_by(&pair.network, &pair.alice.device, &session);
    let from_bob = sent_by(&pair.network, &pair.bob.device, &session);
    let SignalBody::Offer(offer) = &from_alice[0] else {
        panic!("alice starts with the offer: {from_alice:?}");
    };
    let SignalBody::Answer(answer) = &from_bob[0] else {
        panic!("bob starts with the answer: {from_bob:?}");
    };
    for sdp in [&offer.sdp, &answer.sdp] {
        assert!(!sdp.contains("a=candidate"), "{sdp}");
        assert!(sdp.contains("a=fingerprint:sha-256 "));
        assert!(sdp.contains("webrtc-datachannel"));
        // Both say that the handshakes go along with the rest. An answer says
        // so only when the offer did, so this is what the two agreed on.
        assert!(goes_along(sdp), "{sdp}");
    }
    // Alice's candidates follow bob's answer in the order of the network.
    let log = pair.network.sent();
    let answer_at = log
        .iter()
        .position(|r| r.from == pair.bob.device && matches!(r.signal.body, SignalBody::Answer(_)))
        .unwrap();
    let first_from_alice = log
        .iter()
        .position(|r| r.from == pair.alice.device && matches!(r.signal.body, SignalBody::Candidates(_)))
        .unwrap();
    assert!(answer_at < first_from_alice);
    // Host candidates of the loopback interface, as candidate lines.
    for line in candidate_lines(&from_alice).iter().chain(&candidate_lines(&from_bob)) {
        assert!(line.starts_with("candidate:") && line.contains(" typ host"), "{line}");
        assert!(remote_candidate_allowed(line, true));
    }
}

/// Whether the handshakes of DTLS and SCTP go along with the checks of ICE and
/// with the descriptions, as far as this description says.
fn goes_along(sdp: &str) -> bool {
    let options = sdp.lines().filter_map(|line| line.strip_prefix("a=ice-options:"));
    let dtls = options.flat_map(str::split_whitespace).any(|option| option == "sped");
    dtls && sdp.lines().any(|line| line.starts_with("a=sctp-init:"))
}

/// An App from before this was possible, and implementations that know
/// nothing of it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_a_peer_that_cannot_do_it_one_handshake_comes_after_the_other() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let alice_device = target("alice", "PHONE");
    let mut bob = Phone::new(&network, &clock, target("bob", "PHONE"), 2);
    let alice_signaling = Arc::new(Tampering(network.device(alice_device.clone()), |body| {
        if let SignalBody::Offer(offer) = body {
            let lines: Vec<String> = offer
                .sdp
                .split("\r\n")
                .filter(|line| !line.starts_with("a=sctp-init:"))
                .map(|line| match line.strip_prefix("a=ice-options:") {
                    Some(options) => {
                        let known: Vec<&str> = options.split_whitespace().filter(|option| *option != "sped").collect();
                        format!("a=ice-options:{}", known.join(" "))
                    }
                    None => line.to_owned(),
                })
                .collect();
            offer.sdp = lines.join("\r\n");
        }
    }));
    let alice = WebRtcConnector::with_settings(
        alice_device,
        alice_signaling,
        Arc::new(StaticIceServers::default()),
        clock.clone(),
        Arc::new(SeededRng::new(1)),
        loopback_settings(),
    );
    let calling = alice.connect(request(&bob.device, false)).await.unwrap();
    let offer = bob.next_offer().await;
    let answering = bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    let (a, b) = within(10, async { (calling.connected().await, answering.connected().await) }).await;
    let (a, b) = (a.expect("alice's channel"), b.expect("bob's channel"));
    within(5, a.send(b"hello bob".to_vec())).await.unwrap();
    assert_eq!(within(5, b.recv()).await.unwrap().unwrap(), b"hello bob");
    within(5, b.send(b"hello alice".to_vec())).await.unwrap();
    assert_eq!(within(5, a.recv()).await.unwrap().unwrap(), b"hello alice");

    let SignalBody::Offer(offer) = &offer.signal.body else {
        panic!("alice starts with the offer: {offer:?}");
    };
    let answer = sent_by(&network, &bob.device, &calling.session_id()).into_iter().next();
    let Some(SignalBody::Answer(answer)) = answer else {
        panic!("bob starts with the answer: {answer:?}");
    };
    assert!(!goes_along(&offer.sdp) && !goes_along(&answer.sdp));
}

/// Nobody has to read what comes for a file for the messages to go on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_channel_for_files_goes_along_with_the_other() {
    let mut pair = pair();
    let (calling, answering) = connected(&mut pair).await;
    let a = within(10, calling.connected()).await.unwrap();
    let b = within(10, answering.connected()).await.unwrap();
    let (a_files, b_files) = (a.files().unwrap(), b.files().unwrap());
    assert_eq!(a_files.connection_kind(), ConnectionKind::Direct);
    let chunk = |n: usize| vec![n as u8; 16 << 10];
    for n in 0..FILE_WINDOW {
        within(5, a_files.send(chunk(n))).await.unwrap();
    }
    within(5, a.send(b"a message".to_vec())).await.unwrap();
    assert_eq!(within(5, b.recv()).await.unwrap().unwrap(), b"a message");
    within(5, b.send(b"another".to_vec())).await.unwrap();
    assert_eq!(within(5, a.recv()).await.unwrap().unwrap(), b"another");
    for n in 0..FILE_WINDOW {
        assert_eq!(within(5, b_files.recv()).await.unwrap().unwrap(), chunk(n), "{n}");
    }

    b_files.close().await;
    assert!(!b.is_open());
    assert_eq!(within(10, a.recv()).await.unwrap(), None);
    assert_eq!(within(5, a_files.recv()).await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn closing_one_side_closes_the_other() {
    let mut pair = pair();
    let (calling, answering) = connected(&mut pair).await;
    let a = within(10, calling.connected()).await.unwrap();
    let b = within(10, answering.connected()).await.unwrap();
    a.close().await;
    assert!(!a.is_open());
    assert_eq!(within(10, b.recv()).await.unwrap(), None);
    assert!(!b.is_open());
    let closed = error_of(within(5, b.send(b"late".to_vec())).await);
    assert_eq!(closed.code, common_codes::CLOSED);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_offer_nobody_answers_expires_and_a_late_answer_gets_a_bye() {
    let mut pair = pair();
    let calling = pair
        .alice
        .connector
        .connect(request(&pair.bob.device, false))
        .await
        .unwrap();
    let offer = pair.bob.next_offer().await;
    pair.clock.advance(Duration::from_secs(11));
    let expired = error_of(within(5, calling.answered()).await);
    assert_eq!(expired.code, common_codes::TIMEOUT);
    assert_eq!(
        error_of(within(5, calling.connected()).await).code,
        common_codes::TIMEOUT
    );

    // A phone made up under the ID of bob's gets no bye for its answer.
    let SignalBody::Offer(description) = offer.signal.body.clone() else {
        unreachable!("next_offer gives offers");
    };
    let forged = SignalBody::Answer(description);
    pair.network
        .forge(&pair.bob.device, &pair.alice.device, &offer.signal.room_id, forged);
    // Bob's app answers it anyway (the offer is still fresh for bob).
    let answering = pair
        .bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    let left = error_of(within(10, answering.connected()).await);
    assert_eq!(left.code, codes::PEER_LEFT);
    assert!(left.message.contains("timeout"), "{}", left.message);
    let byes = sent_by(&pair.network, &pair.alice.device, &calling.session_id());
    assert_eq!(byes.len(), 2, "the offer and one bye: {byes:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancelling_tells_the_peer() {
    let mut pair = pair();
    // Alice's candidates never arrive, so nothing comes up by itself.
    let alice = pair.alice.device.clone();
    pair.network
        .set_filter(move |record| !(record.from == alice && matches!(record.signal.body, SignalBody::Candidates(_))));
    let (calling, answering) = connected(&mut pair).await;
    within(10, calling.answered()).await.unwrap();
    calling.cancel(ByeReason::SUPERSEDED).await;
    assert_eq!(error_of(calling.connected().await).code, common_codes::CANCELLED);
    let left = error_of(within(10, answering.connected()).await);
    assert_eq!(left.code, codes::PEER_LEFT);
    assert!(left.message.contains("superseded"), "{}", left.message);
    // Cancelling again does nothing.
    calling.cancel(ByeReason::CANCELLED).await;
    let byes = sent_by(&pair.network, &pair.alice.device, &calling.session_id())
        .into_iter()
        .filter(|body| matches!(body, SignalBody::Bye(_)))
        .count();
    assert_eq!(byes, 1);
}

/// The user blocked the peer of a chat, or one of the two left it. The chat
/// in another room goes on.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_late_answer_in_a_chat_that_is_over_gets_nothing() {
    let mut pair = pair();
    let elsewhere = ConnectRequest {
        room_id: RoomId::new("!other:hs1.usir.test"),
        ..request(&pair.bob.device, false)
    };
    let mut offers = Vec::new();
    for request in [request(&pair.bob.device, false), elsewhere] {
        let calling = pair.alice.connector.connect(request).await.unwrap();
        offers.push((calling, pair.bob.next_offer().await));
    }
    pair.clock.advance(Duration::from_secs(11));
    for (calling, _) in &offers {
        let expired = error_of(within(5, calling.answered()).await);
        assert_eq!(expired.code, common_codes::TIMEOUT);
    }
    pair.alice.connector.forget(&room());

    let mut late = Vec::new();
    for (_, offer) in &offers {
        let registered = fake_master_key(&offer.sender);
        late.push(pair.bob.connector.accept(offer, &registered, false).await.unwrap());
    }
    // The answer that came last has its bye, so alice's phone took both.
    let left = error_of(within(10, late[1].connected()).await);
    assert_eq!(left.code, codes::PEER_LEFT);
    let sent = sent_by(&pair.network, &pair.alice.device, &late[0].session_id());
    assert_eq!(sent.len(), 1, "nothing but the offer: {sent:?}");
    late[0].cancel(ByeReason::CANCELLED).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_attempt_says_nothing_more_once_the_chat_is_over() {
    let mut pair = pair();
    // Before the answer.
    let request = || request(&pair.bob.device, false);
    let unanswered = pair.alice.connector.connect(request()).await.unwrap();
    pair.alice.connector.forget(&room());
    unanswered.cancel(ByeReason::CANCELLED).await;
    // And after it: the first candidate does not go.
    let calling = pair.alice.connector.connect(request()).await.unwrap();
    pair.alice.connector.forget(&room());
    pair.bob.next_offer().await;
    let offer = pair.bob.next_offer().await;
    let answering = pair
        .bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    let ended = error_of(within(10, calling.connected()).await);
    assert_eq!(ended.code, common_codes::CANCELLED);
    let sent = pair.network.sent();
    let sent: Vec<_> = sent.iter().filter(|record| record.from == pair.alice.device).collect();
    assert_eq!(sent.len(), 2, "nothing but the two offers: {sent:?}");
    answering.cancel(ByeReason::CANCELLED).await;

    // The chat begins anew.
    let (calling, answering) = connected(&mut pair).await;
    within(10, calling.connected()).await.expect("alice's channel");
    within(10, answering.connected()).await.expect("bob's channel");
}

/// Tells that somebody asks, and answers once the test lets it. Counts how
/// often the relay did not work.
struct SlowServers {
    servers: Vec<IceServer>,
    asked: Notify,
    answer: Notify,
    complaints: AtomicUsize,
}

impl SlowServers {
    fn new(servers: Vec<IceServer>) -> Arc<Self> {
        Arc::new(Self {
            servers,
            asked: Notify::new(),
            answer: Notify::new(),
            complaints: AtomicUsize::new(0),
        })
    }

    fn complaints(&self) -> usize {
        self.complaints.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl IceServerSource for SlowServers {
    async fn ice_servers(&self) -> Result<Vec<IceServer>> {
        self.asked.notify_one();
        self.answer.notified().await;
        Ok(self.servers.clone())
    }

    fn did_not_work(&self) {
        self.complaints.fetch_add(1, Ordering::SeqCst);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_call_that_is_not_through_sends_nothing_once_the_chat_is_over() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let alice = Phone::new(&network, &clock, target("alice", "PHONE"), 1);
    // Only an attempt that may use relays only waits for the servers.
    let with = |servers: Vec<IceServer>, seed| {
        let source = SlowServers::new(servers);
        let bob = Phone::with_source(&network, &clock, target("bob", "PHONE"), seed, source.clone());
        (bob, source)
    };
    let (mut bob, relay) = with(vec![silent_relay()], 2);
    let (without, nothing) = with(Vec::new(), 3);
    alice.connector.connect(request(&bob.device, false)).await.unwrap();
    let offer = bob.next_offer().await;
    let registered = fake_master_key(&offer.sender);

    // The one that fails for lack of a relay says nothing about that either.
    let cases = [
        (&bob, &relay, common_codes::CANCELLED),
        (&without, &nothing, codes::CONNECT_FAILED),
    ];
    for (phone, source, code) in cases {
        let over = async {
            source.asked.notified().await;
            phone.connector.forget(&room());
            source.answer.notify_one();
        };
        let accepting = phone.connector.accept(&offer, &registered, true);
        let (accepted, ()) = within(10, join(accepting, over)).await;
        assert_eq!(error_of(accepted).code, code);
    }
    let over = async {
        relay.asked.notified().await;
        bob.connector.forget(&room());
        relay.answer.notify_one();
    };
    let calling = bob.connector.connect(request(&alice.device, true));
    let (called, ()) = within(10, join(calling, over)).await;
    assert_eq!(error_of(called).code, common_codes::CANCELLED);
    let from_bob = || network.sent().iter().filter(|record| record.from == bob.device).count();
    assert_eq!(from_bob(), 0);

    // The user wants the chat after all, and the offer still stands.
    let answering = within(10, bob.connector.accept(&offer, &registered, false))
        .await
        .unwrap();
    assert_ne!(from_bob(), 0);
    answering.cancel(ByeReason::CANCELLED).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_peer_does_not_wait_for_the_servers() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let (hers, his) = (SlowServers::new(Vec::new()), SlowServers::new(Vec::new()));
    let alice = Phone::with_source(&network, &clock, target("alice", "PHONE"), 1, hers.clone());
    let mut bob = Phone::with_source(&network, &clock, target("bob", "PHONE"), 2, his.clone());
    let calling = within(10, alice.connector.connect(request(&bob.device, false)))
        .await
        .unwrap();
    // Nor do the servers wait for the peer.
    within(10, hers.asked.notified()).await;
    let offer = bob.next_offer().await;
    let registered = fake_master_key(&offer.sender);
    let answering = within(10, bob.connector.accept(&offer, &registered, false))
        .await
        .unwrap();
    within(10, calling.answered()).await.unwrap();
    // Both have been asked for by now, and nobody has a candidate yet.
    within(10, his.asked.notified()).await;
    pause(Duration::from_millis(300)).await;
    let session = calling.session_id();
    let sent = |from: &DeviceTarget| sent_by(&network, from, &session).len();
    assert_eq!((sent(&alice.device), sent(&bob.device)), (1, 1));

    hers.answer.notify_one();
    his.answer.notify_one();
    within(10, calling.connected()).await.expect("alice's channel");
    within(10, answering.connected()).await.expect("bob's channel");
    // There was no relay that could have worked.
    assert_eq!((hers.complaints(), his.complaints()), (0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_chat_that_ends_before_the_servers_are_known_sends_no_candidate() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let (hers, his) = (SlowServers::new(Vec::new()), SlowServers::new(Vec::new()));
    let alice = Phone::with_source(&network, &clock, target("alice", "PHONE"), 1, hers.clone());
    let mut bob = Phone::with_source(&network, &clock, target("bob", "PHONE"), 2, his.clone());
    let calling = alice.connector.connect(request(&bob.device, false)).await.unwrap();
    let offer = bob.next_offer().await;
    let registered = fake_master_key(&offer.sender);
    let answering = bob.connector.accept(&offer, &registered, false).await.unwrap();
    within(10, calling.answered()).await.unwrap();
    for (phone, source, attempt) in [(&alice, &hers, &calling), (&bob, &his, &answering)] {
        phone.connector.forget(&room());
        source.answer.notify_one();
        let ended = error_of(within(10, attempt.connected()).await);
        assert_eq!(ended.code, common_codes::CANCELLED);
        assert_eq!(sent_by(&network, &phone.device, &calling.session_id()).len(), 1);
    }
}

/// A TURN server that refuses everybody: the account has as many
/// allocations as it may have. Counts how often it was asked.
async fn full_relay() -> (IceServer, Arc<AtomicUsize>) {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = socket.local_addr().unwrap();
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    tokio::spawn(async move {
        let mut request = [0; 1500];
        while let Ok((_, from)) = socket.recv_from(&mut request).await {
            count.fetch_add(1, Ordering::SeqCst);
            // An error of the method, with the transaction of the request,
            // and the attribute ERROR-CODE: 486.
            let mut answer = vec![request[0] | 0x01, request[1] | 0x10, 0x00, 0x08];
            answer.extend_from_slice(&request[4..20]);
            answer.extend_from_slice(&[0x00, 0x09, 0x00, 0x04, 0x00, 0x00, 0x04, 86]);
            let _ = socket.send_to(&answer, from).await;
        }
    });
    let server = IceServer {
        urls: vec![format!("turn:{address}?transport=udp")],
        ..silent_relay()
    };
    (server, asked)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_that_gives_nothing_is_reported_to_its_source() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let (full, asked) = full_relay().await;
    let full = SlowServers::new(vec![full]);
    let silent = SlowServers::new(vec![silent_relay()]);
    let alice = Phone::with_source(&network, &clock, target("alice", "PHONE"), 1, full.clone());
    let mut bob = Phone::with_source(&network, &clock, target("bob", "PHONE"), 2, silent.clone());
    full.answer.notify_one();
    silent.answer.notify_one();
    let calling = alice.connector.connect(request(&bob.device, true)).await.unwrap();
    let offer = bob.next_offer().await;
    let registered = fake_master_key(&offer.sender);
    let answering = bob.connector.accept(&offer, &registered, false).await.unwrap();
    let failed = error_of(within(10, calling.connected()).await);
    assert_eq!(failed.code, codes::CONNECT_FAILED);
    let left = error_of(within(10, answering.connected()).await);
    assert_eq!(left.code, codes::PEER_LEFT);
    // Bob's phone was still waiting for its own.
    assert_eq!((full.complaints(), silent.complaints()), (1, 0));
    assert_ne!(asked.load(Ordering::SeqCst), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_relay_that_breaks_is_reported_to_its_source() {
    use RTCPeerConnectionState::{Closed, Disconnected, Failed};
    for (kind, state, complaints) in [
        (ConnectionKind::Relayed, Failed, 1),
        (ConnectionKind::Relayed, Closed, 0),
        (ConnectionKind::Direct, Failed, 0),
    ] {
        let source = SlowServers::new(Vec::new());
        let (peer, _events) = Peer::new(&loopback_settings(), false).await.unwrap();
        let channel = Arc::new(RawChannel::new(peer, kind));
        let (events, receiver) = mpsc::unbounded_channel();
        for state in [Disconnected, state] {
            events.send(PeerEvent::State(state)).unwrap();
        }
        within(10, watch(Arc::downgrade(&channel), receiver, source.clone())).await;
        assert_eq!(source.complaints(), complaints, "{kind:?} {state:?}");
        assert!(!channel.is_open());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_attempt_fails_when_the_peer_cancels() {
    let mut pair = pair();
    let bob = pair.bob.device.clone();
    pair.network
        .set_filter(move |record| !(record.from == bob && matches!(record.signal.body, SignalBody::Candidates(_))));
    let (calling, answering) = connected(&mut pair).await;
    within(10, calling.answered()).await.unwrap();
    answering.cancel(ByeReason::CANCELLED).await;
    let left = error_of(within(10, calling.connected()).await);
    assert_eq!(left.code, codes::PEER_LEFT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_channel_does_not_come_up_after_its_lifetime() {
    let mut pair = pair();
    let alice = pair.alice.device.clone();
    pair.network
        .set_filter(move |record| !(record.from == alice && matches!(record.signal.body, SignalBody::Candidates(_))));
    let (calling, answering) = connected(&mut pair).await;
    within(10, calling.answered()).await.unwrap();
    pair.clock.advance(ATTEMPT_LIFETIME);
    for attempt in [&calling, &answering] {
        // Whichever side notices first; the other may hear the bye.
        let err = error_of(within(10, attempt.connected()).await);
        assert!(
            err.code == common_codes::TIMEOUT || err.code == codes::PEER_LEFT,
            "{err:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn relays_only_without_a_relay_fail_at_once() {
    let mut pair = pair();
    let refused = error_of(pair.alice.connector.connect(request(&pair.bob.device, true)).await);
    assert_eq!(refused.code, codes::CONNECT_FAILED);
    assert!(pair.network.sent().is_empty(), "no offer goes out");

    // Bob wants relays only and has none: he says so with a bye.
    let calling = pair
        .alice
        .connector
        .connect(request(&pair.bob.device, false))
        .await
        .unwrap();
    let offer = pair.bob.next_offer().await;
    let refused = error_of(
        pair.bob
            .connector
            .accept(&offer, &fake_master_key(&offer.sender), true)
            .await,
    );
    assert_eq!(refused.code, codes::CONNECT_FAILED);
    let left = error_of(within(10, calling.connected()).await);
    assert_eq!(left.code, codes::PEER_LEFT);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn when_the_peer_asks_for_relays_only_the_caller_sends_no_direct_candidate() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let alice = Phone::with_servers(&network, &clock, target("alice", "PHONE"), 1, vec![silent_relay()]);
    let mut bob = Phone::with_servers(&network, &clock, target("bob", "PHONE"), 2, vec![silent_relay()]);
    let calling = alice.connector.connect(request(&bob.device, false)).await.unwrap();
    let offer = bob.next_offer().await;
    let answering = bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), true)
        .await
        .unwrap();
    within(10, calling.answered()).await.unwrap();
    // Host candidates would have been gathered within milliseconds.
    pause(Duration::from_millis(1500)).await;
    let session = calling.session_id();
    for from in [&alice.device, &bob.device] {
        let lines = candidate_lines(&sent_by(&network, from, &session));
        assert!(lines.iter().all(|line| line.contains(" typ relay")), "{lines:?}");
    }
    calling.cancel(ByeReason::CANCELLED).await;
    assert_eq!(error_of(within(10, answering.connected()).await).code, codes::PEER_LEFT);
}

/// The phones find no other way, and nobody asked for relays only. ICE waits
/// for a direct path first, and by then the handshakes are long done.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_channel_that_had_to_take_a_relay_says_so() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let relay = working_relay::start(Takes::FromRelays).await;
    // The peer hears of no address but that at the relay.
    let phone = |name, seed| {
        let signaling = Tampering(network.device(target(name, "PHONE")), |body| {
            if let SignalBody::Candidates(sent) = body {
                sent.candidates.retain(|line| line.contains(" typ relay"));
            }
        });
        Phone::tampering(signaling, &clock, target(name, "PHONE"), seed, vec![relay.clone()])
    };
    let mut pair = Pair {
        alice: phone("alice", 1),
        bob: phone("bob", 2),
        network: network.clone(),
        clock: clock.clone(),
    };
    let (calling, answering) = connected(&mut pair).await;
    for attempt in [calling, answering] {
        let channel = within(10, attempt.connected()).await.expect("the channel");
        assert_eq!(channel.connection_kind(), ConnectionKind::Relayed);
        assert_eq!(attempt.timings().kind, Some(ConnectionKind::Relayed));
    }
}

/// The signal that names it can take longer than the first check that comes
/// from it, and ICE by itself thinks much of an address that it does not know.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_relay_that_knocks_before_it_is_named_does_not_come_before_the_direct_path() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let relay = working_relay::start(Takes::All).await;
    // Alice never hears of bob's relay, and what bob names is an address that
    // he knows from a server.
    let signaling = Tampering(network.device(target("bob", "PHONE")), |body| {
        if let SignalBody::Candidates(sent) = body {
            sent.candidates.retain(|line| line.contains(" typ host"));
            for line in &mut sent.candidates {
                let fields: Vec<&str> = line.split(' ').collect();
                let (address, port) = (fields[4], fields[5]);
                *line = format!("candidate:1 1 udp 1694498815 {address} {port} typ srflx raddr 0.0.0.0 rport 9");
            }
        }
    });
    let mut pair = Pair {
        alice: Phone::new(&network, &clock, target("alice", "PHONE"), 1),
        bob: Phone::tampering(signaling, &clock, target("bob", "PHONE"), 2, vec![relay]),
        network: network.clone(),
        clock: clock.clone(),
    };
    let (calling, answering) = connected(&mut pair).await;
    for attempt in [calling, answering] {
        let channel = within(10, attempt.connected()).await.expect("the channel");
        assert_eq!(channel.connection_kind(), ConnectionKind::Direct);
    }
}

/// A peer whose app does not keep to "relays only" names an address of its
/// own: a packet that comes there would tell it where the phone is.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_relays_only_no_packet_goes_straight_to_the_peer() {
    for relay_only in [false, true] {
        let clock = Arc::new(ManualClock::default());
        let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
        let alice = Phone::with_servers(&network, &clock, target("alice", "PHONE"), 1, vec![silent_relay()]);
        let mut bob = Phone::with_servers(&network, &clock, target("bob", "PHONE"), 2, vec![silent_relay()]);
        // The phones do not get to know each other's own candidates.
        network.set_filter(|record| match &record.signal.body {
            SignalBody::Candidates(sent) => sent.candidates.iter().all(|line| line.starts_with("candidate:trap ")),
            _ => true,
        });
        let calling = alice.connector.connect(request(&bob.device, false)).await.unwrap();
        let offer = bob.next_offer().await;
        let registered = fake_master_key(&offer.sender);
        let _answering = bob.connector.accept(&offer, &registered, relay_only).await.unwrap();
        within(10, calling.answered()).await.unwrap();

        let reaches = async |from: &DeviceTarget, to: &DeviceTarget| {
            let trap = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let port = trap.local_addr().unwrap().port();
            let candidates = SignalBody::Candidates(Candidates {
                session_id: calling.session_id(),
                candidates: vec![format!("candidate:trap 1 udp 2130706431 127.0.0.1 {port} typ host")],
                end: false,
            });
            let signaling = network.device(from.clone());
            signaling
                .send(
                    std::slice::from_ref(to),
                    &fake_master_key(&to.user_id),
                    &room(),
                    candidates,
                )
                .await
                .unwrap();
            let mut packet = [0; 1500];
            let came = pin!(trap.recv_from(&mut packet));
            matches!(select(came, pin!(pause(Duration::from_secs(2)))).await, Either::Left(_))
        };
        let (alices, bobs) = join(reaches(&bob.device, &alice.device), reaches(&alice.device, &bob.device)).await;
        assert_eq!((alices, bobs), (!relay_only, !relay_only));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_caller_without_a_relay_gives_up_when_the_peer_asks_for_relays_only() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let alice = Phone::new(&network, &clock, target("alice", "PHONE"), 1);
    let mut bob = Phone::with_servers(&network, &clock, target("bob", "PHONE"), 2, vec![silent_relay()]);
    let calling = alice.connector.connect(request(&bob.device, false)).await.unwrap();
    let offer = bob.next_offer().await;
    let answering = bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), true)
        .await
        .unwrap();
    let failed = error_of(within(10, calling.connected()).await);
    assert_eq!(failed.code, codes::CONNECT_FAILED, "{failed:?}");
    let left = error_of(within(10, answering.connected()).await);
    assert_eq!(left.code, codes::PEER_LEFT);
    assert!(left.message.contains("failed"), "{}", left.message);
    assert!(candidate_lines(&sent_by(&network, &alice.device, &calling.session_id())).is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_peer_connection_binds_every_interface_and_offers_a_data_channel() {
    let (peer, _events) = Peer::new(&Settings::default(), false).await.unwrap();
    let offer = peer.offer().await.unwrap();
    assert!(offer.contains("m=application") && offer.contains("webrtc-datachannel"));
    assert!(peer::fingerprint(&offer).is_some());
    peer.close().await;
}

/// The data channels can be open before that.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nobody_says_which_path_it_is_before_there_is_one() {
    let (peer, _events) = Peer::new(&loopback_settings(), false).await.unwrap();
    let (told, over) = (pin!(peer.connection_kind()), pin!(pause(Duration::from_millis(200))));
    assert!(matches!(select(told, over).await, Either::Right(_)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_changed_nonce_fails_the_handshake_on_both_sides() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let alice_device = target("alice", "PHONE");
    let mut bob = Phone::new(&network, &clock, target("bob", "PHONE"), 2);
    // Alice's signaling changes the nonce of her offer on the way: the two
    // sides end up with different pre-shared keys.
    let alice_signaling = Arc::new(Tampering(network.device(alice_device.clone()), |body| {
        if let SignalBody::Offer(offer) = body {
            offer.nonce = HandshakeNonce::from_bytes([7; HandshakeNonce::LEN]);
        }
    }));
    let alice = WebRtcConnector::with_settings(
        alice_device,
        alice_signaling,
        Arc::new(StaticIceServers::default()),
        clock.clone(),
        Arc::new(SeededRng::new(1)),
        loopback_settings(),
    );
    let calling = alice.connect(request(&bob.device, false)).await.unwrap();
    let offer = bob.next_offer().await;
    let answering = bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    for attempt in [&calling, &answering] {
        let err = error_of(within(15, attempt.connected()).await);
        assert_eq!(err.code, codes::CONNECT_FAILED, "{err:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_changed_certificate_fingerprint_keeps_the_channel_from_coming_up() {
    let clock = Arc::new(ManualClock::default());
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let alice_device = target("alice", "PHONE");
    let mut bob = Phone::new(&network, &clock, target("bob", "PHONE"), 2);
    // Someone between the DTLS ends would have to change the fingerprint in
    // the offer; DTLS then fails, and so would the handshake.
    let alice_signaling = Arc::new(Tampering(network.device(alice_device.clone()), |body| {
        if let SignalBody::Offer(offer) = body {
            let other = Fingerprint::from_bytes([7; Fingerprint::LEN]).to_sdp();
            let lines: Vec<String> = offer
                .sdp
                .split("\r\n")
                .map(|line| match line.strip_prefix("a=fingerprint:") {
                    Some(_) => format!("a=fingerprint:{other}"),
                    None => line.to_owned(),
                })
                .collect();
            offer.sdp = lines.join("\r\n");
        }
    }));
    let alice = WebRtcConnector::with_settings(
        alice_device,
        alice_signaling,
        Arc::new(StaticIceServers::default()),
        clock.clone(),
        Arc::new(SeededRng::new(1)),
        loopback_settings(),
    );
    let calling = alice.connect(request(&bob.device, false)).await.unwrap();
    let offer = bob.next_offer().await;
    let answering = bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    // On loopback a channel is up well within a second; this one never
    // comes up. (webrtc-rs reports the refused certificate only after its
    // handshake retransmissions, about 24 seconds; the lifetime of the
    // attempt bounds it in any case.)
    let both = async { (calling.connected().await, answering.connected().await) };
    if let Either::Left(((a, b), _)) = select(pin!(both), pin!(pause(Duration::from_secs(3)))).await {
        assert!(a.is_err() && b.is_err());
    }
    calling.cancel(ByeReason::CANCELLED).await;
    assert!(within(10, answering.connected()).await.is_err());
}

/// Signaling that changes what it sends.
struct Tampering(FakeSignaling, fn(&mut SignalBody));

#[async_trait]
impl Signaling for Tampering {
    async fn send(
        &self,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        room: &RoomId,
        mut body: SignalBody,
    ) -> Result<usir_types::signaling::SentSignal> {
        (self.1)(&mut body);
        self.0.send(targets, signed_by, room, body).await
    }

    fn subscribe(&self) -> BoxStream<'static, IncomingSignal> {
        self.0.subscribe()
    }
}

/// Every signal of an attempt names the peer's registered master key: a
/// server that shows its own phone under the ID of the peer's gets no offer,
/// no answer and no candidates to read.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn phones_of_another_identity_get_no_signals() {
    let mut pair = pair();
    let another = MasterKey::new("fakemasterkey-another");
    let calling = pair
        .alice
        .connector
        .connect(request(&pair.bob.device, false))
        .await
        .unwrap();
    let offer = pair.bob.next_offer().await;
    let registered = fake_master_key(&offer.sender);
    // Alice has another identity by the time bob answers.
    pair.network.set_master_key(&pair.alice.device.user_id, another.clone());
    let refused = pair.bob.connector.accept(&offer, &registered, false).await;
    assert_eq!(error_of(refused).code, codes::UNREACHABLE);
    pair.network
        .set_master_key(&pair.alice.device.user_id, registered.clone());

    // Bob has another one while his answer is on its way.
    pair.network.set_delay(Duration::from_secs(1));
    let answering = pair.bob.connector.accept(&offer, &registered, false).await.unwrap();
    pair.network.set_master_key(&pair.bob.device.user_id, another);
    pair.clock.advance(Duration::from_secs(1));
    let failed = error_of(within(10, calling.connected()).await);
    assert_eq!(failed.code, codes::UNREACHABLE);
    let refused = pair.alice.connector.connect(request(&pair.bob.device, false)).await;
    assert_eq!(error_of(refused).code, codes::UNREACHABLE);
    let sent = pair.network.sent();
    assert!(
        sent.iter()
            .filter(|record| record.from == pair.alice.device)
            .all(|record| record.signal == offer.signal),
        "nothing but the offer left alice's phone: {sent:?}"
    );
    answering.cancel(ByeReason::CANCELLED).await;
}

/// A server can make up a phone under the ID of the peer's. It can neither
/// answer for the peer nor end the attempt, and its offer gets nothing, not
/// even a bye.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_phone_made_up_under_the_peers_id_has_no_say() {
    let mut pair = pair();
    let calling = pair
        .alice
        .connector
        .connect(request(&pair.bob.device, false))
        .await
        .unwrap();
    let offer = pair.bob.next_offer().await;
    let SignalBody::Offer(description) = &offer.signal.body else {
        unreachable!("next_offer gives offers");
    };
    let bye = Bye {
        session_id: calling.session_id(),
        reason: ByeReason::FAILED,
    };
    for body in [SignalBody::Answer(description.clone()), SignalBody::Bye(bye)] {
        pair.network
            .forge(&pair.bob.device, &pair.alice.device, &offer.signal.room_id, body);
    }
    pair.network.forge(
        &pair.alice.device,
        &pair.bob.device,
        &offer.signal.room_id,
        offer.signal.body.clone(),
    );
    let forged = pair.bob.next_offer().await;
    assert_eq!(forged.sender_target(), pair.alice.device);
    let registered = fake_master_key(&offer.sender);
    let refused = pair.bob.connector.accept(&forged, &registered, false).await;
    assert_eq!(error_of(refused).code, codes::UNREACHABLE);
    assert_eq!(pair.network.sent().len(), 1, "nothing but alice's offer");

    let answering = pair.bob.connector.accept(&offer, &registered, false).await.unwrap();
    within(10, calling.connected()).await.unwrap();
    within(10, answering.connected()).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_offers_can_be_accepted_and_only_once() {
    let mut pair = pair();
    let calling = pair
        .alice
        .connector
        .connect(request(&pair.bob.device, false))
        .await
        .unwrap();
    let offer = pair.bob.next_offer().await;
    let mut not_an_offer = offer.clone();
    not_an_offer.signal.body = SignalBody::Candidates(Candidates {
        session_id: calling.session_id(),
        candidates: Vec::new(),
        end: true,
    });
    assert_eq!(
        error_of(
            pair.bob
                .connector
                .accept(&not_an_offer, &fake_master_key(&offer.sender), false)
                .await
        )
        .code,
        common_codes::INVALID_INPUT
    );
    let answering = pair
        .bob
        .connector
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .unwrap();
    assert_eq!(
        error_of(
            pair.bob
                .connector
                .accept(&offer, &fake_master_key(&offer.sender), false)
                .await
        )
        .code,
        common_codes::INVALID_INPUT
    );
    within(10, answering.connected()).await.unwrap();
    // Also once the attempt is over, say for an offer delivered twice, and
    // whatever the user does to the clock meanwhile.
    pair.bob.clock.set_ahead(24 * 60);
    assert_eq!(
        error_of(
            pair.bob
                .connector
                .accept(&offer, &fake_master_key(&offer.sender), false)
                .await
        )
        .code,
        common_codes::INVALID_INPUT
    );
}

#[test]
fn descriptions_lose_their_candidates() {
    let sdp = "v=0\r\na=fingerprint:sha-256 AB\r\na=candidate:1 1 udp 1 192.0.2.1 9 typ host\r\na=end-of-candidates\r\na=ice-ufrag:x\r\n";
    assert_eq!(
        without_candidates(sdp),
        "v=0\r\na=fingerprint:sha-256 AB\r\na=ice-ufrag:x\r\n"
    );
}

#[test]
fn a_description_needs_exactly_one_sha_256_fingerprint() {
    let hex = vec!["AB"; 32].join(":");
    let one = format!("v=0\r\na=fingerprint:sha-256 {hex}\r\n");
    assert_eq!(peer::fingerprint(&one).unwrap().as_bytes(), &[0xab; 32]);
    assert!(peer::fingerprint("v=0\r\n").is_none());
    assert!(peer::fingerprint(&format!("{one}a=fingerprint:sha-256 {hex}\r\n")).is_none());
    assert!(peer::fingerprint(&format!("v=0\r\na=fingerprint:sha-1 {}\r\n", vec!["AB"; 20].join(":"))).is_none());
}

#[test]
fn only_udp_candidates_with_plain_addresses_are_used() {
    let ok = [
        "candidate:1 1 udp 2130706431 192.0.2.10 50000 typ host",
        "candidate:2 1 UDP 1694498815 198.51.100.7 40000 typ srflx raddr 192.0.2.10 rport 50000",
        "candidate:3 1 udp 16777215 203.0.113.9 3478 typ relay raddr 0.0.0.0 rport 0",
        "candidate:4 1 udp 2130706431 2001:db8::1 50000 typ host",
    ];
    for line in ok {
        assert!(remote_candidate_allowed(line, false), "{line}");
    }
    let refused = [
        "candidate:1 1 tcp 2130706431 192.0.2.10 9 typ host tcptype passive",
        "candidate:1 1 udp 2130706431 abcd.local 50000 typ host",
        "candidate:1 1 udp 2130706431 127.0.0.1 50000 typ host",
        "candidate:1 1 udp 2130706431 fe80::1 50000 typ host",
        "candidate:1 1 udp 2130706431 fe80::1%eth0 50000 typ host",
        "candidate:1 1 udp 2130706431 224.0.0.251 5353 typ host",
        "candidate:1 1 udp 2130706431 0.0.0.0 50000 typ host",
        "candidate:1 1 udp 2130706431 192.0.2.10 0 typ host",
        "candidate:1 2 udp 2130706431 192.0.2.10 50000 typ host",
        "candidate:1 1 udp 2130706431 192.0.2.10 50000 typ other",
        "candidate:1 1 udp 2130706431 192.0.2.10",
        "a=candidate:1 1 udp 2130706431 192.0.2.10 50000 typ host",
    ];
    for line in refused {
        assert!(!remote_candidate_allowed(line, false), "{line}");
    }
    assert!(remote_candidate_allowed(
        "candidate:1 1 udp 2130706431 127.0.0.1 50000 typ host",
        true
    ));
    let long = format!("candidate:1 1 udp 1 192.0.2.10 50000 typ host {}", "x".repeat(1024));
    assert!(!remote_candidate_allowed(&long, false));
}

/// Direct addresses first, whatever the peer says; an address that it knows
/// from a server comes before one that only its checks showed (110, the
/// library's number), and a relay comes last.
#[test]
fn the_rank_of_a_candidate_is_up_to_this_side() {
    let of = |kind: &str, priority: u32| {
        let line = format!("candidate:1 1 udp {priority} 192.0.2.7 5000 typ {kind} raddr 0.0.0.0 rport 9 generation 0");
        let ranked = ranked(&line);
        assert!(remote_candidate_allowed(&ranked, false), "{ranked}");
        let fields: Vec<&str> = ranked.split(' ').collect();
        assert_eq!(fields[..3], ["candidate:1", "1", "udp"]);
        assert_eq!(fields[4..].join(" "), line.splitn(5, ' ').last().unwrap());
        fields[3].parse::<u32>().unwrap()
    };
    let learned = (110 << 24) + (65_535 << 8) + 255;
    for priority in [0, 1, 1_694_498_815, 2_130_706_431, u32::MAX] {
        assert!(of("host", priority) > of("srflx", priority));
        assert!(of("srflx", priority) > learned);
        assert!(learned >= of("prflx", priority));
        assert!(of("prflx", priority) > of("relay", priority));
    }
    // What the peer thinks of its own addresses still orders those of a kind.
    assert!(of("host", 2_130_706_431) > of("host", 2_130_706_175));
    // ICE refuses what is no number.
    let broken = "candidate:1 1 udp high 192.0.2.7 5000 typ host";
    assert_eq!(ranked(broken), broken);
}

#[test]
fn relay_candidates_do_not_tell_where_they_were_gathered() {
    assert_eq!(
        hiding_related_address("candidate:1 1 udp 16777215 203.0.113.7 49160 typ relay raddr 198.51.100.2 rport 50000"),
        "candidate:1 1 udp 16777215 203.0.113.7 49160 typ relay raddr 0.0.0.0 rport 9"
    );
    assert_eq!(
        hiding_related_address("candidate:2 1 udp 16777215 2001:db8::7 49161 typ relay raddr 2001:db8::2 rport 50001"),
        "candidate:2 1 udp 16777215 2001:db8::7 49161 typ relay raddr :: rport 9"
    );
    let plain = "candidate:3 1 udp 16777215 203.0.113.7 49162 typ relay";
    assert_eq!(hiding_related_address(plain), plain);
}

fn candidate(typ: RTCIceCandidateType, address: &str, port: u16) -> RTCIceCandidate {
    RTCIceCandidate {
        typ,
        address: address.to_owned(),
        port,
        ..Default::default()
    }
}

/// The path of the selected pair, as verification 02 found it in a lab with
/// two symmetric NATs: this device's host socket to the peer's relay.
#[test]
fn a_pair_with_a_relay_at_either_end_is_relayed() {
    use RTCIceCandidateType::{Host, Prflx, Relay, Srflx};
    let host = candidate(Host, "10.0.1.2", 50000);
    let srflx = candidate(Srflx, "198.51.100.101", 50000);
    let own_relay = candidate(Relay, "198.51.100.10", 49180);
    let their_relay = candidate(Relay, "198.51.100.11", 50180);
    let their_srflx = candidate(Srflx, "198.51.100.102", 40000);
    let signaled = [
        candidate(Host, "10.0.2.2", 40000),
        their_srflx.clone(),
        their_relay.clone(),
    ];

    assert_eq!(kind_of(&host, &their_srflx, &signaled), ConnectionKind::Direct);
    assert_eq!(kind_of(&srflx, &their_srflx, &signaled), ConnectionKind::Direct);
    assert_eq!(kind_of(&host, &their_relay, &signaled), ConnectionKind::Relayed);
    assert_eq!(kind_of(&own_relay, &their_srflx, &signaled), ConnectionKind::Relayed);
    assert_eq!(kind_of(&own_relay, &their_relay, &signaled), ConnectionKind::Relayed);

    // A check from the peer's relay came before its candidate: ICE knows
    // that end as peer reflexive, at the relay's address.
    let learned = candidate(Prflx, "198.51.100.11", 50180);
    assert_eq!(kind_of(&host, &learned, &signaled), ConnectionKind::Relayed);
    // At another port of the same server, or before any candidate came,
    // it is the peer's own address behind a NAT.
    let other_port = candidate(Prflx, "198.51.100.11", 50181);
    assert_eq!(kind_of(&host, &other_port, &signaled), ConnectionKind::Direct);
    let mapped = candidate(Prflx, "198.51.100.102", 41234);
    assert_eq!(kind_of(&host, &mapped, &signaled), ConnectionKind::Direct);
    assert_eq!(kind_of(&host, &learned, &[]), ConnectionKind::Direct);
}

#[test]
fn relay_servers_need_a_turn_address_webrtc_can_parse() {
    let stun = IceServer {
        urls: vec!["stun:stun.example.org:3478".to_owned()],
        username: String::new(),
        credential: String::new(),
    };
    let turns_only = IceServer {
        urls: vec!["turns:turn.example.org:443?transport=tcp".to_owned()],
        ..silent_relay()
    };
    let without_password = IceServer {
        credential: String::new(),
        ..silent_relay()
    };
    let garbage = IceServer {
        urls: vec!["http://example.org".to_owned()],
        ..silent_relay()
    };
    let usable = peer::usable_servers(vec![stun.clone(), without_password, garbage, silent_relay()]);
    assert_eq!(usable, vec![stun.clone(), silent_relay()]);
    assert!(peer::has_relay(&usable));
    assert!(!peer::has_relay(&[stun, turns_only]));
    let shown = format!("{:?}", silent_relay());
    assert!(
        !shown.contains("not-a-real-password") && !shown.contains("aaaa"),
        "{shown}"
    );
}
