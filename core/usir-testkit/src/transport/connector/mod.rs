// SPDX-License-Identifier: AGPL-3.0-only

//! Fake connectors (WP5): real signaling, loopback channels.
//!
//! [`FakeP2p`] is the network between phones. Every device gets a
//! [`FakeConnector`] that signals through any [`Signaling`] (usually
//! `usir_testkit::signaling::FakeSignaling`) the way the real connector
//! does: an offer, an answer with the answering side's candidates, and the
//! offering side's candidates once it has the answer. Instead of ICE and the
//! handshake, when the answering side has the offering side's candidates the
//! network hands both sides the ends of a [`loopback_pair`], after the time
//! the path takes ([`FakeP2pConfig`]) and on the path the route between the
//! two devices allows ([`FakeRoute`]). A device can be without a relay
//! ([`FakeP2p::set_relay`]); then it has no channel when either side asks for
//! relays only.
//!
//! Each connector reads its signaling in a background task: on the tokio
//! runtime, or wherever [`FakeP2p::with_spawner`] says.

use std::collections::{HashMap, HashSet};
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

use async_trait::async_trait;
use futures::future::{AbortHandle, BoxFuture, abortable, select};
use futures::stream::BoxStream;
use futures::{FutureExt, StreamExt};
use tokio::sync::Notify;
use tokio::sync::futures::Notified;
use usir_types::error::codes as common_codes;
use usir_types::matrix::DeviceTarget;
use usir_types::signaling::{
    Bye, ByeReason, Candidates, HandshakeNonce, IncomingSignal, SessionDescription, SessionId, Signal, SignalBody,
    Signaling,
};
use usir_types::transport::{ConnectAttempt, ConnectRequest, ConnectTimings, Connector, codes};
use usir_types::{Clock, ConnectionKind, ErrorKind, MasterKey, Result, Rng, RoomId, Timestamp, Transport, UsirError};

use super::{LinkConditions, LoopbackLink, loopback_pair};

/// The connection description the fake sends in offers and answers.
pub const FAKE_SDP: &str = "v=0\r\no=- 0 0 IN IP4 0.0.0.0\r\ns=usir-fake\r\nt=0 0\r\n";

/// The host candidate the fake sends unless relays only are allowed.
pub const FAKE_HOST_CANDIDATE: &str = "candidate:1 1 udp 2122260223 192.0.2.10 54321 typ host";

/// The relay candidate the fake always sends.
pub const FAKE_RELAY_CANDIDATE: &str = "candidate:2 1 udp 41885439 198.51.100.7 49160 typ relay raddr 0.0.0.0 rport 0";

/// Which paths work between two devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FakeRoute {
    /// Direct candidates work, and so do the relays.
    Open,
    /// Only the relays work, as between two symmetric NATs.
    RelayOnly,
    /// Nothing works.
    Blocked,
}

/// How long the paths take to come up, measured on the network's clock
/// from the answering side having the offering side's candidates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FakeP2pConfig {
    /// A direct channel. Zero by default.
    pub direct_time: Duration,
    /// A relayed channel. Zero by default.
    pub relay_time: Duration,
    /// Until a blocked route fails. Zero by default.
    pub blocked_time: Duration,
    /// How long an attempt may take from its start until the channel is
    /// up: 30 seconds.
    pub attempt_lifetime: Duration,
    /// How long each frame is on its way, on a channel paired from now on
    /// ([`LinkConditions::delay`]). Zero by default.
    pub delay: Duration,
    /// How fast files go on such a channel ([`LinkConditions::speed`]).
    /// `None` by default.
    pub file_speed: Option<u64>,
}

impl Default for FakeP2pConfig {
    fn default() -> Self {
        Self {
            direct_time: Duration::ZERO,
            relay_time: Duration::ZERO,
            blocked_time: Duration::ZERO,
            attempt_lifetime: Duration::from_secs(30),
            delay: Duration::ZERO,
            file_speed: None,
        }
    }
}

/// The network between the connectors of a test. Clones share it.
#[derive(Clone)]
pub struct FakeP2p {
    shared: Arc<NetworkShared>,
}

