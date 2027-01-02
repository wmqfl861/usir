// SPDX-License-Identifier: AGPL-3.0-only

//! One attempt: the answer, the candidates of both sides, the data channel
//! and the handshake, within the attempt's lifetime.

use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use async_trait::async_trait;
use futures::future::{BoxFuture, Either, OptionFuture, select};
use tokio::sync::{Notify, mpsc};
use tokio::task::AbortHandle;
use usir_types::error::codes as common_codes;
use usir_types::matrix::DeviceTarget;
use usir_types::signaling::{
    Bye, ByeReason, Candidates, HandshakeNonce, MAX_CANDIDATES, SentSignal, SessionId, SignalBody, Signaling,
};
use usir_types::transport::{ConnectAttempt, ConnectTimings, codes};
use usir_types::{Clock, ConnectionKind, ErrorKind, MasterKey, Result, Rng, RoomId, Timestamp, Transport, UsirError};
use webrtc::peer_connection::RTCPeerConnectionState;

use super::channel::{RawChannel, watch};
use super::peer::{Peer, PeerEvent, fingerprint, has_relay, hiding_related_address, remote_candidate_allowed};
use super::{
    IceServerSource, MAX_REMOTE_CANDIDATES, SESSION_MEMORY, Servers, Sessions, connect_failed, lock, unreachable,
    with_relay,
};
use crate::session::{self, Binding, Endpoint};

#[cfg(test)]
mod tests;

/// The side of an attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    /// Sent the offer; starts the handshake.
    Offerer,
    /// Answered it.
    Answerer,
}

/// One attempt, shared by its task, the connector and the caller.
pub(super) struct Attempt {
    pub(super) role: Role,
    pub(super) session_id: SessionId,
    pub(super) room_id: RoomId,
    pub(super) peer: DeviceTarget,
    /// The peer's registered master key: only a device it vouches for gets
    /// a signal of this attempt.
    pub(super) master_key: MasterKey,
    clock: Arc<dyn Clock>,
    signaling: Arc<dyn Signaling>,
    sessions: Weak<Mutex<Sessions>>,
    /// The channel must be up by this uptime of this phone.
    deadline: Duration,
    /// Answers, candidates and byes from the peer, for the task.
    inputs: mpsc::UnboundedSender<SignalBody>,
    state: Mutex<State>,
    changed: Notify,
    task: Mutex<Option<AbortHandle>>,
    /// The peer connection while the attempt runs, to close it on cancel.
    connection: Mutex<Option<Arc<Peer>>>,
    /// Not another word to the peer.
    silent: AtomicBool,
}

struct State {
    timings: ConnectTimings,
    answered: bool,
    outcome: Option<Result<Arc<dyn Transport>>>,
}

/// What the task of an attempt works with.
pub(super) struct Running {
    pub(super) peer: Arc<Peer>,
    pub(super) events: mpsc::UnboundedReceiver<PeerEvent>,
    pub(super) inputs: mpsc::UnboundedReceiver<SignalBody>,
    /// The STUN and TURN servers, once they are known.
    pub(super) servers: Servers,
    /// Where they come from.
    pub(super) source: Arc<dyn IceServerSource>,
    pub(super) rng: Arc<dyn Rng>,
    pub(super) loopback: bool,
}

/// What the side that offered keeps until the answer comes.
pub(super) struct Offered {
    /// The offer, applied only once the answer is there.
    pub(super) sdp: String,
    pub(super) nonce: HandshakeNonce,
    /// This device and its certificate.
    pub(super) own: Endpoint,
    /// This side's own wish.
    pub(super) relay_only: bool,
    /// The offer's expiry, as the uptime of this phone: an answer must come by
    /// then.
    pub(super) answer_deadline: Duration,
    /// How long the session is remembered after the offer expired.
    pub(super) expired_memory: Duration,
}

/// What the side that answered has to apply once it knows the servers.
pub(super) struct Answered {
    /// The answer that went out.
    pub(super) sdp: String,
    /// Either side asked for relays only.
    pub(super) relay_only: bool,
    pub(super) binding: Binding,
}

/// What both sides know once the offer is answered.
struct Agreed {
    relay_only: bool,
    binding: Binding,
    /// A relay is among the servers.
    relay: bool,
    /// Candidates of the peer that came before its answer.
    early: Vec<Candidates>,
}

fn timeout(what: &str) -> UsirError {
    UsirError::new(ErrorKind::Network, common_codes::TIMEOUT, what.to_owned())
}

