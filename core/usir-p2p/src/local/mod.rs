// SPDX-License-Identifier: AGPL-3.0-only

//! Face-to-face channels over TCP on the local network: the real
//! [`LocalConnector`] of C2, for WP4's migration.
//!
//! The phone that listens binds one TCP socket for each address it puts
//! into the invite, on a port the system picks, and only on local networks
//! (not mobile data or a VPN). The phone that dials connects only to the
//! invite's addresses on one of its own subnets. Each connection carries
//! the messages of the session layer with their length in front, starting
//! with the `Noise_NKpsk0` handshake that binds the whole invite
//! ([`crate::session`], `docs/protocol/wp5-session.md`).
//!
//! The apps must hold the platform's local network access: iOS asks the
//! user on the first connection the dialing phone makes and fails that
//! connection meanwhile (`NSLocalNetworkUsageDescription` in `Info.plist`);
//! Android 17 needs `ACCESS_LOCAL_NETWORK` on both phones once the app
//! targets API level 37, and otherwise lets connections time out. `dial`
//! keeps trying for [`LanTimeouts::dial`] for that reason.

mod framing;
mod interfaces;
#[cfg(test)]
mod tests;

use std::fmt;
use std::future::poll_fn;
use std::io;
use std::net::SocketAddr;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Poll;
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::future::BoxFuture;
use futures::stream::FuturesUnordered;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use tokio::task::AbortHandle;
use usir_types::clock::{Elapsed, timeout};
use usir_types::error::codes as common_codes;
use usir_types::matrix::DeviceTarget;
use usir_types::transport::{
    LOCAL_PROTOCOL_VERSION, LocalChannel, LocalConnector, LocalInvite, LocalKey, LocalListening, MAX_LOCAL_ADDRESSES,
    codes, local_address_allowed,
};
use usir_types::{Clock, ConnectionKind, ErrorKind, Result, Rng, Transport, UsirError};

use self::framing::Framed;
use self::interfaces::InterfaceAddress;
use crate::session::{Binding, Role, StaticKeypair, secure};

/// Time limits of a [`LanConnector`], all on its [`Clock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LanTimeouts {
    /// How long `dial` keeps trying while connections to the invite's
    /// addresses neither go through nor get refused. 20 seconds.
    pub dial: Duration,
    /// One TCP connection attempt. 3 seconds.
    pub connect: Duration,
    /// The handshake on one connection, on either side. 10 seconds.
    pub handshake: Duration,
}

impl Default for LanTimeouts {
    fn default() -> Self {
        Self {
            dial: Duration::from_secs(20),
            connect: Duration::from_secs(3),
            handshake: Duration::from_secs(10),
        }
    }
}

/// The first pause between two rounds of `dial`; each pause doubles, up to
/// [`MAX_PAUSE`].
const FIRST_PAUSE: Duration = Duration::from_millis(500);
const MAX_PAUSE: Duration = Duration::from_secs(4);

/// The most handshakes a listening phone runs at once; further connections
/// are closed. Someone on the network cannot hold up the real one with a
/// few silent connections, nor make the phone keep thousands.
const MAX_PENDING: usize = 8;

/// The pause after the system refused to accept a connection, for example
/// for too many open files.
const ACCEPT_PAUSE: Duration = Duration::from_millis(200);

type InterfaceList = Arc<dyn Fn() -> io::Result<Vec<InterfaceAddress>> + Send + Sync>;
type Connect = Arc<dyn Fn(SocketAddr) -> BoxFuture<'static, io::Result<TcpStream>> + Send + Sync>;

/// Face-to-face channels over TCP on the local network. Needs a Tokio
/// runtime with I/O: listening runs in a task of its own.
#[derive(Clone)]
pub struct LanConnector {
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    timeouts: LanTimeouts,
    interfaces: InterfaceList,
    connect: Connect,
    /// Loopback counts as a local network: only in this crate's tests.
    loopback: bool,
}

