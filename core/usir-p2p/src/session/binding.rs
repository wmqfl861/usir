// SPDX-License-Identifier: AGPL-3.0-only

//! What a handshake binds: the prologue and the pre-shared key.

use std::fmt;
use std::net::SocketAddr;

use hkdf::Hkdf;
use sha2::Sha256;
use usir_types::signaling::{HandshakeNonce, SessionId};
use usir_types::transport::{LocalKey, LocalPublicKey};
use usir_types::{DeviceId, Result, RoomId, UserId, UsirError};
use zeroize::Zeroizing;

use super::PROTOCOL_VERSION;
use super::noise::{NOISE_PROTOCOL_LOCAL, NOISE_PROTOCOL_WEBRTC};

/// The first bytes of every prologue.
const PROLOGUE_LABEL: &[u8] = b"usir.p2p";

/// The `info` of HKDF for the pre-shared key of each kind of channel.
const PSK_INFO_WEBRTC: &[u8] = b"usir.p2p psk webrtc";
const PSK_INFO_LOCAL: &[u8] = b"usir.p2p psk local";

/// The name of the hash function of every [`Fingerprint`], as SDP writes it.
pub const FINGERPRINT_ALGORITHM: &str = "sha-256";

/// The SHA-256 fingerprint of a DTLS certificate, as in the `a=fingerprint`
/// attribute of a connection description (RFC 8122). Public: both sides
/// learn it from the other's description and the DTLS handshake checks it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint([u8; Fingerprint::LEN]);

impl Fingerprint {
    /// The length of the hash, in bytes.
    pub const LEN: usize = 32;

    /// From the 32 bytes of the hash.
    pub fn from_bytes(bytes: [u8; Self::LEN]) -> Self {
        Self(bytes)
    }

    /// The 32 bytes of the hash.
    pub fn as_bytes(&self) -> &[u8; Self::LEN] {
        &self.0
    }

    /// Reads the value of an `a=fingerprint` attribute: `sha-256`, one space
    /// and 32 bytes in hex separated by colons. Letters may be in either
    /// case. `None` for any other hash function or a malformed value.
    pub fn from_sdp(value: &str) -> Option<Self> {
        let (algorithm, hex) = value.trim().split_once(' ')?;
        if !algorithm.eq_ignore_ascii_case(FINGERPRINT_ALGORITHM) {
            return None;
        }
        let mut bytes = [0u8; Self::LEN];
        let mut parts = hex.split(':');
        for byte in &mut bytes {
            let part = parts.next()?;
            if part.len() != 2 || !part.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            *byte = u8::from_str_radix(part, 16).ok()?;
        }
        parts.next().is_none().then_some(Self(bytes))
    }

    /// The value of an `a=fingerprint` attribute, in uppercase hex as
    /// browsers write it.
    pub fn to_sdp(&self) -> String {
        let hex: Vec<String> = self.0.iter().map(|b| format!("{b:02X}")).collect();
        format!("{FINGERPRINT_ALGORITHM} {}", hex.join(":"))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Fingerprint({})", self.to_sdp())
    }
}

/// One end of a channel set up through signaling: the device and the
/// certificate of its DTLS connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The account.
    pub user_id: UserId,
    /// The device.
    pub device_id: DeviceId,
    /// The fingerprint of the device's DTLS certificate on this channel.
    pub fingerprint: Fingerprint,
}

/// Everything the handshake on a channel binds. Both sides build the same
/// binding from what they know; if any part differs, the handshake fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    /// A WebRTC channel set up through signaling. The side that sent the
    /// offer starts the handshake.
    WebRtc {
        /// The direct chat the channel is for.
        room_id: RoomId,
        /// The signaling session.
        session_id: SessionId,
        /// The side that sent the offer.
        offerer: Endpoint,
        /// The side that answered it.
        answerer: Endpoint,
        /// The nonce of the offer.
        offer_nonce: HandshakeNonce,
        /// The nonce of the answer.
        answer_nonce: HandshakeNonce,
    },
    /// A face-to-face channel for migration, on the local network: what the
    /// QR code holds. The phone that scanned it dials and starts the
    /// handshake.
    Local {
        /// The account of the phone that listens.
        user_id: UserId,
        /// The device of the phone that listens.
        device_id: DeviceId,
        /// The static public key of the phone that listens.
        public_key: LocalPublicKey,
        /// The addresses of the invite, in its order.
        addresses: Vec<SocketAddr>,
        /// The one-time key of the invite.
        key: LocalKey,
    },
}