struct NetworkShared {
    state: Mutex<NetworkState>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    spawn: Box<dyn Fn(BoxFuture<'static, ()>) + Send + Sync>,
}

struct NetworkState {
    config: FakeP2pConfig,
    routes: HashMap<(DeviceTarget, DeviceTarget), FakeRoute>,
    /// The devices whose server has no relay.
    without_relay: HashSet<DeviceTarget>,
    sessions: HashMap<SessionId, Session>,
}

#[derive(Default)]
struct Session {
    offerer: Option<Arc<AttemptShared>>,
    answerer: Option<Arc<AttemptShared>>,
    link: Option<LoopbackLink>,
    paired: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl FakeP2p {
    /// A network on `clock` (use `ManualClock`); session IDs, nonces and the
    /// losses of the loopback links draw from `rng` (use `SeededRng`). Its
    /// connectors need a tokio runtime.
    pub fn new(clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> Self {
        Self::with_spawner(clock, rng, |task| drop(tokio::spawn(task)))
    }

    /// The same for a test that runs without tokio: `spawn` runs the
    /// background task of each connector.
    pub fn with_spawner(
        clock: Arc<dyn Clock>,
        rng: Arc<dyn Rng>,
        spawn: impl Fn(BoxFuture<'static, ()>) + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(NetworkShared {
                state: Mutex::new(NetworkState {
                    config: FakeP2pConfig::default(),
                    routes: HashMap::new(),
                    without_relay: HashSet::new(),
                    sessions: HashMap::new(),
                }),
                clock,
                rng,
                spawn: Box::new(spawn),
            }),
        }
    }

    /// The connector of device `me`, signaling through `signaling`. Starts
    /// reading the signaling at once, so nothing that arrives later is
    /// missed.
    pub fn connector(&self, me: DeviceTarget, signaling: Arc<dyn Signaling>) -> FakeConnector {
        let signals = signaling.subscribe();
        let inner = Arc::new(ConnectorInner {
            network: self.clone(),
            me,
            signaling,
            attempts: Mutex::new(HashMap::new()),
            driver: Mutex::new(None),
        });
        let (driver, handle) = abortable(drive(Arc::downgrade(&inner), signals));
        *lock(&inner.driver) = Some(handle);
        (self.shared.spawn)(driver.map(drop).boxed());
        FakeConnector { inner }
    }

    /// The configuration as it is now.
    pub fn config(&self) -> FakeP2pConfig {
        lock(&self.shared.state).config
    }

    /// The configuration for channels paired from now on.
    pub fn set_config(&self, config: FakeP2pConfig) {
        lock(&self.shared.state).config = config;
    }

    /// Which paths work between `a` and `b`, both ways. [`FakeRoute::Open`]
    /// until set.
    pub fn set_route(&self, a: &DeviceTarget, b: &DeviceTarget, route: FakeRoute) {
        let mut state = lock(&self.shared.state);
        state.routes.insert((a.clone(), b.clone()), route);
        state.routes.insert((b.clone(), a.clone()), route);
    }

    /// Whether the server of `device` has a relay for it. It has until set.
    pub fn set_relay(&self, device: &DeviceTarget, has: bool) {
        let without = &mut lock(&self.shared.state).without_relay;
        if has {
            without.remove(device);
        } else {
            without.insert(device.clone());
        }
    }

    fn has_relay(&self, device: &DeviceTarget) -> bool {
        !lock(&self.shared.state).without_relay.contains(device)
    }

    /// The link of the channel of `session`, once both sides were paired:
    /// to break it, delay it or read its counters.
    pub fn link(&self, session: &SessionId) -> Option<LoopbackLink> {
        lock(&self.shared.state).sessions.get(session)?.link.clone()
    }

    /// The links of the channels that `device` has or had an end of.
    pub fn links_of(&self, device: &DeviceTarget) -> Vec<LoopbackLink> {
        self.links_with(&[device])
    }

