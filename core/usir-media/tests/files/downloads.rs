// SPDX-License-Identifier: AGPL-3.0-only

use std::sync::Arc;
use std::time::Duration;

use aes::Aes256;
use aes::cipher::{KeyIvInit, StreamCipher};
use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use ctr::Ctr128BE;
use futures::executor::LocalPool;
use futures::future::{AbortHandle, Abortable};
use futures::stream::BoxStream;
use futures::task::LocalSpawnExt;
use futures::{FutureExt, StreamExt};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use usir_media::{Expected, Media, Parts, Progress, State, codes, here};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::clock::ManualClock;
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::platform::ManualConnectivity;
use usir_types::archive::{
    ConversationKind, ConversationRecord, FileOwner, FileRole, FileWriter, MessageRecord, Mutation, RecalledBy,
    codes as archive_codes,
};
use usir_types::media::MediaUri;
use usir_types::{
    Archive, Clock, ConversationId, ErrorKind, MatrixGateway, MessageId, NetworkState, Result, RoomId, UserId,
    UsirError,
};

const SMALL_JPEG: &[u8] = include_bytes!("pictures/plain.jpg");
const GREY_PNG: &[u8] = include_bytes!("pictures/grey.png");
const SECOND: Duration = Duration::from_secs(1);

/// A phone that is logged in, with one conversation. Everything on it happens
/// in [`Self::settle`], and no time passes but what [`Self::wait`] says.
struct Phone {
    pool: LocalPool,
    clock: ManualClock,
    network: Arc<ManualConnectivity>,
    server: FakeMatrix,
    client: Arc<FakeMatrixClient>,
    archive: Arc<MemoryArchive>,
    expected: Expected,
    /// What brings the files now, and what stops it.
    media: Media,
    stop: AbortHandle,
    chat: ConversationId,
    messages: u32,
}

impl Phone {
    fn new() -> Self {
        let clock = ManualClock::default();
        let network = Arc::<ManualConnectivity>::default();
        let server = FakeMatrix::with_clock("hs1.usir.test", Arc::new(clock.clone()));
        let mut pool = LocalPool::new();
        let client = Arc::new(pool.run_until(server.logged_in_client("alice")));
        let archive = Arc::new(MemoryArchive::new());
        let chat = ConversationId::of_channel(&RoomId::new("!general:hs2.usir.test"));
        let conversation = ConversationRecord {
            id: chat.clone(),
            kind: ConversationKind::Channel,
            room_id: None,
            last_activity: clock.now(),
            data: json!({}),
        };
        let put = archive.commit(vec![Mutation::PutConversation(conversation)]);
        put.now_or_never().unwrap().unwrap();
        let expected = Expected::default();
        let (media, stop) = begin(&pool, &client, &archive, &clock, &network, &expected);
        Self {
            pool,
            clock,
            network,
            server,
            client,
            archive,
            expected,
            media,
            stop,
            chat,
            messages: 0,
        }
    }

    /// The modules of the login are made anew.
    fn restart(&mut self) {
        self.stop.abort();
        self.settle();
        (self.media, self.stop) = begin(
            &self.pool,
            &self.client,
            &self.archive,
            &self.clock,
            &self.network,
            &self.expected,
        );
    }

    /// Lets everything go on until all of it waits for something.
    fn settle(&mut self) {
        self.pool.run_until_stalled();
    }

    fn wait(&mut self, duration: Duration) {
        self.settle();
        self.clock.advance(duration);
        self.settle();
    }

    /// Puts `file` on the server, and gives its address.
    fn upload(&self, name: &str, file: &[u8]) -> String {
        let uri = address(name);
        self.server.put_file(&MediaUri::parse(&uri).unwrap(), file);
        uri
    }

    /// The names of the files that the server was asked for so far.
    fn asked(&self) -> Vec<String> {
        let asked = self.server.files_asked_for();
        asked.iter().map(|uri| uri.media_id().to_owned()).collect()
    }

    fn commit(&self, mutation: Mutation) {
        self.archive.commit(vec![mutation]).now_or_never().unwrap().unwrap();
    }

    /// A message with this content comes.
    fn hears(&mut self, content: Value) -> MessageId {
        self.messages += 1;
        let id = MessageId::new(format!("m{}", self.messages));
        self.commit(Mutation::PutMessage(self.record(&id, content)));
        id
    }

    fn record(&self, id: &MessageId, content: Value) -> MessageRecord {
        MessageRecord {
            conversation: self.chat.clone(),
            id: id.clone(),
            sender: UserId::new("@bob:hs2.usir.test"),
            timestamp: self.clock.now(),
            event_id: None,
            content,
        }
    }

    /// A message with a file of so many bytes comes, which is on the server.
    fn hears_of_file(&mut self, name: &str, length: usize) -> MessageId {
        let uri = self.upload(name, &bytes(length));
        self.hears(json!({ "msgtype": "m.file", "url": uri, "info": { "size": length } }))
    }

    /// The same with an image that has a small version, which is [`SMALL_JPEG`].
    fn hears_of_image(&mut self, name: &str) -> MessageId {
        let (uri, small) = (address(name), self.upload(&format!("{name}-small"), SMALL_JPEG));
        let info = json!({ "w": 1600, "h": 1200, "size": 300_000, "thumbnail_url": small });
        self.hears(json!({ "msgtype": "m.image", "url": uri, "info": info }))
    }

    fn try_fetch(&mut self, message: &MessageId) -> Result<()> {
        let asked = self.pool.run_until(self.media.fetch(&self.chat, message));
        self.settle();
        asked
    }

    fn fetch(&mut self, message: &MessageId) {
        self.try_fetch(message).unwrap();
    }

    fn state(&self, message: &MessageId) -> Option<State> {
        self.media.state(&self.chat, message)
    }

    /// Why the file of `message` did not come.
    fn failure(&self, message: &MessageId) -> UsirError {
        match self.state(message) {
            Some(State::Failed(error)) => error,
            state => panic!("it is {state:?}"),
        }
    }

    /// The file of `message` that is here, and what it is to that.
    fn kept(&self, message: &MessageId) -> Option<(FileRole, Vec<u8>)> {
        let archive = &*self.archive;
        let file = here::file(archive, &self.chat, message)
            .now_or_never()
            .unwrap()
            .unwrap()?;
        let bytes = here::read(archive, &file, u64::MAX).now_or_never().unwrap().unwrap();
        match file.owner {
            FileOwner::Message { role, .. } => Some((role, bytes)),
            FileOwner::Copy { .. } => None,
        }
    }