impl Binding {
    /// The Noise protocol of the channel: NNpsk0 on WebRTC channels, NKpsk0
    /// on face-to-face channels, whose listening phone has a static key.
    pub fn noise_protocol(&self) -> &'static str {
        match self {
            Binding::WebRtc { .. } => NOISE_PROTOCOL_WEBRTC,
            Binding::Local { .. } => NOISE_PROTOCOL_LOCAL,
        }
    }

    /// The prologue of the handshake: `usir.p2p`, the protocol version as a
    /// 4-byte big-endian number, then the fields below, each as a 2-byte
    /// big-endian length and its bytes (text in UTF-8).
    ///
    /// - WebRTC: `webrtc`, the room ID, the session ID, then for the side
    ///   that offered and the side that answered in turn: the account, the
    ///   device, `sha-256` and the 32 bytes of the fingerprint.
    /// - Local: `local`, the account and the device of the phone that
    ///   listens, its 32-byte public key, and the addresses as one field:
    ///   for each, in order, 4 or 6, the 4 or 16 bytes of the address and
    ///   the port as 2 bytes big-endian.
    ///
    /// Fails with `USIR_CLIENT_INVALID_INPUT` if a field is longer than
    /// 65 535 bytes or an address has a zone.
    pub fn prologue(&self) -> Result<Vec<u8>> {
        let mut out = Vec::with_capacity(256);
        out.extend_from_slice(PROLOGUE_LABEL);
        out.extend_from_slice(&PROTOCOL_VERSION.to_be_bytes());
        match self {
            Binding::WebRtc {
                room_id,
                session_id,
                offerer,
                answerer,
                ..
            } => {
                field(&mut out, b"webrtc")?;
                field(&mut out, room_id.as_str().as_bytes())?;
                field(&mut out, session_id.as_str().as_bytes())?;
                for end in [offerer, answerer] {
                    field(&mut out, end.user_id.as_str().as_bytes())?;
                    field(&mut out, end.device_id.as_str().as_bytes())?;
                    field(&mut out, FINGERPRINT_ALGORITHM.as_bytes())?;
                    field(&mut out, end.fingerprint.as_bytes())?;
                }
            }
            Binding::Local {
                user_id,
                device_id,
                public_key,
                addresses,
                ..
            } => {
                field(&mut out, b"local")?;
                field(&mut out, user_id.as_str().as_bytes())?;
                field(&mut out, device_id.as_str().as_bytes())?;
                field(&mut out, public_key.as_bytes())?;
                let mut encoded = Vec::with_capacity(addresses.len() * 19);
                for address in addresses {
                    match address {
                        SocketAddr::V4(v4) => {
                            encoded.push(4);
                            encoded.extend_from_slice(&v4.ip().octets());
                        }
                        SocketAddr::V6(v6) if v6.scope_id() == 0 => {
                            encoded.push(6);
                            encoded.extend_from_slice(&v6.ip().octets());
                        }
                        SocketAddr::V6(_) => {
                            return Err(UsirError::invalid_input("the addresses of an invite have no zone"));
                        }
                    }
                    encoded.extend_from_slice(&address.port().to_be_bytes());
                }
                field(&mut out, &encoded)?;
            }
        }
        Ok(out)
    }

    /// The pre-shared key of the handshake: HKDF-SHA256 (RFC 5869) with an
    /// empty salt over the offer's nonce followed by the answer's, or over
    /// the invite's one-time key, with `info` `usir.p2p psk webrtc` or
    /// `usir.p2p psk local`.
    pub fn psk(&self) -> Zeroizing<[u8; 32]> {
        let mut input = Zeroizing::new(Vec::with_capacity(64));
        let info = match self {
            Binding::WebRtc {
                offer_nonce,
                answer_nonce,
                ..
            } => {
                input.extend_from_slice(offer_nonce.as_bytes());
                input.extend_from_slice(answer_nonce.as_bytes());
                PSK_INFO_WEBRTC
            }
            Binding::Local { key, .. } => {
                input.extend_from_slice(key.as_bytes());
                PSK_INFO_LOCAL
            }
        };
        let mut psk = Zeroizing::new([0u8; 32]);
        Hkdf::<Sha256>::new(None, &input)
            .expand(info, psk.as_mut())
            .expect("32 bytes is a valid length for HKDF-SHA256");
        psk
    }
}

/// Appends one length-prefixed field.
fn field(out: &mut Vec<u8>, bytes: &[u8]) -> Result<()> {
    let len =
        u16::try_from(bytes.len()).map_err(|_| UsirError::invalid_input("a field of the prologue is too long"))?;
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(bytes);
    Ok(())
}
