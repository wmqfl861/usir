// SPDX-License-Identifier: AGPL-3.0-only

//! Signaling for direct connections.
//!
//! Defined by WP5: sending and receiving the messages that set up a
//! [`crate::Transport`] (offers, answers and ICE candidates), carried as
//! encrypted to-device messages through [`crate::MatrixGateway`] in the
//! format of C4. Every message carries the time it was sent and how long it
//! stays valid; expired messages are dropped.
//!
//! 0B only declares the interface; WP5 adds the methods and the fake in
//! `usir_testkit::signaling`.

/// Exchanges signaling messages with the devices of a peer.
pub trait Signaling: Send + Sync {}
