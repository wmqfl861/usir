// SPDX-License-Identifier: AGPL-3.0-only

//! A reliable channel between two phones, and how it is set up.
//!
//! Defined by WP5. A [`Transport`] is the control channel of C5 between two
//! devices: whole frames, in order, encrypted and authenticated by the
//! handshake. A [`Connector`] sets channels up through [`crate::Signaling`]:
//! [`Connector::connect`] sends an offer, [`Connector::accept`] answers
//! one that the direct-chat engine decided to answer.
//!
//! The real implementations are in `usir-p2p`: a WebRTC data channel with
//! the Noise handshake of C5 on top; WP4's face-to-face migration uses the
//! same channel. The fakes are in `usir_testkit::transport`:
//! `LoopbackTransport`, with adjustable delay, loss and disconnection for
//! testing delivery receipts and resending, and `FakeP2p`, whose connectors
//! signal through any [`crate::Signaling`] and hand out loopback channels.
//!
//! Face-to-face migration (WP4) uses the same channels without signaling:
//! the new phone listens on the local network with a [`LocalConnector`] and
//! shows a [`LocalInvite`] as a QR code, the old phone scans it and dials.
//! The handshake's pre-shared key is the invite's one-time key.
//!
//! Still to add by WP5: the file channels of C5 (one per file in transfer),
//! and the byte counters for `DiagnosticsApi`.

use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::matrix::DeviceTarget;
use crate::signaling::{ByeReason, IncomingSignal, SessionId};
use crate::{Result, Rng, RoomId, Timestamp};

/// The largest frame of the control channel, in bytes: a Noise transport
/// message is at most 65535 bytes, 16 of them the authentication tag.
pub const MAX_FRAME_LEN: usize = 65_535 - 16;

/// Error codes of setting up channels, besides those of
/// [`crate::error::codes`] (`USIR_CLIENT_TIMEOUT` when the offer expired
/// unanswered or the channel did not come up in time,
/// `USIR_CLIENT_CANCELLED` after [`ConnectAttempt::cancel`]).
pub mod codes {
    /// The peer answered, but no path between the two devices worked, or the
    /// handshake failed. Kind `Network`.
    pub const CONNECT_FAILED: &str = "USIR_P2P_CONNECT_FAILED";
    /// The peer ended the session with a bye before the channel was up. Kind
    /// `Unavailable`; the message names the reason.
    pub const PEER_LEFT: &str = "USIR_P2P_PEER_LEFT";
    /// Signaling could not reach the peer's device: the server refused it,
    /// for example because the device is not cross-signed. Kind
    /// `Unavailable`.
    pub const UNREACHABLE: &str = "USIR_P2P_UNREACHABLE";
}

/// The path a channel takes, as chosen by ICE.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionKind {
    /// Straight between the two phones (host or server-reflexive candidates).
    Direct,
    /// Through a TURN relay.
    Relayed,
}

/// An open channel that carries whole frames in order.
///
/// Frames arrive complete and in the order they were sent, until the
/// channel closes. When it closes, frames still in flight are lost, so the
/// protocol on top acknowledges and resends.
#[async_trait]
pub trait Transport: Send + Sync {
    /// Sends one frame of at most [`Transport::max_frame_len`] bytes. Fails
    /// with `USIR_CLIENT_CLOSED` once the channel is closed, and with
    /// `USIR_CLIENT_INVALID_INPUT` for a frame that is too large.
    async fn send(&self, frame: Vec<u8>) -> Result<()>;

    /// The next frame, or `None` once the channel is closed.
    async fn recv(&self) -> Result<Option<Vec<u8>>>;

    /// Closes the channel for both sides. Frames in flight are lost.
    async fn close(&self);

    /// Whether the channel is still open.
    fn is_open(&self) -> bool;

    /// The path the channel currently takes.
    fn connection_kind(&self) -> ConnectionKind;

    /// The largest frame [`Transport::send`] accepts, in bytes;
    /// [`MAX_FRAME_LEN`] for the channels of C5.
    fn max_frame_len(&self) -> usize;
}

/// Where to connect to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectRequest {
    /// The direct chat the channel is for.
    pub room_id: RoomId,
    /// One of the peer's cross-signed devices.
    pub peer: DeviceTarget,
    /// Use relay candidates only ("hide IP" on either side). The peer may
    /// still ask for it in its answer; then both sides use relays only.
    pub relay_only: bool,
}

/// When the phases of one attempt ended, for `DiagnosticsApi` and
/// verification 2: the signaling round trip is `answered - started` for the
/// side that offers, gathering ends at `gathered`, and the connectivity
/// checks and the handshake take until `connected`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ConnectTimings {
    /// The offer was sent, or the answer was about to be.
    pub started: Timestamp,
    /// The side that offers received the answer; the side that answers sent
    /// it.
    pub answered: Option<Timestamp>,
    /// All local candidates were gathered.
    pub gathered: Option<Timestamp>,
    /// The channel was up and the handshake done.
    pub connected: Option<Timestamp>,
    /// The path the channel took when it came up.
    pub kind: Option<ConnectionKind>,
}

/// One attempt to set up a channel: an offer sent, or one being answered.
///
/// An attempt lives on after the caller stops waiting for it, so that a
/// late answer can still bring a channel up; it ends when it is up, fails,
/// or is cancelled.
#[async_trait]
pub trait ConnectAttempt: Send + Sync {
    /// The session of the attempt.
    fn session_id(&self) -> SessionId;

    /// The peer's device.
    fn peer(&self) -> DeviceTarget;

