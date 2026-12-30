// SPDX-License-Identifier: AGPL-3.0-only

use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::AtomicUsize;

use futures::FutureExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use usir_testkit::clock::{ManualClock, PhoneClock};
use usir_testkit::platform::SeededRng;
use usir_types::error::codes as client_codes;
use usir_types::transport::{LocalPublicKey, MAX_FRAME_LEN};
use usir_types::{DeviceId, UserId};

use super::interfaces::{InterfaceAddress, invite_addresses, on_local_subnet, prefix_len};
use super::*;

fn device(name: &str) -> DeviceTarget {
    DeviceTarget {
        user_id: UserId::new("@alice:hs1.usir.test"),
        device_id: DeviceId::new(name),
    }
}

fn address(text: &str, prefix: u8) -> InterfaceAddress {
    InterfaceAddress {
        ip: text.parse().unwrap(),
        prefix,
        point_to_point: false,
    }
}

fn lo() -> InterfaceAddress {
    address("127.0.0.1", 8)
}

/// A connector that takes loopback for a local network, on `interfaces`.
fn connector(clock: &Arc<ManualClock>, seed: u64, interfaces: Vec<InterfaceAddress>) -> LanConnector {
    LanConnector {
        clock: clock.clone(),
        rng: Arc::new(SeededRng::new(seed)),
        timeouts: LanTimeouts::default(),
        interfaces: Arc::new(move || Ok(interfaces.clone())),
        connect: Arc::new(|address| Box::pin(TcpStream::connect(address))),
        loopback: true,
    }
}

/// Fails the first `failures` connection attempts with `kind`, then
/// connects; counts the attempts.
fn holding_back(connector: &mut LanConnector, failures: usize, kind: io::ErrorKind) -> Arc<AtomicUsize> {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counted = attempts.clone();
    connector.connect = Arc::new(move |address| {
        let attempt = counted.fetch_add(1, Ordering::SeqCst);
        if attempt < failures {
            Box::pin(async move { Err(io::Error::from(kind)) })
        } else {
            Box::pin(TcpStream::connect(address))
        }
    });
    attempts
}

fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::default())
}

fn error_of<T>(result: Result<T>) -> UsirError {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(err) => err,
    }
}

