// SPDX-License-Identifier: AGPL-3.0-only

//! Fake face-to-face channels (WP5, for WP4's migration).
//!
//! [`FakeLocalNetwork`] is the local network both phones are on. A
//! listening phone gets an invite with documentation addresses
//! (192.0.2.0/24 and 2001:db8::/32), a random public key and a random
//! one-time key; a phone that dials with exactly that invite and names the
//! listening device gets the other end of a [`loopback_pair`], with a
//! random handshake hash that both ends share. Anything else fails the way
//! the handshake fails, and spends the invite like the real one. The real
//! connector is `usir_p2p::local::LanConnector`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use tokio::sync::Notify;
use usir_types::error::codes as common_codes;
use usir_types::matrix::DeviceTarget;
use usir_types::transport::{
    LOCAL_PROTOCOL_VERSION, LocalChannel, LocalConnector, LocalInvite, LocalKey, LocalListening, LocalPublicKey,
    MAX_LOCAL_ADDRESSES, codes, local_address_allowed,
};
use usir_types::{Clock, ConnectionKind, ErrorKind, Result, Rng, UsirError};

use super::{LoopbackLink, loopback_pair};

/// The local network of a test. Clones share it.
#[derive(Clone)]
pub struct FakeLocalNetwork {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
}

struct State {
    reachable: bool,
    same_subnet: bool,
    hosts: u16,
    listeners: Vec<Arc<Listener>>,
    links: Vec<LoopbackLink>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl FakeLocalNetwork {
    /// A network on `clock` (use `ManualClock`); keys and the losses of the
    /// loopback links draw from `rng` (use `SeededRng`).
    pub fn new(clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    reachable: true,
                    same_subnet: true,
                    hosts: 0,
                    listeners: Vec::new(),
                    links: Vec::new(),
                }),
                clock,
                rng,
            }),
        }
    }

    /// The connector of a phone on this network.
    pub fn connector(&self) -> FakeLocalConnector {
        FakeLocalConnector { network: self.clone() }
    }

    /// Whether dialing reaches the listeners; `false` is like a network
    /// that keeps its clients apart. `true` until set.
    pub fn set_reachable(&self, reachable: bool) {
        lock(&self.shared.state).reachable = reachable;
    }

    /// Whether the dialing phone is on the subnet of the invite's addresses;
    /// `false` is like a phone on mobile data or another Wi-Fi: `dial`
    /// fails with `USIR_P2P_UNREACHABLE` and tries nothing. `true` until
    /// set.
    pub fn set_same_subnet(&self, same_subnet: bool) {
        lock(&self.shared.state).same_subnet = same_subnet;
    }

    /// The links of the channels set up so far, oldest first: to break
    /// them, delay them or read their counters.
    pub fn links(&self) -> Vec<LoopbackLink> {
        lock(&self.shared.state).links.clone()
    }
}

/// The face-to-face connector of one phone of a [`FakeLocalNetwork`].
#[derive(Clone)]
pub struct FakeLocalConnector {
    network: FakeLocalNetwork,
}

fn connect_failed(why: &str) -> UsirError {
    UsirError::new(ErrorKind::Network, codes::CONNECT_FAILED, why.to_owned())
}

fn unreachable() -> UsirError {
    UsirError::new(
        ErrorKind::Network,
        codes::UNREACHABLE,
        "no address of the invite is on a local network of this phone",
    )
}