impl fmt::Debug for LanConnector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LanConnector")
            .field("timeouts", &self.timeouts)
            .finish_non_exhaustive()
    }
}

impl LanConnector {
    /// A connector on this phone's network interfaces. `rng` must be
    /// cryptographically secure: it makes the keys of the invites and of
    /// the handshakes.
    pub fn new(clock: Arc<dyn Clock>, rng: Arc<dyn Rng>, timeouts: LanTimeouts) -> Self {
        Self {
            clock,
            rng,
            timeouts,
            interfaces: Arc::new(interfaces::system),
            connect: Arc::new(|address| Box::pin(TcpStream::connect(address))),
            loopback: false,
        }
    }

    fn interfaces(&self) -> Result<Vec<InterfaceAddress>> {
        (self.interfaces)().map_err(|_| unreachable("cannot read the network interfaces"))
    }

    fn allowed(&self, address: &SocketAddr) -> bool {
        local_address_allowed(address) || (self.loopback && address.ip().is_loopback() && address.port() != 0)
    }

    fn check(&self, invite: &LocalInvite) -> Result<()> {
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
        if !invite.addresses.iter().all(|a| self.allowed(a)) {
            return Err(UsirError::invalid_input(
                "an address of the invite is not one the format allows",
            ));
        }
        Ok(())
    }
}

fn unreachable(why: &str) -> UsirError {
    UsirError::new(ErrorKind::Network, codes::UNREACHABLE, why.to_owned())
}

fn connect_failed(why: &str) -> UsirError {
    UsirError::new(ErrorKind::Network, codes::CONNECT_FAILED, why.to_owned())
}

#[async_trait]
impl LocalConnector for LanConnector {
    async fn listen(&self, me: DeviceTarget) -> Result<Arc<dyn LocalListening>> {
        let interfaces = self.interfaces()?;
        let mut sockets = Vec::new();
        let mut addresses = Vec::new();
        for ip in interfaces::invite_addresses(&interfaces, self.loopback) {
            if addresses.len() == MAX_LOCAL_ADDRESSES {
                break;
            }
            // The address may have gone away since the list was read.
            let Ok(socket) = TcpListener::bind(SocketAddr::new(ip, 0)).await else {
                continue;
            };
            let Ok(bound) = socket.local_addr() else {
                continue;
            };
            addresses.push(SocketAddr::new(ip, bound.port()));
            sockets.push(socket);
        }
        if addresses.is_empty() {
            return Err(unreachable("this phone is on no local network"));
        }
        let keypair = StaticKeypair::generate(self.rng.clone())?;
        let invite = LocalInvite {
            version: LOCAL_PROTOCOL_VERSION,
            public_key: keypair.public_key(),
            key: LocalKey::generate(&*self.rng),
            addresses,
        };
        let responder = Responder {
            binding: Binding::Local {
                user_id: me.user_id,
                device_id: me.device_id,
                public_key: invite.public_key,
                addresses: invite.addresses.clone(),
                key: invite.key.clone(),
            },
            keypair,
            rng: self.rng.clone(),
            clock: self.clock.clone(),
            handshake: self.timeouts.handshake,
            interfaces,
            loopback: self.loopback,
        };
        let outcome = Arc::new(Outcome::default());
        let task = tokio::spawn(serve(sockets, responder, outcome.clone()));
        Ok(Arc::new(LanListening {
            invite,
            outcome,
            task: task.abort_handle(),
        }))
    }

