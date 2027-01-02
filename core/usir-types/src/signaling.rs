// SPDX-License-Identifier: AGPL-3.0-only

//! Signaling for direct connections.
//!
//! Defined by WP5: the messages that set up a [`crate::Transport`] between two
//! phones, and the "tell me when you are online" pair, carried as end-to-end
//! encrypted to-device messages in the format of C4
//! (`contracts/events/p2p/`):
//!
//! | Type | Body | Valid for |
//! | --- | --- | --- |
//! | `org.usir.p2p.offer` | [`SignalBody::Offer`]: the connection invitation, which is also the online probe | [`SignalingConfig::invite_validity`] |
//! | `org.usir.p2p.answer` | [`SignalBody::Answer`] | the same |
//! | `org.usir.p2p.candidates` | [`SignalBody::Candidates`] | the same |
//! | `org.usir.p2p.bye` | [`SignalBody::Bye`]: ends a session that is not up yet | the same |
//! | `org.usir.p2p.watch` | [`SignalBody::Watch`]: tell me when your app comes to the foreground | [`SignalingConfig::watch_validity`] |
//! | `org.usir.p2p.online` | [`SignalBody::Online`]: the answer to a watch | [`SignalingConfig::invite_validity`] |
//!
//! Every message carries the time it was sent and when it expires, by the
//! sender's clock. Implementations stamp what they send and drop what
//! arrives unless it is [fresh](Signal::arrived), so invitations that piled
//! up while a phone was offline never start a connection when it comes back.
//! Malformed messages are dropped too.
//!
//! A user can set the clock of a phone wrong, so every message says as well
//! what time it was on the sender's server, and a phone goes by the clock of
//! its own server when its own does not fit ([`Moment`]).
//!
//! Implementations do not check who sent a message. The direct-chat engine
//! in `usir-dm` drops signals from anyone but the registered peer of the
//! chat, and does not answer before the chat is accepted or after the peer
//! was blocked (C5).
//!
//! The real implementation is `usir_p2p::MatrixSignaling` over
//! [`crate::MatrixGateway`]; the fake is `usir_testkit::signaling`.

use std::borrow::Cow;
use std::fmt;
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::ids::string_id;
use crate::matrix::{DeviceTarget, ToDeviceReport};
use crate::{DeviceId, DeviceKey, MasterKey, Moment, Result, Rng, RoomId, Timestamp, UserId};

/// The to-device event types of signaling (C4, third group).
pub mod event_types {
    /// [`super::SignalBody::Offer`].
    pub const OFFER: &str = "org.usir.p2p.offer";
    /// [`super::SignalBody::Answer`].
    pub const ANSWER: &str = "org.usir.p2p.answer";
    /// [`super::SignalBody::Candidates`].
    pub const CANDIDATES: &str = "org.usir.p2p.candidates";
    /// [`super::SignalBody::Bye`].
    pub const BYE: &str = "org.usir.p2p.bye";
    /// [`super::SignalBody::Watch`].
    pub const WATCH: &str = "org.usir.p2p.watch";
    /// [`super::SignalBody::Online`].
    pub const ONLINE: &str = "org.usir.p2p.online";

    /// All of them.
    pub const ALL: &[&str] = &[OFFER, ANSWER, CANDIDATES, BYE, WATCH, ONLINE];
}

/// The largest connection description, in characters (C4 schema).
pub const MAX_SDP_CHARS: usize = 65_536;

/// The largest candidate line, in characters (C4 schema).
pub const MAX_CANDIDATE_CHARS: usize = 1_024;

/// The most candidates in one [`SignalBody::Candidates`] message. Not in
/// the C4 schema; a phone has a handful of candidates, so more is an error.
pub const MAX_CANDIDATES: usize = 64;

string_id!(
    /// One signaling session: an offer and everything that follows it. A
    /// lowercase hyphenated UUID version 7 chosen by the side that sends the
    /// offer.
    SessionId
);

impl SessionId {
    /// A new session ID for an offer sent at `now`, random part from `rng`.
    pub fn generate(now: Timestamp, rng: &dyn Rng) -> Self {
        let mut random = [0u8; 10];
        rng.fill_bytes(&mut random);
        let millis = u64::try_from(now.as_millis()).unwrap_or(0);
        let uuid = uuid::Builder::from_unix_timestamp_millis(millis, &random).into_uuid();
        Self::new(uuid.hyphenated().to_string())
    }

    /// Whether it is a lowercase hyphenated UUID version 7, as C4 requires.
    pub fn is_well_formed(&self) -> bool {
        is_uuid_v7(self.as_str())
    }
}

