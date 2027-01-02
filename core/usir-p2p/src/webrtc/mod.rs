// SPDX-License-Identifier: AGPL-3.0-only

//! Channels between the devices of two peers over WebRTC: the real
//! [`Connector`] of C2, with webrtc-rs 0.21.4 and the session layer of C5
//! on top.
//!
//! [`WebRtcConnector`] signals the way `usir_testkit::transport::FakeP2p`
//! does. The side that connects sends an offer and waits for the answer;
//! the side that accepts answers at once (the answer is also the online
//! probe) and then sends its candidates in batches as it gathers them. The
//! side that offered gathers only once it has the answer, so it never sends
//! a candidate before the peer agreed, and it knows by then whether either
//! side asked for relays only ("hide IP"); in that case both gather and
//! send relay candidates only.
//!
//! Each attempt is one peer connection with two data channels, negotiated
//! out of band: stream 0 is the channel of C5, stream 1 the one for the
//! contents of files beside it ([`usir_types::Transport::files`]). Both are
//! ordered and reliable, with messages of up to 65535 bytes, and take turns
//! when both have something to send. Once they are open, the side that
//! offered starts the `Noise_NNpsk0` handshake on stream 0, bound to the
//! room, the session, both devices, both DTLS fingerprints from the
//! descriptions and both nonces ([`crate::session`]). The channel the attempt
//! hands out is the encrypted one. The rules for other implementations are in
//! `docs/protocol/wp5-session.md`, section 2.1.
//!
//! What a peer can make this phone do is limited: only UDP candidates with
//! an IP address that needs no zone are used (no loopback, no link-local
//! IPv6, no host names, no TCP), at most [`MAX_REMOTE_CANDIDATES`] of them.
//! Multicast DNS is off, so host candidates carry plain addresses and no
//! phone ever sends multicast for a connection.
//!
//! STUN and TURN servers come from an [`IceServerSource`] for each attempt,
//! in the app from the relay of the account's own server ([`OwnRelay`]). They
//! are asked for while the offer or the answer is on its way, so nothing
//! waits for them that would not wait for the peer; only an attempt that may
//! use relays only has them before it says anything. webrtc-rs 0.21.4 does
//! TURN over UDP and over TCP (`turn:…?transport=tcp`, also on port 443) but
//! not over TLS; it skips `turns:` addresses.
//!
//! Every connector reads its signaling in a background task and runs each
//! attempt in another, so it needs a tokio runtime; webrtc-rs uses the same
//! runtime for its sockets and timers.

mod attempt;
mod channel;
mod peer;
mod relay;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::future::BoxFuture;
use futures::stream::BoxStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use usir_types::matrix::DeviceTarget;
use usir_types::signaling::{
    ByeReason, HandshakeNonce, IncomingSignal, SessionDescription, SessionId, Signal, SignalBody, Signaling,
};
use usir_types::transport::{ConnectAttempt, ConnectRequest, Connector, codes};
use usir_types::{Clock, ErrorKind, MasterKey, Result, Rng, RoomId, UsirError};

use self::attempt::{Answered, Attempt, Offered, Role, Running};
use self::peer::{Peer, PeerEvent, fingerprint};
pub use self::relay::OwnRelay;
use crate::session::{Binding, Endpoint, Fingerprint};

/// How long an attempt may take from its start until the channel is up,
/// handshake included: 30 seconds, as in `FakeP2pConfig`.
pub const ATTEMPT_LIFETIME: Duration = Duration::from_secs(30);

/// The most candidates of the peer one attempt uses. Further ones are
/// ignored.
pub const MAX_REMOTE_CANDIDATES: usize = 64;

/// How long a session that is over is remembered: one whose offer expired
/// unanswered, so that an answer that still comes gets a bye, and one this
/// side accepted, so that the same offer is not accepted again. Longer than
/// a fresh signal can take to arrive (its validity plus the clock
/// tolerance).
const SESSION_MEMORY: Duration = Duration::from_secs(120);

/// A STUN or TURN server for ICE, as `RTCIceServer` describes it.
#[derive(Clone, PartialEq, Eq)]
pub struct IceServer {
    /// `stun:` and `turn:` addresses, such as
    /// `turn:turn.example.org:3478?transport=udp`.
    pub urls: Vec<String>,
    /// The TURN user name; empty for STUN.
    pub username: String,
    /// The TURN password; empty for STUN.
    pub credential: String,
}