/// Completes once the uptime is `wake` or more, whatever the user does to the
/// clock until then. A sleep counts its duration from its first poll, so one
/// that starts while the clock moves on (a manual clock in tests moves at any
/// moment, from another thread) would end late; then another one starts.
async fn sleep_until(clock: &dyn Clock, wake: Duration) {
    loop {
        let before = clock.uptime();
        if before >= wake {
            return;
        }
        let mut sleep = pin!(clock.sleep(wake.saturating_sub(before)));
        if futures::poll!(sleep.as_mut()).is_pending() && clock.uptime() == before {
            sleep.await;
        }
    }
}

fn cancelled() -> UsirError {
    UsirError::new(ErrorKind::Cancelled, common_codes::CANCELLED, "cancelled")
}

fn peer_left(reason: &ByeReason) -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        codes::PEER_LEFT,
        format!("the peer ended the session: {reason}"),
    )
}

impl Attempt {
    #[allow(clippy::too_many_arguments, reason = "a private constructor of plain fields")]
    pub(super) fn new(
        role: Role,
        session_id: SessionId,
        room_id: RoomId,
        peer: DeviceTarget,
        master_key: MasterKey,
        started: Timestamp,
        deadline: Duration,
        clock: Arc<dyn Clock>,
        signaling: Arc<dyn Signaling>,
        sessions: Weak<Mutex<Sessions>>,
    ) -> (Self, mpsc::UnboundedReceiver<SignalBody>) {
        let (inputs, receiver) = mpsc::unbounded_channel();
        let attempt = Self {
            role,
            session_id,
            room_id,
            peer,
            master_key,
            clock,
            signaling,
            sessions,
            deadline,
            inputs,
            state: Mutex::new(State {
                timings: ConnectTimings {
                    started,
                    ..ConnectTimings::default()
                },
                answered: false,
                outcome: None,
            }),
            changed: Notify::new(),
            task: Mutex::new(None),
            connection: Mutex::new(None),
            silent: AtomicBool::new(false),
        };
        (attempt, receiver)
    }

    /// Passes a signal of the peer about this session to the task.
    pub(super) fn deliver(&self, body: SignalBody) {
        let _ = self.inputs.send(body);
    }

    /// Runs the attempt's task on `connection`.
    pub(super) fn start(&self, connection: Arc<Peer>, task: impl Future<Output = ()> + Send + 'static) {
        *lock(&self.connection) = Some(connection);
        let task = tokio::spawn(task);
        *lock(&self.task) = Some(task.abort_handle());
    }

    /// Ends the attempt with `outcome` unless it is over. Returns whether it
    /// did.
    pub(super) fn settle(&self, outcome: Result<Arc<dyn Transport>>) -> bool {
        let now = self.clock.now();
        let settled = {
            let mut state = lock(&self.state);
            if state.outcome.is_some() {
                false
            } else {
                if let Ok(transport) = &outcome {
                    state.timings.connected = Some(now);
                    state.timings.kind = Some(transport.connection_kind());
                }
                state.outcome = Some(outcome);
                true
            }
        };
        self.changed.notify_waiters();
        settled
    }

    /// The offer was answered: received it, or sent it.
    pub(super) fn mark_answered(&self) {
        let now = self.clock.now();
        {
            let mut state = lock(&self.state);
            state.answered = true;
            state.timings.answered.get_or_insert(now);
        }
        self.changed.notify_waiters();
    }

    fn mark_gathered(&self) {
        let now = self.clock.now();
        lock(&self.state).timings.gathered.get_or_insert(now);
    }

    fn is_over(&self) -> bool {
        lock(&self.state).outcome.is_some()
    }

    /// Fails the attempt unless it is over, closes the peer connection and
    /// tells the peer with a bye if `bye` says why. `expired`: the offer
    /// expired unanswered, so a late answer gets a bye.
    async fn fail(&self, err: UsirError, bye: Option<ByeReason>, expired: Option<Duration>) {
        if !self.settle(Err(err)) {
            return;
        }
        // Before closing, which takes a while: the signals of the peer that
        // come in from now on are the connector's, which answers a late
        // answer with a bye.
        self.end(expired);
        let connection = lock(&self.connection).take();
        if let Some(connection) = connection {
            connection.close().await;
        }
        if let Some(reason) = bye {
            self.bye(reason).await;
        }
    }

    /// Hands out the channel unless the attempt is over. Returns whether it
    /// did.
    fn succeed(&self, transport: Arc<dyn Transport>) -> bool {
        if !self.settle(Ok(transport)) {
            return false;
        }
        lock(&self.connection).take();
        self.end(None);
        true
    }

