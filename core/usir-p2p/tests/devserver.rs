// SPDX-License-Identifier: AGPL-3.0-only

//! The relays of the local development environment (verification 11):
//! WebRTC connectors that use relays only, each with the TURN credentials
//! its account gets from its own server (C3 `getRelayCredentials`, WP1).
//! The development environment has a coturn next to each Synapse,
//! `hs1.usir.test` on port 3478 and `hs2.usir.test` on port 3479, which only
//! relay to each other's relay addresses. Signaling is the fake of the test
//! kit, on the real clock: what is tested here is the relays, not Matrix.
//!
//! Needs the development environment: `tools/dev/env.sh up`, then in
//! `core/` `cargo test --workspace --features usir-matrix/devserver --test devserver`.
//! `USIR_DEV_HOMESERVER` and `USIR_DEV_SECOND_HOMESERVER` point the tests at
//! other servers. Prints the times and the throughput for the verification
//! report (`--nocapture`); the build of the tests is not optimized, so the
//! throughput is a lower bound.

use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::future::{Either, select};
use futures::stream::BoxStream;
use serde_json::{Value, json};
use usir_p2p::webrtc::{IceServer, IceServerSource, WebRtcConnector};
use usir_testkit::devlogin::{DevClock, DevServer};
use usir_testkit::platform::SeededRng;
use usir_testkit::signaling::{FakeSignalingNetwork, fake_master_key};
use usir_types::matrix::DeviceTarget;
use usir_types::signaling::{IncomingSignal, SignalBody, SignalingConfig};
use usir_types::transport::{ConnectAttempt, ConnectRequest, Connector};
use usir_types::{Clock, ConnectionKind, DeviceId, RoomId, Signaling, Timestamp, Transport, UserId};

/// How long setting up one channel may take: far more than the 3 s the
/// direct-chat engine allows, so that a slow runner does not fail the test.
const STEP: Duration = Duration::from_secs(30);

/// What the relay of a server gave a new account.
struct Relay {
    username: String,
    password: String,
    uris: Vec<String>,
}

impl Relay {
    /// The relay's addresses with `transport=` this transport.
    fn over(&self, transport: &str) -> Vec<IceServer> {
        let suffix = format!("?transport={transport}");
        let urls: Vec<String> = self.uris.iter().filter(|uri| uri.ends_with(&suffix)).cloned().collect();
        assert!(
            !urls.is_empty(),
            "the relay has no {transport} address: {:?}",
            self.uris
        );
        vec![IceServer {
            urls,
            username: self.username.clone(),
            credential: self.password.clone(),
        }]
    }

    fn all(&self) -> Vec<IceServer> {
        vec![IceServer {
            urls: self.uris.clone(),
            username: self.username.clone(),
            credential: self.password.clone(),
        }]
    }
}

/// The servers of one phone.
struct Servers {
    servers: Vec<IceServer>,
    /// How often a relay of either phone did not work.
    complaints: Arc<AtomicUsize>,
}

#[async_trait]
impl IceServerSource for Servers {
    async fn ice_servers(&self) -> usir_types::Result<Vec<IceServer>> {
        Ok(self.servers.clone())
    }

    fn did_not_work(&self) {
        self.complaints.fetch_add(1, Ordering::SeqCst);
    }
}

/// Fails the test if `future` takes longer than `limit` of real time.
async fn within<F: Future>(limit: Duration, future: F) -> F::Output {
    let sleep = DevClock.sleep(limit);
    match select(pin!(future), sleep).await {
        Either::Left((output, _)) => output,
        Either::Right(_) => panic!("took longer than {limit:?}"),
    }
}

/// A new account on `server`, logged in, and the relay credentials its
/// server gives it.
async fn relay_of(server: &DevServer) -> Relay {
    let login = server
        .login()
        .await
        .expect("development login; is the development environment up (tools/dev/env.sh up)?");
    let body = json!({
        "type": "m.login.token",
        "token": login.login_token,
        "device_id": login.device_id.as_str(),
    });
    let response = reqwest::Client::new()
        .post(format!("{}/_matrix/client/v3/login", server.homeserver_url()))
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.to_string())
        .send()
        .await
        .expect("login");
    let session: Value = serde_json::from_str(&response.text().await.expect("login response")).expect("JSON");
    let token = session["access_token"].as_str().expect("an access token");
    let credentials = server
        .get_json("/_usir/client/v1/relay/credentials", token)
        .await
        .expect("relay credentials");
    let text = |name: &str| credentials[name].as_str().unwrap_or_default().to_owned();
    let relay = Relay {
        username: text("username"),
        password: text("password"),
        uris: credentials["uris"]
            .as_array()
            .expect("uris")
            .iter()
            .map(|uri| uri.as_str().expect("a uri").to_owned())
            .collect(),
    };
    check_credentials(&relay, &credentials);
    relay
}

