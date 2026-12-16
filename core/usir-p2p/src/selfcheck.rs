// SPDX-License-Identifier: AGPL-3.0-only

//! Self-check for the app builds (G0 item 6): create a WebRTC data channel
//! and an offer for it. Needs a tokio runtime; makes no network request.

use std::sync::Arc;

use usir_types::{Result, UsirError};
use webrtc::peer_connection::{
    PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCConfigurationBuilder,
};
use webrtc::runtime::default_runtime;

/// What the self-check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct P2pReport {
    /// Length of the offer's SDP in bytes.
    pub offer_len: usize,
}

struct Quiet;

impl PeerConnectionEventHandler for Quiet {}

/// Builds a peer connection without ICE servers, adds a data channel,
/// creates an offer, sets it as the local description, checks that it
/// offers a data channel and closes the connection.
pub async fn selfcheck() -> Result<P2pReport> {
    let runtime = default_runtime().ok_or_else(|| UsirError::internal("selfcheck: no async runtime for webrtc"))?;
    let peer = PeerConnectionBuilder::new()
        .with_configuration(RTCConfigurationBuilder::new().build())
        .with_runtime(runtime)
        .with_handler(Arc::new(Quiet))
        .with_udp_addrs(vec!["0.0.0.0:0".to_owned()])
        .build()
        .await
        .map_err(|e| fail("build peer connection", e))?;

    let result = offer(&peer).await;
    let closed = peer.close().await.map_err(|e| fail("close", e));
    let report = result?;
    closed?;
    Ok(report)
}

async fn offer(peer: &impl PeerConnection) -> Result<P2pReport> {
    peer.create_data_channel("usir-selfcheck", None)
        .await
        .map_err(|e| fail("data channel", e))?;
    let offer = peer.create_offer(None).await.map_err(|e| fail("create offer", e))?;
    peer.set_local_description(offer)
        .await
        .map_err(|e| fail("set local description", e))?;
    let local = peer
        .local_description()
        .await
        .ok_or_else(|| UsirError::internal("selfcheck: no local description"))?;
    if !local.sdp.contains("m=application") || !local.sdp.contains("webrtc-datachannel") {
        return Err(UsirError::internal("selfcheck: the offer has no data channel"));
    }
    Ok(P2pReport {
        offer_len: local.sdp.len(),
    })
}

fn fail(step: &str, err: impl std::fmt::Display) -> UsirError {
    UsirError::internal(format!("selfcheck {step}: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn creates_a_data_channel_offer() {
        let report = selfcheck().await.unwrap();
        assert!(report.offer_len > 100);
    }
}