    /// Forgets the attempt in the connector. `expired`: how long to
    /// remember an offer of this side that expired unanswered. An offer
    /// this side accepted is always remembered, so it is accepted once.
    fn end(&self, expired: Option<Duration>) {
        let now = self.clock.uptime();
        let memory = match self.role {
            Role::Offerer => expired,
            Role::Answerer => Some(SESSION_MEMORY),
        };
        if let Some(sessions) = self.sessions.upgrade() {
            lock(&sessions).end(self, memory.map(|memory| now.saturating_add(memory)), now);
        }
    }

    /// After the offer expired and the attempt ended: answers with a bye an
    /// answer that came in just before it ended. The connector answers the
    /// later ones; the peer gets one bye either way.
    async fn refuse_late_answer(&self, inputs: &mut mpsc::UnboundedReceiver<SignalBody>) {
        let mut late = false;
        while let Ok(input) = inputs.try_recv() {
            late |= matches!(input, SignalBody::Answer(_));
        }
        let first = late
            && self
                .sessions
                .upgrade()
                .is_some_and(|sessions| lock(&sessions).expired.remove(&self.session_id).is_some());
        if first {
            self.bye(ByeReason::TIMEOUT).await;
        }
    }

    /// From now on this attempt sends nothing.
    pub(super) fn fall_silent(&self) {
        self.silent.store(true, Ordering::SeqCst);
    }

    /// Best effort: the peer's attempt times out anyway.
    pub(super) async fn bye(&self, reason: ByeReason) {
        let body = SignalBody::Bye(Bye {
            session_id: self.session_id.clone(),
            reason,
        });
        let _ = self.send(body).await;
    }

    /// Sends `body` to the peer; fails when the peer's device does not get
    /// it.
    pub(super) fn send(&self, body: SignalBody) -> BoxFuture<'static, Result<SentSignal>> {
        if self.silent.load(Ordering::SeqCst) {
            return Box::pin(std::future::ready(Err(cancelled())));
        }
        let (signaling, peer) = (self.signaling.clone(), self.peer.clone());
        let (master_key, room_id) = (self.master_key.clone(), self.room_id.clone());
        Box::pin(async move {
            let sent = signaling
                .send(std::slice::from_ref(&peer), &master_key, &room_id, body)
                .await?;
            if sent.report.failed.contains(&peer) {
                return Err(unreachable(&peer));
            }
            Ok(sent)
        })
    }
}

#[async_trait]
impl ConnectAttempt for Attempt {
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
            {
                let state = lock(&self.state);
                if state.answered {
                    return Ok(());
                }
                match &state.outcome {
                    Some(Err(err)) => return Err(err.clone()),
                    Some(Ok(_)) => return Ok(()),
                    None => {}
                }
            }
            changed.await;
        }
    }

    async fn connected(&self) -> Result<Arc<dyn Transport>> {
        loop {
            let mut changed = pin!(self.changed.notified());
            changed.as_mut().enable();
            if let Some(outcome) = &lock(&self.state).outcome {
                return outcome.clone();
            }
            changed.await;
        }
    }

    async fn cancel(&self, reason: ByeReason) {
        if !self.settle(Err(cancelled())) {
            return;
        }
        if let Some(task) = lock(&self.task).take() {
            task.abort();
        }
        self.end(None);
        let connection = lock(&self.connection).take();
        if let Some(connection) = connection {
            connection.close().await;
        }
        self.bye(reason).await;
    }

    fn timings(&self) -> ConnectTimings {
        lock(&self.state).timings
    }
}