#[async_trait]
impl LocalConnector for FakeLocalConnector {
    async fn listen(&self, me: DeviceTarget) -> Result<Arc<dyn LocalListening>> {
        let shared = &self.network.shared;
        let mut state = lock(&shared.state);
        state.hosts += 1;
        let host = state.hosts;
        let [high, low] = host.to_be_bytes();
        let port = 40_000 + host;
        let mut public_key = [0u8; LocalPublicKey::LEN];
        shared.rng.fill_bytes(&mut public_key);
        let invite = LocalInvite {
            version: LOCAL_PROTOCOL_VERSION,
            public_key: LocalPublicKey::from_bytes(public_key),
            key: LocalKey::generate(&*shared.rng),
            addresses: vec![
                SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, low.max(1))), port),
                SocketAddr::new(
                    IpAddr::V6(Ipv6Addr::new(
                        0x2001,
                        0xdb8,
                        0,
                        0,
                        0,
                        0,
                        u16::from(high),
                        u16::from(low),
                    )),
                    port,
                ),
            ],
        };
        let listener = Arc::new(Listener {
            me,
            invite,
            outcome: Mutex::new(None),
            changed: Notify::new(),
        });
        state.listeners.push(listener.clone());
        Ok(listener)
    }

    async fn dial(&self, peer: DeviceTarget, invite: &LocalInvite) -> Result<LocalChannel> {
        if invite.version != LOCAL_PROTOCOL_VERSION {
            return Err(UsirError::unsupported(format!(
                "face-to-face protocol version {}",
                invite.version
            )));
        }
        if invite.addresses.is_empty() || invite.addresses.len() > MAX_LOCAL_ADDRESSES {
            return Err(UsirError::invalid_input(format!(
                "an invite has 1 to {MAX_LOCAL_ADDRESSES} addresses, not {}",
                invite.addresses.len()
            )));
        }
        if !invite.addresses.iter().all(local_address_allowed) {
            return Err(UsirError::invalid_input(
                "an address of the invite is not one the format allows",
            ));
        }
        let shared = &self.network.shared;
        let mut state = lock(&shared.state);
        if !state.same_subnet {
            return Err(unreachable());
        }
        if !state.reachable {
            return Err(connect_failed("no address answered"));
        }
        let Some(listener) = state
            .listeners
            .iter()
            .find(|l| l.is_listening() && l.invite.addresses.iter().any(|a| invite.addresses.contains(a)))
            .cloned()
        else {
            return Err(connect_failed("no address answered"));
        };
        // The handshake binds every part of the invite and the device.
        if listener.invite != *invite || listener.me != peer {
            listener.settle(Err(connect_failed("the handshake failed")));
            return Err(connect_failed("the handshake failed"));
        }
        let (dialing, listening, link) = loopback_pair(shared.clock.clone(), shared.rng.clone());
        link.set_connection_kind(ConnectionKind::Direct);
        state.links.push(link);
        let mut handshake_hash = [0u8; 32];
        shared.rng.fill_bytes(&mut handshake_hash);
        listener.settle(Ok(LocalChannel {
            transport: Arc::new(listening),
            handshake_hash,
        }));
        Ok(LocalChannel {
            transport: Arc::new(dialing),
            handshake_hash,
        })
    }
}

struct Listener {
    me: DeviceTarget,
    invite: LocalInvite,
    outcome: Mutex<Option<Result<LocalChannel>>>,
    changed: Notify,
}

impl Listener {
    fn is_listening(&self) -> bool {
        lock(&self.outcome).is_none()
    }

    fn settle(&self, outcome: Result<LocalChannel>) {
        {
            let mut current = lock(&self.outcome);
            if current.is_none() {
                *current = Some(outcome);
            }
        }
        self.changed.notify_waiters();
    }
}

#[async_trait]
impl LocalListening for Listener {
    fn invite(&self) -> LocalInvite {
        self.invite.clone()
    }

    async fn accepted(&self) -> Result<LocalChannel> {
        loop {
            let mut changed = pin!(self.changed.notified());
            changed.as_mut().enable();
            if let Some(outcome) = lock(&self.outcome).as_ref() {
                return outcome.clone();
            }
            changed.await;
        }
    }

    async fn cancel(&self) {
        self.settle(Err(UsirError::new(
            ErrorKind::Cancelled,
            common_codes::CANCELLED,
            "stopped listening",
        )));
    }
}

#[cfg(test)]
mod tests;
