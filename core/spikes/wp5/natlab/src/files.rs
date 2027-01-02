// SPDX-License-Identifier: AGPL-3.0-only

//! The way of files through the server, over the networks of the lab.
//!
//! The fake homeserver is in this process: it has a file as soon as
//! `usir-media` gives it one. So before that takes a file there, or gets one,
//! as many bytes go over a TCP connection between the phone and an address on
//! the "internet". That gives the time it takes, and how far a file is
//! meanwhile. The phone sends as phones do (CUBIC), and the server as an
//! installed one does (BBR).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use futures::future::{AbortHandle, Abortable};
use nix::sys::socket::setsockopt;
use nix::sys::socket::sockopt::TcpCongestion;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use usir_media::Media;
use usir_testkit::archive::MemoryArchive;
use usir_types::archive::Mutation;
use usir_types::content::files_of;
use usir_types::error::codes::CANCELLED;
use usir_types::media::{Downloads, Uploads};
use usir_types::{Archive, ConversationId, ErrorKind, EventId, MessageId, Result, RoomId, UsirError};

/// How many files go each way at a time, as in `usir-media`.
const AT_ONCE: usize = 2;
const PIECE: usize = 16 << 10;

/// Which way a file goes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Way {
    Up,
    Down,
}

fn control_congestion(stream: &TcpStream, algorithm: &str) {
    setsockopt(stream, TcpCongestion, &OsString::from(algorithm)).expect("the kernel has it");
}

async fn give(stream: &mut TcpStream, size: u64, gone: &AtomicU64) -> io::Result<()> {
    let piece = [0; PIECE];
    let mut left = size;
    while left > 0 {
        let some = stream.write(&piece[..left.min(PIECE as u64) as usize]).await? as u64;
        gone.fetch_add(some, Ordering::Relaxed);
        left -= some;
    }
    Ok(())
}

async fn take(stream: &mut TcpStream, size: u64, come: &AtomicU64) -> io::Result<()> {
    let mut piece = [0; PIECE];
    let mut left = size;
    while left > 0 {
        let some = stream.read(&mut piece[..left.min(PIECE as u64) as usize]).await? as u64;
        if some == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        come.fetch_add(some, Ordering::Relaxed);
        left -= some;
    }
    Ok(())
}

/// The server, at an address of the namespace that this runs in.
pub async fn serve(address: SocketAddr) {
    let listener = TcpListener::bind(address).await.expect("the server listens");
    loop {
        let (mut stream, _) = listener.accept().await.expect("a phone connects");
        control_congestion(&stream, "bbr");
        tokio::spawn(async move {
            let size = stream.read_i64().await?;
            let counted = AtomicU64::new(0);
            if size > 0 {
                take(&mut stream, size.unsigned_abs(), &counted).await?;
                stream.write_u8(0).await
            } else {
                give(&mut stream, size.unsigned_abs(), &counted).await?;
                // The phone closes once it has everything.
                stream.read_u8().await.map(drop)
            }
        });
    }
}

/// A file on its way.
struct Moving {
    bytes: Arc<AtomicU64>,
    stop: AbortHandle,
}

/// How the files of one phone get to the server and from it.
pub struct ThroughServer {
    media: Media,
    archive: Arc<MemoryArchive>,
    server: SocketAddr,
    places: [Semaphore; 2],
    moving: Mutex<BTreeMap<(Way, MessageId), Moving>>,
    /// How many bytes of each file went, also of those that were stopped.
    went: Mutex<BTreeMap<(Way, MessageId), u64>>,
    /// The files that came whole.
    came: Mutex<BTreeSet<MessageId>>,
}

impl ThroughServer {
    pub fn new(media: Media, archive: Arc<MemoryArchive>, server: SocketAddr) -> Self {
        Self {
            media,
            archive,
            server,
            places: [Semaphore::new(AT_ONCE), Semaphore::new(AT_ONCE)],
            moving: Mutex::default(),
            went: Mutex::default(),
            came: Mutex::default(),
        }
    }

    /// How many bytes of the file of a message went this way, also when it was
    /// stopped.
    pub fn bytes(&self, way: Way, message: &MessageId) -> u64 {
        let before = self.went.lock().unwrap().get(&(way, message.clone())).copied();
        before.unwrap_or_default() + self.so_far(way, message)
    }