/// Lets the other tasks and the I/O driver run until `done` holds.
async fn until(mut done: impl FnMut() -> bool) {
    for _ in 0..100_000 {
        if done() {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("the condition never held");
}

/// Runs `future` to its end, moving the clock to the next deadline whenever
/// nothing else happens; for futures that are meant to fail.
async fn driving<T>(clock: &ManualClock, future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    loop {
        // Let the I/O driver and the other tasks run before time moves.
        for _ in 0..100 {
            if let Some(output) = future.as_mut().now_or_never() {
                return output;
            }
            tokio::task::yield_now().await;
        }
        clock.advance_to_next();
    }
}

/// Whether the other side closed `stream`.
async fn closed_by_the_other_side(stream: &mut TcpStream) -> bool {
    let mut buffer = [0u8; 64];
    matches!(stream.read(&mut buffer).await, Ok(0) | Err(_))
}

async fn listening_on_loopback(clock: &Arc<ManualClock>) -> (Arc<dyn LocalListening>, LocalInvite) {
    let listening = connector(clock, 1, vec![lo()]).listen(device("NEW")).await.unwrap();
    let invite = listening.invite();
    (listening, invite)
}

#[tokio::test]
async fn the_scanning_phone_gets_a_channel_to_the_listening_one() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    assert_eq!(invite.version, LOCAL_PROTOCOL_VERSION);
    assert_eq!(invite.addresses.len(), 1);
    assert_eq!(invite.addresses[0].ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_ne!(invite.addresses[0].port(), 0);

    let old_phone = connector(&clock, 2, vec![lo()]);
    let (dialed, accepted) = tokio::join!(old_phone.dial(device("NEW"), &invite), listening.accepted());
    let (dialed, accepted) = (dialed.unwrap(), accepted.unwrap());
    assert_eq!(dialed.handshake_hash, accepted.handshake_hash);
    assert_eq!(dialed.transport.connection_kind(), ConnectionKind::Direct);
    assert_eq!(dialed.transport.max_frame_len(), MAX_FRAME_LEN);

    dialed.transport.send(b"signed handshake hash".to_vec()).await.unwrap();
    assert_eq!(
        accepted.transport.recv().await.unwrap().unwrap(),
        b"signed handshake hash"
    );
    accepted.transport.send(vec![7; MAX_FRAME_LEN]).await.unwrap();
    assert_eq!(dialed.transport.recv().await.unwrap().unwrap(), vec![7; MAX_FRAME_LEN]);

    // Awaited again: the same channel.
    let again = listening.accepted().await.unwrap();
    assert_eq!(again.handshake_hash, accepted.handshake_hash);
    // The invite took its one handshake: nobody listens any more.
    let err = error_of(old_phone.dial(device("NEW"), &invite).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);

    dialed.transport.close().await;
    assert_eq!(accepted.transport.recv().await.unwrap(), None);
    assert!(!accepted.transport.is_open());
}

#[tokio::test]
async fn every_part_of_the_invite_and_the_device_must_match() {
    let clock = clock();
    let old_phone = connector(&clock, 2, vec![lo()]);
    for part in ["key", "public key", "addresses", "device", "account"] {
        let (listening, invite) = listening_on_loopback(&clock).await;
        let mut wrong = invite.clone();
        let mut peer = device("NEW");
        match part {
            "key" => wrong.key = LocalKey::from_bytes([9; 32]),
            "public key" => wrong.public_key = LocalPublicKey::from_bytes([9; 32]),
            "addresses" => wrong.addresses.push("127.0.0.1:9".parse().unwrap()),
            "device" => peer = device("OTHER"),
            "account" => peer.user_id = UserId::new("@mallory:hs1.usir.test"),
            _ => unreachable!(),
        }
        let (dialed, accepted) = tokio::join!(old_phone.dial(peer, &wrong), listening.accepted());
        assert_eq!(error_of(dialed).code, codes::CONNECT_FAILED, "{part}");
        assert_eq!(error_of(accepted).code, codes::CONNECT_FAILED, "{part}");
        // The failed handshake spent the invite.
        let err = error_of(old_phone.dial(device("NEW"), &invite).await);
        assert_eq!(err.code, codes::CONNECT_FAILED, "{part}");
    }
}

#[tokio::test]
async fn a_phone_on_another_network_tries_nothing() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    let elsewhere = connector(&clock, 2, vec![address("192.168.7.2", 24)]);
    let err = error_of(elsewhere.dial(device("NEW"), &invite).await);
    assert_eq!(err.code, codes::UNREACHABLE);
    assert_eq!(err.kind, ErrorKind::Network);
    // Nothing reached the listening phone: the invite still works.
    let old_phone = connector(&clock, 3, vec![lo()]);
    let (dialed, accepted) = tokio::join!(old_phone.dial(device("NEW"), &invite), listening.accepted());
    assert_eq!(dialed.unwrap().handshake_hash, accepted.unwrap().handshake_hash);
}

#[tokio::test]
async fn a_phone_on_no_local_network_cannot_listen() {
    let clock = clock();
    let point_to_point = InterfaceAddress {
        point_to_point: true,
        ..address("10.64.0.1", 32)
    };
    for interfaces in [vec![], vec![point_to_point], vec![address("fe80::1", 64)]] {
        let err = error_of(connector(&clock, 1, interfaces).listen(device("NEW")).await);
        assert_eq!(err.code, codes::UNREACHABLE);
    }
    // Outside tests, loopback is no local network.
    let mut production = connector(&clock, 1, vec![lo()]);
    production.loopback = false;
    let err = error_of(production.listen(device("NEW")).await);
    assert_eq!(err.code, codes::UNREACHABLE);
    // Nor is a phone whose interfaces cannot be read.
    production.interfaces = Arc::new(|| Err(io::Error::from(io::ErrorKind::PermissionDenied)));
    let err = error_of(production.listen(device("NEW")).await);
    assert_eq!(err.code, codes::UNREACHABLE);
}

#[tokio::test]
async fn malformed_invites_are_refused() {
    let clock = clock();
    let (_listening, invite) = listening_on_loopback(&clock).await;
    let old_phone = connector(&clock, 2, vec![lo()]);

    let mut newer = invite.clone();
    newer.version = LOCAL_PROTOCOL_VERSION + 1;
    let err = error_of(old_phone.dial(device("NEW"), &newer).await);
    assert_eq!(err.kind, ErrorKind::Unsupported);

    let mut empty = invite.clone();
    empty.addresses.clear();
    let mut crowded = invite.clone();
    crowded.addresses = vec![invite.addresses[0]; MAX_LOCAL_ADDRESSES + 1];
    let mut zoned = invite.clone();
    zoned.addresses = vec![SocketAddr::V6(std::net::SocketAddrV6::new(
        "fd00::1".parse().unwrap(),
        40_001,
        0,
        3,
    ))];
    let mut port_zero = invite.clone();
    port_zero.addresses = vec!["127.0.0.1:0".parse().unwrap()];
    let mut multicast = invite.clone();
    multicast.addresses = vec!["224.0.0.251:40001".parse().unwrap()];
    for (what, odd) in [
        ("empty", empty),
        ("crowded", crowded),
        ("zoned", zoned),
        ("port 0", port_zero),
        ("multicast", multicast),
    ] {
        let err = error_of(old_phone.dial(device("NEW"), &odd).await);
        assert_eq!(err.kind, ErrorKind::InvalidInput, "{what}");
    }

    // Outside tests a loopback address is refused like the rest.
    let mut production = connector(&clock, 3, vec![lo()]);
    production.loopback = false;
    let err = error_of(production.dial(device("NEW"), &invite).await);
    assert_eq!(err.kind, ErrorKind::InvalidInput);
}

#[tokio::test]
async fn connections_without_a_whole_message_do_not_count() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    let target = invite.addresses[0];
    // Closed at once, after one byte, and halfway through a message.
    for sent in [&[][..], &[0][..], &[0, 48, 1, 2, 3][..]] {
        let mut stream = TcpStream::connect(target).await.unwrap();
        stream.write_all(sent).await.unwrap();
        drop(stream);
    }
    let old_phone = connector(&clock, 2, vec![lo()]);
    let (dialed, accepted) = tokio::join!(old_phone.dial(device("NEW"), &invite), listening.accepted());
    assert_eq!(dialed.unwrap().handshake_hash, accepted.unwrap().handshake_hash);
}

