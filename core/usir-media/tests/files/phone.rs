// SPDX-License-Identifier: AGPL-3.0-only

//! The phone with which the tests get and send files.

use std::cell::Cell;
use std::sync::Arc;
use std::time::Duration;

use aes::Aes256;
use aes::cipher::{KeyIvInit, StreamCipher};
use ctr::Ctr128BE;
use futures::future::{AbortHandle, Abortable, RemoteHandle};
use futures::stream::BoxStream;
use futures::{FutureExt, StreamExt};
use serde_json::{Value, json};
use tokio::runtime::{Builder, Runtime};
use tokio::task::LocalSet;
use usir_media::{Expected, Media, Parts, State, here};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::clock::ManualClock;
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient, FileRequest};
use usir_testkit::platform::{ManualConnectivity, SeededRng};
use usir_testkit::server_api::{FakeServer, FakeServerApi};
use usir_types::archive::{ConversationKind, ConversationRecord, FileOwner, FileRole, MessageRecord, Mutation};
use usir_types::matrix::KeyRule;
use usir_types::media::{InCommunity, MediaUse};
use usir_types::server_api::NewCommunity;
use usir_types::{
    Archive, Clock, ConversationId, JoinMode, MatrixGateway, MessageId, Result, RoomId, ServerApi, UserId, UsirError,
};

/// A phone that is logged in, with one conversation: a channel of a community
/// that its account has made. Everything on it happens in [`Self::settle`],
/// and no time passes but what [`Self::wait`] says.
pub struct Phone {
    pub pool: Pool,
    pub clock: ManualClock,
    pub network: Arc<ManualConnectivity>,
    pub server: FakeMatrix,
    /// What stands beside the homeserver, and what of it the account sees.
    pub modules: FakeServer,
    pub api: Arc<FakeServerApi>,
    pub client: Arc<FakeMatrixClient>,
    pub archive: Arc<MemoryArchive>,
    expected: Expected,
    /// What brings and takes the files now, and what stops it.
    pub media: Media,
    pub stop: AbortHandle,
    pub chat: ConversationId,
    pub room: RoomId,
    /// What the files of [`Self::chat`] are for.
    pub used_for: MediaUse,
    messages: u32,
    /// How many of the requests about files [`Self::requests`] has given.
    seen: Cell<usize>,
}

impl Phone {
    pub fn new() -> Self {
        let clock = ManualClock::default();
        let server = FakeMatrix::with_clock("hs1.usir.test", Arc::new(clock.clone()));
        let modules = FakeServer::new(&server);
        let pool = Pool::new();
        let client = Arc::new(pool.run_until(server.logged_in_client("alice")));
        let api = Arc::new(modules.api(Some(&client.session().unwrap().access_token)));
        let new = NewCommunity {
            name: "Walks".to_owned(),
            description: None,
            avatar: None,
            join_mode: JoinMode::Open,
            retention_days: None,
        };
        let community = pool.run_until(api.create_community(&new, "walks")).unwrap();
        pool.run_until(client.sync_once(Duration::ZERO)).unwrap();
        let status = pool.run_until(client.state(&community.space_id, "org.usir.community.status", ""));
        let room = RoomId::new(status.unwrap().unwrap()["channels"]["general"].as_str().unwrap());
        pool.run_until(client.set_key_rule(&room, KeyRule::Unencrypted))
            .unwrap();

        let archive = Arc::new(MemoryArchive::new());
        let chat = ConversationId::of_channel(&room);
        let conversation = ConversationRecord {
            id: chat.clone(),
            kind: ConversationKind::Channel,
            room_id: Some(room.clone()),
            last_activity: clock.now(),
            data: json!({}),
        };
        let put = archive.commit(vec![Mutation::PutConversation(conversation)]);
        put.now_or_never().unwrap().unwrap();
        let network = Arc::<ManualConnectivity>::default();
        let expected = Expected::default();
        let parts = Parts {
            matrix: client.clone() as Arc<dyn MatrixGateway>,
            server: api.clone() as Arc<dyn ServerApi>,
            archive: archive.clone() as Arc<dyn Archive>,
            clock: Arc::new(clock.clone()),
            rng: Arc::new(SeededRng::new(1)),
            connectivity: network.clone(),
        };
        let (media, stop) = begin(&pool, parts, &expected);
        Self {
            pool,
            clock,
            network,
            server,
            modules,
            api,
            client,
            archive,
            expected,
            media,
            stop,
            chat,
            room,
            used_for: MediaUse::Community(community, InCommunity::Channel("general".to_owned())),
            messages: 0,
            seen: Cell::new(0),
        }
    }

    /// The modules of the login are made anew.
    pub fn restart(&mut self) {
        self.stop.abort();
        self.settle();
        let parts = Parts {
            matrix: self.client.clone(),
            server: self.api.clone(),
            archive: self.archive.clone(),
            clock: Arc::new(self.clock.clone()),
            rng: Arc::new(SeededRng::new(u64::from(self.messages) + 2)),
            connectivity: self.network.clone(),
        };
        (self.media, self.stop) = begin(&self.pool, parts, &self.expected);
    }

    /// Lets everything go on until all of it waits for something, also what is
    /// at work on a thread of its own: there files of the app are read, and
    /// pictures are unpacked.
    pub fn settle(&mut self) {
        self.pool.settle();
    }

    pub fn wait(&mut self, duration: Duration) {
        self.settle();
        self.clock.advance(duration);
        self.settle();
    }

    pub fn commit(&self, mutation: Mutation) {
        self.commit_all(vec![mutation]);
    }

