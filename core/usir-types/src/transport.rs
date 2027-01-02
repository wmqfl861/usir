// SPDX-License-Identifier: AGPL-3.0-only

//! A reliable channel between two phones, and how it is set up.
//!
//! Defined by WP5. A [`Transport`] is the control channel of C5 between two
//! devices: whole frames, in order, encrypted and authenticated by the
//! handshake. The contents of files go over a second channel beside it
//! ([`Transport::files`]), so that they do not hold up the messages.
//! A [`Connector`] sets channels up through [`crate::Signaling`]:
//! [`Connector::connect`] sends an offer, [`Connector::accept`] answers
//! one that the direct-chat engine decided to answer.
//!
//! The real implementations are in `usir-p2p`: a WebRTC data channel with
//! the Noise handshake of C5 on top (`usir_p2p::webrtc::WebRtcConnector`);
//! WP4's face-to-face migration uses the same session layer over TCP
//! (`usir_p2p::local::LanConnector`). The fakes are in `usir_testkit::transport`:
//! `LoopbackTransport`, with adjustable delay, loss and disconnection for
//! testing delivery receipts and resending, and `FakeP2p`, whose connectors
//! signal through any [`crate::Signaling`] and hand out loopback channels.
//!
//! Face-to-face migration (WP4) uses the same channels without signaling:
//! the new phone listens on the local network with a [`LocalConnector`] and
//! shows a [`LocalInvite`] as a QR code, the old phone scans it and dials.
//! The invite carries the new phone's public key and a one-time key, and
//! the handshake proves both ends hold what the QR code promises.
//!
//! Still to add by WP5: the byte counters for `DiagnosticsApi`.

use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::matrix::DeviceTarget;
use crate::signaling::{ByeReason, IncomingSignal, SessionId};
use crate::{MasterKey, Result, Rng, RoomId, Timestamp};

/// The largest frame of a channel, in bytes: a Noise transport message is at
/// most 65535 bytes, 16 of them the authentication tag.
pub const MAX_FRAME_LEN: usize = 65_535 - 16;

/// How many frames may be on the way over the channel for files that the other
/// side has not taken yet ([`Transport::files`]). webrtc-rs keeps twice as many
/// for a side that is slow to take them, and then reads neither channel.
pub const FILE_WINDOW: usize = 128;

/// Error codes of setting up channels, besides those of
/// [`crate::error::codes`] (`USIR_CLIENT_TIMEOUT` when the offer expired
/// unanswered or the channel did not come up in time,
/// `USIR_CLIENT_CANCELLED` after [`ConnectAttempt::cancel`]).
pub mod codes {
    /// The peer answered, but no path between the two devices worked, or the
    /// handshake failed; also at once when the attempt may use relays only
    /// and this device has no relay ([`super::Connector::connect`] then
    /// sends no offer, [`super::Connector::accept`] ends the session with a
    /// bye). On face-to-face channels also: no address of the invite
    /// answered. Kind `Network`.
    pub const CONNECT_FAILED: &str = "USIR_P2P_CONNECT_FAILED";
    /// The peer ended the session with a bye before the channel was up. Kind
    /// `Unavailable`; the message names the reason.
    pub const PEER_LEFT: &str = "USIR_P2P_PEER_LEFT";
    /// Signaling could not reach the peer's device: the server does not know
    /// it, or the identity with the peer's registered master key did not
    /// sign it. Kind `Unavailable`. On face-to-face channels: the two phones
    /// are not on one local network ([`super::LocalConnector`]). Kind
    /// `Network`.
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

    /// How many of the bytes that went into [`Transport::send`] have not
    /// arrived yet, as far as this side knows. They may not have left this
    /// phone. A channel that cannot tell says 0.
    async fn under_way(&self) -> u64 {
        0
    }

    /// Whether the channel is still open.
    fn is_open(&self) -> bool;