    async fn dial(&self, peer: DeviceTarget, invite: &LocalInvite) -> Result<LocalChannel> {
        self.check(invite)?;
        let interfaces = self.interfaces()?;
        let targets: Vec<SocketAddr> = invite
            .addresses
            .iter()
            .copied()
            .filter(|a| interfaces::on_local_subnet(a.ip(), &interfaces, self.loopback))
            .collect();
        if targets.is_empty() {
            return Err(unreachable(
                "no address of the invite is on a local network of this phone",
            ));
        }
        let binding = Binding::Local {
            user_id: peer.user_id,
            device_id: peer.device_id,
            public_key: invite.public_key,
            addresses: invite.addresses.clone(),
            key: invite.key.clone(),
        };
        let give_up = self.clock.uptime().saturating_add(self.timeouts.dial);
        let mut pause = FIRST_PAUSE;
        loop {
            let mut again = false;
            let mut handshake_failed = false;
            for &target in &targets {
                match timeout(&*self.clock, self.timeouts.connect, (self.connect)(target)).await {
                    Ok(Ok(stream)) => {
                        let raw: Arc<dyn Transport> = Arc::new(Framed::new(stream));
                        let handshake = secure(raw.clone(), &binding, Role::Initiator, None, self.rng.clone());
                        match timeout(&*self.clock, self.timeouts.handshake, handshake).await {
                            Ok(Ok(channel)) => {
                                return Ok(LocalChannel {
                                    handshake_hash: *channel.handshake_hash(),
                                    transport: Arc::new(channel),
                                });
                            }
                            Ok(Err(_)) => handshake_failed = true,
                            Err(Elapsed) => {
                                raw.close().await;
                                handshake_failed = true;
                            }
                        }
                    }
                    // Nothing listens there (any more): trying again is no use.
                    Ok(Err(err))
                        if matches!(
                            err.kind(),
                            io::ErrorKind::ConnectionRefused | io::ErrorKind::ConnectionReset
                        ) => {}
                    // Not allowed yet, no answer, or no route: try again.
                    Ok(Err(_)) | Err(Elapsed) => again = true,
                }
            }
            // A handshake that failed spent the invite, or reached someone
            // else; another round would not change that.
            if handshake_failed {
                return Err(connect_failed("the handshake failed"));
            }
            if !again || self.clock.uptime().saturating_add(pause) > give_up {
                return Err(connect_failed("no address of the invite answered"));
            }
            self.clock.sleep(pause).await;
            pause = (pause * 2).min(MAX_PAUSE);
        }
    }
}

/// What the listening side needs for the handshake on each connection.
struct Responder {
    binding: Binding,
    keypair: StaticKeypair,
    rng: Arc<dyn Rng>,
    clock: Arc<dyn Clock>,
    handshake: Duration,
    interfaces: Vec<InterfaceAddress>,
    loopback: bool,
}

/// How the handshake on one connection ended.
enum Answer {
    Channel(LocalChannel),
    /// The first message failed: the invite is spent.
    Rejected,
    /// The connection closed or fell silent before a whole message: it
    /// does not count.
    Ignored,
}

impl Responder {
    async fn answer(&self, stream: TcpStream) -> Answer {
        let raw = Arc::new(Watched::new(Arc::new(Framed::new(stream))));
        let handshake = secure(
            raw.clone(),
            &self.binding,
            Role::Responder,
            Some(&self.keypair),
            self.rng.clone(),
        );
        match timeout(&*self.clock, self.handshake, handshake).await {
            Ok(Ok(channel)) => Answer::Channel(LocalChannel {
                handshake_hash: *channel.handshake_hash(),
                transport: Arc::new(channel),
            }),
            // The responder sends only after the first message passed, so a
            // failed send is the network, not the handshake.
            Ok(Err(_)) if raw.received() && !raw.send_failed() => Answer::Rejected,
            Ok(Err(_)) => Answer::Ignored,
            Err(Elapsed) => {
                raw.close().await;
                Answer::Ignored
            }
        }
    }
}

enum Event {
    Connection(io::Result<(TcpStream, SocketAddr)>),
    Answered(Answer),
}

