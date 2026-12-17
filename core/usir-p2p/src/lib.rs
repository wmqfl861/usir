// SPDX-License-Identifier: AGPL-3.0-only

//! Direct connections between two phones (WP5).
//!
//! - [`MatrixSignaling`]: [`usir_types::Signaling`] over encrypted
//!   to-device messages.
//! - [`session`]: the Noise handshake of C5 on every channel, and the
//!   channel that encrypts each frame with the session keys.
//! - [`webrtc`]: [`usir_types::transport::Connector`] over WebRTC data
//!   channels (webrtc-rs 0.21.4, pinned exactly) with [`session`] on top:
//!   ICE with STUN and the relay, and the connection kind for the
//!   delivery-path marker. DTLS uses aws-lc-rs, the same as TLS in the rest
//!   of the app.
//! - [`local`]: face-to-face channels over TCP on the local network, the
//!   real [`usir_types::transport::LocalConnector`] (WP4's migration).
//! - [`selfcheck`]: the check the app builds run.
//!
//! Still to come here: the byte counters and measurements for
//! `DiagnosticsApi`, and the file channels of C5.

pub mod local;
pub mod selfcheck;
pub mod session;
mod signaling;
pub mod webrtc;

pub use signaling::MatrixSignaling;