    /// Puts these bytes into the archive for `message`, as a module does that
    /// has them from elsewhere.
    fn put(&self, message: &MessageId, role: FileRole, bytes: &[u8]) -> Box<dyn FileWriter> {
        let writer = self.archive.create_file(None).now_or_never().unwrap();
        let mut writer = writer.unwrap();
        writer.write(bytes).now_or_never().unwrap().unwrap();
        let owner = FileOwner::Message {
            conversation: self.chat.clone(),
            id: message.clone(),
            role,
        };
        let id = writer.id().clone();
        self.commit(Mutation::PutFile { id, owner });
        writer
    }

    /// How many files there are in the archive that nobody has.
    fn left_over(&self) -> usize {
        self.archive.files_of_nobody()
    }

    /// Begins to ask for the small version of the image of `message`.
    fn small(&mut self, message: &MessageId) -> Small {
        let (media, chat, message) = (self.media.clone(), self.chat.clone(), message.clone());
        let small = async move { media.small(&chat, &message).await };
        let small = self.pool.spawner().spawn_local_with_handle(small).unwrap();
        self.settle();
        Small(small)
    }
}

/// Somebody who waits for a small version.
struct Small(futures::future::RemoteHandle<Result<Vec<u8>>>);

impl Small {
    /// What it got, unless it is still waiting.
    fn now(&mut self) -> Option<Result<Vec<u8>>> {
        (&mut self.0).now_or_never()
    }
}

fn begin(
    pool: &LocalPool,
    client: &Arc<FakeMatrixClient>,
    archive: &Arc<MemoryArchive>,
    clock: &ManualClock,
    network: &Arc<ManualConnectivity>,
    expected: &Expected,
) -> (Media, AbortHandle) {
    let parts = Parts {
        matrix: client.clone() as Arc<dyn MatrixGateway>,
        archive: archive.clone() as Arc<dyn Archive>,
        clock: Arc::new(clock.clone()),
        connectivity: network.clone(),
    };
    let media = Media::new(parts, expected.clone());
    let (stop, stopped) = AbortHandle::new_pair();
    let run = Abortable::new(media.clone().run(), stopped);
    pool.spawner().spawn_local(run.map(drop)).unwrap();
    (media, stop)
}

fn address(name: &str) -> String {
    format!("mxc://hs2.usir.test/{name}")
}

/// So many bytes, of which no two pieces are the same.
fn bytes(length: usize) -> Vec<u8> {
    (0..length).map(|number| (number * number % 251) as u8).collect()
}

/// Encrypts `file` for the message that shows it: what goes on the server, and
/// the `EncryptedFile` for that at `uri`.
fn encrypt(file: &[u8], uri: &str) -> (Vec<u8>, Value) {
    let mut encrypted = file.to_vec();
    Ctr128BE::<Aes256>::new(&[7; 32].into(), &[9; 16].into()).apply_keystream(&mut encrypted);
    let base64 = |bytes: &[u8]| STANDARD_NO_PAD.encode(bytes);
    let says = json!({
        "v": "v2",
        "url": uri,
        "key": { "kty": "oct", "alg": "A256CTR", "k": base64(&[7; 32]) },
        "iv": base64(&[9; 16]),
        "hashes": { "sha256": base64(&Sha256::digest(&encrypted)) },
    });
    (encrypted, says)
}

/// [`SMALL_JPEG`], which says that it is a little too large for a small one.
fn wide_jpeg() -> Vec<u8> {
    let mut file = SMALL_JPEG.to_vec();
    let frame = file.windows(2).position(|marker| marker == [0xff, 0xc0]).unwrap();
    file[frame + 5..frame + 7].copy_from_slice(&4097_u16.to_be_bytes());
    file
}

fn network() -> UsirError {
    UsirError::network("no way there")
}

/// Everything that has come out of `stream` so far.
fn all<T>(stream: &mut BoxStream<'static, T>) -> Vec<T> {
    std::iter::from_fn(|| stream.next().now_or_never().flatten()).collect()
}

#[test]
fn a_file_comes_once() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 25_000);
    assert_eq!((phone.state(&file), phone.kept(&file)), (None, None));

    phone.server.stop_files_after(Some(1));
    phone.fetch(&file);
    phone.fetch(&file);
    assert_eq!((phone.state(&file), phone.kept(&file)), (Some(State::Coming), None));
    phone.server.stop_files_after(None);
    phone.settle();
    assert_eq!(phone.state(&file), None);
    assert_eq!(phone.kept(&file), Some((FileRole::Document, bytes(25_000))));

    // It is here, and nobody expects it.
    let asked = phone.media.fetch(&phone.chat, &file).now_or_never();
    asked.unwrap().unwrap();
    assert_eq!(phone.state(&file), None);
    phone.settle();
    assert_eq!(phone.asked(), ["notes"]);
}

#[test]
fn a_file_is_kept_as_what_it_is_to_its_message() {
    let mut phone = Phone::new();
    let uri = phone.upload("it", &bytes(100));
    for (says, role) in [
        (json!({ "msgtype": "m.image" }), FileRole::Picture),
        (json!({ "msgtype": "m.video" }), FileRole::Picture),
        (
            json!({ "msgtype": "m.audio", "org.matrix.msc3245.voice": {} }),
            FileRole::Voice,
        ),
        (json!({ "msgtype": "m.audio" }), FileRole::Document),
    ] {
        let mut content = says;
        content["url"] = json!(uri);
        let message = phone.hears(content);
        phone.fetch(&message);
        assert_eq!(phone.kept(&message), Some((role, bytes(100))));
    }
}

#[test]
fn an_encrypted_file_is_kept_only_as_it_was_sent() {
    let mut phone = Phone::new();
    let (encrypted, says) = encrypt(&bytes(25_000), &address("notes"));
    let content = json!({ "msgtype": "m.file", "file": says, "info": { "size": 25_000 } });
    phone.upload("notes", &encrypted);
    let file = phone.hears(content.clone());
    phone.fetch(&file);
    assert_eq!(phone.kept(&file), Some((FileRole::Document, bytes(25_000))));

    let mut changed = encrypted.clone();
    changed[24_999] ^= 1;
    for other in [&changed[..], &encrypted[..24_999]] {
        phone.upload("notes", other);
        let file = phone.hears(content.clone());
        phone.fetch(&file);
        assert_eq!(phone.failure(&file).code, codes::NOT_AS_SENT);
        assert_eq!((phone.kept(&file), phone.left_over()), (None, 0));
    }
    // The server has no other one.
    phone.wait(600 * SECOND);
    assert_eq!(phone.asked().len(), 3);
}