impl fmt::Debug for IceServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The user name names the account's label of the day, and the
        // password is a credential: neither goes into logs.
        f.debug_struct("IceServer")
            .field("urls", &self.urls)
            .finish_non_exhaustive()
    }
}

/// Where a [`WebRtcConnector`] gets its STUN and TURN servers, once for
/// every attempt.
#[async_trait]
pub trait IceServerSource: Send + Sync {
    /// The servers to use now, with credentials that stay valid for the
    /// attempt. Errors and an empty list mean no servers: an attempt then
    /// uses host candidates only, and one that may use relays only fails at
    /// once with `USIR_P2P_CONNECT_FAILED`.
    async fn ice_servers(&self) -> Result<Vec<IceServer>>;

    /// A relay among them did not work: it gave no candidate, or a channel
    /// through it broke. A source that keeps what it found out looks again
    /// before the next attempt.
    fn did_not_work(&self) {}
}

/// A fixed list of servers, for tests and the development environment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StaticIceServers(pub Vec<IceServer>);

#[async_trait]
impl IceServerSource for StaticIceServers {
    async fn ice_servers(&self) -> Result<Vec<IceServer>> {
        Ok(self.0.clone())
    }
}

/// What a connector binds and allows: every interface in production, the
/// loopback interface in tests.
#[derive(Clone, Debug)]
struct Settings {
    /// The local UDP addresses: the unspecified addresses stand for every
    /// interface except loopback and link-local.
    udp_addrs: Vec<SocketAddr>,
    /// Loopback candidates, local and remote. Only in tests.
    loopback: bool,
    /// How long an attempt may take until the channel is up.
    attempt_lifetime: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            udp_addrs: vec![
                SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0)),
                SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)),
            ],
            loopback: false,
            attempt_lifetime: ATTEMPT_LIFETIME,
        }
    }
}

/// The real [`Connector`] of one device: WebRTC data channels with the
/// handshake of C5, set up through any [`Signaling`]. Clones are the same
/// connector; its background task stops when the last clone is dropped.
/// Attempts that are still running finish on their own.
#[derive(Clone)]
pub struct WebRtcConnector {
    inner: Arc<Inner>,
}

impl fmt::Debug for WebRtcConnector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WebRtcConnector").finish_non_exhaustive()
    }
}

struct Inner {
    me: DeviceTarget,
    signaling: Arc<dyn Signaling>,
    ice_servers: Arc<dyn IceServerSource>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    settings: Settings,
    sessions: Arc<Mutex<Sessions>>,
    driver: Mutex<Option<JoinHandle<()>>>,
}

/// The sessions of a connector.
#[derive(Default)]
struct Sessions {
    /// Attempts that are not over.
    live: HashMap<SessionId, Arc<Attempt>>,
    /// Attempts whose offer expired unanswered, and up to which uptime of
    /// this phone they are remembered.
    expired: HashMap<SessionId, (Arc<Attempt>, Duration)>,
    /// The same for offers this side accepted whose attempt is over.
    accepted: HashMap<SessionId, Duration>,
}

impl Sessions {
    /// Whether `session_id` is taken: by an attempt that is not over, or by
    /// an offer this side accepted before.
    fn knows(&self, session_id: &SessionId, now: Duration) -> bool {
        self.live.contains_key(session_id) || self.accepted.get(session_id).is_some_and(|until| *until > now)
    }