    /// The links of the channels that there are or were between two devices.
    pub fn links_between(&self, a: &DeviceTarget, b: &DeviceTarget) -> Vec<LoopbackLink> {
        self.links_with(&[a, b])
    }

    /// While `stalled`, nothing arrives of what `device` sends on the channels
    /// that it has now ([`LoopbackLink::stall`]).
    pub fn stall(&self, device: &DeviceTarget, stalled: bool) {
        for session in lock(&self.shared.state).sessions.values() {
            let sides = [&session.offerer, &session.answerer].into_iter().enumerate();
            for (side, _) in sides.filter(|(_, end)| end.as_ref().is_some_and(|end| end.me == *device)) {
                session.link.iter().for_each(|link| link.stall(side, stalled));
            }
        }
    }

    fn links_with(&self, devices: &[&DeviceTarget]) -> Vec<LoopbackLink> {
        let state = lock(&self.shared.state);
        let has_end = |session: &Session, device: &DeviceTarget| {
            let mut sides = [&session.offerer, &session.answerer].into_iter().flatten();
            sides.any(|side| side.me == *device)
        };
        let sessions = state.sessions.values();
        sessions
            .filter(|session| devices.iter().all(|device| has_end(session, device)))
            .filter_map(|session| session.link.clone())
            .collect()
    }

