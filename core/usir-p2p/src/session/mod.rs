// SPDX-License-Identifier: AGPL-3.0-only

//! The session layer of C5: a Noise handshake on every channel, then every
//! frame encrypted with the session keys.
//!
//! Noise with X25519, ChaCha20-Poly1305 and SHA-256, with `snow`. What
//! authenticates the two sides is a pre-shared key that only they know,
//! and the prologue, which both build from what they know of the channel.
//!
//! - WebRTC channels use the pattern NNpsk0. The pre-shared key comes from
//!   the nonces of the offer and the answer, which travelled end-to-end
//!   encrypted between the two devices, and the prologue holds the room,
//!   the signaling session, both accounts and devices and both DTLS
//!   certificate fingerprints. A relay or anyone between the two DTLS ends
//!   cannot complete the handshake.
//! - Face-to-face channels for migration use NKpsk0: the listening phone
//!   has a static key pair for each invite ([`StaticKeypair`]), whose
//!   public key is in the QR code next to the one-time key, the pre-shared
//!   key. The prologue holds the rest of the QR code. Someone who only saw
//!   the QR code cannot pose as the listening phone.
//!
//! [`Binding`] says what is bound, [`Handshake`] and [`SessionKeys`] are the
//! handshake without input or output, and [`secure`] runs it over a
//! channel and returns a [`SecureTransport`]. The layout is in
//! `docs/protocol/wp5-session.md` and checked against
//! `contracts/testvectors/p2p/handshake.json`.

mod binding;
mod channel;
mod noise;

#[cfg(test)]
mod tests;

pub use binding::{Binding, Endpoint, FINGERPRINT_ALGORITHM, Fingerprint};
pub use channel::{SecureTransport, secure};
pub use noise::{
    HANDSHAKE_MESSAGE_LEN, Handshake, MAX_MESSAGE_LEN, NOISE_PROTOCOL_LOCAL, NOISE_PROTOCOL_WEBRTC, Role, SessionKeys,
    StaticKeypair, TAG_LEN,
};

/// The version of the direct-connection protocol (C5), bound in the
/// prologue. The same as `protocol_version` in the `Hello` frame.
pub const PROTOCOL_VERSION: u32 = 1;
