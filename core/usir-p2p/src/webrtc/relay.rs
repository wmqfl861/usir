// SPDX-License-Identifier: AGPL-3.0-only

//! The relay of the account's own server: the credentials for it, and which
//! of its addresses works from here.
//!
//! The server names up to ten addresses in the order to try them: over UDP,
//! over TCP, and over TCP on port 443 for networks that let out nothing but
//! the web (C3 `getRelayCredentials`). webrtc-rs asks every `turn:` address
//! it is given for an allocation, at once and until the channel closes,
//! whether the channel needs it or not, and an account and a server have only
//! so many of them. So [`OwnRelay`] first finds out which addresses answer,
//! with a STUN Binding request that takes no credentials and leaves nothing
//! behind on the relay, and hands out the first one that does and no other,
//! as an IP address: a name could turn into several.
//!
//! The same address also tells the phone its public address, without which
//! two phones behind routers do not find each other. The server names no
//! `stun:` address of its own.

use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use futures::future::OptionFuture;
use futures::stream::{BoxStream, FuturesUnordered};
use futures::{FutureExt, StreamExt};
use rtc_ice::url::{ProtoType, SchemeType, Url};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket, lookup_host};
use tokio::sync::Mutex;
use usir_types::clock::timeout;
use usir_types::connectivity::{Connectivity, NetworkState};
use usir_types::server_api::{RelayCredentials, ServerApi};
use usir_types::{Clock, ErrorKind, Result, Rng, UsirError};

use super::{ATTEMPT_LIFETIME, IceServer, IceServerSource};

#[cfg(test)]
mod tests;

/// The most names that are looked up, and the most addresses that are asked:
/// as many as the contract lets the server name. A name can have an address
/// of IPv4 and one of IPv6.
const MAX_ADDRESSES: usize = 10;

/// How long an address that answered counts without being asked again. Chats
/// that reach out together, as when the app opens, share one look; later
/// ones take another, since not every phone says when it changed from one
/// Wi-Fi to another. One look takes as long as the way to the server and
/// back, and nothing waits for it that would not wait for the peer.
const FOUND_COUNTS: Duration = Duration::from_secs(60);

/// How long every address has for itself before the next one is asked as
/// well. Most networks let UDP through, and then the relay gets one packet
/// and no connection.
const HEAD_START: Duration = Duration::from_millis(200);

/// How long the server has for the credentials, a name to be resolved, and
/// all the addresses together to answer.
const PATIENCE: Duration = Duration::from_secs(3);

/// When a request over UDP that got no answer goes out again; each further
/// time after twice as long.
const SEND_AGAIN: Duration = Duration::from_millis(250);

/// When a server that has no relay is asked again.
const NO_RELAY_COUNTS: Duration = Duration::from_secs(10 * 60);

/// Credentials that the relay may have stopped taking are not asked for anew
/// before they are this old: the server gives out only so many (C3).
const DOUBT_AFTER: Duration = Duration::from_secs(60);

/// The relay of the account's own server as an [`IceServerSource`]. Both a
/// peer's server and the server of a community would see this phone's
/// address, so there is no other source for the app.
pub struct OwnRelay {
    server: Arc<dyn ServerApi>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    state: Mutex<State>,
    /// How many looks are over. Whoever waited while somebody else looked
    /// takes the same result, also when it is an error.
    looks: AtomicU64,
    /// Something that was handed out did not work.
    doubt: AtomicBool,
}

struct State {
    /// Every change of the network, and the state at the start.
    network: BoxStream<'static, NetworkState>,
    credentials: Option<Credentials>,
    /// Why the server gives no credentials, and when to ask again. All times
    /// here are uptimes of this phone.
    refused: Option<(UsirError, Duration)>,
    /// The addresses that the server named last. They still tell the phone
    /// its public address when the account may not use the relay any more
    /// today.
    named: Vec<Named>,
    found: Option<(Address, Duration)>,
    /// UDP does not get through this network.
    tcp_only: bool,
    last: Result<Vec<IceServer>>,
}

#[derive(Clone)]
struct Credentials {
    username: String,
    password: String,
    asked: Duration,
    /// When they are too old for another attempt.
    until: Duration,
}

impl OwnRelay {
    /// The relay of `server`, the one of the logged-in account. `rng` marks
    /// the requests, so that nobody else can answer them.
    pub fn new(
        server: Arc<dyn ServerApi>,
        connectivity: &dyn Connectivity,
        clock: Arc<dyn Clock>,
        rng: Arc<dyn Rng>,
    ) -> Self {
        Self {
            server,
            clock,
            rng,
            state: Mutex::new(State {
                network: connectivity.subscribe(),
                credentials: None,
                refused: None,
                named: Vec::new(),
                found: None,
                tcp_only: false,
                last: Ok(Vec::new()),
            }),
            looks: AtomicU64::new(0),
            doubt: AtomicBool::new(false),
        }
    }