#[test]
fn nobody_gets_more_than_the_message_says() {
    // As the server says at once, and when it says nothing of it.
    for (says_size, pieces) in [(true, 0), (false, 3)] {
        let mut phone = Phone::new();
        let file = phone.hears_of_file("notes", 25_000);
        phone.upload("notes", &bytes(100_000));
        if !says_size {
            phone.server.hide_file_sizes();
        }
        // The others do not even have to come.
        phone.server.stop_files_after(Some(pieces.max(1)));
        phone.fetch(&file);
        assert_eq!(phone.failure(&file).code, codes::NOT_AS_SENT);
        assert_eq!((phone.kept(&file), phone.left_over()), (None, 0));
    }
}

#[test]
fn the_message_knows_the_size_when_the_server_does_not_say_it() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 25_000);
    phone.server.hide_file_sizes();
    phone.server.stop_files_after(Some(1));
    phone.fetch(&file);
    let mut progress = phone.media.progress(&phone.chat, &file);
    let (done, total) = (FakeMatrix::PIECE as u64, Some(25_000));
    assert_eq!(all(&mut progress), [Progress { done, total }]);
}

#[test]
fn what_says_no_size_has_a_limit() {
    let mut phone = Phone::new();
    phone.server.stop_files_after(Some(1));
    let shown = 50 << 20;
    let taken = 100 << 20;
    for (kind, size, is_taken) in [
        ("m.image", shown, true),
        ("m.image", shown + 1, false),
        ("m.file", shown + 1, true),
        ("m.file", taken, true),
        ("m.file", taken + 1, false),
    ] {
        let uri = phone.upload("it", &vec![0; size]);
        let message = phone.hears(json!({ "msgtype": kind, "url": uri }));
        phone.fetch(&message);
        assert_eq!(phone.state(&message) == Some(State::Coming), is_taken, "{kind}, {size}");
        phone.media.cancel(&phone.chat, &message);
        phone.settle();
    }
}

#[test]
fn what_does_not_come_is_asked_for_a_few_times() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 100);
    phone.server.fail_files(Some(network()));
    phone.fetch(&file);
    for (tries, wait) in [(1, 1), (2, 2), (3, 4), (4, 8)] {
        phone.wait(wait * SECOND - Duration::from_millis(1));
        assert_eq!((phone.asked().len(), phone.state(&file)), (tries, Some(State::Coming)));
        phone.wait(Duration::from_millis(1));
    }
    assert_eq!(phone.failure(&file), network());
    phone.wait(600 * SECOND);
    assert_eq!(phone.asked().len(), 5);

    // It begins anew when the user asks again.
    phone.fetch(&file);
    assert_eq!((phone.asked().len(), phone.state(&file)), (6, Some(State::Coming)));
    phone.server.fail_files(None);
    phone.wait(SECOND);
    assert_eq!((phone.asked().len(), phone.state(&file)), (7, None));
    assert_eq!(phone.kept(&file), Some((FileRole::Document, bytes(100))));
}

#[test]
fn everything_waits_for_a_network() {
    let mut phone = Phone::new();
    let has_network = |phone: &mut Phone, state| {
        phone.network.set(state);
        phone.settle();
    };
    has_network(&mut phone, NetworkState::Offline);
    let (file, image) = (phone.hears_of_file("notes", 25_000), phone.hears_of_image("north"));
    phone.fetch(&file);
    let mut small = phone.small(&image);
    phone.wait(600 * SECOND);
    assert_eq!((phone.state(&file), phone.asked()), (Some(State::Coming), vec![]));
    assert!(small.now().is_none());

    // One piece of each is all of the small version.
    phone.server.stop_files_after(Some(1));
    has_network(&mut phone, NetworkState::Cellular);
    assert_eq!(small.now(), Some(Ok(SMALL_JPEG.to_vec())));
    let mut progress = phone.media.progress(&phone.chat, &file);
    let mut done = |phone: &mut Phone| {
        phone.wait(SECOND);
        all(&mut progress).last().unwrap().done
    };
    assert_eq!(done(&mut phone), FakeMatrix::PIECE as u64);
    // Another network is one, too.
    has_network(&mut phone, NetworkState::Wifi);
    assert_eq!((phone.asked().len(), phone.left_over()), (2, 1));

    // Without one nothing more comes of it.
    for tries in [3, 4] {
        has_network(&mut phone, NetworkState::Offline);
        assert_eq!((phone.state(&file), phone.left_over()), (Some(State::Coming), 0));
        assert_eq!(done(&mut phone), 0);
        if tries == 4 {
            phone.restart();
            phone.server.stop_files_after(None);
        }
        phone.wait(600 * SECOND);
        assert_eq!(phone.asked().len(), tries - 1);
        has_network(&mut phone, NetworkState::Wifi);
        assert_eq!(phone.asked().len(), tries);
    }
    assert_eq!(phone.kept(&file), Some((FileRole::Document, bytes(25_000))));
    assert_eq!(phone.left_over(), 0);
}

/// What failed before the phone lost its network does not count any more.
#[test]
fn with_a_network_again_all_tries_begin_anew() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 100);
    phone.server.fail_files(Some(network()));
    phone.fetch(&file);
    for wait in [1, 2, 4] {
        phone.wait(wait * SECOND);
    }
    assert_eq!(phone.asked().len(), 4);
    phone.network.set(NetworkState::Offline);
    phone.settle();
    phone.network.set(NetworkState::Wifi);
    phone.settle();
    assert_eq!(phone.asked().len(), 5);
    for wait in [1, 2, 4] {
        assert_eq!(phone.state(&file), Some(State::Coming));
        phone.wait(wait * SECOND);
    }
    assert_eq!((phone.asked().len(), phone.state(&file)), (8, Some(State::Coming)));
    phone.wait(8 * SECOND);
    assert_eq!((phone.asked().len(), phone.failure(&file)), (9, network()));
}

#[test]
fn a_file_that_breaks_off_begins_anew() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 25_000);
    phone.server.stop_files_after(Some(2));
    phone.fetch(&file);
    phone.server.fail_files(Some(network()));
    phone.settle();
    assert_eq!(phone.left_over(), 0);
    phone.server.fail_files(None);
    phone.server.stop_files_after(Some(0));
    phone.wait(SECOND);
    let mut progress = phone.media.progress(&phone.chat, &file);
    assert_eq!(all(&mut progress), [Progress::default()]);
    phone.server.stop_files_after(None);
    phone.settle();
    assert_eq!(phone.kept(&file), Some((FileRole::Document, bytes(25_000))));
}

