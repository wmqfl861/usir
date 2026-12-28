// SPDX-License-Identifier: AGPL-3.0-only

//! Gets the files that this phone wants from the peer's, on the channel for
//! files, and writes them into the archive.
//!
//! A file belongs to its message from its first byte on, so that what is here
//! of it stays when the channel breaks, and the next channel goes on from
//! there. It is complete only when all of it has the hash that the message
//! says.

use std::collections::BTreeMap;
use std::slice;
use std::sync::Arc;

use futures::channel::mpsc;
use futures::lock::Mutex;
use futures::stream::StreamExt;
use futures::{FutureExt, select_biased};
use sha2::{Digest, Sha256};
use usir_types::archive::{FileOwner, FileWriter, Mutation, codes};
use usir_types::content::SaidFile;
use usir_types::{Archive, ConversationId, ErrorKind, FileId, MessageId, Result, Transport, UsirError};

use super::files::{part_in, part_of};
use super::giving::{AT_ONCE, READ_AT_ONCE, Which};
use crate::frame::{self, Body, FileChunk, FileGet, FileStop, FilesTaken};

/// The next file is asked for when fewer bytes than this are to come before
/// it, so that nobody waits for the way there and back in between.
const AHEAD: u64 = 8 << 20;
/// After how many frames the peer hears that this phone has taken them.
const TELL_AFTER: u64 = 32;

/// A file that this phone wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Wanted {
    pub message: MessageId,
    pub file: SaidFile,
}

impl Wanted {
    pub fn which(&self) -> Which {
        (self.message.clone(), part_of(self.file.role))
    }
}

/// What became of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    /// It is here, and as the message says.
    Here,
    /// What came is not what the message says.
    NotAsSent,
    /// This phone could not keep it.
    Failed(UsirError),
}

/// What became of a file of a message in `chat`.
pub(super) struct News {
    pub chat: ConversationId,
    pub wanted: Wanted,
    pub fate: Fate,
}

/// What gets the files of a chat on one channel.
pub(super) struct Taker {
    pub archive: Arc<dyn Archive>,
    pub chat: ConversationId,
    /// The channel beside the one for files.
    pub messages: Arc<dyn Transport>,
    pub news: mpsc::UnboundedSender<News>,
}

/// A file that the peer was asked for.
struct Coming {
    wanted: Wanted,
    writer: Box<dyn FileWriter>,
    /// Of what is written.
    hash: Sha256,
}

impl Coming {
    fn left(&self) -> u64 {
        self.wanted.file.size.saturating_sub(self.writer.size())
    }
}

/// The files of one channel.
struct Files {
    taker: Taker,
    /// Those that the peer was not asked for yet, the smallest first.
    waiting: Vec<Wanted>,
    coming: BTreeMap<Which, Coming>,
}

impl Taker {
    /// Gets the files on `files`, until the channel closes or nobody says any
    /// more what is wanted: each of `orders` names all of it. One at a time
    /// does so for a chat, whoever has its `turn`: that of the channel before
    /// may still be writing.
    pub async fn run(
        self,
        files: Arc<dyn Transport>,
        mut orders: mpsc::UnboundedReceiver<Vec<Wanted>>,
        turn: Arc<Mutex<()>>,
    ) {
        let _turn = turn.lock().await;
        let mut all = Files {
            taker: self,
            waiting: Vec::new(),
            coming: BTreeMap::new(),
        };
        let mut taken = 0;
        let mut frame = files.recv().fuse();
        loop {
            select_biased! {
                wanted = orders.next() => match wanted {
                    Some(wanted) => all.want(wanted).await,
                    None => return,
                },
                received = frame => {
                    let Ok(Some(bytes)) = received else {
                        return;
                    };
                    if let Ok(Body::FileChunk(chunk)) = frame::decode(&bytes) {
                        all.on_chunk(chunk).await;
                    }
                    taken += 1;
                    if taken % TELL_AFTER == 0 {
                        all.taker.say(Body::FilesTaken(FilesTaken { frames: taken })).await;
                    }
                    frame = files.recv().fuse();
                }
            }
        }
    }

    /// Says something to the peer on the channel for messages. When that is
    /// closed so is the other one.
    async fn say(&self, body: Body) {
        let _ = self.messages.send(frame::encode(body)).await;
    }

    /// The peer need not send this one any more.
    async fn stop(&self, (message, part): &Which) {
        let stop = FileStop {
            message_id: message.to_string(),
            part: (*part).into(),
            gone: false,
        };
        self.say(Body::FileStop(stop)).await;
    }

    fn tell(&self, wanted: Wanted, fate: Fate) {
        let chat = self.chat.clone();
        // Nobody listens any more when the engine ends.
        let _ = self.news.unbounded_send(News { chat, wanted, fate });
    }

