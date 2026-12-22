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
//! Each attempt is one peer connection with one data channel, negotiated
//! out of band as stream 0: ordered and reliable, messages of up to 65535
//! bytes. Once it is open, the side that offered starts the `Noise_NNpsk0`
//! handshake, bound to the room, the session, both devices, both DTLS
//! fingerprints from the descriptions and both nonces
//! ([`crate::session`]). The channel the attempt hands out is the
//! encrypted one. The rules for other implementations are in
//! `docs/protocol/wp5-session.md`, section 2.1.
//!
//! What a peer can make this phone do is limited: only UDP candidates with
//! an IP address that needs no zone are used (no loopback, no link-local
//! IPv6, no host names, no TCP), at most [`MAX_REMOTE_CANDIDATES`] of them.
//! Multicast DNS is off, so host candidates carry plain addresses and no
//! phone ever sends multicast for a connection.
//!
//! STUN and TURN servers come from an [`IceServerSource`] for each attempt:
//! the relay of the account's own server (C3 `getRelayCredentials`), whose
//! credentials expire. webrtc-rs 0.21.4 does TURN over UDP and over TCP
//! (`turn:…?transport=tcp`, also on port 443) but not over TLS; it skips
//! `turns:` addresses.
//!
//! Every connector reads its signaling in a background task and runs each
//! attempt in another, so it needs a tokio runtime; webrtc-rs uses the same
//! runtime for its sockets and timers.

mod attempt;
mod channel;
mod peer;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::BoxStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use usir_types::matrix::DeviceTarget;
use usir_types::signaling::{
    Bye, ByeReason, HandshakeNonce, IncomingSignal, SessionDescription, SessionId, Signal, SignalBody, Signaling,
};
use usir_types::transport::{ConnectAttempt, ConnectRequest, Connector, codes};
use usir_types::{Clock, ErrorKind, MasterKey, Result, Rng, RoomId, Timestamp, UsirError};

use self::attempt::{Attempt, Offered, Role, Running};
use self::peer::{Peer, fingerprint};
use crate::session::{Binding, Endpoint};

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
    /// Offers that expired unanswered, until when they are remembered.
    expired: HashMap<SessionId, Expired>,
    /// Offers this side accepted whose attempt is over, until when they are
    /// remembered.
    accepted: HashMap<SessionId, Timestamp>,
}

struct Expired {
    peer: DeviceTarget,
    master_key: MasterKey,
    room_id: RoomId,
    until: Timestamp,
}

impl Sessions {
    /// Whether `session_id` is taken: by an attempt that is not over, or by
    /// an offer this side accepted before.
    fn knows(&self, session_id: &SessionId, now: Timestamp) -> bool {
        self.live.contains_key(session_id) || self.accepted.get(session_id).is_some_and(|until| *until > now)
    }