/// The task of the side that offered: waits for the answer until the offer
/// expires, then applies both descriptions and connects.
pub(super) async fn offered(attempt: Arc<Attempt>, mut running: Running, offered: Offered) {
    let mut early = Vec::new();
    let answer = loop {
        // Too late only after the expiry, as for every other signal.
        let wake = offered.answer_deadline.saturating_add(Duration::from_millis(1));
        let received = {
            let sleep = pin!(sleep_until(&*attempt.clock, wake));
            match select(pin!(running.inputs.recv()), sleep).await {
                Either::Left((input, _)) => Some(input),
                Either::Right(_) => None,
            }
        };
        let Some(input) = received else {
            let err = timeout("the offer expired without an answer");
            attempt.fail(err, None, Some(offered.expired_memory)).await;
            return attempt.refuse_late_answer(&mut running.inputs).await;
        };
        match input {
            Some(SignalBody::Answer(answer)) => break answer,
            Some(SignalBody::Candidates(candidates)) => early.push(candidates),
            Some(SignalBody::Bye(bye)) => return attempt.fail(peer_left(&bye.reason), None, None).await,
            Some(_) => {}
            // The attempt holds the sender: never while the task runs.
            None => return,
        }
    };
    attempt.mark_answered();
    let relay_only = offered.relay_only || answer.relay_only;
    let Some(their_fingerprint) = fingerprint(&answer.sdp) else {
        let err = connect_failed("the answer has no usable certificate fingerprint");
        return attempt.fail(err, Some(ByeReason::UNSUPPORTED), None).await;
    };
    let mut servers = (&mut running.servers).await;
    if relay_only {
        servers = match with_relay(servers) {
            Ok(servers) => servers,
            Err(err) => return attempt.fail(err, Some(ByeReason::FAILED), None).await,
        };
    }
    let relay = has_relay(&servers);
    let started = running
        .peer
        .start_offered(&offered.sdp, &answer.sdp, servers, relay_only)
        .await;
    if let Err(err) = started {
        return attempt.fail(err, Some(ByeReason::UNSUPPORTED), None).await;
    }
    let binding = Binding::WebRtc {
        room_id: attempt.room_id.clone(),
        session_id: attempt.session_id.clone(),
        offerer: offered.own,
        answerer: Endpoint {
            user_id: attempt.peer.user_id.clone(),
            device_id: attempt.peer.device_id.clone(),
            fingerprint: their_fingerprint,
        },
        offer_nonce: offered.nonce,
        answer_nonce: answer.nonce,
    };
    let agreed = Agreed {
        relay_only,
        binding,
        relay,
        early,
    };
    connect(attempt, running, agreed).await;
}

/// The task of the side that answered: applies its answer once it knows the
/// servers, and connects.
pub(super) async fn answered(attempt: Arc<Attempt>, mut running: Running, answered: Answered) {
    let Answered {
        sdp,
        relay_only,
        binding,
    } = answered;
    let servers = (&mut running.servers).await;
    let relay = has_relay(&servers);
    if let Err(err) = running.peer.start_answered(&sdp, servers, relay_only).await {
        return attempt.fail(err, Some(ByeReason::FAILED), None).await;
    }
    let agreed = Agreed {
        relay_only,
        binding,
        relay,
        early: Vec::new(),
    };
    connect(attempt, running, agreed).await;
}

/// The local candidates still to send, in batches: one is sent while the
/// previous one is on its way, so candidates that come quickly after each
/// other travel together.
#[derive(Default)]
struct Outgoing {
    pending: Vec<String>,
    total: usize,
    complete: bool,
    sent_end: bool,
}

impl Outgoing {
    fn push(&mut self, line: String) {
        if self.total < MAX_CANDIDATES {
            self.pending.push(line);
            self.total += 1;
        }
    }

    fn next_batch(&mut self, session_id: &SessionId) -> Option<SignalBody> {
        if self.sent_end || (self.pending.is_empty() && !self.complete) {
            return None;
        }
        let candidates = std::mem::take(&mut self.pending);
        let end = self.complete;
        self.sent_end = end;
        Some(SignalBody::Candidates(Candidates {
            session_id: session_id.clone(),
            candidates,
            end,
        }))
    }
}

/// What happened next while connecting.
enum Step {
    Up(Result<session::SecureTransport>),
    Event(Option<PeerEvent>),
    Input(Option<SignalBody>),
    Sent(Result<SentSignal>),
    Deadline,
}