    /// The path the channel currently takes.
    fn connection_kind(&self) -> ConnectionKind;

    /// The largest frame [`Transport::send`] accepts, in bytes;
    /// [`MAX_FRAME_LEN`] for the channels of C5.
    fn max_frame_len(&self) -> usize;

    /// The channel for the contents of files beside this one; `None` if it
    /// has none, as the channels of a face-to-face migration.
    ///
    /// It carries whole frames in order as this one does, and is as secure.
    /// Between the two there is no order: a frame here does not wait for
    /// those that were sent there before. It opens and closes with this one,
    /// whichever of the two is closed.
    ///
    /// The other side says what it has taken there. Whoever sends keeps at
    /// most [`FILE_WINDOW`] frames on the way that it has not, or the frames
    /// of this channel may wait for those as well.
    fn files(&self) -> Option<Arc<dyn Transport>> {
        None
    }
}

/// Where to connect to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectRequest {
    /// The direct chat the channel is for.
    pub room_id: RoomId,
    /// One of the peer's cross-signed devices.
    pub peer: DeviceTarget,
    /// The peer's registered master key. Every signal of the attempt goes
    /// only to a device that the identity with this key signed.
    pub master_key: MasterKey,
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
    /// [`Transport::close`] instead. After [`Connector::forget`] the peer
    /// gets no bye.
    async fn cancel(&self, reason: ByeReason);

    /// The times of the phases so far.
    fn timings(&self) -> ConnectTimings;
}

/// Sets up channels to the devices of peers, through signaling.
#[async_trait]
pub trait Connector: Send + Sync {
    /// Sends an offer to `request.peer` and starts connecting. Fails at once
    /// if the offer cannot be sent, with [`codes::UNREACHABLE`] when the
    /// peer's device is not known or not signed by `request.master_key`;
    /// otherwise the attempt says how it goes. What comes back counts only
    /// when it is from that device and
    /// [signed by](IncomingSignal::is_signed_by) that key.
    async fn connect(&self, request: ConnectRequest) -> Result<Arc<dyn ConnectAttempt>>;

    /// Answers `offer` (an [`crate::signaling::SignalBody::Offer`] that
    /// arrived through signaling) and starts connecting. `master_key` is the
    /// registered one of the peer that sent it: the offer has to be
    /// [signed by](IncomingSignal::is_signed_by) it, the answer and what
    /// follows go only to a device that the identity with this key signed,
    /// and only what comes from there counts. The call fails with
    /// [`codes::UNREACHABLE`] when the offering device is not one, and then
    /// sends nothing. `relay_only` is this side's own wish; the channel uses
    /// relays only if either side asks. Fails with
    /// `USIR_CLIENT_INVALID_INPUT` for anything but an offer, for an offer
    /// accepted before, and for one whose connection description cannot be
    /// used (the peer gets a bye `unsupported`).
    async fn accept(
        &self,
        offer: &IncomingSignal,
        master_key: &MasterKey,
        relay_only: bool,
    ) -> Result<Arc<dyn ConnectAttempt>>;

    /// This side has nothing more to do with the peer of the direct chat in
    /// `room_id`: the user blocked it, or one of the two left. No attempt of
    /// that room that began before says another word to the peer: a call that
    /// did not send its offer or its answer yet fails with
    /// `USIR_CLIENT_CANCELLED`, and a late answer gets no bye. The caller
    /// [cancels](ConnectAttempt::cancel) what is under way as usual. An
    /// attempt that begins later is not affected.
    fn forget(&self, room_id: &RoomId);
}

/// The version of the face-to-face channel protocol in a [`LocalInvite`].
pub const LOCAL_PROTOCOL_VERSION: u32 = 1;

/// The most addresses in one [`LocalInvite`].
pub const MAX_LOCAL_ADDRESSES: usize = 4;