fn is_uuid_v7(text: &str) -> bool {
    match uuid::Uuid::parse_str(text) {
        Ok(uuid) => uuid.get_version_num() == 7 && uuid.hyphenated().to_string() == text,
        Err(_) => false,
    }
}

/// The 32 random bytes each side contributes to the pre-shared key of the
/// handshake on the channel (C5). Secret: `Debug` hides it and it is
/// zeroized when dropped.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct HandshakeNonce([u8; HandshakeNonce::LEN]);

impl HandshakeNonce {
    /// Its length in bytes.
    pub const LEN: usize = 32;

    /// A new random nonce. `rng` must be cryptographically secure outside
    /// tests.
    pub fn generate(rng: &dyn Rng) -> Self {
        let mut bytes = [0u8; Self::LEN];
        rng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// Wraps the bytes.
    pub fn from_bytes(bytes: [u8; Self::LEN]) -> Self {
        Self(bytes)
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8; Self::LEN] {
        &self.0
    }

    /// Unpadded base64url, as in C4.
    pub fn to_base64url(&self) -> String {
        base64url::encode(&self.0)
    }

    /// Parses unpadded base64url of exactly 32 bytes.
    pub fn from_base64url(text: &str) -> Option<Self> {
        let bytes = base64url::decode(text)?;
        let bytes: [u8; Self::LEN] = bytes.try_into().ok()?;
        Some(Self(bytes))
    }
}

impl fmt::Debug for HandshakeNonce {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HandshakeNonce(<hidden>)")
    }
}

/// Why a session ended before it was up, the `reason` of
/// `org.usir.p2p.bye`: a code of up to 32 lowercase letters, digits and
/// underscores, starting with a letter. Receivers treat unknown codes like
/// [`ByeReason::CANCELLED`].
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ByeReason(Cow<'static, str>);

impl ByeReason {
    /// The sender gave up waiting.
    pub const TIMEOUT: Self = Self(Cow::Borrowed("timeout"));
    /// The sender no longer needs the connection.
    pub const CANCELLED: Self = Self(Cow::Borrowed("cancelled"));
    /// Another session between the same two devices replaced this one, for
    /// example when both sent an offer at the same time (C5).
    pub const SUPERSEDED: Self = Self(Cow::Borrowed("superseded"));
    /// The connectivity checks or the handshake failed.
    pub const FAILED: Self = Self(Cow::Borrowed("failed"));
    /// The offer used a version of the protocol the sender does not speak.
    pub const UNSUPPORTED: Self = Self(Cow::Borrowed("unsupported"));

    /// A reason code, or `None` if it is not well-formed.
    pub fn new(code: &str) -> Option<Self> {
        let mut chars = code.chars();
        let first_ok = chars.next().is_some_and(|c| c.is_ascii_lowercase());
        let rest_ok = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        (first_ok && rest_ok && code.len() <= 32).then(|| Self(Cow::Owned(code.to_owned())))
    }

    /// The code.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ByeReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ByeReason({:?})", self.as_str())
    }
}

impl fmt::Display for ByeReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How long signals stay valid. The defaults are the plan's suggested
/// values; all of them are configuration, not fixed by the protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalingConfig {
    /// Offers, answers, candidates, byes and onlines: 10 seconds.
    pub invite_validity: Duration,
    /// Watches: 24 hours. The side with messages still waiting sends a new
    /// one before the old one expires.
    pub watch_validity: Duration,
    /// How far two clocks may disagree: 30 seconds. A signal stays fresh
    /// until this long after it expires, and may be stamped this far in the
    /// future. When neither the clocks of the two phones nor those of their
    /// servers agree better, the phones cannot connect directly, and use the
    /// server instead.
    pub clock_tolerance: Duration,
}

impl Default for SignalingConfig {
    fn default() -> Self {
        Self {
            invite_validity: Duration::from_secs(10),
            watch_validity: Duration::from_secs(24 * 60 * 60),
            clock_tolerance: Duration::from_secs(30),
        }
    }
}

impl SignalingConfig {
    /// How long a signal with this body stays valid.
    pub fn validity(&self, body: &SignalBody) -> Duration {
        match body {
            SignalBody::Watch => self.watch_validity,
            _ => self.invite_validity,
        }
    }
}

/// An offer or an answer: one side's half of a session (C4
/// `org.usir.p2p.offer` and `answer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionDescription {
    /// The session, chosen by the side that offers.
    pub session_id: SessionId,
    /// The connection description (SDP). Without candidates: those follow
    /// in [`SignalBody::Candidates`].
    pub sdp: String,
    /// This side's contribution to the handshake's pre-shared key.
    pub nonce: HandshakeNonce,
    /// This side uses relay candidates only. Both sides do once either asks.
    pub relay_only: bool,
}