    /// The sessions so far that both sides took part in, paired or not.
    pub fn sessions(&self) -> Vec<SessionId> {
        let state = lock(&self.shared.state);
        let mut sessions: Vec<_> = state
            .sessions
            .iter()
            .filter(|(_, s)| s.offerer.is_some() && s.answerer.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        sessions.sort();
        sessions
    }

    fn register(&self, attempt: &Arc<AttemptShared>) {
        let mut state = lock(&self.shared.state);
        let session = state.sessions.entry(attempt.session_id.clone()).or_default();
        match attempt.role {
            Role::Offerer => session.offerer = Some(attempt.clone()),
            Role::Answerer => session.answerer = Some(attempt.clone()),
        }
    }

    /// Both sides have what they need: plan the channel on the route
    /// between them.
    fn pair(&self, session_id: &SessionId) {
        let now = self.shared.clock.now();
        let mut guard = lock(&self.shared.state);
        let state = &mut *guard;
        let Some(session) = state.sessions.get_mut(session_id) else {
            return;
        };
        let (Some(offerer), Some(answerer)) = (session.offerer.clone(), session.answerer.clone()) else {
            return;
        };
        if session.paired {
            return;
        }
        session.paired = true;
        let route = state
            .routes
            .get(&(offerer.me.clone(), answerer.me.clone()))
            .copied()
            .unwrap_or(FakeRoute::Open);
        let relay_only = offerer.relay_only() || answerer.relay_only();
        // One relay is enough unless both sides use nothing else.
        let relay = [&offerer, &answerer].map(|side| !state.without_relay.contains(&side.me));
        let relayed = if relay_only {
            relay == [true; 2]
        } else {
            relay != [false; 2]
        };
        let kind = match (route, relay_only) {
            (FakeRoute::Open, false) => Some(ConnectionKind::Direct),
            (FakeRoute::RelayOnly, _) | (FakeRoute::Open, true) if relayed => Some(ConnectionKind::Relayed),
            _ => None,
        };
        let Some(kind) = kind else {
            let due = now.saturating_add(state.config.blocked_time);
            let failed = UsirError::new(ErrorKind::Network, codes::CONNECT_FAILED, "no path between the devices");
            offerer.plan(due, Err(failed.clone()));
            answerer.plan(due, Err(failed));
            return;
        };
        let delay = match kind {
            ConnectionKind::Direct => state.config.direct_time,
            ConnectionKind::Relayed => state.config.relay_time,
        };
        let (a, b, link) = loopback_pair(self.shared.clock.clone(), self.shared.rng.clone());
        link.set_connection_kind(kind);
        link.set_conditions(LinkConditions {
            delay: state.config.delay,
            speed: state.config.file_speed,
            ..LinkConditions::default()
        });
        session.link = Some(link.clone());
        let due = now.saturating_add(delay);
        offerer.plan(
            due,
            Ok(Channel {
                transport: Arc::new(a),
                link: link.clone(),
                kind,
            }),
        );
        answerer.plan(
            due,
            Ok(Channel {
                transport: Arc::new(b),
                link,
                kind,
            }),
        );
    }
}

/// The connector of one device of a [`FakeP2p`]. Clones are the same
/// connector; its background task stops when the last clone is dropped.
#[derive(Clone)]
pub struct FakeConnector {
    inner: Arc<ConnectorInner>,
}

struct ConnectorInner {
    network: FakeP2p,
    me: DeviceTarget,
    signaling: Arc<dyn Signaling>,
    attempts: Mutex<HashMap<SessionId, Arc<AttemptShared>>>,
    driver: Mutex<Option<AbortHandle>>,
}

impl Drop for ConnectorInner {
    fn drop(&mut self) {
        if let Some(driver) = lock(&self.driver).take() {
            driver.abort();
        }
    }
}

async fn drive(inner: Weak<ConnectorInner>, mut signals: BoxStream<'static, IncomingSignal>) {
    while let Some(incoming) = signals.next().await {
        let Some(inner) = inner.upgrade() else {
            return;
        };
        inner.handle(incoming).await;
    }
}

impl ConnectorInner {
    /// Answers, candidates and byes for this connector's sessions, from the
    /// peer of the session. Offers are for the direct-chat engine, which
    /// decides whether to accept them.
    async fn handle(&self, incoming: IncomingSignal) {
        let Some(session_id) = incoming.signal.body.session_id() else {
            return;
        };
        let Some(attempt) = lock(&self.attempts).get(session_id).cloned() else {
            return;
        };
        if incoming.sender_target() != attempt.peer
            || !incoming.is_signed_by(&attempt.master_key)
            || incoming.signal.room_id != attempt.room_id
        {
            return;
        }
        match (&incoming.signal.body, attempt.role) {
            (SignalBody::Answer(answer), Role::Offerer) => match attempt.on_answer(answer.relay_only) {
                AnswerOutcome::Accepted => {
                    let relay = self.network.has_relay(&self.me);
                    if attempt.relay_only() && !relay {
                        // Only the peer asked for relays.
                        return attempt.end(no_relay(), ByeReason::FAILED).await;
                    }
                    // Only now, with the peer's consent, the candidates.
                    let body = SignalBody::Candidates(Candidates {
                        session_id: attempt.session_id.clone(),
                        candidates: fake_candidates(attempt.relay_only(), relay),
                        end: true,
                    });
                    if let Err(err) = attempt.send(body).await {
                        attempt.fail(err);
                    }
                }
                AnswerOutcome::TooLate => {
                    let body = SignalBody::Bye(Bye {
                        session_id: attempt.session_id.clone(),
                        reason: ByeReason::TIMEOUT,
                    });
                    // Best effort: the peer's attempt times out anyway.
                    let _ = attempt.send(body).await;
                }
                AnswerOutcome::Ignored => {}
            },
            (SignalBody::Candidates(candidates), Role::Answerer) if candidates.end => {
                self.network.pair(&attempt.session_id);
            }
            (SignalBody::Bye(bye), _) => {
                attempt.fail(UsirError::new(
                    ErrorKind::Unavailable,
                    codes::PEER_LEFT,
                    format!("the peer ended the session: {}", bye.reason),
                ));
            }
            _ => {}
        }
    }