    /// Forgets an attempt that is over. With `remember_until` its session
    /// is remembered until then: an offer of this side that expired
    /// unanswered, for a late answer; an offer this side accepted, so that
    /// it is not accepted again.
    fn end(&mut self, attempt: &Attempt, remember_until: Option<Duration>, now: Duration) {
        let ended = self.live.remove(&attempt.session_id);
        self.expired.retain(|_, (_, until)| *until > now);
        self.accepted.retain(|_, until| *until > now);
        let (Some(ended), Some(until)) = (ended, remember_until) else {
            return;
        };
        let session_id = ended.session_id.clone();
        match ended.role {
            Role::Offerer => drop(self.expired.insert(session_id, (ended, until))),
            Role::Answerer => drop(self.accepted.insert(session_id, until)),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl WebRtcConnector {
    /// The connector of device `me`, signaling through `signaling`. Starts
    /// reading the signaling at once, so nothing that arrives later is
    /// missed. `rng` must be cryptographically secure: it makes the session
    /// IDs, the nonces and the handshake keys. Needs a tokio runtime.
    pub fn new(
        me: DeviceTarget,
        signaling: Arc<dyn Signaling>,
        ice_servers: Arc<dyn IceServerSource>,
        clock: Arc<dyn Clock>,
        rng: Arc<dyn Rng>,
    ) -> Self {
        Self::with_settings(me, signaling, ice_servers, clock, rng, Settings::default())
    }

    fn with_settings(
        me: DeviceTarget,
        signaling: Arc<dyn Signaling>,
        ice_servers: Arc<dyn IceServerSource>,
        clock: Arc<dyn Clock>,
        rng: Arc<dyn Rng>,
        settings: Settings,
    ) -> Self {
        let signals = signaling.subscribe();
        let inner = Arc::new(Inner {
            me,
            signaling,
            ice_servers,
            clock,
            rng,
            settings,
            sessions: Arc::default(),
            driver: Mutex::new(None),
        });
        let driver = tokio::spawn(drive(Arc::downgrade(&inner), signals));
        *lock(&inner.driver) = Some(driver);
        Self { inner }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(driver) = lock(&self.driver).take() {
            driver.abort();
        }
    }
}

async fn drive(inner: Weak<Inner>, mut signals: BoxStream<'static, IncomingSignal>) {
    while let Some(incoming) = signals.next().await {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        inner.handle(incoming).await;
    }
}

impl Inner {
    /// Answers, candidates and byes for this connector's sessions, from the
    /// peer of the session: from its device, vouched for by its registered
    /// identity. Offers are for the direct-chat engine, which decides
    /// whether to accept them.
    async fn handle(&self, incoming: IncomingSignal) {
        let from = incoming.sender_target();
        let IncomingSignal {
            sender_master_key: signer,
            signal: Signal { room_id, body, .. },
            ..
        } = incoming;
        let Some(session_id) = body.session_id().cloned() else {
            return;
        };
        if matches!(body, SignalBody::Offer(_)) {
            return;
        }
        let theirs = |attempt: &Attempt| {
            attempt.peer == from && signer.as_ref() == Some(&attempt.master_key) && attempt.room_id == room_id
        };
        let late = {
            let mut sessions = lock(&self.sessions);
            if let Some(attempt) = sessions.live.get(&session_id) {
                if theirs(attempt) {
                    attempt.deliver(body);
                }
                return;
            }
            // An answer to an offer that expired unanswered: say so once.
            let expired = sessions.expired.get(&session_id);
            let late = expired.is_some_and(|(attempt, _)| theirs(attempt)) && matches!(body, SignalBody::Answer(_));
            if !late {
                return;
            }
            sessions.expired.remove(&session_id)
        };
        if let Some((attempt, _)) = late {
            attempt.bye(ByeReason::TIMEOUT).await;
        }
    }

    /// The STUN and TURN servers for an attempt. The peer need not wait for
    /// them, except for an attempt that may use relays only: without a TURN
    /// server it cannot work.
    async fn servers(&self, relay_only: bool) -> Result<Servers> {
        let source = self.ice_servers.clone();
        let servers = async move { peer::usable_servers(source.ice_servers().await.unwrap_or_default()) };
        if relay_only {
            let servers = with_relay(servers.await)?;
            return Ok(Box::pin(std::future::ready(servers)));
        }
        let servers = tokio::spawn(servers);
        Ok(Box::pin(async move { servers.await.unwrap_or_default() }))
    }

    fn register(&self, attempt: &Arc<Attempt>) -> bool {
        let now = self.clock.uptime();
        let mut sessions = lock(&self.sessions);
        if sessions.knows(&attempt.session_id, now) {
            return false;
        }
        sessions.live.insert(attempt.session_id.clone(), attempt.clone());
        true
    }

    /// Drops an attempt that never started, without remembering its
    /// session: an offer whose answer could not be sent can be accepted
    /// again.
    fn drop_early(&self, attempt: &Attempt) {
        lock(&self.sessions).end(attempt, None, self.clock.uptime());
    }

    fn new_attempt(
        &self,
        role: Role,
        session_id: SessionId,
        room_id: RoomId,
        peer: DeviceTarget,
        master_key: MasterKey,
    ) -> (Arc<Attempt>, mpsc::UnboundedReceiver<SignalBody>) {
        let deadline = self.clock.uptime().saturating_add(self.settings.attempt_lifetime);
        let (attempt, inputs) = Attempt::new(
            role,
            session_id,
            room_id,
            peer,
            master_key,
            self.clock.now(),
            deadline,
            self.clock.clone(),
            self.signaling.clone(),
            Arc::downgrade(&self.sessions),
        );
        (Arc::new(attempt), inputs)
    }

    /// This device with the certificate of `fingerprint`.
    fn endpoint(&self, fingerprint: Fingerprint) -> Endpoint {
        Endpoint {
            user_id: self.me.user_id.clone(),
            device_id: self.me.device_id.clone(),
            fingerprint,
        }
    }

    /// Sends the offer of `attempt` and starts it.
    async fn offer(
        &self,
        attempt: &Arc<Attempt>,
        inputs: mpsc::UnboundedReceiver<SignalBody>,
        relay_only: bool,
    ) -> Result<()> {
        let servers = self.servers(relay_only).await?;
        let (peer, events) = Peer::new(&self.settings, relay_only).await?;
        match self.send_offer(attempt, &peer, relay_only).await {
            Ok(offered) => {
                let running = self.running(peer.clone(), events, inputs, servers);
                let task = attempt::offered(attempt.clone(), running, offered);
                attempt.start(peer, task);
                Ok(())
            }
            Err(err) => {
                peer.close().await;
                Err(err)
            }
        }
    }

    async fn send_offer(&self, attempt: &Attempt, peer: &Peer, relay_only: bool) -> Result<Offered> {
        let sdp = peer.offer().await?;
        let own = fingerprint(&sdp).ok_or_else(|| connect_failed("the offer has no certificate fingerprint"))?;
        let nonce = HandshakeNonce::generate(&*self.rng);
        let body = SignalBody::Offer(SessionDescription {
            session_id: attempt.session_id.clone(),
            sdp: sdp.clone(),
            nonce: nonce.clone(),
            relay_only,
        });
        let before = self.clock.uptime();
        let Signal { sent, expires, .. } = attempt.send(body).await?.signal;
        Ok(Offered {
            sdp,
            nonce,
            own: self.endpoint(own),
            relay_only,
            answer_deadline: before.saturating_add(expires.saturating_duration_since(sent)),
            expired_memory: SESSION_MEMORY,
        })
    }

    /// What the task of an attempt works with.
    fn running(
        &self,
        peer: Arc<Peer>,
        events: mpsc::UnboundedReceiver<PeerEvent>,
        inputs: mpsc::UnboundedReceiver<SignalBody>,
        servers: Servers,
    ) -> Running {
        Running {
            peer,
            events,
            inputs,
            servers,
            source: self.ice_servers.clone(),
            rng: self.rng.clone(),
            loopback: self.settings.loopback,
        }
    }

    /// Answers `offer`, which `attempt` is about, and starts the attempt.
    async fn answer(
        &self,
        attempt: &Arc<Attempt>,
        inputs: mpsc::UnboundedReceiver<SignalBody>,
        offer: &SessionDescription,
        relay_only: bool,
    ) -> std::result::Result<(), Refused> {
        let Some(theirs) = fingerprint(&offer.sdp) else {
            let err = UsirError::invalid_input("the offer has no usable certificate fingerprint");
            return Err((err, Some(ByeReason::UNSUPPORTED)));
        };
        let failed = |err| (err, Some(ByeReason::FAILED));
        let servers = self.servers(relay_only).await.map_err(failed)?;
        let (peer, events) = Peer::new(&self.settings, relay_only).await.map_err(failed)?;
        let (sdp, own, nonce) = match self.send_answer(attempt, &peer, offer, relay_only).await {
            Ok(sent) => sent,
            Err(refused) => {
                peer.close().await;
                return Err(refused);
            }
        };
        attempt.mark_answered();
        let binding = Binding::WebRtc {
            room_id: attempt.room_id.clone(),
            session_id: attempt.session_id.clone(),
            offerer: Endpoint {
                user_id: attempt.peer.user_id.clone(),
                device_id: attempt.peer.device_id.clone(),
                fingerprint: theirs,
            },
            answerer: self.endpoint(own),
            offer_nonce: offer.nonce.clone(),
            answer_nonce: nonce,
        };
        let answered = Answered {
            sdp,
            relay_only,
            binding,
        };
        let running = self.running(peer.clone(), events, inputs, servers);
        attempt.start(peer, attempt::answered(attempt.clone(), running, answered));
        Ok(())
    }

    /// Sends the answer; returns it with the fingerprint and the nonce in it.
    async fn send_answer(
        &self,
        attempt: &Attempt,
        peer: &Peer,
        offer: &SessionDescription,
        relay_only: bool,
    ) -> std::result::Result<(String, Fingerprint, HandshakeNonce), Refused> {
        let unsupported = |err| (err, Some(ByeReason::UNSUPPORTED));
        let sdp = peer.answer(&offer.sdp).await.map_err(unsupported)?;
        let Some(own) = fingerprint(&sdp) else {
            let err = connect_failed("the answer has no certificate fingerprint");
            return Err((err, Some(ByeReason::FAILED)));
        };
        let nonce = HandshakeNonce::generate(&*self.rng);
        let body = SignalBody::Answer(SessionDescription {
            session_id: attempt.session_id.clone(),
            sdp: sdp.clone(),
            nonce: nonce.clone(),
            relay_only,
        });
        attempt.send(body).await.map_err(|err| (err, None))?;
        Ok((sdp, own, nonce))
    }
}

/// The STUN and TURN servers of an attempt, on their way.
type Servers = BoxFuture<'static, Vec<IceServer>>;

/// `servers` if a relay is among them.
fn with_relay(servers: Vec<IceServer>) -> Result<Vec<IceServer>> {
    if peer::has_relay(&servers) {
        Ok(servers)
    } else {
        Err(connect_failed("no relay is available"))
    }
}

/// Why an offer was not answered, and what to tell the peer about it.
type Refused = (UsirError, Option<ByeReason>);

fn connect_failed(what: &str) -> UsirError {
    UsirError::new(ErrorKind::Network, codes::CONNECT_FAILED, what.to_owned())
}

fn unreachable(peer: &DeviceTarget) -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        codes::UNREACHABLE,
        format!("signaling cannot reach device {} of {}", peer.device_id, peer.user_id),
    )
}

#[async_trait]
impl Connector for WebRtcConnector {
    async fn connect(&self, request: ConnectRequest) -> Result<Arc<dyn ConnectAttempt>> {
        let inner = &self.inner;
        let (attempt, inputs) = inner.new_attempt(
            Role::Offerer,
            SessionId::generate(inner.clock.now(), &*inner.rng),
            request.room_id,
            request.peer,
            request.master_key,
        );
        // Session IDs are random; a clash would be a broken generator.
        if !inner.register(&attempt) {
            return Err(UsirError::internal("the session ID is in use"));
        }
        if let Err(err) = inner.offer(&attempt, inputs, request.relay_only).await {
            inner.drop_early(&attempt);
            return Err(err);
        }
        Ok(attempt)
    }

