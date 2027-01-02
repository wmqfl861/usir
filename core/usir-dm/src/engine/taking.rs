// SPDX-License-Identifier: AGPL-3.0-only

//! Gets the files that this phone wants from the peer's, on the channel for
//! files, and writes them into the archive.
//!
//! A file belongs to its message from its first byte on, so that what is here
//! of it stays when the channel breaks, and the next channel goes on from
//! there. For as long as it is to come it bears a note, and the user's clearing
//! leaves it. It is complete only when all of it has the hash that the message
//! says.

use std::collections::{BTreeMap, BTreeSet};
use std::slice;
use std::sync::Arc;

use futures::channel::mpsc;
use futures::future::{BoxFuture, Fuse, FusedFuture};
use futures::lock::Mutex;
use futures::stream::StreamExt;
use futures::{FutureExt, select_biased};
use sha2::{Digest, Sha256};
use usir_types::archive::{FileOwner, FileWriter, Mutation, codes};
use usir_types::content::SaidFile;
use usir_types::{Archive, Clock, ConversationId, ErrorKind, FileId, MessageId, Result, Transport, UsirError};

use super::files::{note, part_in, part_of};
use super::giving::{AT_ONCE, READ_AT_ONCE, Which};
use super::moving::{Mover, Moving, Transfer};
use super::pace::{LOOK_EVERY, Pace, time_for};
use super::slow::{Slow, WORTH_IT, Way};
use crate::frame::{self, Body, FileChunk, FileGet, FilePart, FileStop, FilesTaken};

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

/// What the engine says, all of it each time.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Orders {
    /// This phone wants these files.
    pub wanted: Vec<Wanted>,
    /// The user has not asked for the files of these messages, and they do
    /// not come by themselves.
    pub left: BTreeSet<MessageId>,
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

/// What the engine hears about the files that go over the channels.
pub(super) enum News {
    /// What became of one that was to come in this chat.
    Settled(ConversationId, Wanted, Fate),
    Slow(Slow),
}

/// What gets the files of a chat on one channel.
pub(super) struct Taker {
    pub archive: Arc<dyn Archive>,
    pub clock: Arc<dyn Clock>,
    pub chat: ConversationId,
    /// The channel beside the one for files.
    pub messages: Arc<dyn Transport>,
    pub news: mpsc::UnboundedSender<News>,
    /// Counts how much has come.
    pub moving: Moving,
}

/// A file that the peer was asked for.
struct Coming {
    wanted: Wanted,
    writer: Box<dyn FileWriter>,
    /// Of what is written.
    hash: Sha256,
    /// Hears how far it is, unless it is the small version of an image.
    mover: Option<Mover>,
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
    /// The messages whose files this phone does without for now, as the peer
    /// has heard, and those of which it asked for the file since.
    left: BTreeSet<MessageId>,
    /// How fast the files come.
    pace: Pace,
    /// The engine has heard of these that they take long.
    told: BTreeSet<MessageId>,
}

impl Taker {
    /// Gets the files on `files`, until the channel closes or nobody says any
    /// more what is wanted: each of `orders` names all of it. One at a time
    /// does so for a chat, whoever has its `turn`: that of the channel before
    /// may still be writing.
    pub async fn run(
        self,
        files: Arc<dyn Transport>,
        mut orders: mpsc::UnboundedReceiver<Orders>,
        turn: Arc<Mutex<()>>,
    ) {
        let _turn = turn.lock().await;
        let clock = self.clock.clone();
        let mut all = Files {
            taker: self,
            waiting: Vec::new(),
            coming: BTreeMap::new(),
            left: BTreeSet::new(),
            pace: Pace::default(),
            told: BTreeSet::new(),
        };
        let (mut taken, mut came) = (0, 0);
        let mut frame = files.recv().fuse();
        let mut look: Fuse<BoxFuture<'_, ()>> = Fuse::terminated();
        loop {
            if look.is_terminated() && !all.coming.is_empty() {
                look = clock.sleep(LOOK_EVERY).fuse();
            }
            select_biased! {
                orders = orders.next() => match orders {
                    Some(orders) => all.follow(orders).await,
                    None => return,
                },
                received = frame => {
                    let Ok(Some(bytes)) = received else {
                        return;
                    };
                    if let Ok(Body::FileChunk(chunk)) = frame::decode(&bytes) {
                        all.on_chunk(chunk).await;
                    }
                    (taken, came) = (taken + 1, came + bytes.len() as u64);
                    if taken % TELL_AFTER == 0 {
                        all.taker.say(Body::FilesTaken(FilesTaken { frames: taken })).await;
                    }
                    frame = files.recv().fuse();
                }
                () = look => {}
            }
            all.look(came);
        }
    }

