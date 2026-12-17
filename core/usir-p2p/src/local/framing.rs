// SPDX-License-Identifier: AGPL-3.0-only

//! Whole messages over a TCP connection: each message has its length in
//! front, as 2 bytes big-endian, and is 1 to 65535 bytes long
//! (`docs/protocol/wp5-session.md`, section 2). A length of 0 is a
//! protocol error and closes the connection.

use std::fmt;
use std::io;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use futures::future::{Either, select};
use futures::lock::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::Notify;
use usir_types::{ConnectionKind, Result, Transport, UsirError};

/// The largest message: what 2 bytes of length can say, and the largest
/// Noise message.
pub(crate) const MAX_MESSAGE_LEN: usize = u16::MAX as usize;

/// A TCP connection that carries whole messages, for the session layer.
pub(crate) struct Framed {
    reader: Mutex<Reader>,
    /// `None` once the write side is shut.
    writer: Mutex<Option<OwnedWriteHalf>>,
    open: AtomicBool,
    /// Wakes whatever waits on the connection when it closes.
    closing: Notify,
}

struct Reader {
    half: OwnedReadHalf,
    /// Bytes read but not returned yet. They stay here when a `recv` is
    /// dropped halfway, so no message is ever cut.
    buffer: Vec<u8>,
}

impl fmt::Debug for Framed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // No addresses: they never go into logs.
        f.debug_struct("Framed")
            .field("open", &self.is_open())
            .finish_non_exhaustive()
    }
}

fn closed() -> UsirError {
    UsirError::closed("the connection is closed")
}

impl Framed {
    pub(crate) fn new(stream: TcpStream) -> Self {
        // Small messages go out at once; a failure only costs latency.
        let _ = stream.set_nodelay(true);
        let (half, writer) = stream.into_split();
        Self {
            reader: Mutex::new(Reader {
                half,
                buffer: Vec::new(),
            }),
            writer: Mutex::new(Some(writer)),
            open: AtomicBool::new(true),
            closing: Notify::new(),
        }
    }

    /// Marks the connection closed and wakes everything waiting on it.
    fn shut(&self) {
        self.open.store(false, Ordering::SeqCst);
        self.closing.notify_waiters();
    }
}

impl Reader {
    /// The next message, or `None` when the other side closed the
    /// connection or sent a length of 0. Cancel-safe.
    async fn next(&mut self) -> io::Result<Option<Vec<u8>>> {
        loop {
            let wanted = match self.buffer.get(..2) {
                Some(&[high, low]) => {
                    let len = usize::from(u16::from_be_bytes([high, low]));
                    if len == 0 {
                        return Ok(None);
                    }
                    if self.buffer.len() >= 2 + len {
                        let message = self.buffer[2..2 + len].to_vec();
                        self.buffer.drain(..2 + len);
                        return Ok(Some(message));
                    }
                    2 + len
                }
                _ => 2,
            };
            self.buffer.reserve(wanted - self.buffer.len());
            // read_buf keeps what it read even if this future is dropped.
            if self.half.read_buf(&mut self.buffer).await? == 0 {
                return Ok(None);
            }
        }
    }
}

/// Closes the connection unless disarmed: a message half written cannot be
/// taken back, so a dropped `send` ends the connection.
struct CloseUnlessDone<'a> {
    framed: &'a Framed,
    done: bool,
}

impl Drop for CloseUnlessDone<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.framed.shut();
        }
    }
}

#[async_trait]
impl Transport for Framed {
    async fn send(&self, frame: Vec<u8>) -> Result<()> {
        let Ok(len) = u16::try_from(frame.len()) else {
            return Err(UsirError::invalid_input("the message is too large"));
        };
        if len == 0 {
            return Err(UsirError::invalid_input("a message is not empty"));
        }
        let mut closing = pin!(self.closing.notified());
        closing.as_mut().enable();
        if !self.is_open() {
            return Err(closed());
        }
        let mut writer = self.writer.lock().await;
        let Some(mut half) = writer.take() else {
            return Err(closed());
        };
        let mut message = Vec::with_capacity(2 + frame.len());
        message.extend_from_slice(&len.to_be_bytes());
        message.extend_from_slice(&frame);
        let mut guard = CloseUnlessDone {
            framed: self,
            done: false,
        };
        let written = match select(pin!(half.write_all(&message)), closing).await {
            Either::Left((result, _)) => result.is_ok(),
            Either::Right(_) => false,
        };
        if written && self.is_open() {
            *writer = Some(half);
            guard.done = true;
            Ok(())
        } else {
            // Dropping the write half shuts it, so the other side sees the end.
            Err(closed())
        }
    }

    async fn recv(&self) -> Result<Option<Vec<u8>>> {
        let mut closing = pin!(self.closing.notified());
        closing.as_mut().enable();
        if !self.is_open() {
            return Ok(None);
        }
        let mut reader = self.reader.lock().await;
        match select(pin!(reader.next()), closing).await {
            Either::Left((Ok(Some(message)), _)) => Ok(Some(message)),
            // The other side closed, the connection broke, or a length of 0.
            Either::Left((Ok(None) | Err(_), _)) => {
                self.shut();
                Ok(None)
            }
            Either::Right(_) => Ok(None),
        }
    }

    async fn close(&self) {
        self.shut();
        if let Some(mut half) = self.writer.lock().await.take() {
            let _ = half.shutdown().await;
        }
    }

    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    fn connection_kind(&self) -> ConnectionKind {
        ConnectionKind::Direct
    }

    fn max_frame_len(&self) -> usize {
        MAX_MESSAGE_LEN
    }
}
