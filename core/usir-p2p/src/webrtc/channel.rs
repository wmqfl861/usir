// SPDX-License-Identifier: AGPL-3.0-only

//! The two data channels as [`Transport`]s of whole messages, under the
//! session layer: what [`crate::session::secure`] runs the handshake over and
//! then encrypts.

use std::collections::VecDeque;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use async_trait::async_trait;
use bytes::BytesMut;
use futures::future::{Either, select};
use tokio::sync::{Notify, mpsc};
use usir_types::{ConnectionKind, Result, Transport, UsirError};
use webrtc::data_channel::{DataChannel, DataChannelEvent};
use webrtc::peer_connection::RTCPeerConnectionState;

use super::peer::{Peer, PeerEvent};
use super::{IceServerSource, lock};
use crate::session::MAX_MESSAGE_LEN;

#[cfg(test)]
mod tests;

/// A data channel of a peer connection. Carries binary messages of 1 to
/// [`MAX_MESSAGE_LEN`] bytes; a text message from the other side closes it.
/// Closing it closes the peer connection, and so the other one.
pub(super) struct RawChannel {
    channel: Arc<dyn DataChannel>,
    connection: Arc<Connection>,
    /// Messages that arrived while [`RawChannel::opened`] waited, and the
    /// lock that keeps one reader at a time.
    inbox: futures::lock::Mutex<VecDeque<Vec<u8>>>,
    /// The one for files, which goes with this one.
    files: Option<Arc<RawChannel>>,
}

/// What the two data channels have in common.
struct Connection {
    peer: Arc<Peer>,
    open: AtomicBool,
    /// Wakes a waiting `recv` once the connection is closed.
    closing: Notify,
    kind: Mutex<ConnectionKind>,
}

impl RawChannel {
    /// The channel of `peer` for the messages, with that for files.
    pub(super) fn new(peer: Arc<Peer>, kind: ConnectionKind) -> Self {
        let connection = Arc::new(Connection {
            peer: peer.clone(),
            open: AtomicBool::new(true),
            closing: Notify::new(),
            kind: Mutex::new(kind),
        });
        let of = |channel: &Arc<dyn DataChannel>, files| Self {
            channel: channel.clone(),
            connection: connection.clone(),
            inbox: futures::lock::Mutex::new(VecDeque::new()),
            files,
        };
        let files = Arc::new(of(peer.files(), None));
        of(peer.channel(), Some(files))
    }

    /// Waits until the data channel is open, and with it the one for files:
    /// webrtc-rs opens all that were negotiated out of band at once. `false`
    /// if it closed first.
    pub(super) async fn opened(&self) -> bool {
        let mut inbox = self.inbox.lock().await;
        loop {
            match self.next_event().await {
                Some(DataChannelEvent::OnOpen) => return true,
                Some(DataChannelEvent::OnMessage(message)) if !message.is_string => {
                    inbox.push_back(message.data.to_vec());
                }
                Some(DataChannelEvent::OnMessage(_) | DataChannelEvent::OnClose) | None => {
                    self.close().await;
                    return false;
                }
                Some(_) => {}
            }
        }
    }

    /// The path the channel takes, once known.
    pub(super) fn set_kind(&self, kind: ConnectionKind) {
        *lock(&self.connection.kind) = kind;
    }

    /// The next event of the data channel; `None` once the channel is
    /// closed, from either side.
    async fn next_event(&self) -> Option<DataChannelEvent> {
        let mut closing = pin!(self.connection.closing.notified());
        closing.as_mut().enable();
        if !self.is_open() {
            return None;
        }
        let event = pin!(self.channel.poll());
        match select(event, closing).await {
            Either::Left((event, _)) => event,
            Either::Right(_) => None,
        }
    }
}

#[async_trait]
impl Transport for RawChannel {
    async fn send(&self, frame: Vec<u8>) -> Result<()> {
        if frame.is_empty() || frame.len() > MAX_MESSAGE_LEN {
            return Err(UsirError::invalid_input("a message must have 1 to 65535 bytes"));
        }
        if !self.is_open() {
            return Err(UsirError::closed("the channel is closed"));
        }
        // Waits while the send buffer is full (`SEND_BUFFER_LIMIT`).
        if self.channel.send(BytesMut::from(frame.as_slice())).await.is_err() {
            self.close().await;
            return Err(UsirError::closed("the channel is closed"));
        }
        Ok(())
    }

    async fn recv(&self) -> Result<Option<Vec<u8>>> {
        let mut inbox = self.inbox.lock().await;
        if let Some(message) = inbox.pop_front() {
            return Ok(Some(message));
        }
        loop {
            match self.next_event().await {
                Some(DataChannelEvent::OnMessage(message)) if !message.is_string => {
                    return Ok(Some(message.data.to_vec()));
                }
                Some(DataChannelEvent::OnMessage(_) | DataChannelEvent::OnClose) | None => {
                    self.close().await;
                    return Ok(None);
                }
                Some(_) => {}
            }
        }
    }

    async fn close(&self) {
        self.connection.open.store(false, Ordering::SeqCst);
        self.connection.closing.notify_waiters();
        self.connection.peer.close().await;
    }

    async fn under_way(&self) -> u64 {
        // What SCTP has no acknowledgement for. A closed channel has nothing.
        self.channel.outstanding_bytes().await.map_or(0, |bytes| bytes as u64)
    }

    fn is_open(&self) -> bool {
        self.connection.open.load(Ordering::SeqCst)
    }

    fn connection_kind(&self) -> ConnectionKind {
        *lock(&self.connection.kind)
    }

    fn max_frame_len(&self) -> usize {
        MAX_MESSAGE_LEN
    }

    fn files(&self) -> Option<Arc<dyn Transport>> {
        let files = self.files.clone()?;
        Some(files)
    }
}

/// Closes the channel once its peer connection failed (ICE lost the path)
/// or closed, and tells `source` when a path through a relay was lost. Ends
/// with the connection's events, when the connection is gone.
pub(super) async fn watch(
    channel: Weak<RawChannel>,
    mut events: mpsc::UnboundedReceiver<PeerEvent>,
    source: Arc<dyn IceServerSource>,
) {
    while let Some(event) = events.recv().await {
        let PeerEvent::State(state @ (RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed)) = event else {
            continue;
        };
        if let Some(channel) = channel.upgrade() {
            if state == RTCPeerConnectionState::Failed && channel.connection_kind() == ConnectionKind::Relayed {
                source.did_not_work();
            }
            channel.close().await;
        }
        return;
    }
}
