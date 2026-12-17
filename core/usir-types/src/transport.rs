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
//! Still to add by WP5: the file channels of C5 (one per file in transfer),
//! and the byte counters for `DiagnosticsApi`.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::matrix::DeviceTarget;
use crate::signaling::{ByeReason, IncomingSignal, SessionId};
use crate::{Result, RoomId, Timestamp};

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