    async fn look(&self, state: &mut State) -> Result<Vec<IceServer>> {
        if state.network_changed() {
            state.found = None;
            state.tcp_only = false;
        }
        if self.doubt.swap(false, Ordering::SeqCst) {
            state.found = None;
            let old = |kept: &Credentials| self.clock.uptime() >= kept.asked.saturating_add(DOUBT_AFTER);
            if state.credentials.as_ref().is_some_and(old) {
                state.credentials = None;
            }
        }
        let credentials = self.credentials(state).await;
        let Some(address) = self.address(state).await else {
            return Err(credentials.err().unwrap_or_else(|| {
                UsirError::new(
                    ErrorKind::Network,
                    usir_types::transport::codes::CONNECT_FAILED,
                    "no address of the relay answers",
                )
            }));
        };
        let mut servers = Vec::new();
        if let Ok(credentials) = credentials {
            servers.push(IceServer {
                urls: vec![address.turn()],
                username: credentials.username,
                credential: credentials.password,
            });
        }
        servers.extend(address.stun().map(|stun| IceServer {
            urls: vec![stun],
            username: String::new(),
            credential: String::new(),
        }));
        Ok(servers)
    }

    /// Credentials that last for another attempt.
    async fn credentials(&self, state: &mut State) -> Result<Credentials> {
        let now = self.clock.uptime();
        if let Some(kept) = state.credentials.as_ref().filter(|kept| now < kept.until) {
            return Ok(kept.clone());
        }
        if let Some((error, _)) = state.refused.as_ref().filter(|(_, until)| now < *until) {
            return Err(error.clone());
        }
        (state.credentials, state.refused) = (None, None);
        let answer = timeout(&*self.clock, PATIENCE, self.server.relay_credentials()).await;
        match answer.unwrap_or_else(|elapsed| Err(elapsed.into())) {
            Ok(RelayCredentials {
                uris,
                username,
                password,
                valid_for,
                ..
            }) => {
                let named = uris
                    .iter()
                    .filter_map(|uri| Named::of(uri))
                    .take(MAX_ADDRESSES)
                    .collect();
                if state.named != named {
                    state.named = named;
                    state.found = None;
                }
                let credentials = Credentials {
                    username,
                    password,
                    asked: now,
                    until: now.saturating_add(valid_for.saturating_sub(ATTEMPT_LIFETIME)),
                };
                state.credentials = Some(credentials.clone());
                Ok(credentials)
            }
            Err(error) => {
                let gone = error.kind == ErrorKind::NotFound;
                if gone {
                    state.named.clear();
                    state.found = None;
                }
                let wait = error.retry_after_ms.map(Duration::from_millis);
                let wait = wait.or(gone.then_some(NO_RELAY_COUNTS));
                state.refused = wait.map(|wait| (error.clone(), now.saturating_add(wait)));
                Err(error)
            }
        }
    }

    /// An address of the relay that answers.
    async fn address(&self, state: &mut State) -> Option<Address> {
        let now = self.clock.uptime();
        if let Some((address, found)) = &state.found
            && now < found.saturating_add(FOUND_COUNTS)
        {
            return Some(*address);
        }
        let addresses = resolve(&*self.clock, &state.named).await;
        // Where UDP did not get through, nothing waits for it again. It
        // still wins where it does: it needs one round trip and TCP two.
        let head_start = if state.tcp_only { Duration::ZERO } else { HEAD_START };
        let found = first_to_answer(&*self.clock, &*self.rng, &addresses, head_start).await;
        state.tcp_only = found.is_some_and(|address| !address.udp);
        state.found = found.map(|address| (address, self.clock.uptime()));
        found
    }
}

impl State {
    fn network_changed(&mut self) -> bool {
        let mut changed = false;
        while let Some(Some(_)) = self.network.next().now_or_never() {
            changed = true;
        }
        changed
    }
}

#[async_trait]
impl IceServerSource for OwnRelay {
    async fn ice_servers(&self) -> Result<Vec<IceServer>> {
        let before = self.looks.load(Ordering::SeqCst);
        let mut state = self.state.lock().await;
        if self.looks.load(Ordering::SeqCst) == before {
            state.last = self.look(&mut state).await;
            self.looks.fetch_add(1, Ordering::SeqCst);
        }
        state.last.clone()
    }

    fn did_not_work(&self) {
        self.doubt.store(true, Ordering::SeqCst);
    }
}

/// An address of the relay as the server names it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Named {
    host: String,
    port: u16,
    /// Over UDP, not TCP.
    udp: bool,
}

impl Named {
    /// `None` for one that webrtc-rs cannot use: it does no TURN over TLS.
    fn of(uri: &str) -> Option<Self> {
        let Url {
            scheme,
            host,
            port,
            proto,
            ..
        } = Url::parse_url(uri).ok()?;
        let udp = match proto {
            ProtoType::Udp => true,
            ProtoType::Tcp => false,
            _ => return None,
        };
        (scheme == SchemeType::Turn).then_some(Self { host, port, udp })
    }
}

/// One way to the relay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Address {
    ip: SocketAddr,
    /// Over UDP, not TCP.
    udp: bool,
}

impl Address {
    fn turn(&self) -> String {
        let transport = if self.udp { "udp" } else { "tcp" };
        format!("turn:{}?transport={transport}", self.ip)
    }