    /// Opens a file to write on where it ends; `None` when all of it is here.
    async fn open(&self, wanted: &Wanted) -> Result<Option<Coming>> {
        let message = slice::from_ref(&wanted.message);
        let mut files = self.archive.files_of(&self.chat, message).await?.into_iter();
        if let Some(file) = files.find(|file| part_in(file) == Some(part_of(wanted.file.role))) {
            if file.size.is_some() {
                return Ok(None);
            }
            match self.go_on(&file.id, wanted).await {
                // It is of no use: another one comes.
                Err(error) if error.code == codes::FILE_DAMAGED => self.delete(file.id).await?,
                coming => return coming.map(Some),
            }
        }
        let writer = self.archive.create_file(Some(wanted.file.size)).await?;
        let owner = FileOwner::Message {
            conversation: self.chat.clone(),
            id: wanted.message.clone(),
            role: wanted.file.role,
        };
        let id = writer.id().clone();
        self.archive.commit(vec![Mutation::PutFile { id, owner }]).await?;
        Ok(Some(Coming {
            wanted: wanted.clone(),
            writer,
            hash: Sha256::new(),
        }))
    }

    async fn go_on(&self, id: &FileId, wanted: &Wanted) -> Result<Coming> {
        let writer = self.archive.resume_file(id).await?;
        let reader = self.archive.open_file(id).await?;
        let mut hash = Sha256::new();
        let mut at = 0;
        while at < writer.size() {
            let bytes = reader.read_at(at, READ_AT_ONCE).await?;
            if bytes.is_empty() {
                return Err(UsirError::internal("a file has less than it says"));
            }
            hash.update(&bytes);
            at += bytes.len() as u64;
        }
        Ok(Coming {
            wanted: wanted.clone(),
            writer,
            hash,
        })
    }

    async fn delete(&self, id: FileId) -> Result<()> {
        self.archive.commit(vec![Mutation::DeleteFile { id }]).await.map(drop)
    }
}

impl Files {
    /// This phone wants these files, and no others.
    async fn want(&mut self, mut wanted: Vec<Wanted>) {
        let others = self
            .coming
            .iter()
            .filter(|(_, coming)| !wanted.contains(&coming.wanted));
        for which in others.map(|(which, _)| which.clone()).collect::<Vec<_>>() {
            self.coming.remove(&which);
            self.taker.stop(&which).await;
        }
        wanted.retain(|wanted| !self.coming.contains_key(&wanted.which()));
        wanted.sort_by_key(|wanted| wanted.file.size);
        self.waiting = wanted;
        self.ask_on().await;
    }

    /// Asks for the files whose turn it is.
    async fn ask_on(&mut self) {
        while let Some(next) = self.waiting.first()
            && self.coming.len() < AT_ONCE
            && self.before(next.file.size) < AHEAD
        {
            let next = self.waiting.remove(0);
            let which = next.which();
            match self.taker.open(&next).await {
                Ok(None) => self.taker.tell(next, Fate::Here),
                Ok(Some(coming)) if coming.left() == 0 => self.finish(which, coming).await,
                Ok(Some(coming)) => {
                    let get = FileGet {
                        message_id: which.0.to_string(),
                        part: which.1.into(),
                        offset: coming.writer.size(),
                    };
                    self.taker.say(Body::FileGet(get)).await;
                    self.coming.insert(which, coming);
                }
                Err(error) => self.taker.tell(next, Fate::Failed(error)),
            }
        }
    }

    /// How many bytes come before a file with `size`: the peer sends first
    /// what it is done with first.
    fn before(&self, size: u64) -> u64 {
        let left = self.coming.values().map(Coming::left);
        left.filter(|left| *left <= size).sum()
    }

    async fn on_chunk(&mut self, chunk: FileChunk) {
        let which = (MessageId::new(chunk.message_id.clone()), chunk.part());
        let Some(coming) = self.coming.get_mut(&which) else {
            return;
        };
        if chunk.offset != coming.writer.size() {
            // From before this phone asked again.
            return;
        }
        let fits = chunk.data.len() as u64 <= coming.left();
        if fits {
            coming.hash.update(&chunk.data);
            if let Err(error) = coming.writer.write(&chunk.data).await {
                self.broke_off(which, error).await;
            } else if coming.left() == 0
                && let Some(coming) = self.coming.remove(&which)
            {
                self.finish(which, coming).await;
            } else {
                return;
            }
        } else if let Some(coming) = self.coming.remove(&which) {
            self.taker.stop(&which).await;
            self.throw_away(coming).await;
        }
        self.ask_on().await;
    }

    /// All of the file is here.
    async fn finish(&mut self, which: Which, mut coming: Coming) {
        if coming.hash.clone().finalize()[..] != coming.wanted.file.sha256 {
            return self.throw_away(coming).await;
        }
        match coming.writer.finish().await {
            Ok(()) => self.taker.tell(coming.wanted, Fate::Here),
            Err(error) => {
                self.coming.insert(which.clone(), coming);
                self.broke_off(which, error).await;
            }
        }
    }