/// A batch of candidate addresses (C4 `org.usir.p2p.candidates`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidates {
    /// The session.
    pub session_id: SessionId,
    /// Candidate lines as in SDP, without the `a=` prefix.
    pub candidates: Vec<String>,
    /// No more candidates follow.
    pub end: bool,
}

/// The end of a session that is not up yet (C4 `org.usir.p2p.bye`). A
/// channel that is up ends with the `Bye` frame of C5 instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bye {
    /// The session.
    pub session_id: SessionId,
    /// Why.
    pub reason: ByeReason,
}

/// What a signal says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignalBody {
    /// A connection invitation. The peer's app answers it only if it is in
    /// the foreground, the chat is accepted and the sender is not blocked,
    /// so an answer also means the peer is online.
    Offer(SessionDescription),
    /// The answer to an offer.
    Answer(SessionDescription),
    /// Candidate addresses of one side.
    Candidates(Candidates),
    /// The end of a session that is not up yet.
    Bye(Bye),
    /// Asks to get an [`SignalBody::Online`] when the peer's app comes to
    /// the foreground; sent while messages wait for the peer.
    Watch,
    /// The peer's app came to the foreground; sent in answer to a watch.
    Online,
}

impl SignalBody {
    /// The to-device event type.
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::Offer(_) => event_types::OFFER,
            Self::Answer(_) => event_types::ANSWER,
            Self::Candidates(_) => event_types::CANDIDATES,
            Self::Bye(_) => event_types::BYE,
            Self::Watch => event_types::WATCH,
            Self::Online => event_types::ONLINE,
        }
    }

    /// The session it belongs to; `None` for watch and online.
    pub fn session_id(&self) -> Option<&SessionId> {
        match self {
            Self::Offer(d) | Self::Answer(d) => Some(&d.session_id),
            Self::Candidates(c) => Some(&c.session_id),
            Self::Bye(b) => Some(&b.session_id),
            Self::Watch | Self::Online => None,
        }
    }
}

/// One signal about one direct chat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    /// The direct chat's room.
    pub room_id: RoomId,
    /// When it was sent, by the sender's clock. Once it [arrived], by the
    /// receiver's.
    ///
    /// [arrived]: Self::arrived
    pub sent: Timestamp,
    /// When it expires, by the same clock.
    pub expires: Timestamp,
    /// What time it was on the sender's server when it was sent, if the
    /// sender knows.
    pub server_time: Option<Timestamp>,
    /// What it says.
    pub body: SignalBody,
}

/// Why a to-device message is not a valid signal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MalformedSignal(pub String);

impl fmt::Display for MalformedSignal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "malformed signal: {}", self.0)
    }
}

impl std::error::Error for MalformedSignal {}

impl Signal {
    /// A signal sent at `now`, valid for as long as `config` says for its
    /// body.
    pub fn stamp(room_id: RoomId, now: impl Into<Moment>, config: &SignalingConfig, body: SignalBody) -> Self {
        let now = now.into();
        Self {
            room_id,
            sent: now.phone,
            expires: now.phone.saturating_add(config.validity(&body)),
            server_time: now.server,
            body,
        }
    }