    /// Completes once the peer has answered the offer, which means it is
    /// online and willing: this is the online probe. Completes at once for
    /// an attempt that answers an offer. Fails with `USIR_CLIENT_TIMEOUT`
    /// when the offer expired without an answer, and with the reason's
    /// error when the peer said bye first.
    async fn answered(&self) -> Result<()>;

    /// Completes with the channel once it is up. Fails when the attempt
    /// fails or is cancelled. May be awaited again, from several places.
    async fn connected(&self) -> Result<Arc<dyn Transport>>;

    /// Gives up: tells the peer with a bye if the channel is not up yet, and
    /// fails the attempt with `USIR_CLIENT_CANCELLED`. Does nothing once the
    /// attempt is over; a channel that is up is closed with
    /// [`Transport::close`] instead.
    async fn cancel(&self, reason: ByeReason);

    /// The times of the phases so far.
    fn timings(&self) -> ConnectTimings;
}

/// Sets up channels to the devices of peers, through signaling.
#[async_trait]
pub trait Connector: Send + Sync {
    /// Sends an offer to `request.peer` and starts connecting. Fails at once
    /// if the offer cannot be sent; otherwise the attempt says how it goes.
    async fn connect(&self, request: ConnectRequest) -> Result<Arc<dyn ConnectAttempt>>;

    /// Answers `offer` (an [`crate::signaling::SignalBody::Offer`] that
    /// arrived through signaling) and starts connecting. `relay_only` is
    /// this side's own wish; the channel uses relays only if either side
    /// asks. Fails with `USIR_CLIENT_INVALID_INPUT` for anything but an
    /// offer.
    async fn accept(&self, offer: &IncomingSignal, relay_only: bool) -> Result<Arc<dyn ConnectAttempt>>;
}

/// The version of the face-to-face channel protocol in a [`LocalInvite`].
pub const LOCAL_PROTOCOL_VERSION: u32 = 1;

/// The most addresses in one [`LocalInvite`].
pub const MAX_LOCAL_ADDRESSES: usize = 4;

/// The one-time key of a face-to-face channel, the pre-shared key of its
/// handshake. Secret: `Debug` hides it and it is zeroized when dropped.
#[derive(Clone, PartialEq, Eq, Zeroize, ZeroizeOnDrop)]
pub struct LocalKey([u8; LocalKey::LEN]);

impl LocalKey {
    /// Its length in bytes.
    pub const LEN: usize = 32;

    /// A new random key. `rng` must be cryptographically secure outside
    /// tests.
    pub fn generate(rng: &dyn Rng) -> Self {
        let mut bytes = [0u8; Self::LEN];
        rng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    /// Wraps the bytes, for example read from a QR code.
    pub fn from_bytes(bytes: [u8; Self::LEN]) -> Self {
        Self(bytes)
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8; Self::LEN] {
        &self.0
    }
}

impl fmt::Debug for LocalKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LocalKey(<hidden>)")
    }
}

/// What the listening phone shows in its QR code, besides its account and
/// device, which WP4 adds (C7). `Debug` shows neither the key nor the
/// addresses: addresses never go into logs.
#[derive(Clone, PartialEq, Eq)]
pub struct LocalInvite {
    /// [`LOCAL_PROTOCOL_VERSION`] of the listening side.
    pub version: u32,
    /// The one-time key.
    pub key: LocalKey,
    /// Where the listening phone accepts connections on the local network:
    /// at least one, at most [`MAX_LOCAL_ADDRESSES`], IPv4 or IPv6.
    pub addresses: Vec<SocketAddr>,
}

impl fmt::Debug for LocalInvite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalInvite")
            .field("version", &self.version)
            .field("key", &self.key)
            .field("addresses", &self.addresses.len())
            .finish()
    }
}

/// Sets up face-to-face channels on the local network, without signaling.
///
/// The handshake binds the protocol version and the listening device's
/// account and device, which the dialing side has from the QR code; the
/// dialing side's account and device travel inside the handshake,
/// encrypted and authenticated with the one-time key. So a channel comes up
/// only between the device that shows the invite and one that scanned it.
#[async_trait]
pub trait LocalConnector: Send + Sync {
    /// Starts listening as device `me`. The invite of the result goes into
    /// the QR code.
    async fn listen(&self, me: DeviceTarget) -> Result<Arc<dyn LocalListening>>;

    /// Connects as device `me` to `peer`, the listening device named in the
    /// QR code, with its `invite`. Fails with
    /// [`codes::CONNECT_FAILED`] when no address answers or the handshake
    /// fails: a wrong key, or `peer` is not the device that listens. Fails
    /// with `USIR_CLIENT_INVALID_INPUT` for an invite without addresses or
    /// with more than [`MAX_LOCAL_ADDRESSES`], and with
    /// `USIR_CLIENT_UNSUPPORTED` for a version this side does not speak.
    async fn dial(&self, me: DeviceTarget, peer: DeviceTarget, invite: &LocalInvite) -> Result<Arc<dyn Transport>>;
}

/// A phone listening for the device that scans its QR code.
#[async_trait]
pub trait LocalListening: Send + Sync {
    /// What goes into the QR code.
    fn invite(&self) -> LocalInvite;

    /// Completes with the first device that dialed with the invite's key and
    /// finished the handshake, and the channel to it; listening stops then.
    /// Connections that fail the handshake are dropped and do not stop
    /// listening. May be awaited again, from several places. Fails with
    /// `USIR_CLIENT_CANCELLED` after [`LocalListening::cancel`].
    async fn accepted(&self) -> Result<(DeviceTarget, Arc<dyn Transport>)>;

    /// Stops listening. Does nothing once a device was accepted; close its
    /// channel with [`Transport::close`] instead.
    async fn cancel(&self);
}