    /// It is not what the message says: nobody has any use for it.
    async fn throw_away(&mut self, Coming { wanted, writer, .. }: Coming) {
        let id = writer.id().clone();
        drop(writer);
        // What stays when that fails belongs to the message, and nobody shows
        // it: it is not complete.
        let _ = self.taker.delete(id).await;
        self.taker.tell(wanted, Fate::NotAsSent);
    }

    /// Nothing more of a file can be written.
    async fn broke_off(&mut self, which: Which, error: UsirError) {
        let Some(Coming { wanted, .. }) = self.coming.remove(&which) else {
            return;
        };
        self.taker.stop(&which).await;
        if error.kind == ErrorKind::NotFound {
            // Somebody else brought it, cleared it, or took the message back.
            self.waiting.insert(0, wanted);
        } else {
            self.taker.tell(wanted, Fate::Failed(error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use async_trait::async_trait;
    use futures::executor::block_on;
    use futures::future::pending;
    use serde_json::json;
    use usir_testkit::archive::MemoryArchive;
    use usir_types::archive::{ConversationKind, ConversationRecord, FileRole, MessageRecord};
    use usir_types::{ConnectionKind, Timestamp, UserId};

    /// What went out on a channel that nothing comes on.
    #[derive(Default)]
    struct Said(std::sync::Mutex<Vec<Body>>);

    #[async_trait]
    impl Transport for Said {
        async fn send(&self, frame: Vec<u8>) -> Result<()> {
            self.0.lock().unwrap().push(frame::decode(&frame)?);
            Ok(())
        }

        async fn recv(&self) -> Result<Option<Vec<u8>>> {
            pending().await
        }

        async fn close(&self) {}

        fn is_open(&self) -> bool {
            true
        }

        fn connection_kind(&self) -> ConnectionKind {
            ConnectionKind::Direct
        }

        fn max_frame_len(&self) -> usize {
            1 << 16
        }
    }

    /// An archive with the picture of a message, which says that there is a
    /// small version as well.
    async fn with_a_picture(chat: &ConversationId, message: &MessageId, bytes: &[u8]) -> Result<MemoryArchive> {
        let archive = MemoryArchive::new();
        let at = Timestamp::from_millis(1);
        let conversation = ConversationRecord {
            id: chat.clone(),
            kind: ConversationKind::Direct,
            room_id: None,
            last_activity: at,
            data: json!({}),
        };
        let record = MessageRecord {
            conversation: chat.clone(),
            id: message.clone(),
            sender: UserId::new("@a:s"),
            timestamp: at,
            event_id: None,
            content: json!({ "msgtype": "m.image" }),
        };
        let mut writer = archive.create_file(Some(bytes.len() as u64)).await?;
        writer.write(bytes).await?;
        writer.finish().await?;
        let id = writer.id().clone();
        let owner = FileOwner::Message {
            conversation: chat.clone(),
            id: message.clone(),
            role: FileRole::Picture,
        };
        let came = vec![
            Mutation::PutConversation(conversation),
            Mutation::PutMessage(record),
            Mutation::PutFile { id, owner },
        ];
        archive.commit(came).await?;
        Ok(archive)
    }

    /// The server gave this phone the file by the time that its turn comes,
    /// and nobody has said yet that it need not come.
    #[test]
    fn nobody_is_asked_for_what_is_here() {
        let (chat, message) = (ConversationId::new("dm/!1:s"), MessageId::new("m"));
        let wanted = |role| Wanted {
            message: message.clone(),
            file: SaidFile {
                role,
                size: 3,
                sha256: Sha256::digest(b"sea").into(),
            },
        };
        let (said, (news, mut heard)) = (Arc::new(Said::default()), mpsc::unbounded());
        block_on(async {
            let archive = with_a_picture(&chat, &message, b"sea").await.unwrap();
            let taker = Taker {
                archive: Arc::new(archive),
                chat: chat.clone(),
                messages: said.clone(),
                news,
            };
            let mut files = Files {
                taker,
                waiting: Vec::new(),
                coming: BTreeMap::new(),
            };
            files
                .want([FileRole::Picture, FileRole::Small].map(wanted).into())
                .await;
        });
        let first = heard.try_recv().unwrap();
        assert_eq!((first.wanted, first.fate), (wanted(FileRole::Picture), Fate::Here));
        assert!(heard.try_recv().is_err());
        let asked = said.0.lock().unwrap();
        let [Body::FileGet(get)] = asked.as_slice() else {
            panic!("{asked:?}");
        };
        assert_eq!(get.part(), part_of(FileRole::Small));
    }
}