    /// The to-device event type.
    pub fn event_type(&self) -> &'static str {
        self.body.event_type()
    }

    /// This signal as it arrives at `now`, with its times by the clock of
    /// this phone; `None` if it is not valid any more.
    ///
    /// It must not have expired, must not come from too far in the future,
    /// and must not claim to stay valid for longer than its type may. For
    /// that one of the two times when it was sent has to fit one of the two
    /// clocks here, allowing for a difference of up to the configured
    /// tolerance. So it is enough that each side has one clock that is right.
    /// The clocks of the phones come first.
    pub fn arrived(self, now: impl Into<Moment>, config: &SignalingConfig) -> Option<Self> {
        let (now, tolerance) = (now.into(), config.clock_tolerance);
        let lifetime = self.expires.checked_duration_since(self.sent)?;
        if lifetime > config.validity(&self.body) {
            return None;
        }
        let fits = |(sent, clock): &(Timestamp, Timestamp)| {
            let expires = sent.saturating_add(lifetime);
            sent.saturating_sub(tolerance) <= *clock && *clock <= expires.saturating_add(tolerance)
        };
        let (sent, clock) = [
            (Some(self.sent), Some(now.phone)),
            (self.server_time, now.server),
            (Some(self.sent), now.server),
            (self.server_time, Some(now.phone)),
        ]
        .into_iter()
        .filter_map(|(sent, clock)| sent.zip(clock))
        .find(fits)?;
        let ago = clock.as_millis().saturating_sub(sent.as_millis());
        let sent = Timestamp::from_millis(now.phone.as_millis().saturating_sub(ago));
        Some(Self {
            sent,
            expires: sent.saturating_add(lifetime),
            ..self
        })
    }

    /// The content of the to-device message, as in C4, version 1.
    pub fn to_content(&self) -> Value {
        let mut content = json!({
            "v": 1,
            "room_id": self.room_id,
            "sent_ts": self.sent.as_millis(),
            "expires_ts": self.expires.as_millis(),
        });
        if let Some(time) = self.server_time {
            content["server_ts"] = time.as_millis().into();
        }
        let fields = match &self.body {
            SignalBody::Offer(d) | SignalBody::Answer(d) => json!({
                "session_id": d.session_id,
                "sdp": d.sdp,
                "nonce": d.nonce.to_base64url(),
                "relay_only": d.relay_only,
            }),
            SignalBody::Candidates(c) => json!({
                "session_id": c.session_id,
                "candidates": c.candidates,
                "end": c.end,
            }),
            SignalBody::Bye(b) => json!({
                "session_id": b.session_id,
                "reason": b.reason.as_str(),
            }),
            SignalBody::Watch | SignalBody::Online => json!({}),
        };
        if let (Some(content), Value::Object(fields)) = (content.as_object_mut(), fields) {
            content.extend(fields);
        }
        content
    }

    /// Reads a to-device message. `Ok(None)` if `event_type` is not a
    /// signal at all; an error if it is one but its content is not valid.
    /// Unknown fields are ignored, as are higher versions' additions (C4).
    pub fn from_content(event_type: &str, content: &Value) -> Result<Option<Self>, MalformedSignal> {
        if !event_types::ALL.contains(&event_type) {
            return Ok(None);
        }
        let common: Common = parse(content)?;
        if common.v < 1 {
            return Err(MalformedSignal("v must be at least 1".into()));
        }
        let room_id = room_id(common.room_id)?;
        let sent = timestamp(common.sent_ts, "sent_ts")?;
        let expires = timestamp(common.expires_ts, "expires_ts")?;
        let server_time = common.server_ts.map(|time| timestamp(time, "server_ts"));
        let body = match event_type {
            event_types::OFFER => SignalBody::Offer(description(parse(content)?)?),
            event_types::ANSWER => SignalBody::Answer(description(parse(content)?)?),
            event_types::CANDIDATES => SignalBody::Candidates(candidates(parse(content)?)?),
            event_types::BYE => SignalBody::Bye(bye(parse(content)?)?),
            event_types::WATCH => SignalBody::Watch,
            _ => SignalBody::Online,
        };
        Ok(Some(Self {
            room_id,
            sent,
            expires,
            server_time: server_time.transpose()?,
            body,
        }))
    }
}

/// A signal from another device.
///
/// A homeserver can make up a device, give it the account and the device ID
/// of a real one, and encrypt with it. So a signal is the peer's only when
/// [`Self::is_signed_by`] the master key registered for the peer; do nothing
/// about another one, since any answer tells that this phone is online, and
/// a connection where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncomingSignal {
    /// The account that sent it.
    pub sender: UserId,
    /// The ID of the device that encrypted it, for the answer. Signals whose
    /// device is unknown are dropped, since nothing could answer them.
    pub sender_device: DeviceId,
    /// The key of the device that encrypted it.
    pub sender_key: DeviceKey,
    /// The master key of the sender's identity, when that identity vouched
    /// for the device with `sender_key` as far as this device knew when the
    /// signal came. `None` mostly comes from a phone that is new to this
    /// one: look for the device with this key in
    /// [`MatrixGateway::devices`], and when it is signed by the registered
    /// master key, put that one here before passing the signal on.
    ///
    /// [`MatrixGateway::devices`]: crate::MatrixGateway::devices
    pub sender_master_key: Option<MasterKey>,
    /// The signal.
    pub signal: Signal,
}

impl IncomingSignal {
    /// The sending device, as a target for answering it.
    pub fn sender_target(&self) -> DeviceTarget {
        DeviceTarget {
            user_id: self.sender.clone(),
            device_id: self.sender_device.clone(),
        }
    }

    /// Whether the identity with `master_key` vouches for the device that
    /// sent it.
    pub fn is_signed_by(&self, master_key: &MasterKey) -> bool {
        self.sender_master_key.as_ref() == Some(master_key)
    }
}

/// What [`Signaling::send`] sent and to whom it could not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentSignal {
    /// The signal as sent, with its times.
    pub signal: Signal,
    /// The targets that did not get it.
    pub report: ToDeviceReport,
}