    pub fn commit_all(&self, mutations: Vec<Mutation>) {
        self.archive.commit(mutations).now_or_never().unwrap().unwrap();
    }

    /// The name of the next message.
    pub fn next(&mut self) -> MessageId {
        self.messages += 1;
        MessageId::new(format!("m{}", self.messages))
    }

    /// A message with this content comes.
    pub fn hears(&mut self, content: Value) -> MessageId {
        let id = self.next();
        self.commit(Mutation::PutMessage(self.record(&id, content)));
        id
    }

    pub fn record(&self, id: &MessageId, content: Value) -> MessageRecord {
        MessageRecord {
            conversation: self.chat.clone(),
            id: id.clone(),
            sender: UserId::new("@bob:hs2.usir.test"),
            timestamp: self.clock.now(),
            event_id: None,
            content,
        }
    }

    /// What the phone has asked the server about files since the last look.
    pub fn requests(&self) -> Vec<FileRequest> {
        let all = self.server.file_requests();
        let seen = self.seen.replace(all.len());
        all[seen..].to_vec()
    }

    /// How the file of `message` is, also when that has gone.
    pub fn state(&self, message: &MessageId) -> Option<State> {
        let record = self.archive.message(&self.chat, message).now_or_never();
        let record = record.unwrap().unwrap();
        self.media
            .state(&record.unwrap_or_else(|| self.record(message, Value::Null)))
    }

    /// Why the file of `message` did not come.
    pub fn failure(&self, message: &MessageId) -> UsirError {
        match self.state(message) {
            Some(State::Failed(error)) => error,
            state => panic!("it is {state:?}"),
        }
    }

    /// The file of `message` that is here, and what it is to that.
    pub fn kept(&self, message: &MessageId) -> Option<(FileRole, Vec<u8>)> {
        let archive = &*self.archive;
        let file = here::file(archive, &self.chat, message);
        let file = file.now_or_never().unwrap().unwrap()?;
        let bytes = here::read(archive, &file, u64::MAX).now_or_never().unwrap().unwrap();
        match file.owner {
            FileOwner::Message { role, .. } => Some((role, bytes)),
            FileOwner::Copy { .. } => None,
        }
    }

    /// Begins with `work`, which goes on in [`Self::settle`].
    pub fn begin<T: 'static>(&mut self, work: impl Future<Output = Result<T>> + 'static) -> Begun<T> {
        let (work, end) = work.remote_handle();
        self.pool.spawn(work);
        self.settle();
        Begun(end)
    }

    /// How many files there are in the archive that nobody has.
    pub fn left_over(&self) -> usize {
        self.archive.files_of_nobody()
    }
}

/// What the phone is at. It ends with this.
pub struct Begun<T: 'static>(RemoteHandle<Result<T>>);

impl<T> Begun<T> {
    /// What came of it, unless it is still going on.
    pub fn now(&mut self) -> Option<Result<T>> {
        (&mut self.0).now_or_never()
    }

    /// The same once everything on `phone` has gone on, by when it has to have
    /// come to its end.
    pub fn end(mut self, phone: &mut Phone) -> Result<T> {
        phone.settle();
        self.now().expect("it is still going on")
    }
}

/// Where the work of a phone is done.
pub struct Pool {
    runtime: Runtime,
    tasks: LocalSet,
}

impl Pool {
    fn new() -> Self {
        // Its time goes on by itself, and only when there is nothing to do.
        let runtime = Builder::new_current_thread().enable_time().start_paused(true).build();
        Self {
            runtime: runtime.unwrap(),
            tasks: LocalSet::new(),
        }
    }

    fn spawn(&self, work: impl Future<Output = ()> + 'static) {
        self.tasks.spawn_local(work);
    }

    /// See [`Phone::settle`].
    fn settle(&self) {
        #[expect(clippy::disallowed_methods, reason = "it is the time of the runtime that tells")]
        self.run_until(async { tokio::time::sleep(Duration::from_millis(1)).await });
    }

    pub fn run_until<T>(&self, work: impl Future<Output = T>) -> T {
        self.tasks.block_on(&self.runtime, work)
    }
}

fn begin(pool: &Pool, parts: Parts, expected: &Expected) -> (Media, AbortHandle) {
    let media = Media::new(parts, expected.clone());
    let (stop, stopped) = AbortHandle::new_pair();
    let run = Abortable::new(media.clone().run(), stopped);
    pool.spawn(run.map(drop));
    (media, stop)
}

/// So many bytes, of which no two pieces are the same.
pub fn bytes(length: usize) -> Vec<u8> {
    (0..length).map(|number| (number * number % 251) as u8).collect()
}

/// Encrypts `file`, or decrypts it, with another program than the one under
/// test.
pub fn encrypt(file: &[u8], key: [u8; 32], start: [u8; 16]) -> Vec<u8> {
    let mut bytes = file.to_vec();
    Ctr128BE::<Aes256>::new(&key.into(), &start.into()).apply_keystream(&mut bytes);
    bytes
}

pub fn network() -> UsirError {
    UsirError::network("no way there")
}

/// Everything that has come out of `stream` so far.
pub fn all<T>(stream: &mut BoxStream<'static, T>) -> Vec<T> {
    std::iter::from_fn(|| stream.next().now_or_never().flatten()).collect()
}

/// What a request that needs no other task answers.
pub fn now<T>(asked: impl Future<Output = Result<T>>) -> Result<T> {
    asked.now_or_never().expect("nothing to wait for")
}