    /// Forgets an attempt that is over. With `remember_until` its session
    /// is remembered until then: an offer of this side that expired
    /// unanswered, for a late answer; an offer this side accepted, so that
    /// it is not accepted again.
    fn end(&mut self, attempt: &Attempt, remember_until: Option<Timestamp>, now: Timestamp) {
        self.live.remove(&attempt.session_id);
        self.expired.retain(|_, expired| expired.until > now);
        self.accepted.retain(|_, until| *until > now);
        let Some(until) = remember_until else {
            return;
        };
        match attempt.role {
            Role::Offerer => {
                self.expired.insert(
                    attempt.session_id.clone(),
                    Expired {
                        peer: attempt.peer.clone(),
                        master_key: attempt.master_key.clone(),
                        room_id: attempt.room_id.clone(),
                        until,
                    },
                );
            }
            Role::Answerer => {
                self.accepted.insert(attempt.session_id.clone(), until);
            }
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
        let is_from = |peer: &DeviceTarget, master_key: &MasterKey, room: &RoomId| {
            *peer == from && signer.as_ref() == Some(master_key) && *room == room_id
        };
        let late = {
            let mut sessions = lock(&self.sessions);
            if let Some(attempt) = sessions.live.get(&session_id) {
                if is_from(&attempt.peer, &attempt.master_key, &attempt.room_id) {
                    attempt.deliver(body);
                }
                return;
            }
            // An answer to an offer that expired unanswered: say so once.
            let late = matches!(body, SignalBody::Answer(_))
                && sessions
                    .expired
                    .get(&session_id)
                    .is_some_and(|expired| is_from(&expired.peer, &expired.master_key, &expired.room_id));
            if late {
                sessions.expired.remove(&session_id)
            } else {
                None
            }
        };
        if let Some(Expired { peer, master_key, .. }) = late {
            self.bye(&peer, &master_key, &room_id, &session_id, ByeReason::TIMEOUT)
                .await;
        }
    }

    /// Ends a session that is not up with a bye. Best effort: the peer's
    /// attempt times out anyway.
    async fn bye(
        &self,
        peer: &DeviceTarget,
        master_key: &MasterKey,
        room_id: &RoomId,
        session_id: &SessionId,
        reason: ByeReason,
    ) {
        let body = SignalBody::Bye(Bye {
            session_id: session_id.clone(),
            reason,
        });
        let _ = self
            .signaling
            .send(std::slice::from_ref(peer), master_key, room_id, body)
            .await;
    }

    /// The STUN and TURN servers for an attempt. Without a TURN server an
    /// attempt that may use relays only cannot work.
    async fn servers(&self, relay_only: bool) -> Result<Vec<IceServer>> {
        let servers = self.ice_servers.ice_servers().await.unwrap_or_default();
        let servers = peer::usable_servers(servers);
        if relay_only && !peer::has_relay(&servers) {
            return Err(connect_failed("no relay is available"));
        }
        Ok(servers)
    }

    fn register(&self, attempt: &Arc<Attempt>) -> bool {
        let now = self.clock.now();
        let mut sessions = lock(&self.sessions);
        if sessions.knows(&attempt.session_id, now) {
            return false;
        }
        sessions.live.insert(attempt.session_id.clone(), attempt.clone());
        true
    }

    /// Forgets an attempt that never started, without remembering its
    /// session: an offer whose answer could not be sent can be accepted
    /// again.
    fn forget(&self, attempt: &Attempt) {
        lock(&self.sessions).end(attempt, None, self.clock.now());
    }

    fn new_attempt(
        &self,
        role: Role,
        session_id: SessionId,
        room_id: RoomId,
        peer: DeviceTarget,
        master_key: MasterKey,
    ) -> (Attempt, mpsc::UnboundedReceiver<SignalBody>) {
        let started = self.clock.now();
        Attempt::new(
            role,
            session_id,
            room_id,
            peer,
            master_key,
            started,
            started.saturating_add(self.settings.attempt_lifetime),
            self.clock.clone(),
            self.signaling.clone(),
            Arc::downgrade(&self.sessions),
        )
    }
}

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
        let session_id = SessionId::generate(inner.clock.now(), &*inner.rng);
        let nonce = HandshakeNonce::generate(&*inner.rng);
        let servers = inner.servers(request.relay_only).await?;
        let (peer, events) = Peer::new(&inner.settings, servers, request.relay_only).await?;
        let offer_sdp = match peer.offer().await {
            Ok(sdp) => sdp,
            Err(err) => {
                peer.close().await;
                return Err(err);
            }
        };
        let Some(own_fingerprint) = fingerprint(&offer_sdp) else {
            peer.close().await;
            return Err(connect_failed("the offer has no certificate fingerprint"));
        };
        let (attempt, inputs) = inner.new_attempt(
            Role::Offerer,
            session_id.clone(),
            request.room_id.clone(),
            request.peer.clone(),
            request.master_key.clone(),
        );
        let attempt = Arc::new(attempt);
        // Session IDs are random; a clash would be a broken generator.
        if !inner.register(&attempt) {
            peer.close().await;
            return Err(UsirError::internal("the session ID is in use"));
        }
        let body = SignalBody::Offer(SessionDescription {
            session_id,
            sdp: offer_sdp.clone(),
            nonce: nonce.clone(),
            relay_only: request.relay_only,
        });
        let sent = inner
            .signaling
            .send(
                std::slice::from_ref(&request.peer),
                &request.master_key,
                &request.room_id,
                body,
            )
            .await;
        let sent = match sent {
            Ok(sent) if !sent.report.failed.contains(&request.peer) => sent,
            Ok(_) => {
                inner.forget(&attempt);
                attempt.settle(Err(unreachable(&request.peer)));
                peer.close().await;
                return Err(unreachable(&request.peer));
            }
            Err(err) => {
                inner.forget(&attempt);
                attempt.settle(Err(err.clone()));
                peer.close().await;
                return Err(err);
            }
        };
        let offered = Offered {
            sdp: offer_sdp,
            nonce,
            own: Endpoint {
                user_id: inner.me.user_id.clone(),
                device_id: inner.me.device_id.clone(),
                fingerprint: own_fingerprint,
            },
            relay_only: request.relay_only,
            answer_deadline: sent.signal.expires,
            expired_memory: SESSION_MEMORY,
            loopback: inner.settings.loopback,
        };
        let task = attempt::offer(
            attempt.clone(),
            peer.clone(),
            events,
            inputs,
            offered,
            inner.rng.clone(),
        );
        attempt.start(peer, task);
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
        if lock(&inner.sessions).knows(&description.session_id, inner.clock.now()) {
            return Err(UsirError::invalid_input("this offer was accepted already"));
        }
        let room_id = offer.signal.room_id.clone();
        let session_id = description.session_id.clone();
        let relay_only = relay_only || description.relay_only;
        let Some(their_fingerprint) = fingerprint(&description.sdp) else {
            inner
                .bye(&from, master_key, &room_id, &session_id, ByeReason::UNSUPPORTED)
                .await;
            return Err(UsirError::invalid_input(
                "the offer has no usable certificate fingerprint",
            ));
        };
        let servers = match inner.servers(relay_only).await {
            Ok(servers) => servers,
            Err(err) => {
                inner
                    .bye(&from, master_key, &room_id, &session_id, ByeReason::FAILED)
                    .await;
                return Err(err);
            }
        };
        let (peer, events) = match Peer::new(&inner.settings, servers, relay_only).await {
            Ok(created) => created,
            Err(err) => {
                inner
                    .bye(&from, master_key, &room_id, &session_id, ByeReason::FAILED)
                    .await;
                return Err(err);
            }
        };
        let answer_sdp = match peer.answer(&description.sdp).await {
            Ok(sdp) => sdp,
            Err(err) => {
                peer.close().await;
                inner
                    .bye(&from, master_key, &room_id, &session_id, ByeReason::UNSUPPORTED)
                    .await;
                return Err(err);
            }
        };
        let Some(own_fingerprint) = fingerprint(&answer_sdp) else {
            peer.close().await;
            inner
                .bye(&from, master_key, &room_id, &session_id, ByeReason::FAILED)
                .await;
            return Err(connect_failed("the answer has no certificate fingerprint"));
        };
        let (attempt, inputs) = inner.new_attempt(
            Role::Answerer,
            session_id.clone(),
            room_id.clone(),
            from.clone(),
            master_key.clone(),
        );
        let attempt = Arc::new(attempt);
        if !inner.register(&attempt) {
            peer.close().await;
            return Err(UsirError::invalid_input("this offer was accepted already"));
        }
        let nonce = HandshakeNonce::generate(&*inner.rng);
        let body = SignalBody::Answer(SessionDescription {
            session_id: session_id.clone(),
            sdp: answer_sdp,
            nonce: nonce.clone(),
            relay_only,
        });
        let sent = inner
            .signaling
            .send(std::slice::from_ref(&from), master_key, &room_id, body)
            .await;
        let err = match sent {
            Ok(sent) if !sent.report.failed.contains(&from) => None,
            Ok(_) => Some(unreachable(&from)),
            Err(err) => Some(err),
        };
        if let Some(err) = err {
            inner.forget(&attempt);
            attempt.settle(Err(err.clone()));
            peer.close().await;
            return Err(err);
        }
        attempt.mark_answered();
        let binding = Binding::WebRtc {
            room_id,
            session_id,
            offerer: Endpoint {
                user_id: from.user_id,
                device_id: from.device_id,
                fingerprint: their_fingerprint,
            },
            answerer: Endpoint {
                user_id: inner.me.user_id.clone(),
                device_id: inner.me.device_id.clone(),
                fingerprint: own_fingerprint,
            },
            offer_nonce: description.nonce.clone(),
            answer_nonce: nonce,
        };
        let running = Running {
            peer: peer.clone(),
            events,
            inputs,
            relay_only,
            binding,
            early: Vec::new(),
            loopback: inner.settings.loopback,
        };
        attempt.start(peer, attempt::connect(attempt.clone(), running, inner.rng.clone()));
        Ok(attempt)
    }
}