/// Exchanges signals with the devices of peers.
#[async_trait]
pub trait Signaling: Send + Sync {
    /// Sends `body` about the direct chat `room` to each of `targets`,
    /// devices of the peer, stamped with the current [`Moment`] and valid for
    /// as long as the configuration says for its type. Always end-to-end
    /// encrypted, and only for devices that the identity with the master key
    /// `signed_by`, the peer's registered one, signed; the others are in the
    /// report ([`MatrixGateway::send_to_device`]). A signal tells who is
    /// online, and an offer or its candidates the phone's addresses.
    ///
    /// [`MatrixGateway::send_to_device`]: crate::MatrixGateway::send_to_device
    async fn send(
        &self,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        room: &RoomId,
        body: SignalBody,
    ) -> Result<SentSignal>;

    /// The signals that arrive from now on: well-formed and fresh when they
    /// arrive ([`Signal::arrived`]), from any account and from any device that
    /// claims to be one of its ([`IncomingSignal`]). Every subscriber gets the
    /// same signals.
    fn subscribe(&self) -> BoxStream<'static, IncomingSignal>;
}

#[derive(Deserialize)]
struct Common {
    v: i64,
    room_id: String,
    sent_ts: i64,
    expires_ts: i64,
    server_ts: Option<i64>,
}

#[derive(Deserialize)]
struct WireDescription {
    session_id: String,
    sdp: String,
    nonce: String,
    relay_only: bool,
}

#[derive(Deserialize)]
struct WireCandidates {
    session_id: String,
    candidates: Vec<String>,
    #[serde(default)]
    end: bool,
}

#[derive(Deserialize)]
struct WireBye {
    session_id: String,
    reason: String,
}

fn parse<T: for<'de> Deserialize<'de>>(content: &Value) -> Result<T, MalformedSignal> {
    T::deserialize(content).map_err(|e| MalformedSignal(e.to_string()))
}

/// The largest timestamp of C4 (`ts_ms`): 2^53 - 1.
const MAX_TS: i64 = 9_007_199_254_740_991;

fn timestamp(millis: i64, field: &str) -> Result<Timestamp, MalformedSignal> {
    if (0..=MAX_TS).contains(&millis) {
        Ok(Timestamp::from_millis(millis))
    } else {
        Err(MalformedSignal(format!("{field} out of range")))
    }
}

fn room_id(text: String) -> Result<RoomId, MalformedSignal> {
    let well_formed = text.len() <= 255
        && text.strip_prefix('!').is_some_and(|rest| {
            !rest.is_empty()
                && rest
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._~+/=:-".contains(c))
        });
    if well_formed {
        Ok(RoomId::new(text))
    } else {
        Err(MalformedSignal("room_id is not a room ID".into()))
    }
}

fn session_id(text: String) -> Result<SessionId, MalformedSignal> {
    let id = SessionId::new(text);
    if id.is_well_formed() {
        Ok(id)
    } else {
        Err(MalformedSignal("session_id is not a UUID version 7".into()))
    }
}

fn description(wire: WireDescription) -> Result<SessionDescription, MalformedSignal> {
    if wire.sdp.chars().count() > MAX_SDP_CHARS {
        return Err(MalformedSignal("sdp too long".into()));
    }
    let nonce =
        HandshakeNonce::from_base64url(&wire.nonce).ok_or_else(|| MalformedSignal("nonce is not 32 bytes".into()))?;
    Ok(SessionDescription {
        session_id: session_id(wire.session_id)?,
        sdp: wire.sdp,
        nonce,
        relay_only: wire.relay_only,
    })
}

fn candidates(wire: WireCandidates) -> Result<Candidates, MalformedSignal> {
    if wire.candidates.len() > MAX_CANDIDATES {
        return Err(MalformedSignal("too many candidates".into()));
    }
    if wire.candidates.iter().any(|c| c.chars().count() > MAX_CANDIDATE_CHARS) {
        return Err(MalformedSignal("candidate too long".into()));
    }
    Ok(Candidates {
        session_id: session_id(wire.session_id)?,
        candidates: wire.candidates,
        end: wire.end,
    })
}

fn bye(wire: WireBye) -> Result<Bye, MalformedSignal> {
    Ok(Bye {
        session_id: session_id(wire.session_id)?,
        reason: ByeReason::new(&wire.reason).ok_or_else(|| MalformedSignal("reason is not a code".into()))?,
    })
}

/// Unpadded base64url (RFC 4648 section 5), the binary encoding of C4.
mod base64url {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