#[tokio::test]
async fn a_whole_message_that_fails_spends_the_invite() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    let mut stream = TcpStream::connect(invite.addresses[0]).await.unwrap();
    stream.write_all(&[0, 3, 1, 2, 3]).await.unwrap();
    let err = error_of(listening.accepted().await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    assert!(closed_by_the_other_side(&mut stream).await);
    let old_phone = connector(&clock, 2, vec![lo()]);
    let err = error_of(old_phone.dial(device("NEW"), &invite).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
}

#[tokio::test]
async fn a_silent_connection_does_not_hold_up_the_real_one() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    let _silent = TcpStream::connect(invite.addresses[0]).await.unwrap();
    let old_phone = connector(&clock, 2, vec![lo()]);
    let (dialed, accepted) = tokio::join!(old_phone.dial(device("NEW"), &invite), listening.accepted());
    assert_eq!(dialed.unwrap().handshake_hash, accepted.unwrap().handshake_hash);
}

#[tokio::test]
async fn silent_connections_are_closed_after_the_time_limit_and_there_are_few_at_once() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    let target = invite.addresses[0];
    let mut silent = Vec::new();
    for _ in 0..MAX_PENDING {
        silent.push(TcpStream::connect(target).await.unwrap());
    }
    // Each runs a handshake, with its time limit.
    until(|| clock.pending_sleeps() == MAX_PENDING).await;
    let mut one_too_many = TcpStream::connect(target).await.unwrap();
    assert!(closed_by_the_other_side(&mut one_too_many).await);

    clock.advance(LanTimeouts::default().handshake);
    for stream in &mut silent {
        assert!(closed_by_the_other_side(stream).await);
    }
    // They did not count.
    let old_phone = connector(&clock, 2, vec![lo()]);
    let (dialed, accepted) = tokio::join!(old_phone.dial(device("NEW"), &invite), listening.accepted());
    assert_eq!(dialed.unwrap().handshake_hash, accepted.unwrap().handshake_hash);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn connections_from_outside_the_local_networks_are_turned_away() {
    let clock = clock();
    // The listening phone's network is 127.0.0.1/32; 127.0.0.2 is outside.
    let listening = connector(&clock, 1, vec![address("127.0.0.1", 32)])
        .listen(device("NEW"))
        .await
        .unwrap();
    let invite = listening.invite();
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.2:0".parse().unwrap()).unwrap();
    let mut outsider = socket.connect(invite.addresses[0]).await.unwrap();
    // A whole message that would spend the invite, if it counted. The
    // write may fail once the listening side has closed the connection.
    let _ = outsider.write_all(&[0, 3, 1, 2, 3]).await;
    assert!(closed_by_the_other_side(&mut outsider).await);
    // It did not spend the invite.
    let old_phone = connector(&clock, 2, vec![address("127.0.0.1", 32)]);
    let (dialed, accepted) = tokio::join!(old_phone.dial(device("NEW"), &invite), listening.accepted());
    assert_eq!(dialed.unwrap().handshake_hash, accepted.unwrap().handshake_hash);
}

