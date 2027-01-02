// SPDX-License-Identifier: AGPL-3.0-only

//! The handshake over a channel, and the channel that encrypts each frame.

use std::fmt;
use std::ops::Range;
use std::sync::Arc;

use async_trait::async_trait;
use futures::lock::Mutex;
use usir_types::transport::MAX_FRAME_LEN;
use usir_types::{ConnectionKind, Result, Rng, Transport, UsirError};

use super::Binding;
use super::noise::{Handshake, MAX_MESSAGE_LEN, Role, SessionKeys, StaticKeypair, handshake_failed};

/// The nonces of the messages on the channel itself, in one direction, and
/// of those on the channel for files. The same keys encrypt both, so no nonce
/// may serve twice. The last one of all is reserved by Noise.
const CONTROL_NONCES: Range<u64> = 0..1 << 63;
const FILE_NONCES: Range<u64> = 1 << 63..u64::MAX;

/// Runs the handshake of C5 over `raw` and returns the channel that
/// encrypts every frame with the session keys, together with that for files
/// if `raw` has one. `listening` is as for [`Handshake::new`].
///
/// `raw` carries whole messages in order and must take messages of
/// [`MAX_MESSAGE_LEN`] bytes. Fails with `USIR_P2P_CONNECT_FAILED` if the
/// handshake fails, for example because the other side built a different
/// binding, or if `raw` closes first; `raw` is closed then. There is no
/// time limit here: the connector bounds the whole setup by its budget and
/// closes `raw` when it runs out.
pub async fn secure(
    raw: Arc<dyn Transport>,
    binding: &Binding,
    role: Role,
    listening: Option<&StaticKeypair>,
    rng: Arc<dyn Rng>,
) -> Result<SecureTransport> {
    if raw.max_frame_len() < MAX_MESSAGE_LEN {
        return Err(UsirError::invalid_input("the channel cannot carry Noise messages"));
    }
    let result = match Handshake::new(binding, role, listening, rng) {
        Ok(handshake) => run(raw.as_ref(), handshake).await,
        Err(err) => Err(err),
    };
    match result {
        Ok(keys) => {
            let keys = Arc::new(keys);
            let files = raw.files().map(|files| {
                let files = SecureTransport::new(files, keys.clone(), FILE_NONCES, None);
                Arc::new(files)
            });
            Ok(SecureTransport::new(raw, keys, CONTROL_NONCES, files))
        }
        Err(err) => {
            raw.close().await;
            Err(err)
        }
    }
}

async fn run(raw: &dyn Transport, mut handshake: Handshake) -> Result<SessionKeys> {
    while !handshake.is_finished() {
        if handshake.is_my_turn() {
            let message = handshake.write_message()?;
            raw.send(message).await.map_err(|_| handshake_failed())?;
        } else {
            let message = raw.recv().await.ok().flatten().ok_or_else(handshake_failed)?;
            handshake.read_message(&message)?;
        }
    }
    handshake.finish()
}

/// A channel whose frames are encrypted and authenticated with the session
/// keys of the handshake. A message that does not authenticate (changed,
/// replayed, reordered or from someone else) closes the channel.
pub struct SecureTransport {
    raw: Arc<dyn Transport>,
    keys: Arc<SessionKeys>,
    /// The nonces left for the messages sent. Held while one is sent, so that
    /// messages leave in the order of their nonces.
    sending: Mutex<Range<u64>>,
    /// Those of the messages received.
    receiving: Mutex<Range<u64>>,
    files: Option<Arc<SecureTransport>>,
}

impl fmt::Debug for SecureTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecureTransport")
            .field("initiator", &self.keys.is_initiator())
            .finish_non_exhaustive()
    }
}

impl SecureTransport {
    fn new(raw: Arc<dyn Transport>, keys: Arc<SessionKeys>, nonces: Range<u64>, files: Option<Arc<Self>>) -> Self {
        Self {
            raw,
            keys,
            sending: Mutex::new(nonces.clone()),
            receiving: Mutex::new(nonces),
            files,
        }
    }

    /// The handshake hash: the same on both sides, unique to the session.
    pub fn handshake_hash(&self) -> &[u8; 32] {
        self.keys.handshake_hash()
    }
}

#[async_trait]
impl Transport for SecureTransport {
    async fn send(&self, frame: Vec<u8>) -> Result<()> {
        if frame.len() > MAX_FRAME_LEN {
            return Err(UsirError::invalid_input("the frame is too large"));
        }
        let mut nonces = self.sending.lock().await;
        if !self.raw.is_open() {
            return Err(UsirError::closed("the channel is closed"));
        }
        if nonces.is_empty() {
            // No session gets near that.
            self.raw.close().await;
            return Err(UsirError::closed("the channel used up its nonces"));
        }
        let message = self.keys.encrypt(nonces.start, &frame)?;
        nonces.start += 1;
        self.raw.send(message).await
    }

    async fn recv(&self) -> Result<Option<Vec<u8>>> {
        let mut nonces = self.receiving.lock().await;
        let Some(message) = self.raw.recv().await? else {
            return Ok(None);
        };
        match self.keys.decrypt(nonces.start, &message) {
            Some(frame) if !nonces.is_empty() => {
                nonces.start += 1;
                Ok(Some(frame))
            }
            _ => {
                self.raw.close().await;
                Err(UsirError::closed("a frame did not authenticate; the channel is closed"))
            }
        }
    }

    async fn close(&self) {
        self.raw.close().await;
    }

    async fn under_way(&self) -> u64 {
        self.raw.under_way().await
    }

    fn is_open(&self) -> bool {
        self.raw.is_open()
    }

    fn connection_kind(&self) -> ConnectionKind {
        self.raw.connection_kind()
    }

    fn max_frame_len(&self) -> usize {
        MAX_FRAME_LEN
    }

    fn files(&self) -> Option<Arc<dyn Transport>> {
        let files = self.files.clone()?;
        Some(files)
    }
}