/// Exchanges candidates until the data channel is open and the handshake
/// done, or the attempt fails.
async fn connect(attempt: Arc<Attempt>, mut running: Running, agreed: Agreed) {
    let Agreed {
        relay_only,
        binding,
        relay,
        early,
    } = agreed;
    let role = match attempt.role {
        Role::Offerer => session::Role::Initiator,
        Role::Answerer => session::Role::Responder,
    };
    let assumed = if relay_only {
        ConnectionKind::Relayed
    } else {
        ConnectionKind::Direct
    };
    let raw = Arc::new(RawChannel::new(running.peer.clone(), assumed));
    let state_changed = Arc::new(Notify::new());
    let up = {
        let (raw, peer, rng) = (raw.clone(), running.peer.clone(), running.rng.clone());
        let state_changed = state_changed.clone();
        async move {
            if !raw.opened().await {
                return Err(connect_failed("the data channel closed before it opened"));
            }
            let secure = session::secure(raw.clone(), &binding, role, None, rng).await?;
            // DTLS and SCTP are up before ICE has chosen a path, when they
            // went along with its checks, and so can this handshake be, for
            // the side that says its last word.
            let kind = loop {
                match peer.connection_kind().await {
                    Some(kind) => break kind,
                    None => state_changed.notified().await,
                }
            };
            raw.set_kind(kind);
            Ok(secure)
        }
    };
    let mut up = pin!(up);
    let mut remote = 0usize;
    for candidates in early {
        if let Err((err, bye)) = add_remote(&running.peer, running.loopback, &candidates, &mut remote).await {
            return attempt.fail(err, bye, None).await;
        }
    }
    let mut outgoing = Outgoing::default();
    let mut relay_is_silent = relay;
    let mut sending: Option<BoxFuture<'static, Result<SentSignal>>> = None;
    loop {
        if attempt.is_over() {
            return;
        }
        if sending.is_none()
            && let Some(body) = outgoing.next_batch(&attempt.session_id)
        {
            sending = Some(attempt.send(body));
        }
        let step = tokio::select! {
            biased;
            result = &mut up => Step::Up(result),
            event = running.events.recv() => Step::Event(event),
            input = running.inputs.recv() => Step::Input(input),
            Some(sent) = OptionFuture::from(sending.as_mut()), if sending.is_some() => Step::Sent(sent),
            () = sleep_until(&*attempt.clock, attempt.deadline) => Step::Deadline,
        };
        match step {
            Step::Up(Ok(secure)) => {
                let transport: Arc<dyn Transport> = Arc::new(secure);
                if attempt.succeed(transport.clone()) {
                    tokio::spawn(watch(Arc::downgrade(&raw), running.events, running.source));
                } else {
                    transport.close().await;
                }
                return;
            }
            // The channel is closed: the peer sees it and fails too.
            Step::Up(Err(err)) => return attempt.fail(err, None, None).await,
            Step::Event(Some(PeerEvent::Candidate { line, relay })) => {
                relay_is_silent &= !relay;
                if !relay_only {
                    outgoing.push(line);
                } else if relay {
                    outgoing.push(hiding_related_address(&line));
                }
            }
            Step::Event(Some(PeerEvent::GatheringComplete)) => {
                attempt.mark_gathered();
                if relay_is_silent {
                    running.source.did_not_work();
                }
                outgoing.complete = true;
                if outgoing.total == 0 {
                    let err = connect_failed(if relay_only {
                        "no relay candidate could be gathered"
                    } else {
                        "no candidate could be gathered"
                    });
                    return attempt.fail(err, Some(ByeReason::FAILED), None).await;
                }
            }
            Step::Event(Some(PeerEvent::State(RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed))) => {
                let err = connect_failed("no path between the devices worked");
                return attempt.fail(err, Some(ByeReason::FAILED), None).await;
            }
            Step::Event(Some(PeerEvent::State(_))) => state_changed.notify_one(),
            Step::Event(None) => {
                let err = connect_failed("the peer connection stopped");
                return attempt.fail(err, Some(ByeReason::FAILED), None).await;
            }
            Step::Input(Some(SignalBody::Candidates(candidates))) => {
                if let Err((err, bye)) = add_remote(&running.peer, running.loopback, &candidates, &mut remote).await {
                    return attempt.fail(err, bye, None).await;
                }
            }
            Step::Input(Some(SignalBody::Bye(bye))) => return attempt.fail(peer_left(&bye.reason), None, None).await,
            Step::Input(Some(_)) => {}
            Step::Input(None) => return,
            Step::Sent(result) => {
                sending = None;
                if let Err(err) = result {
                    return attempt.fail(err, None, None).await;
                }
            }
            Step::Deadline => {
                let err = timeout("the channel did not come up in time");
                return attempt.fail(err, Some(ByeReason::TIMEOUT), None).await;
            }
        }
    }
}

/// Adds the peer's candidates that may be used, up to
/// [`MAX_REMOTE_CANDIDATES`] in all. Fails once the peer said it has no more
/// and none of them could be used.
async fn add_remote(
    peer: &Peer,
    loopback: bool,
    candidates: &Candidates,
    added: &mut usize,
) -> std::result::Result<(), (UsirError, Option<ByeReason>)> {
    for line in &candidates.candidates {
        if *added >= MAX_REMOTE_CANDIDATES {
            break;
        }
        if remote_candidate_allowed(line, loopback) && peer.add_remote_candidate(line).await {
            *added += 1;
        }
    }
    if candidates.end && *added == 0 {
        let err = connect_failed("the peer has no usable candidate");
        return Err((err, Some(ByeReason::FAILED)));
    }
    Ok(())
}