/// Whether `address` may be in a [`LocalInvite`]: a unicast address that
/// needs no zone, on a port other than 0. Not allowed are the unspecified
/// addresses, loopback, multicast, the IPv4 broadcast address, IPv6
/// link-local addresses (`fe80::/10`, which only work with a zone),
/// IPv4-mapped IPv6 addresses (the invite has the IPv4 address instead)
/// and IPv6 addresses with a zone.
pub fn local_address_allowed(address: &SocketAddr) -> bool {
    if address.port() == 0 {
        return false;
    }
    match address {
        SocketAddr::V4(v4) => {
            let ip = v4.ip();
            !(ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() || ip.is_broadcast())
        }
        SocketAddr::V6(v6) => {
            let ip = v6.ip();
            v6.scope_id() == 0
                && !(ip.is_unspecified()
                    || ip.is_loopback()
                    || ip.is_multicast()
                    || ip.is_unicast_link_local()
                    || ip.to_ipv4_mapped().is_some())
        }
    }
}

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

/// The static public key (X25519) of a listening phone, new for each
/// invite. Its private key never leaves the listening phone's connector;
/// the handshake proves that the other end holds it. `Debug` hides it like
/// every key.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct LocalPublicKey([u8; LocalPublicKey::LEN]);

impl LocalPublicKey {
    /// Its length in bytes.
    pub const LEN: usize = 32;

    /// Wraps the bytes, for example read from a QR code.
    pub fn from_bytes(bytes: [u8; Self::LEN]) -> Self {
        Self(bytes)
    }

    /// The bytes.
    pub fn as_bytes(&self) -> &[u8; Self::LEN] {
        &self.0
    }
}

impl fmt::Debug for LocalPublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("LocalPublicKey(..)")
    }
}

/// What the listening phone shows in its QR code, besides its account and
/// device, which WP4 adds (C7), in this order: version, public key,
/// one-time key, addresses. `Debug` shows neither the keys nor the
/// addresses: addresses never go into logs.
#[derive(Clone, PartialEq, Eq)]
pub struct LocalInvite {
    /// [`LOCAL_PROTOCOL_VERSION`] of the listening side.
    pub version: u32,
    /// The listening phone's static public key for this invite.
    pub public_key: LocalPublicKey,
    /// The one-time key.
    pub key: LocalKey,
    /// Where the listening phone accepts connections on the local network:
    /// at least one, at most [`MAX_LOCAL_ADDRESSES`], IPv4 or IPv6 without
    /// a zone, in the order the dialing phone tries them.
    pub addresses: Vec<SocketAddr>,
}

impl fmt::Debug for LocalInvite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalInvite")
            .field("version", &self.version)
            .field("public_key", &self.public_key)
            .field("key", &self.key)
            .field("addresses", &self.addresses.len())
            .finish()
    }
}

/// A face-to-face channel and the handshake hash of its session.
#[derive(Clone)]
pub struct LocalChannel {
    /// The channel.
    pub transport: Arc<dyn Transport>,
    /// The same on both phones and unique to this channel. Both sign it in
    /// their first frame to recognize each other (C7,
    /// `docs/protocol/wp4-migration.md`), since the handshake only proves
    /// that the dialing phone scanned the QR code.
    pub handshake_hash: [u8; 32],
}

impl fmt::Debug for LocalChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalChannel")
            .field("open", &self.transport.is_open())
            .finish_non_exhaustive()
    }
}

/// Sets up face-to-face channels on the local network, without signaling.
///
/// The handshake (C5, `docs/protocol/wp5-session.md`) binds everything in
/// the QR code: the protocol version, the listening device's account and
/// device, its public key, the addresses, and the one-time key as the
/// pre-shared key. So the dialing phone reaches only the phone that shows
/// the invite, and the listening phone only one that scanned it. Whose
/// phones they are is for the protocol on top to prove (WP4): both sign
/// [`LocalChannel::handshake_hash`].
#[async_trait]
pub trait LocalConnector: Send + Sync {
    /// Starts listening as device `me`: a new key pair and one-time key,
    /// and the addresses of this phone's network interfaces that
    /// [`local_address_allowed`] allows, on local networks only (not mobile
    /// data or a VPN). The invite of the result goes into the QR code.
    /// Fails with [`codes::UNREACHABLE`] when there is no such address:
    /// the phone is on no local network.
    async fn listen(&self, me: DeviceTarget) -> Result<Arc<dyn LocalListening>>;