/// What the connector relies on in the answer of C3 `getRelayCredentials`.
fn check_credentials(relay: &Relay, credentials: &Value) {
    // `<expiry in Unix seconds>:<label>`; the label is no account ID.
    let (expiry, label) = relay.username.split_once(':').expect("expiry:label");
    let expiry: i64 = expiry.parse().expect("the expiry is a number");
    assert!(
        label.len() == 22
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "{label}"
    );
    let now_s = DevClock.now().as_millis() / 1000;
    let ttl_s = credentials["ttl_ms"].as_i64().expect("ttl_ms") / 1000;
    assert!(
        expiry > now_s && (expiry - now_s - ttl_s).abs() <= 5,
        "{expiry} {now_s} {ttl_s}"
    );
    // Standard base64 of a 20-byte HMAC-SHA1.
    assert_eq!(relay.password.len(), 28, "the password is base64 of 20 bytes");
    assert!((1..=10).contains(&relay.uris.len()));
    assert!(
        relay
            .uris
            .iter()
            .all(|uri| uri.starts_with("turn:") || uri.starts_with("turns:"))
    );
    assert!(credentials["max_file_bytes"].as_u64().is_some());
}

fn phone(user: &str) -> DeviceTarget {
    DeviceTarget {
        user_id: UserId::new(format!("@{user}:hs1.usir.test")),
        device_id: DeviceId::new("PHONE"),
    }
}

/// A channel that came up, with what it took.
struct Channel {
    alice: Arc<dyn Transport>,
    bob: Arc<dyn Transport>,
    /// The candidate lines both sides sent.
    candidates: Vec<String>,
    /// From the offer until alice's channel was up, handshake included.
    took: Duration,
    /// How often a relay of either phone did not work.
    complaints: Arc<AtomicUsize>,
    /// They read their signaling in the background.
    _connectors: [WebRtcConnector; 2],
}

impl Channel {
    /// Closes it on both phones, which gives their relays the ports back. A
    /// relay of the development environment has 40 of them, and keeps those of
    /// a phone that just goes away for ten minutes.
    async fn close(self) {
        within(STEP, async { tokio::join!(self.alice.close(), self.bob.close()) }).await;
        assert!(!self.alice.is_open() && !self.bob.is_open());
    }
}

/// Alice offers with `alice_servers`, bob answers with `bob_servers`;
/// `relay_only` is alice's wish.
async fn channel(alice_servers: Vec<IceServer>, bob_servers: Vec<IceServer>, relay_only: bool) -> Channel {
    let clock: Arc<dyn Clock> = Arc::new(DevClock);
    let network = FakeSignalingNetwork::new(clock.clone(), SignalingConfig::default());
    let (alice, bob) = (phone("alice"), phone("bob"));
    let complaints = Arc::new(AtomicUsize::new(0));
    let source = |servers| Servers {
        servers,
        complaints: complaints.clone(),
    };
    let alice_signaling = network.device(alice.clone());
    let bob_signaling = network.device(bob.clone());
    let mut inbox: BoxStream<'static, IncomingSignal> = bob_signaling.subscribe();
    let calling_side = WebRtcConnector::new(
        alice,
        Arc::new(alice_signaling),
        Arc::new(source(alice_servers)),
        clock.clone(),
        Arc::new(SeededRng::new(1)),
    );
    let answering_side = WebRtcConnector::new(
        bob.clone(),
        Arc::new(bob_signaling),
        Arc::new(source(bob_servers)),
        clock.clone(),
        Arc::new(SeededRng::new(2)),
    );
    let request = ConnectRequest {
        room_id: RoomId::new("!dm:hs1.usir.test"),
        master_key: fake_master_key(&bob.user_id),
        peer: bob,
        relay_only,
    };
    let calling = calling_side.connect(request).await.expect("the offer goes out");
    let offer = loop {
        let incoming = within(STEP, inbox.next()).await.expect("the inbox stays open");
        if matches!(incoming.signal.body, SignalBody::Offer(_)) {
            break incoming;
        }
    };
    let answering = answering_side
        .accept(&offer, &fake_master_key(&offer.sender), false)
        .await
        .expect("bob answers");
    let (alice_side, bob_side) = within(STEP, async { (calling.connected().await, answering.connected().await) }).await;
    let alice_side = alice_side.expect("alice's channel");
    let bob_side = bob_side.expect("bob's channel");
    let timings = calling.timings();
    let took = timings
        .connected
        .expect("connected")
        .saturating_duration_since(timings.started);
    let candidates = network
        .sent()
        .into_iter()
        .filter_map(|record| match record.signal.body {
            SignalBody::Candidates(candidates) => Some(candidates.candidates),
            _ => None,
        })
        .flatten()
        .collect();
    print_timings("alice", &*calling);
    print_timings("bob", &*answering);
    Channel {
        alice: alice_side,
        bob: bob_side,
        candidates,
        took,
        complaints,
        _connectors: [calling_side, answering_side],
    }
}