#[test]
fn each_one_waits_for_its_own_next_try() {
    let mut phone = Phone::new();
    phone.server.fail_files(Some(network()));
    let first = phone.hears_of_file("first", 100);
    phone.fetch(&first);
    phone.wait(SECOND);
    // It waits two seconds now, and this one a second.
    let second = phone.hears_of_file("second", 100);
    phone.fetch(&second);
    assert_eq!(phone.asked(), ["first", "first", "second"]);
    phone.server.fail_files(None);
    phone.wait(SECOND);
    assert_eq!((phone.state(&first), phone.state(&second)), (Some(State::Coming), None));

    // When its time comes there is no place for it: others are on their way.
    phone.server.stop_files_after(Some(0));
    for name in ["third", "fourth"] {
        let file = phone.hears_of_file(name, 100);
        phone.fetch(&file);
    }
    phone.wait(SECOND);
    assert_eq!(phone.asked()[4..], ["third", "fourth"]);
    phone.server.stop_files_after(None);
    phone.settle();
    assert!(phone.kept(&first).is_some());
}

#[test]
fn a_server_that_is_busy_gets_the_time_it_asks_for() {
    for (asked_for, waits) in [(20, 20), (600, 60)] {
        let mut phone = Phone::new();
        let file = phone.hears_of_file("notes", 100);
        let mut busy = UsirError::new(ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "too many requests");
        busy.retry_after_ms = Some(asked_for * 1000);
        phone.server.fail_files(Some(busy));
        phone.fetch(&file);
        phone.server.fail_files(None);
        phone.wait(waits * SECOND - Duration::from_millis(1));
        assert_eq!(phone.asked().len(), 1);
        phone.wait(Duration::from_millis(1));
        assert!(phone.kept(&file).is_some());
    }
}

#[test]
fn a_refusal_is_not_asked_for_again() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 100);
    let refused = UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "no");
    phone.server.fail_files(Some(refused.clone()));
    phone.fetch(&file);
    assert_eq!(phone.failure(&file), refused);
    phone.wait(600 * SECOND);
    assert_eq!(phone.asked().len(), 1);
}

#[test]
fn what_no_server_has_is_gone() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 100);
    phone.server.lose_file(&MediaUri::parse(&address("notes")).unwrap());
    phone.fetch(&file);
    assert_eq!(phone.state(&file), Some(State::Gone));
    phone.wait(600 * SECOND);
    assert_eq!(phone.asked().len(), 1);

    phone.upload("notes", &bytes(100));
    phone.fetch(&file);
    assert_eq!(phone.state(&file), None);
    assert!(phone.kept(&file).is_some());
}

#[test]
fn what_the_user_stops_leaves_nothing() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 25_000);
    phone.server.stop_files_after(Some(1));
    phone.fetch(&file);
    assert_eq!(phone.left_over(), 1);
    phone.media.cancel(&phone.chat, &file);
    assert_eq!(phone.state(&file), None);
    phone.settle();
    assert_eq!(phone.left_over(), 0);
    phone.server.stop_files_after(None);
    phone.wait(600 * SECOND);
    assert_eq!((phone.kept(&file), phone.asked().len()), (None, 1));

    // Also while it waits for its next try.
    phone.server.fail_files(Some(network()));
    phone.fetch(&file);
    phone.media.cancel(&phone.chat, &file);
    phone.server.fail_files(None);
    phone.wait(600 * SECOND);
    assert_eq!((phone.kept(&file), phone.asked().len()), (None, 2));

    // Who asks again at once gets it, however the first one ends.
    phone.server.stop_files_after(Some(1));
    phone.fetch(&file);
    phone.media.cancel(&phone.chat, &file);
    phone.fetch(&file);
    phone.server.stop_files_after(None);
    phone.settle();
    assert!(phone.kept(&file).is_some());
    assert_eq!((phone.asked().len(), phone.left_over()), (4, 0));
    // Nothing happens to one that is here.
    phone.media.cancel(&phone.chat, &file);
    phone.settle();
    assert!(phone.kept(&file).is_some());
}

#[test]
fn so_many_come_at_a_time_in_their_order() {
    let mut phone = Phone::new();
    phone.server.stop_files_after(Some(0));
    let mut messages = Vec::new();
    for number in 0..6 {
        messages.push(phone.hears_of_file(&format!("file{number}"), 100));
        let uri = phone.upload(&format!("image{number}"), &bytes(100));
        messages.push(phone.hears(json!({ "msgtype": "m.image", "url": uri })));
    }
    for message in &messages {
        phone.fetch(message);
    }
    let mut first = phone.asked();
    first.sort();
    assert_eq!(first, ["file0", "file1", "image0", "image1", "image2", "image3"]);

    // One that ends makes room for the next.
    phone.media.cancel(&phone.chat, &messages[1]);
    phone.settle();
    assert_eq!(phone.asked()[6..], ["image4"]);
    phone.media.cancel(&phone.chat, &messages[0]);
    phone.settle();
    assert_eq!(phone.asked()[7..], ["file2"]);
    // The user waits for a voice message as well.
    phone.media.cancel(&phone.chat, &messages[3]);
    phone.media.cancel(&phone.chat, &messages[5]);
    phone.settle();
    assert_eq!(phone.asked()[8..], ["image5"]);
    let uri = phone.upload("voice", &bytes(100));
    let content = json!({ "msgtype": "m.audio", "url": uri, "org.matrix.msc3245.voice": {} });
    let voice = phone.hears(content);
    phone.fetch(&voice);
    assert_eq!(phone.asked()[9..], ["voice"]);

    phone.server.stop_files_after(None);
    phone.settle();
    assert_eq!(phone.asked().len(), 13);
    let rest = messages
        .iter()
        .enumerate()
        .filter(|(number, _)| ![0, 1, 3, 5].contains(number));
    assert!(
        rest.map(|(_, message)| message)
            .chain([&voice])
            .all(|message| phone.kept(message).is_some())
    );
}

#[test]
fn a_message_that_goes_takes_its_file_along() {
    let mut phone = Phone::new();
    for is_deleted in [true, false] {
        for has_begun in [true, false] {
            let name = format!("file-{is_deleted}-{has_begun}");
            let file = phone.hears_of_file(&name, 25_000);
            phone.server.stop_files_after(Some(1));
            if has_begun {
                phone.fetch(&file);
            } else {
                // Nothing happens to it until the next `settle`.
                let asked = phone.media.fetch(&phone.chat, &file).now_or_never();
                asked.unwrap().unwrap();
            }
            let mut record = phone.record(&file, json!({}));
            record.recall(RecalledBy::Sender);
            phone.commit(match is_deleted {
                true => Mutation::DeleteMessage {
                    conversation: phone.chat.clone(),
                    id: file.clone(),
                },
                false => Mutation::PutMessage(record),
            });
            phone.server.stop_files_after(None);
            phone.settle();
            assert_eq!(
                (phone.state(&file), phone.kept(&file), phone.left_over()),
                (None, None, 0)
            );
            assert_eq!(phone.asked().contains(&name), has_begun);
            for refused in [phone.try_fetch(&file).err(), phone.small(&file).now().unwrap().err()] {
                assert_eq!(refused.unwrap().kind, ErrorKind::NotFound);
            }
        }
    }
}