    async fn accept(
        &self,
        offer: &IncomingSignal,
        master_key: &MasterKey,
        relay_only: bool,
    ) -> Result<Arc<dyn ConnectAttempt>> {
        let SignalBody::Offer(description) = &offer.signal.body else {
            return Err(UsirError::invalid_input("only an offer can be accepted"));
        };
        let from = offer.sender_target();
        if !offer.is_signed_by(master_key) {
            return Err(unreachable(&from));
        }
        let inner = &self.inner;
        let (attempt, inputs) = inner.new_attempt(
            Role::Answerer,
            description.session_id.clone(),
            offer.signal.room_id.clone(),
            from,
            master_key.clone(),
        );
        if !inner.register(&attempt) {
            return Err(UsirError::invalid_input("this offer was accepted already"));
        }
        let relay_only = relay_only || description.relay_only;
        if let Err((err, bye)) = inner.answer(&attempt, inputs, description, relay_only).await {
            inner.drop_early(&attempt);
            if let Some(reason) = bye {
                attempt.bye(reason).await;
            }
            return Err(err);
        }
        Ok(attempt)
    }

    fn forget(&self, room_id: &RoomId) {
        let sessions = lock(&self.inner.sessions);
        let expired = sessions.expired.values().map(|(attempt, _)| attempt);
        for attempt in sessions.live.values().chain(expired) {
            if attempt.room_id == *room_id {
                attempt.fall_silent();
            }
        }
    }
}