    /// Says something to the peer on the channel for messages. When that is
    /// closed so is the other one.
    async fn say(&self, body: Body) {
        let _ = self.messages.send(frame::encode(body)).await;
    }

    /// The peer need not send this one, or no more of it.
    async fn stop(&self, (message, part): &Which) {
        let stop = FileStop {
            message_id: message.to_string(),
            part: (*part).into(),
            gone: false,
        };
        self.say(Body::FileStop(stop)).await;
    }

    fn tell(&self, wanted: Wanted, fate: Fate) {
        // Nobody listens any more when the engine ends.
        let _ = self.news.unbounded_send(News::Settled(self.chat.clone(), wanted, fate));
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
        let stays = note(&id, Some(true));
        self.archive
            .commit(vec![Mutation::PutFile { id, owner }, stays])
            .await?;
        Ok(Some(self.begin(wanted, writer, Sha256::new())))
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
        Ok(self.begin(wanted, writer, hash))
    }

    /// The file goes on where `writer` is. What is there has the `hash`.
    fn begin(&self, wanted: &Wanted, writer: Box<dyn FileWriter>, hash: Sha256) -> Coming {
        let begins = || {
            let transfer = Transfer {
                done: writer.size(),
                total: wanted.file.size,
                leaves: false,
            };
            self.moving.begin((self.chat.clone(), wanted.message.clone()), transfer)
        };
        let mover = (part_of(wanted.file.role) == FilePart::Whole).then(begins);
        Coming {
            wanted: wanted.clone(),
            writer,
            hash,
            mover,
        }
    }

    async fn delete(&self, id: FileId) -> Result<()> {
        self.archive.commit(vec![Mutation::DeleteFile { id }]).await.map(drop)
    }

    /// Has the user's clearing leave a file, or no longer. An archive that
    /// takes nothing now leaves that as it was.
    async fn note(&self, id: &FileId, stays: Option<bool>) {
        let _ = self.archive.commit(vec![note(id, stays)]).await;
    }
}

