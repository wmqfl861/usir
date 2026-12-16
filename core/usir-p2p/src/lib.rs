// SPDX-License-Identifier: AGPL-3.0-only

//! Direct connections between two phones (WP5).
//!
//! WP5 implements [`usir_types::Transport`] here as a WebRTC data channel
//! with webrtc-rs 0.21.4 (pinned exactly), and [`usir_types::Signaling`] over
//! encrypted to-device messages: ICE with STUN and the relay, the connection
//! kind for the delivery-path marker, and the measurements for
//! `DiagnosticsApi`. DTLS uses aws-lc-rs, the same as TLS in the rest of
//! the app.
//!
//! Until then this crate only has the [`selfcheck`] run by the app builds.

pub mod selfcheck;