    fn new_attempt(
        &self,
        role: Role,
        session_id: SessionId,
        room_id: RoomId,
        peer: DeviceTarget,
        master_key: MasterKey,
        relay_only: bool,
    ) -> Arc<AttemptShared> {
        let shared = &self.network.shared;
        let now = shared.clock.now();
        let lifetime = lock(&shared.state).config.attempt_lifetime;
        let answered = role == Role::Answerer;
        let attempt = Arc::new(AttemptShared {
            role,
            session_id: session_id.clone(),
            room_id,
            me: self.me.clone(),
            peer,
            master_key,
            clock: shared.clock.clone(),
            signaling: self.signaling.clone(),
            state: Mutex::new(AttemptState {
                timings: ConnectTimings {
                    started: now,
                    answered: answered.then_some(now),
                    // The fake has its candidates at once.
                    gathered: Some(now),
                    connected: None,
                    kind: None,
                },
                relay_only,
                answered,
                expired: false,
                // Set from the offer's expiry once it is sent.
                answer_deadline: Timestamp::from_millis(i64::MAX),
                deadline: now.saturating_add(lifetime),
                planned: None,
                outcome: None,
            }),
            changed: Notify::new(),
            silent: AtomicBool::new(false),
        });
        lock(&self.attempts).insert(session_id, attempt.clone());
        self.network.register(&attempt);
        attempt
    }

    fn forget(&self, session_id: &SessionId) {
        lock(&self.attempts).remove(session_id);
    }
}

/// The candidates of a device that has a `relay` or not.
fn fake_candidates(relay_only: bool, relay: bool) -> Vec<String> {
    let host = (!relay_only).then_some(FAKE_HOST_CANDIDATE);
    let relay = relay.then_some(FAKE_RELAY_CANDIDATE);
    host.into_iter().chain(relay).map(str::to_owned).collect()
}

fn no_relay() -> UsirError {
    UsirError::new(ErrorKind::Network, codes::CONNECT_FAILED, "no relay is available")
}

fn unreachable(peer: &DeviceTarget) -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        codes::UNREACHABLE,
        format!("signaling cannot reach device {} of {}", peer.device_id, peer.user_id),
    )
}

#[async_trait]
impl Connector for FakeConnector {
    async fn connect(&self, request: ConnectRequest) -> Result<Arc<dyn ConnectAttempt>> {
        let inner = &self.inner;
        if request.relay_only && !inner.network.has_relay(&inner.me) {
            return Err(no_relay());
        }
        let shared = &inner.network.shared;
        let session_id = SessionId::generate(shared.clock.now(), &*shared.rng);
        let nonce = HandshakeNonce::generate(&*shared.rng);
        let attempt = inner.new_attempt(
            Role::Offerer,
            session_id.clone(),
            request.room_id.clone(),
            request.peer.clone(),
            request.master_key.clone(),
            request.relay_only,
        );
        let body = SignalBody::Offer(SessionDescription {
            session_id: session_id.clone(),
            sdp: FAKE_SDP.to_owned(),
            nonce,
            relay_only: request.relay_only,
        });
        let sent = match attempt.send(body).await {
            Ok(sent) => sent,
            Err(err) => {
                inner.forget(&session_id);
                attempt.fail(err.clone());
                return Err(err);
            }
        };
        // The phone's clock need not show the same as the network's.
        let valid_for = sent.expires.saturating_duration_since(sent.sent);
        attempt.lock().answer_deadline = shared.clock.now().saturating_add(valid_for);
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
        if !offer.is_signed_by(master_key) {
            return Err(unreachable(&offer.sender_target()));
        }
        let inner = &self.inner;
        if lock(&inner.attempts).contains_key(&description.session_id) {
            return Err(UsirError::invalid_input("this offer was accepted already"));
        }
        let relay_only = relay_only || description.relay_only;
        let attempt = inner.new_attempt(
            Role::Answerer,
            description.session_id.clone(),
            offer.signal.room_id.clone(),
            offer.sender_target(),
            master_key.clone(),
            relay_only,
        );
        let relay = inner.network.has_relay(&inner.me);
        if relay_only && !relay {
            inner.forget(&description.session_id);
            attempt.end(no_relay(), ByeReason::FAILED).await;
            return Err(no_relay());
        }
        let shared = &inner.network.shared;
        let answer = SignalBody::Answer(SessionDescription {
            session_id: description.session_id.clone(),
            sdp: FAKE_SDP.to_owned(),
            nonce: HandshakeNonce::generate(&*shared.rng),
            relay_only,
        });
        let candidates = SignalBody::Candidates(Candidates {
            session_id: description.session_id.clone(),
            candidates: fake_candidates(relay_only, relay),
            end: true,
        });
        for body in [answer, candidates] {
            if let Err(err) = attempt.send(body).await {
                inner.forget(&description.session_id);
                attempt.fail(err.clone());
                return Err(err);
            }
        }
        Ok(attempt)
    }