impl Files {
    /// This phone wants what `orders` says, and nothing else.
    async fn follow(&mut self, Orders { mut wanted, left }: Orders) {
        let others = self
            .coming
            .iter()
            .filter(|(_, coming)| !wanted.contains(&coming.wanted));
        for which in others.map(|(which, _)| which.clone()).collect::<Vec<_>>() {
            self.coming.remove(&which);
            self.do_without(which).await;
        }
        for message in left {
            if self.left.insert(message.clone()) {
                self.taker.stop(&(message, FilePart::Whole)).await;
            }
        }
        self.told
            .retain(|message| wanted.iter().any(|wanted| wanted.message == *message));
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
                Err(error) => {
                    self.do_without(which).await;
                    self.taker.tell(next, Fate::Failed(error));
                }
            }
        }
    }

    /// This phone does not take a file for now, and the peer's hears so.
    async fn do_without(&mut self, which: Which) {
        self.taker.stop(&which).await;
        if which.1 == FilePart::Whole {
            self.left.insert(which.0);
        }
    }

    /// Sees how long the files take when so many bytes have come. The engine
    /// hears once of each that takes long.
    fn look(&mut self, came: u64) {
        if self.coming.is_empty() {
            return self.pace.rest();
        }
        self.pace.saw(self.taker.clock.uptime(), came);
        let Some(rate) = self.pace.slow() else {
            return;
        };
        let coming = self.coming.values().map(|coming| (&coming.wanted, coming.left()));
        let waiting = self.waiting.iter().map(|wanted| (wanted, wanted.file.size));
        let mut all: Vec<_> = coming.chain(waiting).collect();
        all.sort_by_key(|(_, left)| *left);
        let mut before = 0;
        for (wanted, left) in all {
            before += left;
            let is_whole = part_of(wanted.file.role) == FilePart::Whole;
            if !is_whole || time_for(before, rate) < WORTH_IT || !self.told.insert(wanted.message.clone()) {
                continue;
            }
            let slow = Slow {
                chat: self.taker.chat.clone(),
                message: wanted.message.clone(),
                rate,
                way: Way::Comes,
            };
            let _ = self.taker.news.unbounded_send(News::Slow(slow));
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
            } else if coming.left() > 0 {
                if let Some(mover) = &coming.mover {
                    mover.has_done(coming.writer.size());
                }
                return;
            } else if let Some(coming) = self.coming.remove(&which) {
                self.finish(which, coming).await;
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
        // As soon as anybody sees that it is here the user can clear it.
        let id = coming.writer.id().clone();
        self.taker.note(&id, None).await;
        match coming.writer.finish().await {
            Ok(()) => self.taker.tell(coming.wanted, Fate::Here),
            Err(error) => {
                self.taker.note(&id, Some(true)).await;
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
        self.do_without(which).await;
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
    use usir_testkit::clock::ManualClock;
    use usir_types::archive::{ConversationKind, ConversationRecord, FileRole, MessageRecord};
    use usir_types::{ConnectionKind, Timestamp, UserId};

    use crate::delivery::RECORD_MODULE;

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

    fn chat() -> ConversationId {
        ConversationId::new("dm/!1:s")
    }

    fn message() -> MessageId {
        MessageId::new("m")
    }

    /// One of the files of the message.
    fn wanted(role: FileRole) -> Wanted {
        Wanted {
            message: message(),
            file: SaidFile {
                role,
                size: 3,
                sha256: Sha256::digest(b"sea").into(),
            },
        }
    }

    /// What gets the files of the message, what it says to the peer, and what
    /// the engine hears.
    async fn taking() -> Result<(Files, Arc<Said>, mpsc::UnboundedReceiver<News>)> {
        taking_by(ManualClock::default()).await
    }

    async fn taking_by(clock: ManualClock) -> Result<(Files, Arc<Said>, mpsc::UnboundedReceiver<News>)> {
        let archive = MemoryArchive::new();
        let at = Timestamp::from_millis(1);
        let conversation = ConversationRecord {
            id: chat(),
            kind: ConversationKind::Direct,
            room_id: None,
            last_activity: at,
            data: json!({}),
        };
        let record = MessageRecord {
            conversation: chat(),
            id: message(),
            sender: UserId::new("@a:s"),
            timestamp: at,
            event_id: None,
            content: json!({ "msgtype": "m.image" }),
        };
        let came = vec![Mutation::PutConversation(conversation), Mutation::PutMessage(record)];
        archive.commit(came).await?;
        let (said, (news, heard)) = (Arc::new(Said::default()), mpsc::unbounded());
        let taker = Taker {
            archive: Arc::new(archive),
            clock: Arc::new(clock),
            chat: chat(),
            messages: said.clone(),
            news,
            moving: Moving::default(),
        };
        let files = Files {
            taker,
            waiting: Vec::new(),
            coming: BTreeMap::new(),
            left: BTreeSet::new(),
            pace: Pace::default(),
            told: BTreeSet::new(),
        };
        Ok((files, said, heard))
    }

    /// What the engine hears next became of a file.
    fn fate(heard: &mut mpsc::UnboundedReceiver<News>) -> Option<(Wanted, Fate)> {
        match heard.try_recv().ok()? {
            News::Settled(_, wanted, fate) => Some((wanted, fate)),
            News::Slow(slow) => panic!("{slow:?}"),
        }
    }

    /// The picture of the message has come another way.
    async fn put_picture(archive: &dyn Archive) -> Result<()> {
        let mut writer = archive.create_file(Some(3)).await?;
        writer.write(b"sea").await?;
        writer.finish().await?;
        let id = writer.id().clone();
        let owner = FileOwner::Message {
            conversation: chat(),
            id: message(),
            role: FileRole::Picture,
        };
        archive.commit(vec![Mutation::PutFile { id, owner }]).await.map(drop)
    }

    /// The server gave this phone the file by the time that its turn comes,
    /// and nobody has said yet that it need not come.
    #[test]
    fn nobody_is_asked_for_what_is_here() {
        let (mut files, said, mut heard) = block_on(taking()).unwrap();
        block_on(put_picture(&*files.taker.archive)).unwrap();
        let orders = Orders {
            wanted: [FileRole::Picture, FileRole::Small].map(wanted).into(),
            left: BTreeSet::new(),
        };
        block_on(files.follow(orders));
        assert_eq!(fate(&mut heard), Some((wanted(FileRole::Picture), Fate::Here)));
        assert_eq!(fate(&mut heard), None);
        let asked = said.0.lock().unwrap();
        let [Body::FileGet(get)] = asked.as_slice() else {
            panic!("{asked:?}");
        };
        assert_eq!(get.part(), FilePart::Small);
    }

    #[test]
    fn the_engine_hears_once_that_a_file_comes_slowly() {
        // What is to come of the message, at ten thousand bytes a second, and
        // whether that takes long.
        for (small, picture, takes_long) in [
            (None, Some(80_000), false),
            (None, Some(150_000), true),
            // The small version comes first.
            (Some(60_000), Some(70_000), true),
            // Nobody wants the picture itself.
            (Some(300_000), None, false),
        ] {
            let clock = ManualClock::default();
            let (mut files, _said, mut heard) = block_on(taking_by(clock.clone())).unwrap();
            let sizes = [(FileRole::Small, small), (FileRole::Picture, picture)];
            let to_come = sizes.into_iter().filter_map(|(role, size)| {
                let Wanted { message, file } = wanted(role);
                let file = SaidFile { size: size?, ..file };
                Some(Wanted { message, file })
            });
            let orders = Orders {
                wanted: to_come.collect(),
                left: BTreeSet::new(),
            };
            block_on(files.follow(orders));
            for second in 0..30 {
                files.look(second * 10_000);
                clock.advance(LOOK_EVERY);
            }
            let told = std::iter::from_fn(|| match heard.try_recv().ok()? {
                News::Slow(slow) => Some((slow.message, slow.rate, slow.way)),
                News::Settled(_, wanted, fate) => panic!("{wanted:?} {fate:?}"),
            });
            let expected = takes_long.then(|| (message(), 10_000, Way::Comes));
            assert!(told.eq(expected), "{small:?} {picture:?}");
        }
    }

    /// Writes a file, which the user can clear as soon as it is complete.
    struct Clearable {
        writer: Box<dyn FileWriter>,
        archive: Arc<dyn Archive>,
        has_room: bool,
    }

    #[async_trait]
    impl FileWriter for Clearable {
        fn id(&self) -> &FileId {
            self.writer.id()
        }

        fn size(&self) -> u64 {
            self.writer.size()
        }

        async fn write(&mut self, bytes: &[u8]) -> Result<()> {
            self.writer.write(bytes).await
        }

        async fn finish(&mut self) -> Result<()> {
            assert!(self.archive.noted_files(RECORD_MODULE).await?.is_empty());
            match self.has_room {
                true => self.writer.finish().await,
                false => Err(UsirError::new(ErrorKind::Conflict, codes::STORAGE_FULL, "no space")),
            }
        }
    }

    #[test]
    fn the_user_clears_a_file_only_once_all_of_it_is_here() {
        for has_room in [true, false] {
            let (mut files, _said, mut heard) = block_on(taking()).unwrap();
            let archive = files.taker.archive.clone();
            let is_noted = || block_on(archive.noted_files(RECORD_MODULE)).unwrap().len() == 1;
            let picture = wanted(FileRole::Picture);
            let mut coming = block_on(files.taker.open(&picture)).unwrap().unwrap();
            coming.hash.update(b"sea");
            block_on(coming.writer.write(b"sea")).unwrap();
            assert!(is_noted());
            coming.writer = Box::new(Clearable {
                writer: coming.writer,
                archive: archive.clone(),
                has_room,
            });
            block_on(files.finish(picture.which(), coming));
            let is_here = fate(&mut heard).unwrap().1 == Fate::Here;
            assert_eq!((is_here, is_noted()), (has_room, !has_room));
        }
    }

    #[test]
    fn the_peer_hears_once_that_this_phone_does_without_a_file() {
        let (small, whole) = (FilePart::Small, FilePart::Whole);
        for (first, both) in [
            (FileRole::Picture, &[("without", whole)][..]),
            (FileRole::Small, &[("without", small), ("without", whole)]),
        ] {
            let (mut files, said, _heard) = block_on(taking()).unwrap();
            // What the engine says, and the files that this phone asks for then
            // or says that it does without.
            let mut hears = |coming: Option<FileRole>, is_left: bool| {
                let orders = Orders {
                    wanted: coming.map(wanted).into_iter().collect(),
                    left: is_left.then(message).into_iter().collect(),
                };
                block_on(files.follow(orders));
                let said = std::mem::take(&mut *said.0.lock().unwrap());
                let said = said.into_iter().map(|body| match body {
                    Body::FileGet(get) => ("get", get.part()),
                    Body::FileStop(stop) => ("without", stop.part()),
                    body => panic!("{body:?}"),
                });
                said.collect::<Vec<_>>()
            };
            assert_eq!(hears(Some(first), false), [("get", part_of(first))]);
            assert_eq!(hears(None, true), both);
            assert_eq!(hears(None, true), []);
            assert_eq!(hears(Some(FileRole::Picture), false), [("get", whole)]);
            assert_eq!(hears(None, true), [("without", whole)]);
            assert_eq!(hears(None, true), []);
        }
    }
}
