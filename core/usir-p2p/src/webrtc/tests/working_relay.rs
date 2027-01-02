// SPDX-License-Identifier: AGPL-3.0-only

//! A TURN server on the loopback interface that relays, unlike the others of
//! these tests: the one of rtc-turn, which leaves the sockets to its host.

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;

use rtc_shared::{TransportContext, TransportProtocol};
use rtc_turn::crypto::default_provider;
use rtc_turn::server::{AllocationId, Authenticator, Event, Server, ServerConfig};
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

use crate::webrtc::IceServer;

const USER: &str = "phone";
const REALM: &str = "relay";
const PASSWORD: &str = "not-a-real-password";
/// The MD5 sum of "phone:relay:not-a-real-password", as TURN wants it.
const KEY: [u8; 16] = [
    0x69, 0x97, 0xa9, 0x9e, 0x62, 0x2a, 0x7c, 0x5f, 0xdb, 0xea, 0x3a, 0x66, 0x72, 0xff, 0x08, 0x33,
];

struct OneUser;

impl Authenticator for OneUser {
    fn credential_key(&self, username: &str, realm: &str) -> Option<Vec<u8>> {
        (username == USER && realm == REALM).then(|| KEY.to_vec())
    }

    /// Also the addresses of this machine, which a real one refuses: those of
    /// its own allocations are among them here.
    fn allow_peer(&self, _: &str, _: SocketAddr) -> bool {
        true
    }
}

/// From whom a relay takes something for the phone that it works for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Takes {
    All,
    /// What comes straight from a phone would tell the other one its address,
    /// and there is nothing between them here. A real server refuses the
    /// private addresses of phones.
    FromRelays,
}

/// What came to the address of an allocation, and from where.
type FromPeer = (AllocationId, SocketAddr, Vec<u8>);

/// Starts one; it runs as long as the runtime of the test.
pub async fn start(takes: Takes) -> IceServer {
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = socket.local_addr().unwrap();
    tokio::spawn(serve(socket, address, takes));
    IceServer {
        urls: vec![format!("turn:{address}?transport=udp")],
        username: USER.to_owned(),
        credential: PASSWORD.to_owned(),
    }
}

#[expect(clippy::disallowed_methods, reason = "the server wants the time of the system")]
fn now() -> Instant {
    Instant::now()
}

async fn serve(socket: UdpSocket, local_addr: SocketAddr, takes: Takes) {
    let config = ServerConfig {
        realm: REALM.to_owned(),
        ..ServerConfig::default()
    };
    let provider = default_provider().unwrap();
    let mut server = Server::new(config, Arc::new(OneUser), provider, now()).unwrap();
    let mut relays: HashMap<AllocationId, Arc<UdpSocket>> = HashMap::new();
    let (from_peers, mut arrivals) = mpsc::unbounded_channel::<FromPeer>();
    let mut packet = vec![0; 1 << 16];
    loop {
        tokio::select! {
            received = socket.recv_from(&mut packet) => {
                let Ok((len, peer_addr)) = received else { continue };
                let transport = TransportContext {
                    local_addr,
                    peer_addr,
                    transport_protocol: TransportProtocol::UDP,
                    ecn: None,
                };
                let _ = server.handle_datagram(now(), transport, &packet[..len]);
            }
            Some((allocation, peer, data)) = arrivals.recv() => {
                let is_relay = |relay: &Arc<UdpSocket>| relay.local_addr().is_ok_and(|own| own == peer);
                if takes == Takes::All || relays.values().any(is_relay) {
                    let _ = server.handle_peer_data(now(), allocation, peer, &data);
                }
            }
        }
        while let Some(event) = server.poll_event() {
            match event {
                Event::AllocateRelay { allocation_id, .. } => {
                    let relay = Arc::new(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap());
                    let address = relay.local_addr().unwrap();
                    server.complete_allocate(now(), allocation_id, Ok(address)).unwrap();
                    tokio::spawn(receive(allocation_id, relay.clone(), from_peers.clone()));
                    relays.insert(allocation_id, relay);
                }
                Event::ReleaseRelay { allocation_id } => drop(relays.remove(&allocation_id)),
                Event::SendToClient { transport, data } => {
                    let _ = socket.send_to(&data, transport.peer_addr).await;
                }
                Event::SendToPeer {
                    allocation_id,
                    peer,
                    data,
                } => {
                    if let Some(relay) = relays.get(&allocation_id) {
                        let _ = relay.send_to(&data, peer).await;
                    }
                }
                _ => {}
            }
        }
    }
}

/// Hands on what comes to the address of an allocation.
async fn receive(allocation: AllocationId, relay: Arc<UdpSocket>, arrivals: mpsc::UnboundedSender<FromPeer>) {
    let mut packet = vec![0; 1 << 16];
    loop {
        if let Ok((len, peer)) = relay.recv_from(&mut packet).await
            && arrivals.send((allocation, peer, packet[..len].to_vec())).is_err()
        {
            return;
        }
    }
}