    /// webrtc-rs asks for the public address over UDP only.
    fn stun(&self) -> Option<String> {
        self.udp.then(|| format!("stun:{}", self.ip))
    }

    /// Sends a Binding request; completes once the relay has answered it.
    async fn ask(&self, clock: &dyn Clock, request: &[u8; HEADER_LEN]) -> io::Result<()> {
        if self.udp {
            self.ask_over_udp(clock, request).await
        } else {
            let mut stream = TcpStream::connect(self.ip).await?;
            stream.write_all(request).await?;
            let mut answer = [0; HEADER_LEN];
            stream.read_exact(&mut answer).await?;
            if is_answer(&answer, request) {
                Ok(())
            } else {
                Err(io::ErrorKind::InvalidData.into())
            }
        }
    }

    async fn ask_over_udp(&self, clock: &dyn Clock, request: &[u8; HEADER_LEN]) -> io::Result<()> {
        let any: IpAddr = if self.ip.is_ipv4() {
            Ipv4Addr::UNSPECIFIED.into()
        } else {
            Ipv6Addr::UNSPECIFIED.into()
        };
        let socket = UdpSocket::bind((any, 0)).await?;
        socket.connect(self.ip).await?;
        let mut wait = SEND_AGAIN;
        loop {
            socket.send(request).await?;
            let answered = async {
                let mut answer = [0; 512];
                loop {
                    let len = socket.recv(&mut answer).await?;
                    if is_answer(&answer[..len], request) {
                        return Ok(());
                    }
                }
            };
            match timeout(clock, wait, answered).await {
                Ok(answered) => return answered,
                Err(_) => wait *= 2,
            }
        }
    }
}

/// The addresses behind the names.
async fn resolve(clock: &dyn Clock, named: &[Named]) -> Vec<Address> {
    let mut known: BTreeMap<&str, Vec<IpAddr>> = BTreeMap::new();
    for Named { host, .. } in named {
        if !known.contains_key(host.as_str()) {
            let found = match timeout(clock, PATIENCE, lookup_host((host.as_str(), 0))).await {
                Ok(Ok(found)) => found.map(|address| address.ip()).collect(),
                _ => Vec::new(),
            };
            known.insert(host, found);
        }
    }
    to_ask(named, &known)
}

/// The addresses to ask, in the order of the names, whose addresses are
/// `known`.
fn to_ask(named: &[Named], known: &BTreeMap<&str, Vec<IpAddr>>) -> Vec<Address> {
    let addresses = named.iter().flat_map(|Named { host, port, udp }| {
        one_of_each(&known[host.as_str()]).map(|ip| Address {
            ip: SocketAddr::new(ip, *port),
            udp: *udp,
        })
    });
    addresses.take(MAX_ADDRESSES).collect()
}

/// Of the addresses of one name one of IPv4 and one of IPv6. IPv4 comes
/// first: phones have several IPv6 addresses, and webrtc-rs takes an
/// allocation for each of them.
fn one_of_each(ips: &[IpAddr]) -> impl Iterator<Item = IpAddr> {
    let first = |v4| ips.iter().copied().find(move |ip| ip.is_ipv4() == v4);
    [first(true), first(false)].into_iter().flatten()
}

/// The first of `addresses` that answers. Each is asked `head_start` after
/// the one before it, or as soon as one of those asked has failed.
async fn first_to_answer(
    clock: &dyn Clock,
    rng: &dyn Rng,
    addresses: &[Address],
    head_start: Duration,
) -> Option<Address> {
    let mut waiting = addresses.iter();
    let mut asked = FuturesUnordered::new();
    let mut patience = clock.sleep(PATIENCE);
    let mut pause = None;
    loop {
        if pause.is_none()
            && let Some(address) = waiting.next()
        {
            let request = binding_request(rng);
            asked.push(async move { address.ask(clock, &request).await.map(|()| *address) });
            pause = Some(clock.sleep(head_start));
        }
        if asked.is_empty() {
            return None;
        }
        tokio::select! {
            biased;
            Some(answer) = asked.next() => match answer {
                Ok(address) => return Some(address),
                Err(_) => pause = None,
            },
            Some(()) = OptionFuture::from(pause.as_mut()), if waiting.len() > 0 => pause = None,
            () = &mut patience => return None,
        }
    }
}

/// The length of a STUN message without attributes (RFC 8489, section 5).
const HEADER_LEN: usize = 20;

/// A STUN Binding request. The last twelve bytes are random and tell its
/// answer from anything else.
fn binding_request(rng: &dyn Rng) -> [u8; HEADER_LEN] {
    let mut request = [0; HEADER_LEN];
    request[..8].copy_from_slice(&[0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xa4, 0x42]);
    rng.fill_bytes(&mut request[8..]);
    request
}

/// Whether `message` answers `request`. An error is an answer too: the relay
/// is there.
fn is_answer(message: &[u8], request: &[u8; HEADER_LEN]) -> bool {
    message.len() >= HEADER_LEN
        && matches!(message[..2], [0x01, 0x01] | [0x01, 0x11])
        && message[4..HEADER_LEN] == request[4..]
}