/// Nobody waits until a large file is there that nobody can have any more.
#[test]
fn a_message_that_goes_stops_its_file() {
    let mut phone = Phone::new();
    let goes: [fn(&Phone, &MessageId) -> Mutation; 3] = [
        |phone, message| {
            let mut record = phone.record(message, json!({}));
            record.recall(RecalledBy::Sender);
            Mutation::PutMessage(record)
        },
        |phone, message| Mutation::DeleteMessage {
            conversation: phone.chat.clone(),
            id: message.clone(),
        },
        |phone, _| Mutation::DeleteConversation(phone.chat.clone()),
    ];
    for (number, goes) in goes.into_iter().enumerate() {
        phone.server.stop_files_after(Some(0));
        let file = phone.hears_of_file(&format!("file{number}"), 25_000);
        let image = phone.hears_of_image(&format!("image{number}"));
        phone.fetch(&file);
        let mut small = phone.small(&image);
        // What does not concern it changes nothing.
        let other = phone.hears(json!({ "msgtype": "m.text", "body": "hello" }));
        let text = phone.record(
            &file,
            json!({ "msgtype": "m.file", "url": address(&format!("file{number}")) }),
        );
        phone.commit(Mutation::PutMessage(text));
        phone.commit(goes(&phone, &other));
        phone.settle();
        // Unless all of them go at once.
        let stays = number < 2;
        assert_eq!(phone.state(&file), stays.then_some(State::Coming));

        if stays {
            phone.commit(goes(&phone, &file));
            phone.commit(goes(&phone, &image));
            phone.settle();
        }
        assert_eq!((phone.state(&file), phone.left_over()), (None, 0));
        assert_eq!(small.now().unwrap().unwrap_err().kind, ErrorKind::Cancelled);
    }
}

#[test]
fn a_message_needs_a_file_that_is_somewhere() {
    let mut phone = Phone::new();
    for content in [
        json!({ "msgtype": "m.text", "body": "hello" }),
        json!({ "msgtype": "m.file", "url": "file" }),
        json!({ "msgtype": "m.file" }),
    ] {
        let message = phone.hears(content);
        assert_eq!(phone.try_fetch(&message).unwrap_err().kind, ErrorKind::NotFound);
    }
    // It is another one meanwhile, which has none.
    let file = phone.hears_of_file("notes", 100);
    let asked = phone.media.fetch(&phone.chat, &file).now_or_never();
    asked.unwrap().unwrap();
    phone.commit(Mutation::PutMessage(
        phone.record(&file, json!({ "msgtype": "m.file" })),
    ));
    phone.settle();
    assert_eq!(phone.state(&file), Some(State::Gone));
    assert_eq!(phone.asked(), [""; 0]);
}

#[test]
fn the_next_modules_go_on() {
    let mut phone = Phone::new();
    let files: Vec<_> = (0..3)
        .map(|number| phone.hears_of_file(&format!("file{number}"), 25_000))
        .collect();
    phone.server.stop_files_after(Some(1));
    for file in &files {
        phone.fetch(file);
    }
    assert_eq!((phone.asked().len(), phone.left_over()), (2, 2));
    phone.stop.abort();
    phone.settle();
    assert_eq!((phone.state(&files[0]), phone.left_over()), (Some(State::Coming), 0));

    phone.restart();
    phone.server.stop_files_after(None);
    phone.settle();
    for file in &files {
        assert_eq!(phone.kept(file), Some((FileRole::Document, bytes(25_000))));
    }
    assert_eq!(phone.asked(), ["file0", "file1", "file0", "file1", "file2"]);

    // They know, too, what did not come.
    phone
        .server
        .fail_files(Some(UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", "no")));
    let file = phone.hears_of_file("notes", 100);
    phone.fetch(&file);
    phone.restart();
    assert_eq!(phone.failure(&file).code, "M_FORBIDDEN");
}

#[test]
fn a_connection_over_which_nothing_comes_is_broken() {
    // How many bytes the message says that there are, and how many seconds
    // the server has until the first of them.
    for (said, patience) in [
        (json!(100), 30),
        (json!(64 << 20), 30 + 102),
        (json!(1_u64 << 40), 180),
        (json!(null), 180),
    ] {
        let mut phone = Phone::new();
        phone.server.stop_files_after(Some(0));
        let uri = phone.upload("notes", &bytes(100));
        let file = phone.hears(json!({ "msgtype": "m.file", "url": uri, "info": { "size": said } }));
        phone.fetch(&file);
        // Were it a moment less, the next try would begin in the last of these.
        let moment = Duration::from_millis(1);
        for wait in [patience * SECOND - moment, moment, SECOND - moment] {
            phone.wait(wait);
            assert_eq!(phone.asked().len(), 1, "{said}");
        }
        phone.wait(moment);
        assert_eq!(phone.asked().len(), 2, "{said}");
    }

    // Later it is about the next ones, however long all of them take.
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 45_000);
    phone.server.stop_files_after(Some(1));
    phone.fetch(&file);
    for pieces in 2..5 {
        phone.wait(59 * SECOND);
        phone.server.stop_files_after(Some(pieces));
    }
    phone.wait(59 * SECOND);
    assert_eq!((phone.state(&file), phone.asked().len()), (Some(State::Coming), 1));
    phone.wait(SECOND);
    assert_eq!(phone.left_over(), 0);
    phone.wait(SECOND);
    assert_eq!((phone.state(&file), phone.asked().len()), (Some(State::Coming), 2));
}

#[test]
fn a_phone_that_cannot_keep_it_says_so() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 100);
    // The archive takes the file, but does not note whose it is.
    phone.archive.fail_next_commit();
    phone.fetch(&file);
    assert!(!phone.failure(&file).is_retryable());
    assert_eq!((phone.kept(&file), phone.left_over()), (None, 0));

    phone.archive.fill_up();
    phone.fetch(&file);
    assert_eq!(phone.failure(&file).code, archive_codes::STORAGE_FULL);
    assert_eq!((phone.kept(&file), phone.left_over()), (None, 0));
    phone.wait(600 * SECOND);
    assert_eq!(phone.asked().len(), 2);
}

