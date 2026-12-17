// SPDX-License-Identifier: AGPL-3.0-only

use futures::FutureExt;
use usir_types::{DeviceId, UserId};

use super::*;
use crate::clock::ManualClock;
use crate::platform::SeededRng;

fn device(name: &str) -> DeviceTarget {
    DeviceTarget {
        user_id: UserId::new("@alice:hs1.usir.test"),
        device_id: DeviceId::new(name),
    }
}

fn network() -> FakeLocalNetwork {
    FakeLocalNetwork::new(Arc::new(ManualClock::default()), Arc::new(SeededRng::new(8)))
}

fn error_of<T>(result: Result<T>) -> UsirError {
    match result {
        Ok(_) => panic!("expected an error"),
        Err(err) => err,
    }
}

#[tokio::test]
async fn the_scanning_phone_connects_to_the_listening_one() {
    let network = network();
    let new_phone = network.connector();
    let old_phone = network.connector();
    let listening = new_phone.listen(device("NEW")).await.unwrap();
    let invite = listening.invite();
    assert_eq!(invite.version, LOCAL_PROTOCOL_VERSION);
    assert_eq!(invite.addresses.len(), 2);
    assert!(invite.addresses.iter().any(SocketAddr::is_ipv4));
    assert!(invite.addresses.iter().any(SocketAddr::is_ipv6));
    // Neither the keys nor the addresses show up in logs.
    let shown = format!("{invite:?}");
    assert!(!shown.contains("192.0.2") && !shown.contains("2001:db8"), "{shown}");
    assert!(
        shown.contains("<hidden>") && shown.contains("LocalPublicKey(..)"),
        "{shown}"
    );
    // Each invite has its own keys.
    let other = new_phone.listen(device("NEW")).await.unwrap().invite();
    assert_ne!(other.public_key, invite.public_key);
    assert_ne!(other.key, invite.key);

    let mut accepted = listening.accepted();
    assert!((&mut accepted).now_or_never().is_none());
    let dialed = old_phone.dial(device("NEW"), &invite).await.unwrap();
    let channel = accepted.await.unwrap();
    assert_eq!(dialed.handshake_hash, channel.handshake_hash);
    assert_eq!(dialed.transport.connection_kind(), ConnectionKind::Direct);
    dialed.transport.send(b"backup".to_vec()).await.unwrap();
    assert_eq!(channel.transport.recv().await.unwrap().unwrap(), b"backup");
    // Awaiting again gives the same channel.
    assert_eq!(
        listening.accepted().await.unwrap().handshake_hash,
        dialed.handshake_hash
    );

    network.links()[0].disconnect();
    assert!(!channel.transport.is_open());
}

#[tokio::test]
async fn every_part_of_the_invite_must_match() {
    let network = network();
    let connector = network.connector();
    let changes: [fn(&mut LocalInvite); 3] = [
        |invite| invite.key = LocalKey::from_bytes([7; LocalKey::LEN]),
        |invite| invite.public_key = LocalPublicKey::from_bytes([7; LocalPublicKey::LEN]),
        |invite| invite.addresses.reverse(),
    ];
    for change in changes {
        let listening = connector.listen(device("NEW")).await.unwrap();
        let mut invite = listening.invite();
        change(&mut invite);
        let err = error_of(connector.dial(device("NEW"), &invite).await);
        assert_eq!(
            (err.kind, err.code.as_str()),
            (ErrorKind::Network, codes::CONNECT_FAILED)
        );
        assert_eq!(error_of(listening.accepted().await).code, codes::CONNECT_FAILED);
    }
    assert!(network.links().is_empty());
}

#[tokio::test]
async fn one_handshake_per_invite() {
    let network = network();
    let connector = network.connector();

    // A wrong device: the handshake fails and the invite is spent.
    let listening = connector.listen(device("NEW")).await.unwrap();
    let invite = listening.invite();
    let err = error_of(connector.dial(device("OTHER"), &invite).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    let err = error_of(listening.accepted().await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    let err = error_of(connector.dial(device("NEW"), &invite).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);

    // A good one: listening stops with the first channel.
    let listening = connector.listen(device("NEW")).await.unwrap();
    let invite = listening.invite();
    let first = connector.dial(device("NEW"), &invite).await.unwrap();
    let err = error_of(connector.dial(device("NEW"), &invite).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    assert_eq!(listening.accepted().await.unwrap().handshake_hash, first.handshake_hash);
    assert_eq!(network.links().len(), 1);
}

#[tokio::test]
async fn cancelling_stops_listening() {
    let network = network();
    let connector = network.connector();
    let listening = connector.listen(device("NEW")).await.unwrap();
    listening.cancel().await;
    let err = error_of(listening.accepted().await);
    assert_eq!(
        (err.kind, err.code.as_str()),
        (ErrorKind::Cancelled, common_codes::CANCELLED)
    );
    let err = error_of(connector.dial(device("NEW"), &listening.invite()).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
}

#[tokio::test]
async fn an_unreachable_network_fails() {
    let network = network();
    let connector = network.connector();
    let listening = connector.listen(device("NEW")).await.unwrap();
    network.set_reachable(false);
    let err = error_of(connector.dial(device("NEW"), &listening.invite()).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    network.set_reachable(true);
    connector.dial(device("NEW"), &listening.invite()).await.unwrap();
}

#[tokio::test]
async fn a_phone_on_another_network_is_told_so_and_spends_nothing() {
    let network = network();
    let connector = network.connector();
    let listening = connector.listen(device("NEW")).await.unwrap();
    network.set_same_subnet(false);
    let err = error_of(connector.dial(device("NEW"), &listening.invite()).await);
    assert_eq!(err.code, codes::UNREACHABLE);
    assert_eq!(err.kind, ErrorKind::Network);
    network.set_same_subnet(true);
    connector.dial(device("NEW"), &listening.invite()).await.unwrap();
}

#[tokio::test]
async fn malformed_invites_are_refused() {
    let network = network();
    let connector = network.connector();
    let invite = connector.listen(device("NEW")).await.unwrap().invite();

    let mut empty = invite.clone();
    empty.addresses.clear();
    let err = error_of(connector.dial(device("NEW"), &empty).await);
    assert_eq!(err.kind, ErrorKind::InvalidInput);

    let mut crowded = invite.clone();
    crowded.addresses = vec![invite.addresses[0]; MAX_LOCAL_ADDRESSES + 1];
    let err = error_of(connector.dial(device("NEW"), &crowded).await);
    assert_eq!(err.kind, ErrorKind::InvalidInput);

    let mut zoned = invite.clone();
    zoned.addresses = vec![SocketAddr::V6(std::net::SocketAddrV6::new(
        "fe80::1".parse().unwrap(),
        40_001,
        0,
        3,
    ))];
    let err = error_of(connector.dial(device("NEW"), &zoned).await);
    assert_eq!(err.kind, ErrorKind::InvalidInput);

    for refused in [
        "127.0.0.1:40001",
        "224.0.0.251:40001",
        "[::ffff:192.0.2.1]:40001",
        "192.0.2.1:0",
    ] {
        let mut odd = invite.clone();
        odd.addresses = vec![refused.parse().unwrap()];
        let err = error_of(connector.dial(device("NEW"), &odd).await);
        assert_eq!(err.kind, ErrorKind::InvalidInput, "{refused}");
    }

    let mut newer = invite;
    newer.version = LOCAL_PROTOCOL_VERSION + 1;
    let err = error_of(connector.dial(device("NEW"), &newer).await);
    assert_eq!(err.kind, ErrorKind::Unsupported);
}