#[tokio::test]
async fn dial_keeps_trying_while_the_system_holds_connections_back() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    let mut old_phone = connector(&clock, 2, vec![lo()]);
    // Like iOS while it asks the user for local network access.
    let attempts = holding_back(&mut old_phone, 2, io::ErrorKind::PermissionDenied);
    let started = clock.now();
    let drive = async {
        while attempts.load(Ordering::SeqCst) < 3 {
            until(|| clock.pending_sleeps() > 0 || attempts.load(Ordering::SeqCst) >= 3).await;
            if attempts.load(Ordering::SeqCst) < 3 {
                clock.advance_to_next();
            }
        }
    };
    let (dialed, accepted, ()) = tokio::join!(old_phone.dial(device("NEW"), &invite), listening.accepted(), drive);
    assert_eq!(dialed.unwrap().handshake_hash, accepted.unwrap().handshake_hash);
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
    // Pauses of half a second and a second.
    assert_eq!(clock.now(), started + Duration::from_millis(1_500));
}

#[tokio::test]
async fn dial_gives_up_after_its_time_limit() {
    let clock = clock();
    let (_listening, invite) = listening_on_loopback(&clock).await;
    let mut old_phone = connector(&clock, 2, vec![lo()]);
    let attempts = holding_back(&mut old_phone, usize::MAX, io::ErrorKind::TimedOut);
    // The user sets the clock back as soon as the first round begins.
    let shown = PhoneClock::new(clock.clone());
    old_phone.clock = Arc::new(shown.clone());
    let connect = old_phone.connect.clone();
    old_phone.connect = Arc::new(move |address| {
        shown.set_ahead(-60);
        connect(address)
    });
    let started = clock.now();
    let result = driving(&clock, old_phone.dial(device("NEW"), &invite)).await;
    assert_eq!(error_of(result).code, codes::CONNECT_FAILED);
    // Rounds at 0, 0.5, 1.5, 3.5, 7.5, 11.5, 15.5 and 19.5 seconds; the
    // next pause would end after 20.
    assert_eq!(attempts.load(Ordering::SeqCst), 8);
    assert_eq!(clock.now(), started + Duration::from_millis(19_500));
}

#[tokio::test]
async fn a_refused_connection_is_final() {
    let clock = clock();
    let (_listening, invite) = listening_on_loopback(&clock).await;
    let mut old_phone = connector(&clock, 2, vec![lo()]);
    let attempts = holding_back(&mut old_phone, usize::MAX, io::ErrorKind::ConnectionRefused);
    let err = error_of(old_phone.dial(device("NEW"), &invite).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
    assert_eq!(clock.pending_sleeps(), 0);
}

#[tokio::test]
async fn cancelling_stops_listening() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    listening.cancel().await;
    let err = error_of(listening.accepted().await);
    assert_eq!(err.kind, ErrorKind::Cancelled);
    assert_eq!(err.code, client_codes::CANCELLED);
    let old_phone = connector(&clock, 2, vec![lo()]);
    let err = error_of(driving(&clock, old_phone.dial(device("NEW"), &invite)).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
}

#[tokio::test]
async fn cancelling_after_the_handshake_keeps_the_channel() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    let old_phone = connector(&clock, 2, vec![lo()]);
    let (dialed, accepted) = tokio::join!(old_phone.dial(device("NEW"), &invite), listening.accepted());
    let (dialed, accepted) = (dialed.unwrap(), accepted.unwrap());
    listening.cancel().await;
    drop(listening);
    assert!(accepted.transport.is_open());
    dialed.transport.send(b"still here".to_vec()).await.unwrap();
    assert_eq!(accepted.transport.recv().await.unwrap().unwrap(), b"still here");
}