    /// Whether the file of a message came whole from the server.
    pub fn brought(&self, message: &MessageId) -> bool {
        self.came.lock().unwrap().contains(message)
    }

    async fn go(&self, way: Way, size: u64, bytes: &AtomicU64) -> io::Result<()> {
        let _place = self.places[way as usize].acquire().await;
        let mut stream = TcpStream::connect(self.server).await?;
        control_congestion(&stream, "cubic");
        let size_and_way = i64::try_from(size).unwrap_or(i64::MAX);
        match way {
            Way::Up => {
                stream.write_i64(size_and_way).await?;
                give(&mut stream, size, bytes).await?;
                stream.read_u8().await.map(drop)
            }
            Way::Down => {
                stream.write_i64(-size_and_way).await?;
                take(&mut stream, size, bytes).await
            }
        }
    }

    /// Takes the bytes of a file there, or gets them.
    async fn carry(&self, way: Way, conversation: &ConversationId, message: &MessageId) -> Result<()> {
        let record = self.archive.message(conversation, message).await?;
        let content = record.ok_or_else(|| UsirError::not_found("no such message"))?.content;
        let size = files_of(&content).iter().map(|file| file.size).sum();
        let (stop, stopped) = AbortHandle::new_pair();
        let bytes = Arc::new(AtomicU64::new(0));
        let key = (way, message.clone());
        let moving = Moving {
            bytes: bytes.clone(),
            stop,
        };
        self.moving.lock().unwrap().insert(key.clone(), moving);
        let _over = Over { files: self, key };
        match Abortable::new(self.go(way, size, &bytes), stopped).await {
            Ok(went) => went.map_err(|error| UsirError::network(error.to_string())),
            Err(_) => Err(UsirError::new(ErrorKind::Cancelled, CANCELLED, "not wanted any more")),
        }
    }

    fn so_far(&self, way: Way, message: &MessageId) -> u64 {
        let moving = self.moving.lock().unwrap();
        let file = moving.get(&(way, message.clone()));
        file.map_or(0, |file| file.bytes.load(Ordering::Relaxed))
    }
}

/// A file is not on its way any more once this goes.
struct Over<'a> {
    files: &'a ThroughServer,
    key: (Way, MessageId),
}

impl Drop for Over<'_> {
    fn drop(&mut self) {
        let over = self.files.moving.lock().unwrap().remove(&self.key);
        let bytes = over.map_or(0, |file| file.bytes.load(Ordering::Relaxed));
        *self.files.went.lock().unwrap().entry(self.key.clone()).or_default() += bytes;
    }
}

#[async_trait]
impl Uploads for ThroughServer {
    async fn upload(&self, conversation: &ConversationId, message: &MessageId) -> Result<Value> {
        if Uploads::uploaded(&self.media, conversation, message).await?.is_none() {
            self.carry(Way::Up, conversation, message).await?;
        }
        Uploads::upload(&self.media, conversation, message).await
    }

    async fn uploaded(&self, conversation: &ConversationId, message: &MessageId) -> Result<Option<Value>> {
        Uploads::uploaded(&self.media, conversation, message).await
    }

    async fn shown(
        &self,
        conversation: &ConversationId,
        message: &MessageId,
        room: &RoomId,
        event: &EventId,
    ) -> Result<Vec<Mutation>> {
        Uploads::shown(&self.media, conversation, message, room, event).await
    }

    async fn let_go(&self, conversation: &ConversationId, message: &MessageId) -> Result<Vec<Mutation>> {
        Uploads::let_go(&self.media, conversation, message).await
    }

    fn went(&self, _conversation: &ConversationId, message: &MessageId) -> u64 {
        self.so_far(Way::Up, message)
    }
}

#[async_trait]
impl Downloads for ThroughServer {
    async fn download(&self, conversation: &ConversationId, message: &MessageId) -> Result<()> {
        self.carry(Way::Down, conversation, message).await?;
        self.came.lock().unwrap().insert(message.clone());
        self.media.download(conversation, message).await
    }

    fn came(&self, _conversation: &ConversationId, message: &MessageId) -> u64 {
        self.so_far(Way::Down, message)
    }

    fn cancel(&self, conversation: &ConversationId, message: &MessageId) {
        if let Some(file) = self.moving.lock().unwrap().get(&(Way::Down, message.clone())) {
            file.stop.abort();
        }
        Downloads::cancel(&self.media, conversation, message);
    }
}