    /// Connects to `peer`, the listening device named in the QR code, with
    /// its `invite`. Tries only the addresses on the same subnet as one of
    /// this phone's network interfaces, in the invite's order. Fails with
    /// [`codes::UNREACHABLE`] when there is none, with
    /// [`codes::CONNECT_FAILED`] when none answers or the handshake fails
    /// (the QR code is not this device's, or not the current one), with
    /// `USIR_CLIENT_INVALID_INPUT` for an invite without addresses, with
    /// more than [`MAX_LOCAL_ADDRESSES`] or with an address that
    /// [`local_address_allowed`] refuses, and with
    /// `USIR_CLIENT_UNSUPPORTED` for a version this side does not speak.
    async fn dial(&self, peer: DeviceTarget, invite: &LocalInvite) -> Result<LocalChannel>;
}

/// A phone listening for the device that scans its QR code.
#[async_trait]
pub trait LocalListening: Send + Sync {
    /// What goes into the QR code.
    fn invite(&self) -> LocalInvite;

    /// Completes with the channel of the first connection whose handshake
    /// succeeded. An invite takes one handshake: after a connection whose
    /// first message fails the handshake, listening stops and this fails
    /// with [`codes::CONNECT_FAILED`]; show a new invite then. Connections
    /// that close or fall silent before sending a whole message do not
    /// count, nor do connections from outside this phone's local networks.
    /// May be awaited again, from several places. Fails with
    /// `USIR_CLIENT_CANCELLED` after [`LocalListening::cancel`].
    async fn accepted(&self) -> Result<LocalChannel>;

    /// Stops listening; the invite is spent. Dropping the last handle does
    /// the same. Does nothing once a channel was accepted; close it with
    /// [`Transport::close`] instead.
    async fn cancel(&self);
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV6};

    use super::*;

    fn v4(a: u8, b: u8, c: u8, d: u8) -> SocketAddr {
        SocketAddr::from((Ipv4Addr::new(a, b, c, d), 40_001))
    }

    fn v6(text: &str) -> SocketAddr {
        SocketAddr::from((text.parse::<Ipv6Addr>().expect("an IPv6 address"), 40_001))
    }

    #[test]
    fn invites_take_unicast_addresses_without_a_zone() {
        for allowed in [
            v4(192, 168, 1, 23),
            v4(10, 0, 0, 5),
            v4(172, 16, 4, 1),
            v4(169, 254, 3, 4),
            v4(100, 64, 1, 2),
            v4(203, 0, 113, 9),
            v6("fd00:1234::23"),
            v6("2001:db8::23"),
        ] {
            assert!(local_address_allowed(&allowed), "{allowed} is allowed");
        }
        let zoned = SocketAddr::V6(SocketAddrV6::new(
            "fd00:1234::23".parse().expect("an address"),
            40_001,
            0,
            3,
        ));
        let port_zero = SocketAddr::from((Ipv4Addr::new(192, 168, 1, 23), 0));
        for refused in [
            v4(0, 0, 0, 0),
            v4(127, 0, 0, 1),
            v4(224, 0, 0, 251),
            v4(255, 255, 255, 255),
            v6("::"),
            v6("::1"),
            v6("ff02::1"),
            v6("fe80::1"),
            v6("febf::1"),
            v6("::ffff:192.168.1.23"),
            zoned,
            port_zero,
        ] {
            assert!(!local_address_allowed(&refused), "{refused} is refused");
        }
    }
}