    fn forget(&self, room_id: &RoomId) {
        for attempt in lock(&self.inner.attempts).values() {
            if attempt.room_id == *room_id {
                attempt.silent.store(true, Ordering::SeqCst);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Offerer,
    Answerer,
}

/// One side's end of a planned channel.
struct Channel {
    transport: Arc<dyn Transport>,
    /// To close both ends at once, without waiting.
    link: LoopbackLink,
    kind: ConnectionKind,
}

type Planned = Result<Channel>;

/// What became of an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnswerOutcome {
    /// The first answer, in time: go on.
    Accepted,
    /// The first answer to an offer that expired unanswered: tell the peer.
    TooLate,
    /// Another answer, or one to an attempt that this side cancelled.
    Ignored,
}

struct AttemptShared {
    role: Role,
    session_id: SessionId,
    room_id: RoomId,
    me: DeviceTarget,
    peer: DeviceTarget,
    /// The peer's registered master key: only a device it vouches for gets
    /// a signal of this attempt.
    master_key: MasterKey,
    clock: Arc<dyn Clock>,
    signaling: Arc<dyn Signaling>,
    state: Mutex<AttemptState>,
    changed: Notify,
    /// Not another word to the peer.
    silent: AtomicBool,
}

struct AttemptState {
    timings: ConnectTimings,
    relay_only: bool,
    answered: bool,
    /// The offer expired unanswered, and no answer came since.
    expired: bool,
    /// An answer later than this is too late: the offer expired.
    answer_deadline: Timestamp,
    /// The attempt fails if the channel is not up by then.
    deadline: Timestamp,
    /// What the network planned, and when it happens.
    planned: Option<(Timestamp, Planned)>,
    outcome: Option<Result<Arc<dyn Transport>>>,
}

fn timeout(what: &str) -> UsirError {
    UsirError::new(ErrorKind::Network, common_codes::TIMEOUT, what.to_owned())
}

fn cancelled() -> UsirError {
    UsirError::new(ErrorKind::Cancelled, common_codes::CANCELLED, "cancelled")
}

impl AttemptState {
    /// Moves the attempt on to `now`: a planned channel comes up, deadlines
    /// pass.
    fn settle(&mut self, now: Timestamp) {
        if self.outcome.is_some() {
            return;
        }
        if let Some((due, _)) = &self.planned
            && *due <= now
        {
            let (due, planned) = self.planned.take().expect("checked above");
            self.outcome = Some(planned.map(|channel| {
                self.timings.connected = Some(due);
                self.timings.kind = Some(channel.kind);
                channel.transport
            }));
        } else if !self.answered && now > self.answer_deadline {
            self.expired = true;
            self.outcome = Some(Err(timeout("the offer expired without an answer")));
        } else if now >= self.deadline {
            self.outcome = Some(Err(timeout("the channel did not come up in time")));
        }
    }

    /// When something may change by itself next.
    fn next_wake(&self) -> Timestamp {
        let mut wake = self.deadline;
        if let Some((due, _)) = &self.planned {
            wake = wake.min(*due);
        }
        if !self.answered {
            wake = wake.min(self.answer_deadline.saturating_add(Duration::from_millis(1)));
        }
        wake
    }

    /// Fails the attempt if it is not over, and closes a planned channel:
    /// the other side sees it close. Returns whether it failed it.
    fn fail(&mut self, err: UsirError) -> bool {
        if self.outcome.is_some() {
            return false;
        }
        if let Some((_, Ok(channel))) = self.planned.take() {
            channel.link.disconnect();
        }
        self.outcome = Some(Err(err));
        true
    }
}

impl AttemptShared {
    fn lock(&self) -> MutexGuard<'_, AttemptState> {
        lock(&self.state)
    }

    fn relay_only(&self) -> bool {
        self.lock().relay_only
    }

    /// Sends `body` to the peer; fails when the peer's device does not get
    /// it.
    async fn send(&self, body: SignalBody) -> Result<Signal> {
        if self.silent.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        let peer = std::slice::from_ref(&self.peer);
        let sent = self.signaling.send(peer, &self.master_key, &self.room_id, body).await?;
        if sent.report.failed.contains(&self.peer) {
            return Err(unreachable(&self.peer));
        }
        Ok(sent.signal)
    }

    fn on_answer(&self, relay_only: bool) -> AnswerOutcome {
        let outcome = {
            let now = self.clock.now();
            let mut state = self.lock();
            state.settle(now);
            if std::mem::take(&mut state.expired) {
                AnswerOutcome::TooLate
            } else if state.answered || state.outcome.is_some() {
                AnswerOutcome::Ignored
            } else {
                state.answered = true;
                state.timings.answered = Some(now);
                state.relay_only |= relay_only;
                AnswerOutcome::Accepted
            }
        };
        self.changed.notify_waiters();
        outcome
    }

    fn plan(&self, due: Timestamp, planned: Planned) {
        {
            let mut state = self.lock();
            if state.outcome.is_none() {
                state.planned = Some((due, planned));
            } else if let Ok(channel) = planned {
                channel.link.disconnect();
            }
        }
        self.changed.notify_waiters();
    }

    fn fail(&self, err: UsirError) {
        let now = self.clock.now();
        {
            let mut state = self.lock();
            state.settle(now);
            state.fail(err);
        }
        self.changed.notify_waiters();
    }

    /// Fails the attempt and tells the peer, unless it is over.
    async fn end(&self, err: UsirError, reason: ByeReason) {
        let now = self.clock.now();
        let failed = {
            let mut state = self.lock();
            state.settle(now);
            state.fail(err)
        };
        self.changed.notify_waiters();
        if failed {
            let body = SignalBody::Bye(Bye {
                session_id: self.session_id.clone(),
                reason,
            });
            // Best effort: the peer's attempt times out anyway.
            let _ = self.send(body).await;
        }
    }

    /// Waits until the attempt changed, or until `wake` on the clock.
    async fn wait(&self, changed: Pin<&mut Notified<'_>>, wake: Timestamp) {
        let sleep = self.clock.sleep(wake.saturating_duration_since(self.clock.now()));
        let _ = select(sleep, changed).await;
    }
}

#[async_trait]
impl ConnectAttempt for AttemptShared {
    fn session_id(&self) -> SessionId {
        self.session_id.clone()
    }