#[tokio::test]
async fn dropping_the_listening_handle_stops_listening() {
    let clock = clock();
    let (listening, invite) = listening_on_loopback(&clock).await;
    drop(listening);
    let old_phone = connector(&clock, 2, vec![lo()]);
    let err = error_of(driving(&clock, old_phone.dial(device("NEW"), &invite)).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
}

#[test]
fn netmasks_become_prefixes() {
    let ip = |text: &str| text.parse::<IpAddr>().unwrap();
    assert_eq!(prefix_len(ip("192.168.1.23"), ip("255.255.255.0")), Some(24));
    assert_eq!(prefix_len(ip("10.1.2.3"), ip("255.255.255.255")), Some(32));
    assert_eq!(prefix_len(ip("10.1.2.3"), ip("0.0.0.0")), Some(0));
    assert_eq!(prefix_len(ip("fd00::1"), ip("ffff:ffff:ffff:ffff::")), Some(64));
    assert_eq!(
        prefix_len(ip("fd00::1"), ip("ffff:ffff:ffff:ffff:ffff:ffff:ffff:ffff")),
        Some(128)
    );
    // Not a prefix, or of the other family.
    assert_eq!(prefix_len(ip("10.1.2.3"), ip("255.0.255.0")), None);
    assert_eq!(prefix_len(ip("10.1.2.3"), ip("ffff::")), None);
}

#[test]
fn the_invite_has_one_address_per_subnet_best_first() {
    let point_to_point = InterfaceAddress {
        point_to_point: true,
        ..address("10.200.0.1", 32)
    };
    let interfaces = [
        address("100.64.1.2", 10),
        address("2001:db8:1::5", 64),
        address("2001:db8:1::6", 64),
        address("fd12:3456::5", 64),
        address("169.254.3.4", 16),
        lo(),
        address("::1", 128),
        address("fe80::1", 64),
        point_to_point,
        address("192.168.1.23", 24),
        address("192.168.1.24", 24),
        address("10.0.0.5", 8),
    ];
    let chosen: Vec<String> = invite_addresses(&interfaces, false)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        chosen,
        [
            "192.168.1.23",
            "10.0.0.5",
            "fd12:3456::5",
            "2001:db8:1::5",
            "100.64.1.2",
            "169.254.3.4"
        ]
    );
    // Loopback only in tests.
    assert!(invite_addresses(&[lo()], true).contains(&IpAddr::V4(Ipv4Addr::LOCALHOST)));
}

#[test]
fn only_hosts_on_a_subnet_of_this_phone_are_dialed() {
    let ip = |text: &str| text.parse::<IpAddr>().unwrap();
    let wifi = [address("192.168.1.5", 24), address("2001:db8:1::5", 64)];
    for host in ["192.168.1.23", "192.168.1.1", "192.168.1.254", "2001:db8:1::23"] {
        assert!(on_local_subnet(ip(host), &wifi, false), "{host}");
    }
    for other in [
        "192.168.2.23",
        "10.0.0.23",
        "2001:db8:2::23",
        // The network and broadcast addresses, and the subnet's anycast.
        "192.168.1.0",
        "192.168.1.255",
        "2001:db8:1::",
    ] {
        assert!(!on_local_subnet(ip(other), &wifi, false), "{other}");
    }
    // A /31 has two hosts and no broadcast address.
    let pair = [address("10.0.0.0", 31)];
    assert!(on_local_subnet(ip("10.0.0.1"), &pair, false));
    assert!(on_local_subnet(ip("10.0.0.0"), &pair, false));
    // Point-to-point links and, outside tests, loopback are no local network.
    let point_to_point = [InterfaceAddress {
        point_to_point: true,
        ..address("10.64.0.1", 24)
    }];
    assert!(!on_local_subnet(ip("10.64.0.2"), &point_to_point, false));
    assert!(!on_local_subnet(ip("127.0.0.1"), &[lo()], false));
    assert!(on_local_subnet(ip("127.0.0.1"), &[lo()], true));
}

/// Two ends of a [`Framed`] connection over loopback, and a raw stream for
/// writing bytes by hand to the first.
async fn framed_pair() -> (Framed, Framed) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap();
    let (dialed, accepted) = tokio::join!(TcpStream::connect(target), listener.accept());
    (Framed::new(dialed.unwrap()), Framed::new(accepted.unwrap().0))
}