#[test]
fn the_app_hears_how_it_goes() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 25_000);
    let elsewhere = ConversationId::of_channel(&RoomId::new("!elsewhere:hs2.usir.test"));
    let mut news = phone.media.news(&phone.chat);
    let mut others = phone.media.news(&elsewhere);
    assert_eq!(
        phone.media.progress(&phone.chat, &file).next().now_or_never(),
        Some(None)
    );

    phone.server.stop_files_after(Some(0));
    phone.fetch(&file);
    assert_eq!(all(&mut news), std::slice::from_ref(&file));
    let mut progress = phone.media.progress(&phone.chat, &file);
    let so_far = |done, total| Progress { done, total };
    assert_eq!(all(&mut progress), [so_far(0, None)]);
    let tenth = Duration::from_millis(100);
    for (pieces, done) in [(1, 10_007), (2, 20_014)] {
        // It is not asked to draw it more often than ten times a second.
        phone.server.stop_files_after(Some(pieces));
        phone.wait(tenth - Duration::from_millis(1));
        assert_eq!(all(&mut progress), []);
        phone.wait(Duration::from_millis(1));
        assert_eq!(all(&mut progress), [so_far(done, Some(25_000))]);
    }
    assert_eq!(all(&mut news), [""; 0].map(MessageId::new));
    phone.server.stop_files_after(None);
    phone.wait(tenth);
    assert_eq!(all(&mut progress), [so_far(25_000, Some(25_000))]);
    phone.wait(tenth);
    assert_eq!(progress.next().now_or_never(), Some(None));
    assert_eq!(all(&mut news), [file]);

    let lost = phone.hears_of_file("lost", 100);
    phone.server.lose_file(&MediaUri::parse(&address("lost")).unwrap());
    phone.fetch(&lost);
    assert_eq!(all(&mut news), [lost]);
    // It says nothing of that one again.
    let next = phone.hears_of_file("next", 100);
    phone.server.stop_files_after(Some(0));
    phone.fetch(&next);
    assert_eq!(all(&mut news), [next]);
    assert!(all(&mut others).is_empty());
}

/// Whoever reads the news only now may have looked at the file in between.
#[test]
fn the_app_also_hears_of_what_is_as_it_was() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 100);
    let mut news = phone.media.news(&phone.chat);
    phone.server.stop_files_after(Some(0));
    phone.fetch(&file);
    phone.media.cancel(&phone.chat, &file);
    assert_eq!(phone.state(&file), None);
    assert_eq!(all(&mut news), std::slice::from_ref(&file));

    phone.fetch(&file);
    assert_eq!(all(&mut news), std::slice::from_ref(&file));
    phone.media.cancel(&phone.chat, &file);
    assert_eq!(all(&mut news), std::slice::from_ref(&file));

    phone.server.stop_files_after(None);
    phone.server.lose_file(&MediaUri::parse(&address("notes")).unwrap());
    phone.fetch(&file);
    assert_eq!(phone.state(&file), Some(State::Gone));
    assert_eq!(all(&mut news), std::slice::from_ref(&file));
    phone.fetch(&file);
    assert_eq!(phone.state(&file), Some(State::Gone));
    assert_eq!(all(&mut news), [file]);
}

#[test]
fn an_image_shows_its_small_version() {
    let mut phone = Phone::new();
    let image = phone.hears_of_image("north");
    let mut news = phone.media.news(&phone.chat);
    phone.server.stop_files_after(Some(0));
    let (mut small, mut again) = (phone.small(&image), phone.small(&image));
    assert!(small.now().is_none() && again.now().is_none());
    // That is nothing of the file itself.
    assert_eq!(phone.state(&image), None);
    assert!(all(&mut news).is_empty());
    phone.server.stop_files_after(None);
    phone.settle();
    assert_eq!(small.now(), Some(Ok(SMALL_JPEG.to_vec())));
    assert_eq!(again.now(), Some(Ok(SMALL_JPEG.to_vec())));
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
    assert_eq!(
        (phone.asked(), phone.kept(&image)),
        (vec!["north-small".to_owned()], None)
    );
    assert!(all(&mut news).is_empty());

    // Of an encrypted one, too.
    let (encrypted, says) = encrypt(SMALL_JPEG, &address("south-small"));
    phone.upload("south-small", &encrypted);
    let info = json!({ "thumbnail_file": says, "thumbnail_info": { "size": SMALL_JPEG.len() } });
    let image = phone.hears(json!({ "msgtype": "m.image", "file": says, "info": info }));
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
}

#[test]
fn a_small_image_is_its_own_small_version() {
    let mut phone = Phone::new();
    let uri = phone.upload("sticker", SMALL_JPEG);
    let size = SMALL_JPEG.len();
    let content = |info: Value| json!({ "msgtype": "m.image", "url": uri, "info": info });
    let image = phone.hears(content(json!({ "size": size, "w": 33, "h": 21 })));
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
    assert_eq!(phone.kept(&image), Some((FileRole::Picture, SMALL_JPEG.to_vec())));
    // It says as much of the sides as the sender knew.
    for info in [json!({ "size": size }), json!({ "size": size, "w": 4096 })] {
        let image = phone.hears(content(info));
        assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
    }
    // One of a long page is large in one direction only.
    let image = phone.hears(content(json!({ "size": size, "w": 288, "h": 4096 })));
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
    assert_eq!(phone.asked().len(), 4);

    // Nobody loads a large one for a list.
    for info in [
        json!({ "size": size, "w": 801, "h": 289 }),
        json!({ "size": size, "w": 289, "h": 801 }),
        json!({ "size": size, "w": u64::MAX, "h": 21 }),
        json!({ "size": (3 << 20) + 1 }),
        json!({}),
        json!({ "size": size, "mimetype": "image/heic" }),
    ] {
        let image = phone.hears(content(info));
        assert_eq!(
            phone.small(&image).now().unwrap().unwrap_err().kind,
            ErrorKind::Unsupported
        );
    }
    for kind in ["m.video", "m.file", "m.audio"] {
        let mut content = json!({ "msgtype": kind, "url": uri, "info": { "size": size } });
        content["org.matrix.msc3245.voice"] = json!({});
        let file = phone.hears(content);
        assert_eq!(
            phone.small(&file).now().unwrap().unwrap_err().kind,
            ErrorKind::Unsupported
        );
    }
    assert_eq!(phone.asked().len(), 4);
    // Once it is here it serves, whatever its message says.
    let image = phone.hears(content(json!({ "w": 801 })));
    phone.fetch(&image);
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
    // Not so when it is large, or its file is, or when it moves.
    let moving = include_bytes!("pictures/plain.gif");
    let uri = phone.upload("moving", moving);
    let info = json!({ "size": moving.len(), "w": 33, "h": 21 });
    let image = phone.hears(json!({ "msgtype": "m.image", "url": uri, "info": info }));
    let before = phone.asked().len();
    for _ in 0..2 {
        let refused = phone.small(&image).now().unwrap().unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Unsupported);
        assert_eq!(phone.kept(&image), Some((FileRole::Picture, moving.to_vec())));
        assert_eq!(phone.asked().len(), before + 1);
    }
    let long = [SMALL_JPEG, &vec![0; 3 << 20]].concat();
    for (name, file) in [("wide", wide_jpeg()), ("long", long)] {
        let uri = phone.upload(name, &file);
        let image = phone.hears(json!({ "msgtype": "m.image", "url": uri }));
        phone.fetch(&image);
        assert!(phone.kept(&image).is_some());
        assert_eq!(
            phone.small(&image).now().unwrap().unwrap_err().kind,
            ErrorKind::Unsupported,
            "{name}"
        );
    }
}

