// SPDX-License-Identifier: AGPL-3.0-only

//! The data channel as a [`Transport`] of whole messages, under the session
//! layer: what [`crate::session::secure`] runs the handshake over and then
//! encrypts.

use std::collections::VecDeque;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use async_trait::async_trait;
use bytes::BytesMut;
use futures::future::{Either, select};
use tokio::sync::{Notify, mpsc};
use usir_types::{ConnectionKind, Result, Transport, UsirError};
use webrtc::data_channel::DataChannelEvent;
use webrtc::peer_connection::RTCPeerConnectionState;

use super::peer::{Peer, PeerEvent};
use super::{IceServerSource, lock};
use crate::session::MAX_MESSAGE_LEN;

/// The data channel of one peer connection. Carries binary messages of 1 to
/// [`MAX_MESSAGE_LEN`] bytes; a text message from the other side closes it.
/// Closing it closes the peer connection.
pub(super) struct RawChannel {
    peer: Arc<Peer>,
    open: AtomicBool,
    /// Wakes a waiting `recv` once the channel is closed.
    closing: Notify,
    kind: Mutex<ConnectionKind>,
    /// Messages that arrived while [`RawChannel::opened`] waited, and the
    /// lock that keeps one reader at a time.
    inbox: futures::lock::Mutex<VecDeque<Vec<u8>>>,
}

impl RawChannel {
    pub(super) fn new(peer: Arc<Peer>, kind: ConnectionKind) -> Self {
        Self {
            peer,
            open: AtomicBool::new(true),
            closing: Notify::new(),
            kind: Mutex::new(kind),
            inbox: futures::lock::Mutex::new(VecDeque::new()),
        }
    }

    /// Waits until the data channel is open. `false` if it closed first.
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
        *lock(&self.kind) = kind;
    }

    /// The next event of the data channel; `None` once the channel is
    /// closed, from either side.
    async fn next_event(&self) -> Option<DataChannelEvent> {
        let mut closing = pin!(self.closing.notified());
        closing.as_mut().enable();
        if !self.is_open() {
            return None;
        }
        let event = pin!(self.peer.channel().poll());
        match select(event, closing).await {
            Either::Left((event, _)) => event,
            Either::Right(_) => None,
        }
    }

    /// Marks the channel closed and wakes a waiting `recv`.
    fn shut(&self) {
        self.open.store(false, Ordering::SeqCst);
        self.closing.notify_waiters();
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
        if self
            .peer
            .channel()
            .send(BytesMut::from(frame.as_slice()))
            .await
            .is_err()
        {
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
        self.shut();
        self.peer.close().await;
    }

    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    fn connection_kind(&self) -> ConnectionKind {
        *lock(&self.kind)
    }

    fn max_frame_len(&self) -> usize {
        MAX_MESSAGE_LEN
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