async fn framed_and_raw() -> (Framed, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = listener.local_addr().unwrap();
    let (dialed, accepted) = tokio::join!(TcpStream::connect(target), listener.accept());
    (Framed::new(accepted.unwrap().0), dialed.unwrap())
}

#[tokio::test]
async fn messages_have_their_length_in_front() {
    let (framed, mut raw) = framed_and_raw().await;
    framed.send(vec![1, 2, 3]).await.unwrap();
    let mut wire = [0u8; 5];
    raw.read_exact(&mut wire).await.unwrap();
    assert_eq!(wire, [0, 3, 1, 2, 3]);

    // Two messages in one write, then one in single bytes.
    raw.write_all(&[0, 2, 9, 8, 0, 1, 7]).await.unwrap();
    assert_eq!(framed.recv().await.unwrap().unwrap(), [9, 8]);
    assert_eq!(framed.recv().await.unwrap().unwrap(), [7]);
    for byte in [0, 3, 4, 5, 6] {
        raw.write_all(&[byte]).await.unwrap();
        raw.flush().await.unwrap();
    }
    assert_eq!(framed.recv().await.unwrap().unwrap(), [4, 5, 6]);
}

#[tokio::test]
async fn messages_of_every_allowed_length_go_through() {
    let (a, b) = framed_pair().await;
    assert_eq!(a.max_frame_len(), 65_535);
    for len in [1, 48, 1_000, 65_535] {
        a.send(vec![0xA5; len]).await.unwrap();
        assert_eq!(b.recv().await.unwrap().unwrap().len(), len);
    }
    for len in [0, 65_536] {
        let err = error_of(a.send(vec![0; len]).await);
        assert_eq!(err.kind, ErrorKind::InvalidInput, "{len}");
    }
    assert!(a.is_open());
}

#[tokio::test]
async fn a_length_of_zero_closes_the_connection() {
    let (framed, mut raw) = framed_and_raw().await;
    raw.write_all(&[0, 0]).await.unwrap();
    assert_eq!(framed.recv().await.unwrap(), None);
    assert!(!framed.is_open());
    assert_eq!(error_of(framed.send(vec![1]).await).code, client_codes::CLOSED);
}

#[tokio::test]
async fn a_dropped_recv_loses_no_bytes() {
    let (framed, mut raw) = framed_and_raw().await;
    raw.write_all(&[0, 5, 1, 2]).await.unwrap();
    // Poll a few times so that the first bytes are read, dropping each recv.
    for _ in 0..1_000 {
        assert!(framed.recv().now_or_never().is_none());
        tokio::task::yield_now().await;
    }
    raw.write_all(&[3, 4, 5]).await.unwrap();
    assert_eq!(framed.recv().await.unwrap().unwrap(), [1, 2, 3, 4, 5]);
}

#[tokio::test]
async fn closing_ends_both_sides_and_wakes_waiting_receivers() {
    let (a, b) = framed_pair().await;
    let a = Arc::new(a);
    let waiting = tokio::spawn({
        let a = a.clone();
        async move { a.recv().await }
    });
    tokio::task::yield_now().await;
    a.close().await;
    assert_eq!(waiting.await.unwrap().unwrap(), None);
    assert!(!a.is_open());
    assert_eq!(error_of(a.send(vec![1]).await).code, client_codes::CLOSED);
    // The other side sees the end.
    assert_eq!(b.recv().await.unwrap(), None);
    assert!(!b.is_open());
}

#[tokio::test]
async fn the_end_of_the_stream_closes_the_connection() {
    let (framed, raw) = framed_and_raw().await;
    drop(raw);
    assert_eq!(framed.recv().await.unwrap(), None);
    assert!(!framed.is_open());
}

#[test]
fn invites_do_not_show_their_keys_or_addresses() {
    let invite = LocalInvite {
        version: LOCAL_PROTOCOL_VERSION,
        public_key: LocalPublicKey::from_bytes([0x5a; LocalPublicKey::LEN]),
        key: LocalKey::from_bytes([0xa5; LocalKey::LEN]),
        addresses: vec!["192.168.1.23:40001".parse().unwrap()],
    };
    assert_eq!(
        format!("{invite:?}"),
        format!(
            "LocalInvite {{ version: {LOCAL_PROTOCOL_VERSION}, public_key: LocalPublicKey(..), key: LocalKey(<hidden>), addresses: 1 }}"
        )
    );
}
