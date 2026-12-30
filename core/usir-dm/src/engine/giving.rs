// SPDX-License-Identifier: AGPL-3.0-only

//! Sends the files that the peer's phone asks for, on the channel for files.
//!
//! What it asks for goes in pieces, the file first of which the least is
//! left: a picture does not wait for a video that is on its way. Only so many
//! pieces are out that the peer has not taken yet, or the messages on the
//! other channel would wait for them ([`FILE_WINDOW`]).

use std::collections::BTreeMap;
use std::sync::Arc;

use futures::channel::mpsc;
use futures::future::{BoxFuture, Fuse, FusedFuture};
use futures::stream::StreamExt;
use futures::{FutureExt, select_biased};
use usir_types::archive::{FileReader, codes};
use usir_types::transport::FILE_WINDOW;
use usir_types::{ConversationId, MessageId, Result, Transport, UsirError};

use super::moving::{Mover, Moving, Transfer};
use crate::frame::{self, Body, FileChunk, FilePart, FileStop};

/// How many bytes of a file one frame has. The larger they are, the longer a
/// message waits for the one that is just going.
const PIECE: usize = 16 << 10;
/// How many are read at once: as many as the archive has in one block.
pub(super) const READ_AT_ONCE: usize = 64 << 10;
/// How many files one side asks for at the same time.
pub(super) const AT_ONCE: usize = 16;

/// One of the files of a message.
pub(super) type Which = (MessageId, FilePart);

/// What the engine says.
pub(super) enum Order {
    /// The peer asks for a file, from this byte on.
    Send(Which, Arc<dyn FileReader>, u64),
    /// It does not want the file any more, or is not to have it.
    Stop(Which),
    /// The peer has taken so many frames since the channel is up.
    Taken(u64),
}

/// What gives the files of a chat on one channel.
pub(super) struct Giver {
    pub chat: ConversationId,
    /// The channel beside the one for files.
    pub messages: Arc<dyn Transport>,
    /// Counts how much has gone.
    pub moving: Moving,
}

/// A file on its way.
struct Leaving {
    reader: Arc<dyn FileReader>,
    /// Where the next piece begins.
    at: u64,
    /// What is read of it from there on.
    read: Vec<u8>,
    /// Hears how far it is, unless it is the small version of an image.
    mover: Option<Mover>,
}

impl Leaving {
    fn left(&self) -> u64 {
        self.reader.size().saturating_sub(self.at)
    }

    /// The next piece, and where it begins.
    async fn next_piece(&mut self) -> Result<(u64, Vec<u8>)> {
        if self.read.is_empty() {
            self.read = self.reader.read_at(self.at, READ_AT_ONCE).await?;
        }
        if self.read.is_empty() {
            return Err(UsirError::internal("a file ends before its end"));
        }
        let rest = self.read.split_off(PIECE.min(self.read.len()));
        let piece = std::mem::replace(&mut self.read, rest);
        let at = self.at;
        self.at += piece.len() as u64;
        if let Some(mover) = &self.mover {
            mover.has_done(self.at);
        }
        Ok((at, piece))
    }
}

impl Giver {
    /// Sends what `orders` asks for on `files`, until the channel closes or
    /// nobody gives orders any more.
    pub async fn run(self, files: Arc<dyn Transport>, mut orders: mpsc::UnboundedReceiver<Order>) {
        let mut leaving = BTreeMap::new();
        let (mut sent, mut taken) = (0, 0);
        // One that has begun goes to its end: both sides count them.
        let mut frame: Fuse<BoxFuture<'_, Result<()>>> = Fuse::terminated();
        loop {
            if frame.is_terminated()
                && sent - taken < FILE_WINDOW as u64
                && let Some(piece) = next_piece(&mut leaving, &*self.messages).await
            {
                sent += 1;
                frame = files.send(piece).fuse();
            }
            select_biased! {
                order = orders.next() => match order {
                    Some(Order::Send(which, reader, at)) => {
                        // Nobody who keeps to the protocol asks for more.
                        if leaving.len() < AT_ONCE {
                            let file = self.begin(&which, reader, at);
                            leaving.insert(which, file);
                        }
                    }
                    Some(Order::Stop(which)) => drop(leaving.remove(&which)),
                    Some(Order::Taken(frames)) => taken = frames.min(sent),
                    None => return,
                },
                result = frame => if result.is_err() {
                    return;
                }
            }
        }
    }

    fn begin(&self, (message, part): &Which, reader: Arc<dyn FileReader>, at: u64) -> Leaving {
        let begins = || {
            let transfer = Transfer {
                done: at,
                total: reader.size(),
                leaves: true,
            };
            self.moving.begin((self.chat.clone(), message.clone()), transfer)
        };
        let mover = (*part == FilePart::Whole).then(begins);
        Leaving {
            reader,
            at,
            read: Vec::new(),
            mover,
        }
    }
}

/// The frame with the next piece of the file of which the least is left. The
/// peer hears on `messages` of one that cannot be read.
async fn next_piece(leaving: &mut BTreeMap<Which, Leaving>, messages: &dyn Transport) -> Option<Vec<u8>> {
    loop {
        let (which, file) = leaving.iter_mut().min_by_key(|(_, file)| file.left())?;
        let which = which.clone();
        let piece = file.next_piece().await;
        if piece.is_err() || file.left() == 0 {
            leaving.remove(&which);
        }
        let (message, part) = which;
        let (message_id, part) = (message.into_string(), part.into());
        match piece {
            Ok((offset, data)) => {
                return Some(frame::encode(Body::FileChunk(FileChunk {
                    message_id,
                    part,
                    offset,
                    data,
                })));
            }
            Err(error) => {
                let gone = error.code == codes::FILE_DAMAGED;
                let stop = FileStop { message_id, part, gone };
                // When this fails the other channel is closed as well.
                let _ = messages.send(frame::encode(Body::FileStop(stop))).await;
            }
        }
    }
}