/// Accepts connections and runs their handshakes until one settles the
/// invite. Dropped (with every connection) when the listening handle is
/// cancelled or dropped.
async fn serve(sockets: Vec<TcpListener>, responder: Responder, outcome: Arc<Outcome>) {
    let settled = {
        let mut pending = FuturesUnordered::new();
        loop {
            let event = poll_fn(|cx| {
                if let Poll::Ready(Some(answer)) = pending.poll_next_unpin(cx) {
                    return Poll::Ready(Event::Answered(answer));
                }
                for socket in &sockets {
                    if let Poll::Ready(connection) = socket.poll_accept(cx) {
                        return Poll::Ready(Event::Connection(connection));
                    }
                }
                Poll::Pending
            })
            .await;
            match event {
                Event::Connection(Ok((stream, from))) => {
                    // Only phones on this phone's local networks, and not
                    // too many at once; dropping the stream closes it.
                    if pending.len() < MAX_PENDING
                        && interfaces::on_local_subnet(from.ip(), &responder.interfaces, responder.loopback)
                    {
                        pending.push(responder.answer(stream));
                    }
                }
                Event::Connection(Err(_)) => responder.clock.sleep(ACCEPT_PAUSE).await,
                Event::Answered(Answer::Channel(channel)) => break Ok(channel),
                Event::Answered(Answer::Rejected) => break Err(connect_failed("the handshake failed")),
                Event::Answered(Answer::Ignored) => {}
            }
        }
    };
    // Stop listening before anyone learns the outcome, so that the ports
    // are closed once `accepted` returns.
    drop(sockets);
    outcome.settle(settled);
}

/// A channel that remembers whether a whole message arrived and whether a
/// send failed, to tell a failed handshake from a connection that broke.
struct Watched {
    inner: Arc<dyn Transport>,
    received: AtomicBool,
    send_failed: AtomicBool,
}

impl Watched {
    fn new(inner: Arc<dyn Transport>) -> Self {
        Self {
            inner,
            received: AtomicBool::new(false),
            send_failed: AtomicBool::new(false),
        }
    }

    fn received(&self) -> bool {
        self.received.load(Ordering::SeqCst)
    }

    fn send_failed(&self) -> bool {
        self.send_failed.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Transport for Watched {
    async fn send(&self, frame: Vec<u8>) -> Result<()> {
        let result = self.inner.send(frame).await;
        if result.is_err() {
            self.send_failed.store(true, Ordering::SeqCst);
        }
        result
    }

    async fn recv(&self) -> Result<Option<Vec<u8>>> {
        let result = self.inner.recv().await;
        if matches!(result, Ok(Some(_))) {
            self.received.store(true, Ordering::SeqCst);
        }
        result
    }

    async fn close(&self) {
        self.inner.close().await;
    }

    fn is_open(&self) -> bool {
        self.inner.is_open()
    }

    fn connection_kind(&self) -> ConnectionKind {
        self.inner.connection_kind()
    }

    fn max_frame_len(&self) -> usize {
        self.inner.max_frame_len()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The outcome of listening, once there is one.
#[derive(Default)]
struct Outcome {
    result: Mutex<Option<Result<LocalChannel>>>,
    changed: Notify,
}

impl Outcome {
    /// Sets the outcome unless there is one already.
    fn settle(&self, result: Result<LocalChannel>) {
        {
            let mut current = lock(&self.result);
            if current.is_none() {
                *current = Some(result);
            }
        }
        self.changed.notify_waiters();
    }

    async fn wait(&self) -> Result<LocalChannel> {
        loop {
            let mut changed = pin!(self.changed.notified());
            changed.as_mut().enable();
            if let Some(result) = lock(&self.result).as_ref() {
                return result.clone();
            }
            changed.await;
        }
    }
}

/// A phone listening on the local network.
struct LanListening {
    invite: LocalInvite,
    outcome: Arc<Outcome>,
    task: AbortHandle,
}

impl Drop for LanListening {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[async_trait]
impl LocalListening for LanListening {
    fn invite(&self) -> LocalInvite {
        self.invite.clone()
    }

    async fn accepted(&self) -> Result<LocalChannel> {
        self.outcome.wait().await
    }

    async fn cancel(&self) {
        self.outcome.settle(Err(UsirError::new(
            ErrorKind::Cancelled,
            common_codes::CANCELLED,
            "stopped listening",
        )));
        self.task.abort();
    }
}