    fn peer(&self) -> DeviceTarget {
        self.peer.clone()
    }

    async fn answered(&self) -> Result<()> {
        loop {
            let mut changed = pin!(self.changed.notified());
            changed.as_mut().enable();
            let wake = {
                let now = self.clock.now();
                let mut state = self.lock();
                state.settle(now);
                if state.answered {
                    return Ok(());
                }
                if let Some(Err(err)) = &state.outcome {
                    return Err(err.clone());
                }
                state.next_wake()
            };
            self.wait(changed, wake).await;
        }
    }

    async fn connected(&self) -> Result<Arc<dyn Transport>> {
        loop {
            let mut changed = pin!(self.changed.notified());
            changed.as_mut().enable();
            let wake = {
                let now = self.clock.now();
                let mut state = self.lock();
                state.settle(now);
                match &state.outcome {
                    Some(Ok(transport)) => return Ok(transport.clone()),
                    Some(Err(err)) => return Err(err.clone()),
                    None => state.next_wake(),
                }
            };
            self.wait(changed, wake).await;
        }
    }

    async fn cancel(&self, reason: ByeReason) {
        self.end(cancelled(), reason).await;
    }

    fn timings(&self) -> ConnectTimings {
        let now = self.clock.now();
        let mut state = self.lock();
        state.settle(now);
        state.timings
    }
}

#[cfg(test)]
mod tests;