    pub(super) fn encode(bytes: &[u8]) -> String {
        let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
        for chunk in bytes.chunks(3) {
            let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            let chars = chunk.len() + 1;
            for i in 0..chars {
                out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 0x3f) as usize]));
            }
        }
        out
    }

    pub(super) fn decode(text: &str) -> Option<Vec<u8>> {
        if text.len() % 4 == 1 {
            return None;
        }
        let mut out = Vec::with_capacity(text.len() * 3 / 4);
        for chunk in text.as_bytes().chunks(4) {
            let mut n = 0u32;
            for (i, &c) in chunk.iter().enumerate() {
                let value = ALPHABET.iter().position(|&a| a == c)? as u32;
                n |= value << (18 - 6 * i);
            }
            let bytes = n.to_be_bytes();
            let len = chunk.len() - 1;
            // Bits after the last full byte must be zero (canonical form).
            let unused = match len {
                1 => n & 0xffff,
                2 => n & 0xff,
                _ => 0,
            };
            if unused != 0 {
                return None;
            }
            out.extend_from_slice(&bytes[1..=len]);
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants;

    struct Counter(std::sync::Mutex<u8>);

    impl Rng for Counter {
        fn fill_bytes(&self, dest: &mut [u8]) {
            let mut next = self.0.lock().unwrap();
            for byte in dest {
                *byte = *next;
                *next = next.wrapping_add(1);
            }
        }
    }

    fn rng() -> Counter {
        Counter(std::sync::Mutex::new(0))
    }

    const ROOM: &str = "!pR7tY1uI3oP5aS7dF9gH1jK3lZ5xC7vB9nM1qW3eR5t";
    const T0: Timestamp = Timestamp::from_millis(1_797_465_600_000);

    fn offer() -> Signal {
        let r = rng();
        Signal::stamp(
            RoomId::new(ROOM),
            T0,
            &SignalingConfig::default(),
            SignalBody::Offer(SessionDescription {
                session_id: SessionId::generate(T0, &r),
                sdp: "v=0".into(),
                nonce: HandshakeNonce::generate(&r),
                relay_only: false,
            }),
        )
    }

    #[test]
    fn event_types_use_the_namespace() {
        for event_type in event_types::ALL {
            assert!(
                event_type.starts_with(&format!("{}.p2p.", constants::NAMESPACE)),
                "{event_type}"
            );
        }
    }

    #[test]
    fn base64url_round_trips_and_rejects_noncanonical_input() {
        for len in 0..40 {
            let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            let text = base64url::encode(&bytes);
            assert!(!text.contains('='), "{text}");
            assert_eq!(base64url::decode(&text), Some(bytes));
        }
        assert_eq!(base64url::encode(b"\xfb\xff"), "-_8");
        assert_eq!(
            base64url::decode("AAECAwQFBgcICQoLDA0ODw").unwrap(),
            (0..16).collect::<Vec<u8>>()
        );
        assert_eq!(base64url::decode("A"), None);
        assert_eq!(base64url::decode("AB"), None, "trailing bits must be zero");
        assert_eq!(base64url::decode("AA=="), None);
        assert_eq!(base64url::decode("A+A"), None);
    }

    #[test]
    fn nonce_is_32_bytes_and_hidden() {
        let nonce = HandshakeNonce::generate(&rng());
        let text = nonce.to_base64url();
        assert_eq!(text.len(), 43);
        assert_eq!(HandshakeNonce::from_base64url(&text), Some(nonce.clone()));
        assert_eq!(HandshakeNonce::from_base64url("AAECAwQFBgcICQoLDA0ODw"), None);
        assert_eq!(format!("{nonce:?}"), "HandshakeNonce(<hidden>)");
    }

    #[test]
    fn session_ids_are_uuid_v7() {
        let id = SessionId::generate(T0, &rng());
        assert!(id.is_well_formed());
        assert!(!SessionId::new("019B2A4E-7C1D-7A3B-9F2E-5D4C3B2A1F0E").is_well_formed());
        assert!(!SessionId::new("019b2a4e-7c1d-4a3b-9f2e-5d4c3b2a1f0e").is_well_formed());
        assert!(!SessionId::new("not a uuid").is_well_formed());
    }

    #[test]
    fn bye_reasons_are_codes() {
        assert_eq!(ByeReason::new("timeout"), Some(ByeReason::TIMEOUT));
        assert_eq!(ByeReason::new("x_1").unwrap().as_str(), "x_1");
        for bad in ["", "Timeout", "1x", "has space", "a-b", &"a".repeat(33)] {
            assert_eq!(ByeReason::new(bad), None, "{bad}");
        }
    }

    #[test]
    fn content_round_trips() {
        let r = rng();
        let config = SignalingConfig::default();
        let session_id = SessionId::generate(T0, &r);
        let bodies = [
            offer().body,
            SignalBody::Answer(SessionDescription {
                session_id: session_id.clone(),
                sdp: "v=0 answer".into(),
                nonce: HandshakeNonce::generate(&r),
                relay_only: true,
            }),
            SignalBody::Candidates(Candidates {
                session_id: session_id.clone(),
                candidates: vec!["candidate:1 1 udp 2122260223 192.0.2.10 54321 typ host".into()],
                end: true,
            }),
            SignalBody::Bye(Bye {
                session_id,
                reason: ByeReason::TIMEOUT,
            }),
            SignalBody::Watch,
            SignalBody::Online,
        ];
        for body in bodies {
            for server in [None, Some(T0 + Duration::from_secs(1))] {
                let now = Moment { phone: T0, server };
                let signal = Signal::stamp(RoomId::new(ROOM), now, &config, body.clone());
                let content = signal.to_content();
                assert_eq!(content["v"], 1);
                assert_eq!(content["room_id"], ROOM);
                assert_eq!(content.get("server_ts").is_some(), server.is_some());
                let back = Signal::from_content(signal.event_type(), &content).unwrap().unwrap();
                assert_eq!(back, signal);
            }
        }
    }

    #[test]
    fn stamps_with_the_validity_of_the_type() {
        let config = SignalingConfig::default();
        let offer = offer();
        assert_eq!(offer.expires, T0 + Duration::from_secs(10));
        let watch = Signal::stamp(RoomId::new(ROOM), T0, &config, SignalBody::Watch);
        assert_eq!(watch.expires, T0 + Duration::from_secs(24 * 3600));
    }

    #[test]
    fn other_event_types_are_not_signals() {
        assert_eq!(Signal::from_content("org.usir.dm.ack", &json!({})), Ok(None));
        assert_eq!(Signal::from_content("m.room_key", &json!({})), Ok(None));
    }

    #[test]
    fn malformed_signals_are_rejected() {
        let good = offer().to_content();
        let with = |field: &str, value: Value| {
            let mut content = good.clone();
            content[field] = value;
            content
        };
        let without = |field: &str| {
            let mut content = good.clone();
            content.as_object_mut().unwrap().remove(field);
            content
        };
        let bad = [
            without("v"),
            with("v", json!(0)),
            without("room_id"),
            with("room_id", json!("#alias:hs1.usir.test")),
            with("room_id", json!("!")),
            with("sent_ts", json!(-1)),
            with("expires_ts", json!(9_007_199_254_740_992_i64)),
            with("expires_ts", json!("soon")),
            with("server_ts", json!(-1)),
            without("session_id"),
            with("session_id", json!("019b2a4e-7c1d-4a3b-9f2e-5d4c3b2a1f0e")),
            without("sdp"),
            with("sdp", json!("x".repeat(MAX_SDP_CHARS + 1))),
            with("nonce", json!("AAECAwQFBgcICQoLDA0ODw")),
            with("nonce", json!("not base64!")),
            without("relay_only"),
            json!([]),
        ];
        for content in bad {
            assert!(Signal::from_content(event_types::OFFER, &content).is_err(), "{content}");
        }
        let candidates = |list: Value| {
            json!({"v": 1, "room_id": ROOM, "session_id": "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e",
                   "candidates": list, "sent_ts": 1, "expires_ts": 2})
        };
        assert!(Signal::from_content(event_types::CANDIDATES, &candidates(json!(["c"]))).is_ok());
        let too_many: Vec<String> = (0..=MAX_CANDIDATES).map(|i| format!("c{i}")).collect();
        let too_long = vec!["c".repeat(MAX_CANDIDATE_CHARS + 1)];
        assert!(Signal::from_content(event_types::CANDIDATES, &candidates(json!(too_many))).is_err());
        assert!(Signal::from_content(event_types::CANDIDATES, &candidates(json!(too_long))).is_err());
        let bye = json!({"v": 1, "room_id": ROOM, "session_id": "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e",
                         "reason": "Not A Code", "sent_ts": 1, "expires_ts": 2});
        assert!(Signal::from_content(event_types::BYE, &bye).is_err());
    }

    #[test]
    fn higher_versions_and_unknown_fields_are_read() {
        let mut content = offer().to_content();
        content["v"] = json!(2);
        content["something_new"] = json!({"x": 1});
        let signal = Signal::from_content(event_types::OFFER, &content).unwrap().unwrap();
        assert_eq!(signal.body, offer().body);
        // A missing `end` means more candidates may follow.
        let candidates = json!({"v": 1, "room_id": ROOM, "session_id": "019b2a4e-7c1d-7a3b-9f2e-5d4c3b2a1f0e",
                                "candidates": [], "sent_ts": 1, "expires_ts": 2});
        let signal = Signal::from_content(event_types::CANDIDATES, &candidates)
            .unwrap()
            .unwrap();
        assert!(matches!(
            signal.body,
            SignalBody::Candidates(Candidates { end: false, .. })
        ));
    }

    /// So many seconds after the offer went out.
    fn at(secs: i64) -> Timestamp {
        Timestamp::from_millis(T0.as_millis() + secs * 1000)
    }

    #[test]
    fn freshness_allows_for_clock_differences() {
        let is_fresh = |signal: &Signal, now| {
            let arrived = signal.clone().arrived(now, &SignalingConfig::default());
            // Its times are left as they are.
            assert!(arrived.is_none() || arrived.as_ref() == Some(signal));
            arrived.is_some()
        };
        let offer = offer();
        assert!(is_fresh(&offer, at(0)));
        assert!(is_fresh(&offer, at(10)));
        // The peer's clock may be up to 30 s behind ours ...
        assert!(is_fresh(&offer, at(40)));
        assert!(!is_fresh(&offer, at(41)));
        // ... or ahead of it.
        assert!(is_fresh(&offer, at(-30)));
        assert!(!is_fresh(&offer, at(-31)));
        // An offer that claims to stay valid for longer than offers may is
        // not believed, however its times look.
        let mut long = offer.clone();
        long.expires = at(11);
        assert!(!is_fresh(&long, at(0)));
        let mut backwards = offer;
        backwards.expires = at(-1);
        assert!(!is_fresh(&backwards, at(-1)));
        let watch = Signal::stamp(RoomId::new(ROOM), T0, &SignalingConfig::default(), SignalBody::Watch);
        assert!(is_fresh(&watch, at(24 * 3600 + 30)));
        assert!(!is_fresh(&watch, at(24 * 3600 + 31)));
    }

    /// Each side needs one clock that is right, whichever that is.
    #[test]
    fn a_wrong_clock_does_not_matter_while_the_other_one_is_right() {
        let config = SignalingConfig::default();
        let hour = 3600;
        // How far the clocks of the sender and of the receiver are ahead: of
        // the phone, and of its server.
        let cases = [
            ((0, None), (0, None), true),
            ((hour, None), (0, Some(0)), false),
            ((hour, Some(0)), (0, None), true),
            ((0, None), (-hour, Some(0)), true),
            ((hour, Some(0)), (-hour, Some(0)), true),
            ((0, Some(hour)), (0, Some(0)), true),
            ((hour, Some(0)), (0, Some(-hour)), true),
            ((hour, Some(-hour)), (0, Some(0)), false),
            // Two that are wrong by the same.
            ((hour, None), (hour, Some(0)), true),
        ];
        for (from, to, fits) in cases {
            let seen_by = |(phone, server): (i64, Option<i64>), secs: i64| Moment {
                phone: at(phone + secs),
                server: server.map(|server| at(server + secs)),
            };
            let offer = Signal::stamp(RoomId::new(ROOM), seen_by(from, 0), &config, offer().body);
            let arrives = |secs: i64| offer.clone().arrived(seen_by(to, secs), &config);
            for secs in [-30, 0, 2, 40] {
                // By the clock of the phone where it arrived.
                let sent = arrives(secs).map(|offer| (offer.sent, offer.expires));
                let expected = fits.then(|| (at(to.0), at(to.0 + 10)));
                assert_eq!(sent, expected, "{from:?} to {to:?} after {secs} s");
            }
            for secs in [-31, 41, 10 * hour] {
                assert_eq!(arrives(secs), None, "{from:?} to {to:?} after {secs} s");
            }
        }
    }

    /// The examples of the C4 schemas read and write back unchanged, so this
    /// side of the contract matches the published one.
    #[test]
    fn contract_examples_round_trip() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts/events/p2p");
        let mut checked = 0;
        for event_type in event_types::ALL {
            let path = dir.join(format!("{event_type}.schema.json"));
            let schema: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            for example in schema["examples"].as_array().unwrap() {
                let signal = Signal::from_content(event_type, example)
                    .unwrap_or_else(|e| panic!("{event_type}: {e}"))
                    .unwrap();
                let mut written = signal.to_content();
                // `end` is optional; the examples leave it out when false.
                if example.get("end").is_none() && written["end"] == json!(false) {
                    written.as_object_mut().unwrap().remove("end");
                }
                assert_eq!(&written, example, "{event_type}");
                checked += 1;
            }
        }
        assert!(checked >= event_types::ALL.len());
    }
}
