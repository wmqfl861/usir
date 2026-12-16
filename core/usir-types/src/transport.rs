// SPDX-License-Identifier: AGPL-3.0-only

//! A reliable channel between two phones.
//!
//! Defined by WP5. The real implementation is a WebRTC data channel in
//! `usir-p2p`; WP4's face-to-face migration uses it too. Fake:
//! `usir_testkit::transport::LoopbackTransport`, with adjustable delay, loss
//! and disconnection for testing delivery receipts and resending.
//!
//! Still to add by WP5: establishing a channel (through [`crate::Signaling`]),
//! the largest frame size, and the measurements for `DiagnosticsApi`.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::Result;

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
    /// Sends one frame. Fails with `USIR_CLIENT_CLOSED` once the channel is
    /// closed.
    async fn send(&self, frame: Vec<u8>) -> Result<()>;

    /// The next frame, or `None` once the channel is closed.
    async fn recv(&self) -> Result<Option<Vec<u8>>>;

    /// Closes the channel for both sides. Frames in flight are lost.
    async fn close(&self);

    /// Whether the channel is still open.
    fn is_open(&self) -> bool;

    /// The path the channel currently takes.
    fn connection_kind(&self) -> ConnectionKind;
}
