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
    // Neither the key nor the addresses show up in logs.
    let shown = format!("{invite:?}");
    assert!(!shown.contains("192.0.2") && !shown.contains("2001:db8"), "{shown}");
    assert!(shown.contains("<hidden>"), "{shown}");

    let mut accepted = listening.accepted();
    assert!((&mut accepted).now_or_never().is_none());
    let dialed = old_phone.dial(device("OLD"), device("NEW"), &invite).await.unwrap();
    let (who, channel) = accepted.await.unwrap();
    assert_eq!(who, device("OLD"));
    assert_eq!(dialed.connection_kind(), ConnectionKind::Direct);
    dialed.send(b"backup".to_vec()).await.unwrap();
    assert_eq!(channel.recv().await.unwrap().unwrap(), b"backup");
    // Awaiting again gives the same device.
    assert_eq!(listening.accepted().await.unwrap().0, device("OLD"));

    network.links()[0].disconnect();
    assert!(!channel.is_open());
}

#[tokio::test]
async fn a_wrong_key_or_device_fails_and_listening_goes_on() {
    let network = network();
    let connector = network.connector();
    let listening = connector.listen(device("NEW")).await.unwrap();
    let invite = listening.invite();

    let mut wrong_key = invite.clone();
    wrong_key.key = LocalKey::from_bytes([7; LocalKey::LEN]);
    let err = error_of(connector.dial(device("OLD"), device("NEW"), &wrong_key).await);
    assert_eq!(
        (err.kind, err.code.as_str()),
        (ErrorKind::Network, codes::CONNECT_FAILED)
    );
    let err = error_of(connector.dial(device("OLD"), device("OTHER"), &invite).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    assert!(listening.accepted().now_or_never().is_none());

    connector.dial(device("OLD"), device("NEW"), &invite).await.unwrap();
    // Listening stopped with the first device.
    let err = error_of(connector.dial(device("THIRD"), device("NEW"), &invite).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    assert_eq!(listening.accepted().await.unwrap().0, device("OLD"));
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
    let err = error_of(connector.dial(device("OLD"), device("NEW"), &listening.invite()).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
}

#[tokio::test]
async fn an_unreachable_network_fails() {
    let network = network();
    let connector = network.connector();
    let listening = connector.listen(device("NEW")).await.unwrap();
    network.set_reachable(false);
    let err = error_of(connector.dial(device("OLD"), device("NEW"), &listening.invite()).await);
    assert_eq!(err.code, codes::CONNECT_FAILED);
    network.set_reachable(true);
    connector
        .dial(device("OLD"), device("NEW"), &listening.invite())
        .await
        .unwrap();
}

#[tokio::test]
async fn malformed_invites_are_refused() {
    let network = network();
    let connector = network.connector();
    let invite = connector.listen(device("NEW")).await.unwrap().invite();

    let mut empty = invite.clone();
    empty.addresses.clear();
    let err = error_of(connector.dial(device("OLD"), device("NEW"), &empty).await);
    assert_eq!(err.kind, ErrorKind::InvalidInput);

    let mut crowded = invite.clone();
    crowded.addresses = vec![invite.addresses[0]; MAX_LOCAL_ADDRESSES + 1];
    let err = error_of(connector.dial(device("OLD"), device("NEW"), &crowded).await);
    assert_eq!(err.kind, ErrorKind::InvalidInput);

    let mut newer = invite;
    newer.version = LOCAL_PROTOCOL_VERSION + 1;
    let err = error_of(connector.dial(device("OLD"), device("NEW"), &newer).await);
    assert_eq!(err.kind, ErrorKind::Unsupported);
}