#[test]
fn the_small_version_comes_before_the_image() {
    let mut phone = Phone::new();
    let image = phone.hears_of_image("north");
    let mut small = phone.put(&image, FileRole::Small, SMALL_JPEG);
    let mut file = phone.put(&image, FileRole::Picture, GREY_PNG);
    // More may come of it.
    assert_eq!(phone.kept(&image), None);
    file.finish().now_or_never().unwrap().unwrap();
    assert_eq!(phone.kept(&image), Some((FileRole::Picture, GREY_PNG.to_vec())));
    assert_eq!(phone.small(&image).now(), Some(Ok(GREY_PNG.to_vec())));
    small.finish().now_or_never().unwrap().unwrap();
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
    assert_eq!(phone.asked(), [""; 0]);
}

#[test]
fn only_a_small_version_is_one() {
    let others: [&[u8]; 3] = [&wide_jpeg(), include_bytes!("pictures/plain.gif"), b"<html></html>"];
    for (number, other) in others.into_iter().enumerate() {
        let mut phone = Phone::new();
        // The image itself has to do, if it can.
        for (info, serves) in [
            (json!({ "size": SMALL_JPEG.len() }), true),
            (json!({ "w": 1600, "h": 1200 }), false),
        ] {
            let mut info = info;
            info["thumbnail_url"] = json!(phone.upload("small", other));
            let uri = phone.upload("image", SMALL_JPEG);
            let image = phone.hears(json!({ "msgtype": "m.image", "url": uri, "info": info }));
            let small = phone.small(&image).now().unwrap();
            match serves {
                true => assert_eq!(small, Ok(SMALL_JPEG.to_vec()), "{number}"),
                false => assert_eq!(small.unwrap_err().code, codes::NOT_AS_SENT, "{number}"),
            }
            assert_eq!(phone.left_over(), 0);
            // It is known now that this one is none.
            let before = phone.asked().len();
            assert_eq!(phone.small(&image).now().unwrap().is_ok(), serves);
            assert_eq!(phone.asked().len(), before);
        }
    }
}

#[test]
fn a_small_version_is_asked_for_again() {
    let mut phone = Phone::new();
    let (uri, small) = (
        phone.upload("north", SMALL_JPEG),
        phone.upload("north-small", SMALL_JPEG),
    );
    let info = json!({ "size": SMALL_JPEG.len(), "thumbnail_url": small });
    let image = phone.hears(json!({ "msgtype": "m.image", "url": uri, "info": info }));
    phone.server.fail_files(Some(network()));
    let mut small = phone.small(&image);
    for wait in [1, 2, 4] {
        phone.wait(wait * SECOND);
        assert!(small.now().is_none());
    }
    phone.wait(8 * SECOND);
    assert_eq!(small.now(), Some(Err(network())));
    // The image itself would do as well, and does not come either.
    assert_eq!(phone.asked(), ["north-small"; 5]);
    phone.server.fail_files(None);
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));

    // But not when nobody has it, or when the server does not give it.
    for kind in [ErrorKind::NotFound, ErrorKind::Forbidden] {
        let image = phone.hears_of_image("south");
        match kind {
            ErrorKind::NotFound => phone
                .server
                .lose_file(&MediaUri::parse(&address("south-small")).unwrap()),
            kind => phone.server.fail_files(Some(UsirError::new(kind, "M_FORBIDDEN", "no"))),
        }
        let before = phone.asked().len();
        for _ in 0..2 {
            assert_eq!(phone.small(&image).now().unwrap().unwrap_err().kind, kind);
            assert_eq!(phone.asked().len(), before + 1);
        }
    }
}

/// What went wrong was the phone, and not the image.
#[test]
fn a_small_version_comes_once_the_phone_can_keep_it() {
    let mut phone = Phone::new();
    let image = phone.hears_of_image("north");
    phone.archive.fail_next_commit();
    assert!(phone.small(&image).now().unwrap().is_err());
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));

    let image = phone.hears_of_image("south");
    phone.archive.fill_up();
    let refused = phone.small(&image).now().unwrap().unwrap_err();
    assert_eq!(refused.code, archive_codes::STORAGE_FULL);
    phone.archive.make_room();
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
}

#[test]
fn a_large_small_version_stays_where_it_is() {
    let mut phone = Phone::new();
    let uri = phone.upload("small", SMALL_JPEG);
    for (size, is_taken) in [(3 << 20, true), ((3 << 20) + 1, false)] {
        let info = json!({ "thumbnail_url": uri, "thumbnail_info": { "size": size } });
        let image = phone.hears(json!({ "msgtype": "m.image", "url": address("north"), "info": info }));
        assert_eq!(phone.small(&image).now().unwrap().is_ok(), is_taken);
    }
    let too_large = phone.upload("small", &vec![0; (3 << 20) + 1]);
    let info = json!({ "thumbnail_url": too_large });
    let image = phone.hears(json!({ "msgtype": "m.image", "url": address("north"), "info": info }));
    assert_eq!(phone.small(&image).now().unwrap().unwrap_err().code, codes::NOT_AS_SENT);
}