fn print_timings(who: &str, attempt: &dyn ConnectAttempt) {
    let t = attempt.timings();
    let since = |at: Option<Timestamp>| at.map(|at| at.saturating_duration_since(t.started));
    println!(
        "  {who}: answered after {:?}, gathered after {:?}, up after {:?}, {:?}",
        since(t.answered),
        since(t.gathered),
        since(t.connected),
        t.kind
    );
}

/// Frames both ways, then `megabytes` from alice to bob; prints the rate.
async fn exchange(channel: &Channel, case: &str, megabytes: usize) {
    within(STEP, channel.alice.send(b"hello bob".to_vec()))
        .await
        .expect("send");
    assert_eq!(
        within(STEP, channel.bob.recv()).await.expect("recv").expect("a frame"),
        b"hello bob"
    );
    within(STEP, channel.bob.send(b"hello alice".to_vec()))
        .await
        .expect("send");
    assert_eq!(
        within(STEP, channel.alice.recv())
            .await
            .expect("recv")
            .expect("a frame"),
        b"hello alice"
    );

    let frame = vec![0x42u8; 60_000];
    let frames = megabytes * 1_000_000 / frame.len();
    let started = DevClock.now();
    let alice = channel.alice.clone();
    let sending = tokio::spawn(async move {
        for _ in 0..frames {
            alice.send(frame.clone()).await.expect("send");
        }
    });
    for _ in 0..frames {
        within(STEP, channel.bob.recv()).await.expect("recv").expect("a frame");
    }
    sending.await.expect("the sender");
    let took = DevClock
        .now()
        .saturating_duration_since(started)
        .max(Duration::from_millis(1));
    let bytes = frames * 60_000;
    #[allow(clippy::cast_precision_loss, reason = "a printed figure")]
    let mbit = bytes as f64 * 8.0 / 1e6 / took.as_secs_f64();
    println!("  {case}: {bytes} bytes in {took:?}, {mbit:.1} Mbit/s");
    assert_eq!(channel.complaints.load(Ordering::SeqCst), 0, "the relays work");
}

/// Every candidate is a relay one and does not tell the address it was
/// gathered from.
fn only_relays(candidates: &[String]) {
    assert!(!candidates.is_empty());
    for line in candidates {
        assert!(line.contains(" typ relay"), "{line}");
        assert!(
            line.contains(" raddr 0.0.0.0 rport 9") || line.contains(" raddr :: rport 9"),
            "{line}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn accounts_of_two_servers_meet_through_their_own_relays() {
    let first = relay_of(&DevServer::from_env()).await;
    let second = relay_of(&DevServer::second_from_env()).await;
    let channel = channel(first.over("udp"), second.over("udp"), true).await;
    println!("two servers, two relays, UDP: up in {:?}", channel.took);
    assert_eq!(channel.alice.connection_kind(), ConnectionKind::Relayed);
    assert_eq!(channel.bob.connection_kind(), ConnectionKind::Relayed);
    only_relays(&channel.candidates);
    exchange(&channel, "two relays", 8).await;
    channel.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn accounts_of_one_server_meet_through_its_relay() {
    let server = DevServer::from_env();
    let alice = relay_of(&server).await;
    let bob = relay_of(&server).await;
    let channel = channel(alice.over("udp"), bob.over("udp"), true).await;
    println!("one server, one relay, UDP: up in {:?}", channel.took);
    assert_eq!(channel.alice.connection_kind(), ConnectionKind::Relayed);
    assert_eq!(channel.bob.connection_kind(), ConnectionKind::Relayed);
    only_relays(&channel.candidates);
    exchange(&channel, "one relay", 8).await;
    channel.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_relays_also_work_over_tcp() {
    let first = relay_of(&DevServer::from_env()).await;
    let second = relay_of(&DevServer::second_from_env()).await;
    let channel = channel(first.over("tcp"), second.over("tcp"), true).await;
    println!("two servers, two relays, TCP: up in {:?}", channel.took);
    assert_eq!(channel.alice.connection_kind(), ConnectionKind::Relayed);
    assert_eq!(channel.bob.connection_kind(), ConnectionKind::Relayed);
    only_relays(&channel.candidates);
    exchange(&channel, "two relays over TCP", 4).await;
    channel.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn with_relays_allowed_the_phones_still_connect_directly() {
    let first = relay_of(&DevServer::from_env()).await;
    let second = relay_of(&DevServer::second_from_env()).await;
    let channel = channel(first.all(), second.all(), false).await;
    println!("direct with relays at hand: up in {:?}", channel.took);
    assert_eq!(channel.alice.connection_kind(), ConnectionKind::Direct);
    assert_eq!(channel.bob.connection_kind(), ConnectionKind::Direct);
    assert!(channel.candidates.iter().any(|line| line.contains(" typ host")));
    exchange(&channel, "direct", 8).await;
    channel.close().await;
}