#[test]
fn what_the_user_looks_at_now_comes_first() {
    let mut phone = Phone::new();
    let images: Vec<_> = (0..70)
        .map(|number| phone.hears_of_image(&format!("image{number}")))
        .collect();
    phone.server.stop_files_after(Some(0));
    let mut small: Vec<_> = images.iter().map(|image| phone.small(image)).collect();
    let name = |number: usize| format!("image{number}-small");
    assert_eq!(phone.asked(), [0, 1, 2, 3].map(name));
    // Sixty of the others wait. Those before them are out of sight.
    for (number, small) in small.iter_mut().enumerate() {
        let is_dropped = (4..10).contains(&number);
        assert_eq!(
            small
                .now()
                .is_some_and(|answer| answer.unwrap_err().kind == ErrorKind::Cancelled),
            is_dropped
        );
    }

    // What the user opens goes before all of them.
    let uri = phone.upload("opened", SMALL_JPEG);
    let opened = phone.hears(json!({ "msgtype": "m.image", "url": uri }));
    phone.fetch(&opened);
    phone.server.stop_files_after(None);
    phone.settle();
    assert_eq!(phone.asked()[4], "opened");
    let rest: Vec<_> = (10..70).rev().map(name).collect();
    assert_eq!(phone.asked()[5..], rest);
    small.drain(4..10);
    for mut small in small {
        assert_eq!(small.now(), Some(Ok(SMALL_JPEG.to_vec())));
    }
}

/// Images that need no small version stand in lists as they are.
#[test]
fn what_the_user_scrolls_back_to_comes_first() {
    let mut phone = Phone::new();
    let images: Vec<_> = (0..68)
        .map(|number| {
            let uri = phone.upload(&format!("image{number}"), SMALL_JPEG);
            let info = json!({ "size": SMALL_JPEG.len(), "w": 40, "h": 30 });
            phone.hears(json!({ "msgtype": "m.image", "url": uri, "info": info }))
        })
        .collect();
    phone.server.stop_files_after(Some(0));
    let mut small: Vec<_> = images[..64].iter().map(|image| phone.small(image)).collect();
    // The fourth is on its way, and the next ones wait.
    for number in [3, 4, 6] {
        small.push(phone.small(&images[number]));
    }
    // The user opens the last of these, and keeps looking at it.
    phone.fetch(&images[6]);
    small.push(phone.small(&images[6]));
    // For those that come now the oldest go that only a list waits for.
    small.extend(images[64..].iter().map(|image| phone.small(image)));
    for number in [5, 7, 8] {
        let dropped = small[number].now().unwrap();
        assert_eq!(dropped.unwrap_err().kind, ErrorKind::Cancelled, "{number}");
    }

    phone.server.stop_files_after(None);
    phone.settle();
    let name = |number: usize| format!("image{number}");
    let order = [0, 1, 2, 3, 6].into_iter().chain((64..68).rev()).chain([4]);
    let order: Vec<_> = order.chain((9..64).rev()).map(name).collect();
    assert_eq!(phone.asked(), order);
    for (number, small) in small.iter_mut().enumerate() {
        if ![5, 7, 8].contains(&number) {
            assert_eq!(small.now(), Some(Ok(SMALL_JPEG.to_vec())), "{number}");
        }
    }
}

/// What the user has scrolled past does not come back as another file, before
/// what they look at now.
#[test]
fn what_made_way_for_others_stays_away() {
    let mut phone = Phone::new();
    let images: Vec<_> = (0..65)
        .map(|number| {
            let name = format!("image{number}");
            let small = phone.upload(&format!("{name}-small"), SMALL_JPEG);
            let uri = phone.upload(&name, SMALL_JPEG);
            let info = json!({ "size": SMALL_JPEG.len(), "w": 40, "h": 30, "thumbnail_url": small });
            phone.hears(json!({ "msgtype": "m.image", "url": uri, "info": info }))
        })
        .collect();
    phone.server.stop_files_after(Some(0));
    let mut small: Vec<_> = images.iter().map(|image| phone.small(image)).collect();
    // Four are on their way, and sixty may wait.
    let dropped = small[4].now().unwrap();
    assert_eq!(dropped.unwrap_err().kind, ErrorKind::Cancelled);

    phone.server.stop_files_after(None);
    phone.settle();
    let order = (0..4).chain((5..65).rev());
    let order: Vec<_> = order.map(|number| format!("image{number}-small")).collect();
    assert_eq!(phone.asked(), order);
}

#[test]
fn a_damaged_file_comes_again() {
    let mut phone = Phone::new();
    let image = phone.hears_of_image("north");
    assert!(phone.small(&image).now().unwrap().is_ok());
    let files = |phone: &Phone| {
        let messages = [image.clone()];
        let files = phone.archive.files_of(&phone.chat, &messages);
        files.now_or_never().unwrap().unwrap()
    };
    phone.archive.damage_file(&files(&phone)[0].id);
    assert_eq!(phone.small(&image).now(), Some(Ok(SMALL_JPEG.to_vec())));
    assert_eq!(phone.asked(), ["north-small"; 2]);

    let file = phone.hears_of_file("notes", 100);
    for is_needed in [false, true] {
        phone.fetch(&file);
        let archive = &*phone.archive;
        let here = || here::file(archive, &phone.chat, &file).now_or_never().unwrap().unwrap();
        let id = here().unwrap().id;
        if is_needed {
            // Somebody has something to do with it.
            phone.commit(Mutation::SetFileNote {
                id: id.clone(),
                module: "dm".to_owned(),
                value: Some(json!("sending")),
            });
        }
        phone.archive.damage_file(&id);
        let read = here::read(archive, &here().unwrap(), 100).now_or_never().unwrap();
        assert_eq!(read.unwrap_err().code, archive_codes::FILE_DAMAGED);
        assert_eq!(here().is_some(), is_needed);
    }
}

#[test]
fn many_messages_are_looked_up_at_once() {
    let mut phone = Phone::new();
    let [whole, half, elsewhere] = ["whole", "half", "elsewhere"].map(|name| phone.hears_of_file(name, 25_000));
    let image = phone.hears_of_image("north");
    phone.fetch(&whole);
    phone.small(&image).now().unwrap().unwrap();
    phone.server.stop_files_after(Some(1));
    phone.fetch(&half);
    let all = [&whole, &half, &elsewhere, &image, &MessageId::new("nothing")].map(Clone::clone);
    let found = here::those_with_files(&*phone.archive, &phone.chat, &all);
    // The image itself is still on the server.
    assert_eq!(found.now_or_never().unwrap().unwrap(), [whole].into());
}

#[test]
fn nobody_reads_more_than_the_memory_holds() {
    let mut phone = Phone::new();
    let file = phone.hears_of_file("notes", 100);
    phone.fetch(&file);
    let archive = &*phone.archive;
    let here = here::file(archive, &phone.chat, &file).now_or_never().unwrap();
    let here = here.unwrap().unwrap();
    assert_eq!(here::read(archive, &here, 100).now_or_never().unwrap(), Ok(bytes(100)));
    let refused = here::read(archive, &here, 99).now_or_never().unwrap();
    assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput);
    assert!(phone.kept(&file).is_some());
}
