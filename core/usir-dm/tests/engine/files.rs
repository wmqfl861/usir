// SPDX-License-Identifier: AGPL-3.0-only

//! The files of messages, which the phone that lacks them gets from the other
//! one over a channel. How they get to the server is in [`crate::uploads`], and
//! how they come from there in [`crate::downloads`].

use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use usir_dm::codes;
use usir_dm::delivery::{MSG, OutgoingState, OutgoingStatus, Path};
use usir_dm::engine::{FileState, OpenChat, Progress, WaitsFor};
use usir_dm::events::RECEIPT;
use usir_dm::frame::{self, Body, FileChunk, FileGet, FilePart, FileStop, FilesTaken, Hello, Msg, MsgKind};
use usir_testkit::platform::SeededRng;
use usir_testkit::transport::{FakeP2pConfig, FakeRoute};
use usir_types::archive::{ArchiveRow, FileOwner, FileRecord, FileRole, Mutation, RecalledBy};
use usir_types::{Archive, Clock, ConversationId, ErrorKind, ErrorParams, FileId, MessageId, Result, UsirError};

use crate::channels::{self, MINUTE, RawEnd, SECOND, apps_open, connected, is_connected, over, signals};
use crate::trust;
use crate::uploads::noted;
use crate::world::{Phone, World, body_of, talking, waiting};

pub const KIB: usize = 1 << 10;
pub const MIB: usize = 1 << 20;

/// How long a frame is on its way between phones that are far apart.
pub const WAY: Duration = Duration::from_millis(100);

/// `size` bytes, no KiB of which is like another.
fn bytes(size: usize) -> Vec<u8> {
    let mut bytes = vec![0x55; size];
    for (n, block) in (1u64..).zip(bytes.chunks_mut(KIB)) {
        for (byte, number) in block.iter_mut().zip(n.to_be_bytes()) {
            *byte = number;
        }
    }
    bytes
}

/// What a message says about a file.
fn info(bytes: &[u8]) -> Value {
    json!({
        "size": bytes.len(),
        "org.usir.sha256": STANDARD_NO_PAD.encode(Sha256::digest(bytes)),
    })
}

/// A message with files, as the app makes it.
#[derive(Clone)]
pub struct Attached {
    content: Map<String, Value>,
    /// As the archive of the sender has them.
    pub files: BTreeMap<FileRole, Vec<u8>>,
}

impl Attached {
    fn new(kind: &str, info: Value, files: BTreeMap<FileRole, Vec<u8>>) -> Self {
        let Value::Object(content) = json!({ "msgtype": kind, "body": "a file", "info": info }) else {
            unreachable!("it is an object");
        };
        Self { content, files }
    }

    /// The same with files that no other message has, and `text` for their
    /// name.
    pub fn of(mut self, text: &str) -> Self {
        let claimed = self.content["info"]["size"].clone();
        for bytes in self.files.values_mut() {
            for (byte, letter) in bytes.iter_mut().skip(8).zip(text.bytes()) {
                *byte = letter;
            }
        }
        for (role, bytes) in &self.files {
            let says = &mut self.content["info"];
            match role {
                FileRole::Small => says["thumbnail_info"] = info(bytes),
                _ => says["org.usir.sha256"] = info(bytes)["org.usir.sha256"].clone(),
            }
        }
        self.content["info"]["size"] = claimed;
        self.content["body"] = text.into();
        self
    }

    /// How large the largest file is that the message says it has.
    pub fn largest(&self) -> u64 {
        self.content["info"]["size"].as_u64().expect("a size")
    }

    /// The archive of the sender has something else than the message says.
    pub fn spoil(&mut self) {
        for byte in self.files.values_mut().filter_map(|bytes| bytes.last_mut()) {
            *byte ^= 1;
        }
    }

    pub fn document(size: usize) -> Self {
        let bytes = bytes(size);
        Self::new("m.file", info(&bytes), [(FileRole::Document, bytes)].into())
    }

    /// An image with a small version of it.
    pub fn image(size: usize, small: usize) -> Self {
        let (own, small) = (bytes(size), bytes(small));
        let mut says = info(&own);
        says["thumbnail_info"] = info(&small);
        let files = [(FileRole::Picture, own), (FileRole::Small, small)];
        Self::new("m.image", says, files.into())
    }

    /// An image that has no small version.
    pub fn plain_image(size: usize) -> Self {
        let bytes = bytes(size);
        Self::new("m.image", info(&bytes), [(FileRole::Picture, bytes)].into())
    }

    /// A document that is not as large as its message says.
    pub fn claims(size: usize) -> Self {
        let mut claims = Self::document(1);
        claims.content["info"]["size"] = size.into();
        claims
    }

    /// The document as the archive of its sender has it, which is not what
    /// the message says.
    fn but_with(mut self, bytes: Vec<u8>) -> Self {
        self.files.insert(FileRole::Document, bytes);
        self
    }
}

/// The user of `phone` sends a message with files. The app deletes them when
/// that fails.
pub fn send(world: &mut World, phone: &Phone, chat: &ConversationId, attached: &Attached) -> Result<MessageId> {
    let (engine, disk, chat) = (phone.engine(), phone.disk.clone(), chat.clone());
    let Attached { content, files } = attached.clone();
    world.call(async move {
        let mut put = Vec::new();
        for (role, bytes) in files {
            let mut writer = disk.create_file(Some(bytes.len() as u64)).await.unwrap();
            writer.write(&bytes).await.unwrap();
            writer.finish().await.unwrap();
            put.push((writer.id().clone(), role));
        }
        let taken_in: Vec<_> = put
            .iter()
            .map(|(id, _)| Mutation::DeleteFile { id: id.clone() })
            .collect();
        let owned = move |conversation: &ConversationId, id: &MessageId| {
            let owner = |role| FileOwner::Message {
                conversation: conversation.clone(),
                id: id.clone(),
                role,
            };
            let put = put.into_iter();
            put.map(|(id, role)| Mutation::PutFile { id, owner: owner(role) })
                .collect()
        };
        let sent = engine.send_files(&chat, content, None, owned).await;
        if sent.is_err() {
            disk.commit(taken_in).await.unwrap();
        }
        sent
    })
}

/// The files of a message that `phone` has, also those that are not
/// complete.
pub fn records(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Vec<FileRecord> {
    let (disk, chat, message) = (phone.disk.clone(), chat.clone(), message.clone());
    world.call(async move { disk.files_of(&chat, &[message]).await.unwrap() })
}

/// The complete ones among them, by their roles.
pub fn complete(
    world: &mut World,
    phone: &Phone,
    chat: &ConversationId,
    message: &MessageId,
) -> BTreeMap<FileRole, FileId> {
    let files = records(world, phone, chat, message).into_iter();
    let complete = files.filter(|file| file.size.is_some());
    complete
        .map(|file| match file.owner {
            FileOwner::Message { role, .. } => (role, file.id),
            FileOwner::Copy { .. } => panic!("a copy belongs to no message"),
        })
        .collect()
}

/// What is in them.
pub fn here(
    world: &mut World,
    phone: &Phone,
    chat: &ConversationId,
    message: &MessageId,
) -> BTreeMap<FileRole, Vec<u8>> {
    let (files, disk) = (complete(world, phone, chat, message), phone.disk.clone());
    world.call(async move {
        let mut here = BTreeMap::new();
        for (role, id) in files {
            let reader = disk.open_file(&id).await.unwrap();
            here.insert(role, reader.read_at(0, usize::MAX).await.unwrap());
        }
        here
    })
}

/// How much `phone` has of the only file of a message, which is not
/// complete.
pub fn part(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> u64 {
    let files = records(world, phone, chat, message);
    let [file] = files.as_slice() else {
        panic!("one file, not {files:?}");
    };
    assert_eq!(file.size, None, "it is complete");
    let (disk, id) = (phone.disk.clone(), file.id.clone());
    world.call(async move { disk.open_file(&id).await.unwrap().size() })
}

/// Deletes the files of a message on `phone`, behind the back of its app.
pub fn lose(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) {
    let files = records(world, phone, chat, message).into_iter();
    let lost = files.map(|file| Mutation::DeleteFile { id: file.id }).collect();
    let disk = phone.disk.clone();
    world.call(async move { disk.commit(lost).await.unwrap() });
}

/// `phone` gets the files of a message another way, whole or only the
/// beginning of each.
fn bring(
    world: &mut World,
    phone: &Phone,
    chat: &ConversationId,
    message: &MessageId,
    attached: &Attached,
    is_whole: bool,
) {
    let (disk, chat, message, files) = (
        phone.disk.clone(),
        chat.clone(),
        message.clone(),
        attached.files.clone(),
    );
    world.call(async move {
        for (role, bytes) in files {
            let mut writer = disk.create_file(None).await.unwrap();
            if is_whole {
                writer.write(&bytes).await.unwrap();
                writer.finish().await.unwrap();
            } else {
                writer.write(&bytes[..bytes.len() / 2]).await.unwrap();
            }
            let owner = FileOwner::Message {
                conversation: chat.clone(),
                id: message.clone(),
                role,
            };
            let id = writer.id().clone();
            disk.commit(vec![Mutation::PutFile { id, owner }]).await.unwrap();
        }
    });
}

/// The user clears the files of a chat on `phone`.
pub fn clear(world: &mut World, phone: &Phone, chat: &ConversationId) {
    let roles = [FileRole::Document, FileRole::Picture, FileRole::Small];
    clear_only(world, phone, chat, &roles);
}

/// Only those with these roles go.
pub fn clear_only(world: &mut World, phone: &Phone, chat: &ConversationId, roles: &[FileRole]) {
    let clear = roles.iter().map(|role| Mutation::ClearFiles {
        conversation: chat.clone(),
        role: *role,
    });
    let (disk, clear) = (phone.disk.clone(), clear.collect());
    world.call(async move { disk.commit(clear).await.unwrap() });
}

/// What the app of `phone` shows of the files that are to come.
pub fn coming(world: &mut World, phone: &Phone, chat: &ConversationId) -> BTreeMap<MessageId, FileState> {
    world.follow_files(phone, chat).files()
}

/// The user of `phone` asks for the file of a message.
pub fn download(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Result<()> {
    let (engine, chat, message) = (phone.engine(), chat.clone(), message.clone());
    world.call(async move { engine.download(&chat, &message).await })
}

/// The user of `phone` does without it for now.
pub fn cancel(world: &mut World, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Result<()> {
    let (engine, chat, message) = (phone.engine(), chat.clone(), message.clone());
    world.call(async move { engine.cancel_download(&chat, &message).await })
}

/// Every frame between the phones takes its time from now on.
fn go_apart(world: &World) {
    world.p2p.set_config(FakeP2pConfig {
        delay: WAY,
        ..FakeP2pConfig::default()
    });
}

/// Alice and Bob far apart, with a channel. Alice has the chat on her
/// screen.
pub fn far_apart() -> (World, Phone, Phone, ConversationId, OpenChat) {
    let (mut world, alice, bob, chat) = apps_open();
    go_apart(&world);
    let shown = world.show(&alice, &chat);
    connect(&mut world, &alice, &bob);
    // They greet each other.
    world.pass(WAY * 2);
    channels::clear(&[&alice, &bob]);
    (world, alice, bob, chat, shown)
}

/// From now on nothing of the chat goes through the server: Bob does not want
/// that.
pub fn keep_off_the_server(world: &mut World, alice: &Phone, bob: &Phone, chat: &ConversationId) {
    world.set_never_server(bob, chat, Some(true)).unwrap();
    world.sync_all(&[alice, bob]);
    channels::clear(&[alice, bob]);
}

/// Waits until there is a channel between the two.
pub fn connect(world: &mut World, alice: &Phone, bob: &Phone) {
    for _ in 0..60 {
        world.sync_all(&[alice, bob]);
        if is_connected(world, alice) && is_connected(world, bob) {
            return;
        }
        world.pass(SECOND);
    }
    panic!("no channel");
}

/// The network between the two goes away for a moment. How many frames they
/// had sent on the channel.
pub fn break_off(world: &mut World, alice: &Phone) -> u64 {
    let [link] = world.channels(alice).try_into().ok().expect("one channel");
    link.disconnect();
    world.run();
    link.stats(0).sent + link.stats(1).sent
}

pub fn delivered(path: Path) -> OutgoingStatus {
    over(path, OutgoingState::Delivered)
}

// --- On the way ---------------------------------------------------------------

#[test]
fn a_file_goes_straight_to_the_other_phone() {
    let (mut world, alice, bob, chat, _shown) = connected();
    // The clock of his phone says nothing about when she sent it.
    world.set_clock(&bob, -60);
    // Nobody syncs from now on.
    for attached in [Attached::document(300 * KIB), Attached::image(70 * KIB, 3 * KIB)] {
        world.pass(SECOND);
        let message = send(&mut world, &alice, &chat, &attached).unwrap();
        assert_eq!(here(&mut world, &bob, &chat, &message), attached.files);
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
        let [hers, his] = [&alice, &bob].map(|phone| world.archived(phone, &chat).pop().unwrap());
        assert_eq!((hers.id, hers.timestamp), (his.id, his.timestamp));
    }
    assert_eq!(world.unread(&bob, &chat), 2);
    assert!(coming(&mut world, &bob, &chat).is_empty());
    assert!(world.progress(&alice, &chat).is_empty());
    for phone in [&alice, &bob] {
        assert!(phone.network.take_in_rooms().is_empty());
        assert!(phone.network.take_to_devices().is_empty());
        assert_eq!(phone.disk.archive.files_of_nobody(), 0);
        assert!(world.kept(phone, "files/").is_empty());
    }
}

#[test]
fn a_message_shows_before_its_files_are_there() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let mut files = world.follow_files(&bob, &chat);
    let image = Attached::image(3 * MIB, 20 * KIB);
    let message = send(&mut world, &alice, &chat, &image).unwrap();

    world.pass(WAY);
    let messages = world.archived(&bob, &chat);
    assert_eq!(messages.last().map(|message| &message.id), Some(&message));
    assert_eq!(world.unread(&bob, &chat), 1);
    assert_eq!(files.files(), [(message.clone(), FileState::Coming)].into());
    assert!(here(&mut world, &bob, &chat, &message).is_empty());

    // Bob asks for them, and the small version comes first.
    world.pass(WAY * 2);
    let there = here(&mut world, &bob, &chat, &message);
    assert_eq!(there.keys().collect::<Vec<_>>(), [&FileRole::Small]);
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    assert_eq!(
        world.outgoing(&alice, &chat, &message),
        over(Path::Direct, OutgoingState::Transferring)
    );

    // Not much of it goes before the first bytes are there.
    world.pass(WAY * 4);
    assert_eq!(here(&mut world, &bob, &chat, &message), image.files);
    assert!(files.files().is_empty());
    world.pass(WAY);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
}

#[test]
fn nothing_waits_for_a_large_file() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let large = send(&mut world, &alice, &chat, &Attached::document(15 * MIB)).unwrap();
    world.pass(WAY * 4);
    let picture = Attached::image(400 * KIB, 20 * KIB);
    let second = send(&mut world, &alice, &chat, &picture).unwrap();
    world.send(&alice, &chat, "Look!").unwrap();
    world.pass(WAY);
    let last = world.archived(&bob, &chat).pop().expect("a message");
    assert_eq!(body_of(&last), "Look!");
    // What is on its way comes before the picture, and nothing else.
    world.pass(WAY * 4);
    assert_eq!(here(&mut world, &bob, &chat, &second), picture.files);
    assert!(part(&mut world, &bob, &chat, &large) > 0);
}

#[test]
fn many_files_arrive() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let mut sent = Vec::new();
    for n in 0..40 {
        for phone in [&alice, &bob] {
            let attached = Attached::document(n * 10 * KIB);
            let message = send(&mut world, phone, &chat, &attached).unwrap();
            sent.push((message, attached.files));
        }
    }
    world.pass(WAY * 20);
    for (message, files) in &sent {
        for phone in [&alice, &bob] {
            assert_eq!(here(&mut world, phone, &chat, message), *files);
        }
    }
    for phone in [&alice, &bob] {
        assert!(world.progress(phone, &chat).is_empty());
        assert!(coming(&mut world, phone, &chat).is_empty());
    }
}

// --- What breaks off ------------------------------------------------------------

#[test]
fn a_file_goes_on_where_it_broke_off() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(12 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    let (mut before, mut frames) = (0, 0);
    for _ in 0..3 {
        world.pass(WAY * 4);
        frames += break_off(&mut world, &alice);
        let now = part(&mut world, &bob, &chat, &message);
        assert!(now > before);
        before = now;
        let paused = [(message.clone(), FileState::Paused)].into();
        assert_eq!(coming(&mut world, &bob, &chat), paused);
        connect(&mut world, &alice, &bob);
    }
    world.pass(WAY * 10);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
    frames += break_off(&mut world, &alice);
    // Only what was on its way went once more.
    let (all, on_its_way) = (12 * 64, 128 + 4);
    assert!(frames < all + 3 * on_its_way + 60, "{frames} frames");
}

#[test]
fn a_file_goes_on_when_an_app_was_closed() {
    for who in 0..2 {
        let (mut world, mut alice, mut bob, chat, _shown) = far_apart();
        keep_off_the_server(&mut world, &alice, &bob, &chat);
        let document = Attached::document(12 * MIB);
        let message = send(&mut world, &alice, &chat, &document).unwrap();
        world.pass(WAY * 4);
        world.restart(if who == 0 { &mut alice } else { &mut bob });
        world.pass(MINUTE);
        let before = part(&mut world, &bob, &chat, &message);
        assert!(before > 0);
        let paused = [(message.clone(), FileState::Paused)].into();
        assert_eq!(coming(&mut world, &bob, &chat), paused);
        connect(&mut world, &alice, &bob);
        // Not enough for all of it.
        world.pass(WAY * 4);
        assert!(part(&mut world, &bob, &chat, &message) > before);
        world.pass(WAY * 10);
        assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
    }
}

#[test]
fn a_file_has_one_writer_at_a_time() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    break_off(&mut world, &alice);
    // The next channel breaks as well, while Bob's phone reads what it has.
    let gate = bob.disk.hold_files();
    for _ in 0..2 {
        connect(&mut world, &alice, &bob);
        world.pass(WAY * 2);
        let coming = coming(&mut world, &bob, &chat);
        assert_eq!(coming, [(message.clone(), FileState::Coming)].into());
        break_off(&mut world, &alice);
    }
    connect(&mut world, &alice, &bob);
    gate.open();
    world.pass(SECOND * 2);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn a_part_that_nobody_can_read_is_fetched_again() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    break_off(&mut world, &alice);
    let [file] = records(&mut world, &bob, &chat, &message).try_into().expect("a part");
    bob.disk.archive.damage_file(&file.id);
    connect(&mut world, &alice, &bob);
    world.pass(SECOND * 2);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

// --- What does not come -----------------------------------------------------------

#[test]
fn a_file_that_is_not_what_the_message_says_is_thrown_away() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let mut other = bytes(100 * KIB);
    other[70_000] ^= 1;
    let document = Attached::document(100 * KIB).but_with(other);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    for _ in 0..2 {
        let shown = coming(&mut world, &bob, &chat);
        let Some(FileState::Failed(error)) = shown.get(&message) else {
            panic!("{shown:?}");
        };
        assert_eq!(error.code, usir_types::content::codes::NOT_AS_SENT);
        assert!(records(&mut world, &bob, &chat, &message).is_empty());
        // The message is there all the same, and does not come again.
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
        // It gets no better when the user asks for it.
        download(&mut world, &bob, &chat, &message).unwrap();
    }
}

#[test]
fn a_file_waits_for_space() {
    let (mut world, alice, bob, chat, _shown) = connected();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    bob.disk.archive.fill_up();
    let document = Attached::document(100 * KIB);
    let (first, second) = (
        send(&mut world, &alice, &chat, &document).unwrap(),
        send(&mut world, &alice, &chat, &document).unwrap(),
    );
    let shown = coming(&mut world, &bob, &chat);
    for message in [&first, &second] {
        let Some(FileState::Failed(error)) = shown.get(message) else {
            panic!("{shown:?}");
        };
        assert_eq!(error.code, usir_types::archive::codes::STORAGE_FULL);
    }
    let left = Progress::Waits(WaitsFor::PeerToAsk);
    assert_eq!(world.progress(&alice, &chat), [left.clone(), left]);

    // One comes when the user asks for it, the other over the next channel.
    bob.disk.archive.make_room();
    download(&mut world, &bob, &chat, &first).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &first), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &first), delivered(Path::Direct));
    assert!(here(&mut world, &bob, &chat, &second).is_empty());
    break_off(&mut world, &alice);
    connect(&mut world, &alice, &bob);
    assert_eq!(here(&mut world, &bob, &chat, &second), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &second), delivered(Path::Direct));
}

#[test]
fn a_file_stops_on_its_way_when_there_is_no_more_space() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    bob.disk.archive.fill_up();
    world.pass(WAY * 10);
    let shown = coming(&mut world, &bob, &chat);
    assert!(matches!(shown[&message], FileState::Failed(_)), "{shown:?}");
    // What nobody can keep need not come.
    let sent = break_off(&mut world, &alice);
    assert!(sent < 5 * 64, "{sent} frames");
    bob.disk.archive.make_room();
    connect(&mut world, &alice, &bob);
    world.pass(WAY * 10);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn a_file_that_its_sender_has_no_more_is_gone() {
    // Its archive deletes it, has only a part of it, or cannot read it any
    // more.
    for way in 0..3 {
        let (mut world, alice, bob, chat, _shown) = far_apart();
        keep_off_the_server(&mut world, &alice, &bob, &chat);
        let document = Attached::document(9 * MIB);
        let message = send(&mut world, &alice, &chat, &document).unwrap();
        world.pass(WAY * 4);
        break_off(&mut world, &alice);
        assert!(part(&mut world, &bob, &chat, &message) > 0);
        match way {
            0 => lose(&mut world, &alice, &chat, &message),
            1 => bring(&mut world, &alice, &chat, &message, &document, false),
            _ => {
                let [file] = records(&mut world, &alice, &chat, &message).try_into().expect("a file");
                alice.disk.archive.damage_file(&file.id);
            }
        }
        connect(&mut world, &alice, &bob);
        world.pass(WAY * 5);
        let gone = [(message.clone(), FileState::Gone)].into();
        assert_eq!(coming(&mut world, &bob, &chat), gone);
        assert!(
            records(&mut world, &bob, &chat, &message).is_empty(),
            "nobody needs a part"
        );
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
        assert!(world.kept(&bob, "files/").is_empty());
    }
}

#[test]
fn a_file_that_its_sender_cannot_read_now_comes_later() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let document = Attached::document(100 * KIB);
    let (first, second) = (
        send(&mut world, &alice, &chat, &document).unwrap(),
        send(&mut world, &alice, &chat, &document).unwrap(),
    );
    alice.disk.set_unreadable(true);
    world.pass(WAY * 4);
    alice.disk.set_unreadable(false);
    world.pass(WAY * 4);
    let paused = [&first, &second].map(|message| (message.clone(), FileState::Paused));
    assert_eq!(coming(&mut world, &bob, &chat), paused.into());
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving, Progress::Leaving]);

    // One comes when the user asks for it, the other over the next channel.
    download(&mut world, &bob, &chat, &first).unwrap();
    world.pass(WAY * 4);
    assert_eq!(here(&mut world, &bob, &chat, &first), document.files);
    assert!(here(&mut world, &bob, &chat, &second).is_empty());
    break_off(&mut world, &alice);
    connect(&mut world, &alice, &bob);
    world.pass(WAY * 4);
    assert_eq!(here(&mut world, &bob, &chat, &second), document.files);
    assert!(world.progress(&alice, &chat).is_empty());
}

// --- What the user says -------------------------------------------------------------

#[test]
fn a_large_file_waits_for_the_user() {
    let (mut world, alice, bob, chat, _shown) = connected();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let smaller = send(&mut world, &alice, &chat, &Attached::document(20 * MIB)).unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &smaller), delivered(Path::Direct));
    let document = Attached::document(20 * MIB + 1);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    assert_eq!(world.unread(&bob, &chat), 2);
    assert!(coming(&mut world, &bob, &chat).is_empty());
    assert!(records(&mut world, &bob, &chat, &message).is_empty());
    let left = [Progress::Waits(WaitsFor::PeerToAsk)];
    assert_eq!(world.progress(&alice, &chat), left);
    // Neither does it come over the next channel, on which Alice's phone
    // hears so again.
    break_off(&mut world, &alice);
    assert_ne!(world.progress(&alice, &chat), left);
    connect(&mut world, &alice, &bob);
    assert!(records(&mut world, &bob, &chat, &message).is_empty());
    assert_eq!(world.progress(&alice, &chat), left);

    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
}

#[test]
fn the_small_version_of_a_large_image_does_not_wait_for_the_user() {
    let (mut world, alice, bob, chat, _shown) = connected();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let image = Attached::image(20 * MIB + 1, 5 * KIB);
    let message = send(&mut world, &alice, &chat, &image).unwrap();
    let small = here(&mut world, &bob, &chat, &message);
    assert_eq!(small.into_keys().collect::<Vec<_>>(), [FileRole::Small]);
    let left = Progress::Waits(WaitsFor::PeerToAsk);
    assert_eq!(world.progress(&alice, &chat), [left]);
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), image.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
}

#[test]
fn a_file_that_the_user_stops_goes_on_when_asked_for() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    cancel(&mut world, &bob, &chat, &message).unwrap();
    assert!(coming(&mut world, &bob, &chat).is_empty());
    let before = part(&mut world, &bob, &chat, &message);
    assert!(before > 0);
    // Alice hears of it, and sends nothing more.
    world.pass(WAY);
    let [link] = world.channels(&alice).try_into().ok().expect("one channel");
    let sent = link.stats(0).sent;
    world.pass(WAY * 3);
    assert_eq!((link.stats(0).sent, link.in_flight()), (sent, 0));
    let left = [Progress::Waits(WaitsFor::PeerToAsk)];
    assert_eq!(world.progress(&alice, &chat), left);
    break_off(&mut world, &alice);
    connect(&mut world, &alice, &bob);
    world.pass(SECOND);
    assert_eq!(part(&mut world, &bob, &chat, &message), before);
    assert_eq!(world.progress(&alice, &chat), left);

    download(&mut world, &bob, &chat, &message).unwrap();
    world.pass(WAY * 2);
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    world.pass(WAY * 10);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
    let frames = break_off(&mut world, &alice);
    let left = 9 * 64 - before / (16 * KIB as u64);
    assert!(frames < left + 60, "{frames} frames for {left} pieces");
}

#[test]
fn only_so_many_messages_wait_for_the_user() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let first = Attached::document(20 * MIB + 1);
    let mut messages = vec![send(&mut world, &alice, &chat, &first).unwrap()];
    for _ in 0..31 {
        world.pass(SECOND);
        messages.push(send(&mut world, &alice, &chat, &Attached::claims(21 * MIB)).unwrap());
    }
    assert_eq!(world.progress(&alice, &chat).len(), 32);
    world.pass(SECOND);
    messages.push(send(&mut world, &alice, &chat, &Attached::claims(21 * MIB)).unwrap());
    // Bob has the first one, as far as Alice can tell.
    assert_eq!(world.outgoing(&alice, &chat, &messages[0]), delivered(Path::Direct));
    let waiting = over(Path::Direct, OutgoingState::Transferring);
    for message in &messages[1..] {
        assert_eq!(world.outgoing(&alice, &chat, message), waiting);
    }
    // Its file comes all the same, once he asks for it.
    download(&mut world, &bob, &chat, &messages[0]).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &messages[0]), first.files);

    // One that he stops waits for him as well.
    alice.disk.set_unreadable(true);
    let stopped = send(&mut world, &alice, &chat, &Attached::document(1)).unwrap();
    alice.disk.set_unreadable(false);
    let paused = [(stopped.clone(), FileState::Paused)].into();
    assert_eq!(coming(&mut world, &bob, &chat), paused);
    assert_eq!(world.outgoing(&alice, &chat, &messages[1]), waiting);
    cancel(&mut world, &bob, &chat, &stopped).unwrap();
    assert_eq!(world.outgoing(&alice, &chat, &messages[1]), delivered(Path::Direct));
    assert_eq!(world.outgoing(&alice, &chat, &messages[2]), waiting);
}

/// Whether a file of 20 MiB, which comes with a message of Alice's, comes to
/// Bob without him asking for it. In the end it does not: Alice has another
/// one.
fn is_asked_for(world: &mut World, alice: &Phone, bob: &Phone, chat: &ConversationId) -> bool {
    let message = send(world, alice, chat, &Attached::claims(20 * MIB)).unwrap();
    coming(world, bob, chat).get(&message) == Some(&FileState::Gone)
}

#[test]
fn nobody_fills_up_the_phone_of_somebody_who_is_away() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    for _ in 0..10 {
        assert!(is_asked_for(&mut world, &alice, &bob, &chat));
    }
    assert!(!is_asked_for(&mut world, &alice, &bob, &chat));
    // The small versions of images do not count.
    let image = send(&mut world, &alice, &chat, &Attached::image(20 * MIB, 10 * KIB)).unwrap();
    let there = here(&mut world, &bob, &chat, &image);
    assert_eq!(there.keys().collect::<Vec<_>>(), [&FileRole::Small]);
    let reopen = |world: &mut World, bob: &mut Phone| {
        world.restart(bob);
        world.pass(MINUTE);
        connect(world, &alice, bob);
    };
    reopen(&mut world, &mut bob);
    assert!(!is_asked_for(&mut world, &alice, &bob, &chat));

    // Bob looks at the chat, and sees what comes as long as he does.
    drop(world.show(&bob, &chat));
    reopen(&mut world, &mut bob);
    assert!(is_asked_for(&mut world, &alice, &bob, &chat));
    let looks = world.show(&bob, &chat);
    for _ in 0..25 {
        assert!(is_asked_for(&mut world, &alice, &bob, &chat));
    }
    drop(looks);
    world.run();
    for _ in 0..10 {
        assert!(is_asked_for(&mut world, &alice, &bob, &chat));
    }
    assert!(!is_asked_for(&mut world, &alice, &bob, &chat));
    // He sees of each of them that it did not come.
    assert_eq!(coming(&mut world, &bob, &chat).len(), 1 + 25 + 10);
}

#[test]
fn what_the_user_wants_outlives_the_app() {
    let (mut world, alice, mut bob, chat, _shown) = far_apart();
    let (small, middle, large) = (
        Attached::document(10 * KIB),
        Attached::document(9 * MIB),
        Attached::document(21 * MIB),
    );
    let cleared = send(&mut world, &alice, &chat, &small).unwrap();
    world.pass(WAY * 4);
    assert_eq!(world.outgoing(&alice, &chat, &cleared), delivered(Path::Direct));
    clear(&mut world, &bob, &chat);
    let (stopped, wanted) = (
        send(&mut world, &alice, &chat, &middle).unwrap(),
        send(&mut world, &alice, &chat, &large).unwrap(),
    );
    world.pass(WAY * 4);
    cancel(&mut world, &bob, &chat, &stopped).unwrap();
    for message in [&cleared, &wanted] {
        download(&mut world, &bob, &chat, message).unwrap();
    }
    world.restart(&mut bob);
    let paused = [&cleared, &wanted].map(|message| (message.clone(), FileState::Paused));
    assert_eq!(coming(&mut world, &bob, &chat), paused.into());
    world.pass(MINUTE);
    connect(&mut world, &alice, &bob);
    world.pass(WAY * 30);
    assert_eq!(here(&mut world, &bob, &chat, &cleared), small.files);
    assert_eq!(here(&mut world, &bob, &chat, &wanted), large.files);
    assert!(part(&mut world, &bob, &chat, &stopped) < 9 * MIB as u64);
}

#[test]
fn the_phones_meet_for_a_file_that_the_user_asks_for() {
    let (mut world, mut alice, bob, chat, shown) = connected();
    let document = Attached::document(100 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    clear(&mut world, &bob, &chat);
    drop(shown);
    world.close(&mut alice);
    world.pass(MINUTE);
    channels::clear(&[&bob]);
    download(&mut world, &bob, &chat, &message).unwrap();
    world.pass(MINUTE * 5);
    let sent = signals(&bob);
    assert!(sent.contains(&"offer".to_owned()), "{sent:?}");
    assert_eq!(sent.iter().filter(|kind| *kind == "watch").count(), 1);

    // Bob's phone hears of it as soon as Alice opens her app.
    world.open(&mut alice);
    world.sync_all(&[&alice, &bob]);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn nobody_looks_for_the_other_phone_without_space_for_its_file() {
    let (mut world, mut alice, bob, chat, shown) = connected();
    bob.disk.archive.fill_up();
    send(&mut world, &alice, &chat, &Attached::document(100 * KIB)).unwrap();
    drop(shown);
    world.close(&mut alice);
    world.pass(MINUTE);
    channels::clear(&[&bob]);
    world.pass(MINUTE * 60);
    assert_eq!(signals(&bob), Vec::<String>::new());
}

#[test]
fn only_files_can_be_asked_for() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let own = send(&mut world, &alice, &chat, &Attached::document(1)).unwrap();
    let text = world.send(&bob, &chat, "Hello").unwrap();
    let nothing = MessageId::generate(world.clock.now(), &SeededRng::new(1));
    for message in [&text, &nothing] {
        let error = download(&mut world, &alice, &chat, message).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound);
        // There is nothing to stop either.
        cancel(&mut world, &alice, &chat, message).unwrap();
    }
    download(&mut world, &alice, &chat, &own).unwrap();
    assert!(coming(&mut world, &alice, &chat).is_empty(), "it is here");
    // The other phone gives nobody back what they sent.
    clear(&mut world, &alice, &chat);
    download(&mut world, &alice, &chat, &own).unwrap();
    let gone = [(own.clone(), FileState::Gone)].into();
    assert_eq!(coming(&mut world, &alice, &chat), gone);
    let no_chat = ConversationId::new("!nothing");
    for error in [
        download(&mut world, &alice, &no_chat, &own),
        cancel(&mut world, &alice, &no_chat, &own),
    ] {
        assert_eq!(error.unwrap_err().kind, ErrorKind::NotFound);
    }
}

#[test]
fn a_file_that_the_user_cleared_comes_again() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let document = Attached::document(100 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    clear(&mut world, &bob, &chat);
    assert!(records(&mut world, &bob, &chat, &message).is_empty());
    download(&mut world, &bob, &chat, &message).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    download(&mut world, &bob, &chat, &message).unwrap();
    assert!(coming(&mut world, &bob, &chat).is_empty(), "it is here");

    for phone in [&alice, &bob] {
        clear(&mut world, phone, &chat);
    }
    download(&mut world, &bob, &chat, &message).unwrap();
    let gone = [(message.clone(), FileState::Gone)].into();
    assert_eq!(coming(&mut world, &bob, &chat), gone);
}

#[test]
fn a_file_that_is_to_come_stays_when_the_user_clears_the_others() {
    let (mut world, alice, mut bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    let before = part(&mut world, &bob, &chat, &message);
    assert!(before > 0);
    // While it comes, while it waits for the other phone, and when the app was
    // closed.
    clear(&mut world, &bob, &chat);
    break_off(&mut world, &alice);
    clear(&mut world, &bob, &chat);
    world.restart(&mut bob);
    clear(&mut world, &bob, &chat);
    assert!(part(&mut world, &bob, &chat, &message) >= before);
    connect(&mut world, &alice, &bob);
    world.pass(WAY * 10);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    let frames = break_off(&mut world, &alice);
    let left = 9 * 64 - before / (16 * KIB as u64);
    assert!(frames < left + 60, "{frames} frames for {left} pieces");
    // Now it is one of the others.
    assert_eq!(noted(&mut world, &bob), [0, 0]);
    clear(&mut world, &bob, &chat);
    assert!(records(&mut world, &bob, &chat, &message).is_empty());
}

#[test]
fn the_user_clears_what_is_here_of_a_file_that_they_stopped() {
    let (mut world, alice, mut bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    for is_restarted in [false, true] {
        cancel(&mut world, &bob, &chat, &message).unwrap();
        let before = part(&mut world, &bob, &chat, &message);
        assert!(before > 0);
        // They want it after all.
        break_off(&mut world, &alice);
        download(&mut world, &bob, &chat, &message).unwrap();
        clear(&mut world, &bob, &chat);
        assert_eq!(part(&mut world, &bob, &chat, &message), before);
        cancel(&mut world, &bob, &chat, &message).unwrap();
        if is_restarted {
            world.restart(&mut bob);
        }
        clear(&mut world, &bob, &chat);
        assert!(records(&mut world, &bob, &chat, &message).is_empty());
        connect(&mut world, &alice, &bob);
        download(&mut world, &bob, &chat, &message).unwrap();
        world.pass(WAY * 4);
    }
    world.pass(WAY * 10);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn files_stay_until_the_other_phone_has_them() {
    let (mut world, alice, mut bob, chat) = apps_open();
    world.close(&mut bob);
    let (document, large) = (Attached::document(100 * KIB), Attached::document(20 * MIB + 1));
    let (first, second) = (
        send(&mut world, &alice, &chat, &document).unwrap(),
        send(&mut world, &alice, &chat, &large).unwrap(),
    );
    clear(&mut world, &alice, &chat);
    world.open(&mut bob);
    connect(&mut world, &alice, &bob);
    assert_eq!(here(&mut world, &bob, &chat, &first), document.files);
    clear(&mut world, &alice, &chat);
    assert!(records(&mut world, &alice, &chat, &first).is_empty(), "Bob has it");
    // Bob did not ask for the other one yet.
    download(&mut world, &bob, &chat, &second).unwrap();
    assert_eq!(here(&mut world, &bob, &chat, &second), large.files);
}

#[test]
fn a_message_has_the_files_that_it_says() {
    let (mut world, alice, bob, chat, _shown) = connected();
    let (document, image) = (Attached::document(1), Attached::image(1, 1));
    let but_with = |attached: &Attached, files: &BTreeMap<_, _>| Attached {
        files: files.clone(),
        ..attached.clone()
    };
    let small = [(FileRole::Small, vec![1])].into();
    for wrong in [
        but_with(&document, &BTreeMap::new()),
        but_with(&document, &image.files),
        but_with(&image, &document.files),
        but_with(&image, &small),
    ] {
        let error = send(&mut world, &alice, &chat, &wrong).unwrap_err();
        assert_eq!(error.kind, ErrorKind::InvalidInput);
    }
    let (engine, id) = (alice.engine(), chat.clone());
    let sent = world.call(async move { engine.send(&id, document.content, None).await });
    assert_eq!(sent.unwrap_err().kind, ErrorKind::InvalidInput);
    for phone in [&alice, &bob] {
        assert!(world.archived(phone, &chat).is_empty());
    }
}

// --- Messages and chats that go ------------------------------------------------------

#[test]
fn a_message_taken_back_takes_its_files_along() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let message = send(&mut world, &alice, &chat, &Attached::document(9 * MIB)).unwrap();
    world.pass(WAY * 4);
    assert!(part(&mut world, &bob, &chat, &message) > 0);
    world.recall(&alice, &chat, &message).unwrap();
    // The recall comes after what is on its way, and nothing comes after it.
    world.pass(WAY * 3);
    let [link] = world.channels(&alice).try_into().ok().expect("one channel");
    assert_eq!(link.in_flight(), 0);
    assert!(coming(&mut world, &bob, &chat).is_empty());
    for phone in [&alice, &bob] {
        assert!(records(&mut world, phone, &chat, &message).is_empty());
        assert_eq!(phone.disk.archive.files_of_nobody(), 0);
    }
    let error = download(&mut world, &bob, &chat, &message).unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotFound);

    // Nor does Bob see that one is gone, which nobody misses now.
    let message = send(&mut world, &alice, &chat, &Attached::document(20 * MIB + 1)).unwrap();
    lose(&mut world, &alice, &chat, &message);
    world.pass(WAY * 2);
    download(&mut world, &bob, &chat, &message).unwrap();
    world.pass(WAY * 2);
    let gone = [(message.clone(), FileState::Gone)].into();
    assert_eq!(coming(&mut world, &bob, &chat), gone);
    world.recall(&alice, &chat, &message).unwrap();
    world.pass(WAY * 2);
    assert!(coming(&mut world, &bob, &chat).is_empty());
}

#[test]
fn nothing_comes_from_somebody_who_is_blocked() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    world.block(&bob, &alice.user).unwrap();
    let before = part(&mut world, &bob, &chat, &message);
    for _ in 0..60 {
        world.pass(SECOND);
        world.sync_all(&[&alice, &bob]);
    }
    assert_eq!(part(&mut world, &bob, &chat, &message), before);
    assert_eq!(download(&mut world, &bob, &chat, &message), Ok(()));
    let paused = [(message.clone(), FileState::Paused)].into();
    assert_eq!(coming(&mut world, &bob, &chat), paused);

    world.unblock(&bob, &alice.user).unwrap();
    connect(&mut world, &alice, &bob);
    world.pass(SECOND * 2);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn an_image_that_comes_later_brings_its_small_version() {
    // Bob blocks Alice for a moment, or his app opens anew.
    for restarts in [false, true] {
        let (mut world, alice, mut bob, chat, _shown) = far_apart();
        keep_off_the_server(&mut world, &alice, &bob, &chat);
        let image = Attached::image(300 * KIB, 5 * KIB);
        let message = send(&mut world, &alice, &chat, &image).unwrap();
        world.pass(WAY);
        if restarts {
            world.restart(&mut bob);
        } else {
            world.block(&bob, &alice.user).unwrap();
            world.unblock(&bob, &alice.user).unwrap();
        }
        assert_eq!(world.archived(&bob, &chat).len(), 1);
        assert!(here(&mut world, &bob, &chat, &message).is_empty());
        connect(&mut world, &alice, &bob);
        world.pass(WAY * 5);
        assert_eq!(here(&mut world, &bob, &chat, &message), image.files);
    }
}

#[test]
fn a_chat_that_ends_leaves_nothing_to_come() {
    for who in 0..2 {
        let (mut world, alice, bob, chat, _shown) = far_apart();
        let message = send(&mut world, &alice, &chat, &Attached::document(9 * MIB)).unwrap();
        world.pass(WAY * 4);
        let mut files = world.follow_files(&bob, &chat);
        assert_eq!(files.files().len(), 1);
        if who == 0 {
            // Alice deletes the chat. Bob keeps what he has.
            world.delete(&alice, &chat).unwrap();
            world.sync_all(&[&alice, &bob]);
            assert!(files.files().is_empty());
            assert!(part(&mut world, &bob, &chat, &message) > 0);
            download(&mut world, &bob, &chat, &message).unwrap();
            assert_eq!(files.files(), [(message.clone(), FileState::Gone)].into());
        } else {
            world.delete(&bob, &chat).unwrap();
            world.sync_all(&[&alice, &bob]);
            assert!(files.is_over());
            // Nobody waits for Alice's file any more.
            clear(&mut world, &alice, &chat);
            assert!(records(&mut world, &alice, &chat, &message).is_empty());
        }
        assert!(world.kept(&bob, "files/").is_empty());
        for phone in [&alice, &bob] {
            assert_eq!(phone.disk.archive.files_of_nobody(), 0);
        }
    }
}

// --- Through relays ---------------------------------------------------------------------

/// What the user hears about a file that is too large for every way.
pub fn too_large(limit: usize) -> UsirError {
    let error = UsirError::new(
        ErrorKind::Conflict,
        codes::FILE_TOO_LARGE,
        "the file is too large for every way that there is now",
    );
    error.with_params(ErrorParams {
        max_bytes: Some(limit as i64),
        ..ErrorParams::default()
    })
}

/// Which paths work between the two from now on.
pub fn set_route(world: &World, alice: &Phone, bob: &Phone, route: FakeRoute) {
    world.p2p.set_route(&alice.target(), &bob.target(), route);
}

#[test]
fn relays_take_files_up_to_the_smaller_limit() {
    // The server of one of the two may have no relay.
    for limits in [[Some(3), Some(5)], [Some(5), Some(3)], [None, Some(3)], [Some(3), None]] {
        let (mut world, alice, bob, chat) = apps_open();
        keep_off_the_server(&mut world, &alice, &bob, &chat);
        set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
        for (phone, limit) in [&alice, &bob].into_iter().zip(limits) {
            world.set_relay(phone, limit.is_some());
            world.set_relay_limit(phone, limit.unwrap_or(1) * MIB as u64);
        }
        let _shown = world.show(&alice, &chat);
        connect(&mut world, &alice, &bob);
        for phone in [&alice, &bob] {
            let large = Attached::document(3 * MIB + 1);
            assert_eq!(send(&mut world, phone, &chat, &large), Err(too_large(3 * MIB)));
            assert!(world.archived(phone, &chat).is_empty());
        }
        let document = Attached::document(3 * MIB);
        let message = send(&mut world, &alice, &chat, &document).unwrap();
        assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Relayed));
    }
}

#[test]
fn a_relay_may_be_there_for_messages_alone() {
    for whose in [0, 1] {
        let (mut world, alice, bob, chat) = apps_open();
        keep_off_the_server(&mut world, &alice, &bob, &chat);
        set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
        world.set_relay_limit([&alice, &bob][whose], 0);
        let _shown = world.show(&alice, &chat);
        connect(&mut world, &alice, &bob);
        for phone in [&alice, &bob] {
            assert_eq!(
                send(&mut world, phone, &chat, &Attached::document(1)),
                Err(too_large(0))
            );
        }
        let message = world.send(&alice, &chat, "Hello").unwrap();
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Relayed));
    }
}

#[test]
fn a_file_too_large_for_the_relays_waits_for_a_direct_channel() {
    let (mut world, alice, bob, chat) = apps_open();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
    for phone in [&alice, &bob] {
        world.set_relay_limit(phone, 3 * MIB as u64);
    }
    // Nobody knows yet that there are only relays.
    let document = Attached::document(3 * MIB + 1);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.send(&alice, &chat, "Hello").unwrap();
    connect(&mut world, &alice, &bob);
    assert_eq!(world.progress(&alice, &chat), [Progress::Failed(too_large(3 * MIB))]);
    let messages = world.archived(&bob, &chat);
    assert_eq!(messages.iter().map(body_of).collect::<Vec<_>>(), ["Hello"]);

    set_route(&world, &alice, &bob, FakeRoute::Open);
    break_off(&mut world, &alice);
    assert_eq!(world.outgoing(&alice, &chat, &message), waiting());
    connect(&mut world, &alice, &bob);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
}

#[test]
fn a_file_that_the_relays_do_not_take_goes_once_nobody_hides_the_address() {
    for hides_alice in [true, false] {
        let (mut world, alice, bob, chat) = apps_open();
        keep_off_the_server(&mut world, &alice, &bob, &chat);
        for phone in [&alice, &bob] {
            world.set_relay_limit(phone, 3 * MIB as u64);
        }
        let hides = if hides_alice { &alice } else { &bob };
        let document = Attached::document(3 * MIB + 1);
        let message = send(&mut world, &alice, &chat, &document).unwrap();
        world.set_hide_ip(hides, &chat, Some(true)).unwrap();
        connect(&mut world, &alice, &bob);
        assert_eq!(world.progress(&alice, &chat), [Progress::Failed(too_large(3 * MIB))]);
        assert_eq!(
            send(&mut world, &alice, &chat, &document),
            Err(too_large(3 * MIB)),
            "the user hears it before another one waits"
        );

        // Both apps stay open meanwhile.
        world.set_hide_ip(hides, &chat, None).unwrap();
        world.sync_all(&[&alice, &bob]);
        connect(&mut world, &alice, &bob);
        assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
        let next = send(&mut world, &alice, &chat, &document).unwrap();
        assert_eq!(world.outgoing(&alice, &chat, &next), delivered(Path::Direct));
    }
}

#[test]
fn a_file_that_the_relays_do_not_take_goes_on_over_a_direct_channel() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
    world.set_relay_limit(&alice, 3 * MIB as u64);
    break_off(&mut world, &alice);
    connect(&mut world, &alice, &bob);
    let before = part(&mut world, &bob, &chat, &message);
    world.pass(SECOND * 2);
    assert_eq!(part(&mut world, &bob, &chat, &message), before);
    let paused = [(message.clone(), FileState::Paused)].into();
    assert_eq!(coming(&mut world, &bob, &chat), paused);

    set_route(&world, &alice, &bob, FakeRoute::Open);
    break_off(&mut world, &alice);
    connect(&mut world, &alice, &bob);
    world.pass(SECOND * 2);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
}

#[test]
fn whoever_hides_the_address_hears_of_the_limit_before_there_is_a_channel() {
    let (mut world, alice, bob, chat) = apps_open();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    world.set_hide_ip(&alice, &chat, Some(true)).unwrap();
    world.set_relay_limit(&alice, 5 * MIB as u64);
    world.set_relay_limit(&bob, 3 * MIB as u64);
    let large = Attached::document(5 * MIB + 1);
    assert_eq!(send(&mut world, &alice, &chat, &large), Err(too_large(5 * MIB)));
    // What the other server allows is known from the last channel.
    let shown = world.show(&alice, &chat);
    connect(&mut world, &alice, &bob);
    drop(shown);
    break_off(&mut world, &alice);
    let document = Attached::document(3 * MIB + 1);
    assert_eq!(send(&mut world, &alice, &chat, &document), Err(too_large(3 * MIB)));
    assert!(send(&mut world, &alice, &chat, &Attached::document(3 * MIB)).is_ok());
}

// --- New phones and other ways -------------------------------------------------------------

#[test]
fn a_file_that_came_with_a_backup_stays_until_the_other_phone_has_it() {
    let (mut world, mut alice, mut bob, chat) = apps_open();
    world.close(&mut bob);
    let document = Attached::document(100 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    // A backup has the file, and no notes on it.
    world.close(&mut alice);
    let [file] = records(&mut world, &alice, &chat, &message).try_into().expect("a file");
    let forget = |module: &String| Mutation::SetFileNote {
        id: file.id.clone(),
        module: module.clone(),
        value: None,
    };
    let (disk, forgotten) = (alice.disk.clone(), file.notes.keys().map(forget).collect::<Vec<_>>());
    assert_eq!(forgotten.len(), 1);
    world.call(async move { disk.commit(forgotten).await.unwrap() });
    world.open(&mut alice);
    clear(&mut world, &alice, &chat);
    world.open(&mut bob);
    connect(&mut world, &alice, &bob);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    clear(&mut world, &alice, &chat);
    assert!(records(&mut world, &alice, &chat, &message).is_empty(), "Bob has it");
}

#[test]
fn a_new_phone_gets_the_files_that_its_backup_lacks() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    assert!(part(&mut world, &bob, &chat, &message) > 0);
    let backup = bob.disk.copy();
    let bob = world.replace_phone(bob, backup, &[&alice]);
    world.show_app(&bob, true);
    world.pass(MINUTE);
    connect(&mut world, &alice, &bob);
    world.pass(SECOND * 2);
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
}

#[test]
fn a_new_phone_without_the_files_says_that_they_are_gone() {
    let (mut world, mut alice, mut bob, chat) = apps_open();
    world.close(&mut bob);
    let message = send(&mut world, &alice, &chat, &Attached::document(1)).unwrap();
    let backup = alice.disk.copy();
    alice = world.replace_phone(alice, backup, &[]);
    world.show_app(&alice, true);
    world.open(&mut bob);
    let _shown = world.show(&alice, &chat);
    connect(&mut world, &alice, &bob);
    let gone = [(message.clone(), FileState::Gone)].into();
    assert_eq!(coming(&mut world, &bob, &chat), gone);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
}

#[test]
fn a_file_that_was_gone_comes_from_the_next_phone_that_has_it() {
    let (mut world, mut alice, mut bob, chat) = apps_open();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    world.close(&mut bob);
    let document = Attached::document(100 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    let backup = alice.disk.copy();
    lose(&mut world, &alice, &chat, &message);
    world.open(&mut bob);
    connect(&mut world, &alice, &bob);
    let gone = [(message.clone(), FileState::Gone)].into();
    assert_eq!(coming(&mut world, &bob, &chat), gone);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));

    // The backup is from before that, and has the file.
    for _ in 0..2 {
        alice = world.replace_phone(alice, backup.copy(), &[&bob]);
        bring(&mut world, &alice, &chat, &message, &document, true);
        world.show_app(&alice, true);
        let _shown = world.show(&alice, &chat);
        world.pass(MINUTE);
        connect(&mut world, &alice, &bob);
        assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
        assert!(coming(&mut world, &bob, &chat).is_empty());
        assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
        // To ask for what is here is no reason to have it again, and none
        // not to.
        download(&mut world, &bob, &chat, &message).unwrap();
        clear(&mut world, &bob, &chat);
    }
}

#[test]
fn a_file_that_is_here_when_the_app_opens_counts() {
    let (mut world, alice, mut bob, chat, _shown) = far_apart();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    world.close(&mut bob);
    bring(&mut world, &bob, &chat, &message, &document, true);
    world.open(&mut bob);
    assert!(coming(&mut world, &bob, &chat).is_empty());
    assert!(world.kept(&bob, "files/").is_empty());
    world.pass(MINUTE);
    connect(&mut world, &alice, &bob);
    world.pass(WAY * 2);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
}

#[test]
fn what_nobody_vouches_for_says_nothing_about_files() {
    let (mut world, alice, mut bob, chat) = apps_open();
    world.close(&mut bob);
    let document = Attached::document(100 * KIB);
    let messages = [0; 2].map(|_| send(&mut world, &alice, &chat, &document).unwrap());
    // Bob has them from an old backup, and anybody could have written that:
    // one says that it has another file, one that Alice took it back.
    let mut copies = world.archived(&alice, &chat);
    copies[0].content["info"] = info(b"another file");
    copies[1].recall(RecalledBy::Sender);
    for copy in &mut copies {
        assert!(copy.mark_from_old_backup());
    }
    let (disk, rows) = (bob.disk.clone(), copies.into_iter().map(ArchiveRow::Message).collect());
    world.call(async move { disk.import(rows).await.unwrap() });
    world.open(&mut bob);
    download(&mut world, &bob, &chat, &messages[0]).unwrap();
    connect(&mut world, &alice, &bob);
    assert_eq!(here(&mut world, &bob, &chat, &messages[0]), document.files);
    assert!(records(&mut world, &bob, &chat, &messages[1]).is_empty());
    for message in &messages {
        assert_eq!(world.outgoing(&alice, &chat, message), delivered(Path::Direct));
    }
    // It is not news to Bob, but his phone minds how much came by itself.
    world.restart(&mut bob);
    let _shown = world.show(&alice, &chat);
    world.pass(MINUTE);
    connect(&mut world, &alice, &bob);
    let come = [0; 10].map(|_| is_asked_for(&mut world, &alice, &bob, &chat));
    assert_eq!(come.into_iter().filter(|comes| *comes).count(), 9);
}

#[test]
fn a_message_from_the_server_does_not_wait_for_a_channel() {
    let (mut world, alice, bob, chat) = talking();
    let mut content = Value::Object(Attached::document(1).content);
    content["org.usir.dm"] = trust::message("", 1)["org.usir.dm"].clone();
    world.write(&bob.client(), &chat, &alice.user, MSG, content);
    channels::clear(&[&alice]);
    world.sync(&alice);
    assert_eq!(world.archived(&alice, &chat).len(), 1);
    assert!(coming(&mut world, &alice, &chat).is_empty());
    let sent = alice.network.take_to_devices().into_iter().map(|(kind, _)| kind);
    assert_eq!(sent.collect::<Vec<_>>(), [RECEIPT]);
}

#[test]
fn a_file_that_comes_another_way_is_not_fetched_twice() {
    let (mut world, alice, bob, chat, _shown) = far_apart();
    let document = Attached::document(9 * MIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    world.pass(WAY * 4);
    // The whole file takes the place of the part.
    bring(&mut world, &bob, &chat, &message, &document, true);
    world.pass(WAY * 5);
    assert!(coming(&mut world, &bob, &chat).is_empty());
    assert_eq!(here(&mut world, &bob, &chat, &message), document.files);
    assert_eq!(world.outgoing(&alice, &chat, &message), delivered(Path::Direct));
    let [link] = world.channels(&alice).try_into().ok().expect("one channel");
    assert_eq!(link.in_flight(), 0);
    assert!(link.stats(0).sent + link.stats(1).sent < 6 * 64, "Alice stopped");
}

// --- Phones that do as they like --------------------------------------------------------------

fn get(message: &MessageId, part: FilePart, offset: u64) -> Vec<u8> {
    frame::encode(Body::FileGet(FileGet {
        message_id: message.to_string(),
        part: part.into(),
        offset,
    }))
}

/// The next frame about files that comes to `end` on the channel for
/// messages.
pub fn about_files(world: &mut World, end: &RawEnd) -> Body {
    loop {
        match end.recv(world) {
            Body::Hello(_) | Body::Ack(_) | Body::Msg(_) => {}
            body => return body,
        }
    }
}

/// All that `end` has heard about files. The other phone has said it by the
/// time that it answers what `end` asks now.
fn heard(world: &mut World, end: &RawEnd) -> Vec<Body> {
    let nothing = MessageId::new("nothing");
    end.send(world, get(&nothing, FilePart::Whole, 0));
    let mut heard = Vec::new();
    loop {
        match about_files(world, end) {
            Body::FileStop(stop) if stop.message_id == nothing.to_string() => return heard,
            body => heard.push(body),
        }
    }
}

/// The next piece of a file that comes to `end`.
fn piece(world: &mut World, end: &RawEnd) -> FileChunk {
    let files = end.transport.files().expect("a channel for files");
    let frame = world.call(async move { files.recv().await.unwrap() });
    match frame::decode(&frame.expect("the channel is up")) {
        Ok(Body::FileChunk(chunk)) => chunk,
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_other_phone_gets_only_files_of_messages_to_it() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    let carol = world.phone("carol");
    let other_chat = world.chat(&alice, &carol);
    let document = Attached::document(100 * KIB);
    let message = send(&mut world, &alice, &chat, &document).unwrap();
    let from_bob = send(&mut world, &bob, &chat, &document).unwrap();
    let text = world.send(&alice, &chat, "Hello").unwrap();
    let recalled = send(&mut world, &alice, &chat, &document).unwrap();
    world.recall(&alice, &chat, &recalled).unwrap();
    let to_carol = send(&mut world, &alice, &other_chat, &document).unwrap();
    let nothing = MessageId::generate(world.clock.now(), &SeededRng::new(1));

    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    for (message, part) in [
        (&from_bob, FilePart::Whole),
        (&text, FilePart::Whole),
        (&recalled, FilePart::Whole),
        (&to_carol, FilePart::Whole),
        (&nothing, FilePart::Whole),
        (&message, FilePart::Small),
        (&message, FilePart::Unspecified),
    ] {
        end.send(&mut world, get(message, part, 0));
        let stop = FileStop {
            message_id: message.to_string(),
            part: part.into(),
            gone: true,
        };
        assert_eq!(
            about_files(&mut world, &end),
            Body::FileStop(stop),
            "nothing more is said"
        );
    }

    // The one that is for Bob comes from the byte on that he asks for.
    end.send(&mut world, get(&message, FilePart::Whole, 70_001));
    let chunk = piece(&mut world, &end);
    let bytes = &document.files[&FileRole::Document];
    assert_eq!(chunk.message_id, message.to_string());
    assert_eq!((chunk.part(), chunk.offset), (FilePart::Whole, 70_001));
    assert_eq!(chunk.data, bytes[70_001..70_001 + 16 * KIB]);
    assert_eq!(piece(&mut world, &end).data, bytes[70_001 + 16 * KIB..]);
    // There is nothing behind its end, and no harm in asking.
    for offset in [bytes.len() as u64, u64::MAX] {
        end.send(&mut world, get(&message, FilePart::Whole, offset));
    }
    end.send(&mut world, get(&message, FilePart::Whole, bytes.len() as u64 - 1));
    assert_eq!(piece(&mut world, &end).data, bytes[bytes.len() - 1..]);
}

/// A document of `phone` for the chat, in the frame that brings it.
fn brings(world: &World, seq: u64, attached: &Attached) -> (MessageId, Vec<u8>) {
    let message = MessageId::generate(world.clock.now(), &SeededRng::new(seq));
    let frame = frame_of(world, &message, seq, attached);
    (message, frame)
}

/// The frame that brings `message`, which has these files.
pub fn frame_of(world: &World, message: &MessageId, seq: u64, attached: &Attached) -> Vec<u8> {
    let clock = world.clock.now().as_millis() as u64;
    let msg = Msg {
        message_id: message.to_string(),
        seq,
        epoch: clock,
        clock,
        kind: MsgKind::File.into(),
        body: serde_json::to_vec(&attached.content).unwrap(),
        reply_to: String::new(),
    };
    frame::encode(Body::Msg(msg))
}

#[test]
fn only_so_many_files_go_at_once() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    // One piece more than Bob's phone lets wait.
    let large = send(&mut world, &alice, &chat, &Attached::document(129 * 16 * KIB)).unwrap();
    let small = [0; 16].map(|_| send(&mut world, &alice, &chat, &Attached::document(1)).unwrap());
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    for message in [&large].into_iter().chain(&small) {
        end.send(&mut world, get(message, FilePart::Whole, 0));
    }
    let next = |world: &mut World| piece(world, &end).message_id;
    for _ in 0..128 {
        assert_eq!(next(&mut world), large.to_string());
    }
    // It says that it took more than there were, which does no harm.
    let taken = Body::FilesTaken(FilesTaken { frames: u64::MAX });
    end.send(&mut world, frame::encode(taken));
    for message in small[..15].iter().chain([&large]) {
        assert_eq!(next(&mut world), message.to_string());
    }
    // One was too many. It comes when it is asked for again.
    end.send(&mut world, get(&small[15], FilePart::Whole, 0));
    assert_eq!(next(&mut world), small[15].to_string());
}

#[test]
fn a_phone_asks_only_for_so_much_at_once() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    let mut seq = 0;
    let mut bring = |world: &mut World, size: usize| {
        seq += 1;
        let (message, brought) = brings(world, seq, &Attached::claims(size));
        end.send(world, brought);
        message.to_string()
    };
    let asked = |world: &mut World| {
        let heard = heard(world, &end).into_iter();
        let asked = heard.map(|body| match body {
            Body::FileGet(get) => get.message_id,
            body => panic!("{body:?}"),
        });
        asked.collect::<Vec<_>>()
    };
    // Large files come one after the other, and leave room for small ones.
    let large = [0; 3].map(|_| bring(&mut world, 8 * MIB));
    assert_eq!(asked(&mut world), large[..1]);
    let small = [0; 16].map(|_| bring(&mut world, KIB));
    assert_eq!(asked(&mut world), small[..15]);
    // The next one has its turn when one is over.
    let chunk = FileChunk {
        message_id: small[0].clone(),
        part: FilePart::Whole.into(),
        offset: 0,
        data: vec![0; KIB],
    };
    let files = end.transport.files().expect("a channel for files");
    world.call(async move { files.send(frame::encode(Body::FileChunk(chunk))).await.unwrap() });
    assert_eq!(asked(&mut world), small[15..]);
}

#[test]
fn a_phone_keeps_to_what_its_relay_takes_whatever_the_other_one_does() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    let sizes = [3 * MIB, 3 * MIB + 1];
    let [small, large] = sizes.map(|size| send(&mut world, &alice, &chat, &Attached::document(size)).unwrap());
    world.set_relay_limit(&alice, 3 * MIB as u64);
    set_route(&world, &alice, &bob, FakeRoute::RelayOnly);
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    let not_now = |message: &MessageId| {
        Body::FileStop(FileStop {
            message_id: message.to_string(),
            part: FilePart::Whole.into(),
            gone: false,
        })
    };
    // Bob's phone does not say yet what his relay takes.
    end.send(&mut world, get(&small, FilePart::Whole, 0));
    assert_eq!(heard(&mut world, &end), [not_now(&small)]);
    let hello = Hello {
        relay_file_limit: Some(5 * MIB as u64),
        ..Hello::default()
    };
    end.send(&mut world, frame::encode(Body::Hello(hello)));
    for message in [&large, &small] {
        end.send(&mut world, get(message, FilePart::Whole, 0));
    }
    assert_eq!(heard(&mut world, &end), [not_now(&large)]);
    assert_eq!(piece(&mut world, &end).message_id, small.to_string());

    // It asks for nothing larger either.
    let [message, _] = [(1, sizes[0]), (2, sizes[1])].map(|(seq, size)| {
        let (message, brought) = brings(&world, seq, &Attached::claims(size));
        end.send(&mut world, brought);
        message
    });
    let asked = Body::FileGet(FileGet {
        message_id: message.to_string(),
        part: FilePart::Whole.into(),
        offset: 0,
    });
    assert_eq!(heard(&mut world, &end), [asked]);
}

#[test]
fn a_message_waits_for_the_peer_whose_phone_does_without_its_file() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    keep_off_the_server(&mut world, &alice, &bob, &chat);
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    let message = send(&mut world, &alice, &chat, &Attached::image(300 * KIB, 5 * KIB)).unwrap();
    let without = |part: FilePart| {
        frame::encode(Body::FileStop(FileStop {
            message_id: message.to_string(),
            part: part.into(),
            gone: false,
        }))
    };
    let left = [Progress::Waits(WaitsFor::PeerToAsk)];
    // The small version is another file.
    end.send(&mut world, without(FilePart::Small));
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    end.send(&mut world, without(FilePart::Whole));
    assert_eq!(world.progress(&alice, &chat), left);
    // It does without the file because Alice's phone cannot give it now.
    alice.disk.set_unreadable(true);
    end.send(&mut world, get(&message, FilePart::Whole, 0));
    alice.disk.set_unreadable(false);
    end.send(&mut world, without(FilePart::Whole));
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    // Alice's phone can, and Bob stops it.
    end.send(&mut world, get(&message, FilePart::Whole, 0));
    assert_eq!(world.progress(&alice, &chat), [Progress::Leaving]);
    end.send(&mut world, without(FilePart::Whole));
    assert_eq!(world.progress(&alice, &chat), left);
}

#[test]
fn pieces_count_only_where_they_belong() {
    let (mut world, alice, mut bob, chat, _shown) = connected();
    let end = RawEnd::new(&mut world, &mut bob, &alice, &chat);
    let files = end.transport.files().expect("a channel for files");
    let send_piece = |world: &mut World, message: &MessageId, offset: usize, data: &[u8]| {
        let chunk = FileChunk {
            message_id: message.to_string(),
            part: FilePart::Whole.into(),
            offset: offset as u64,
            data: data.to_vec(),
        };
        let files = files.clone();
        world.call(async move { files.send(frame::encode(Body::FileChunk(chunk))).await.unwrap() });
    };
    let document = Attached::document(100_000);
    let bytes = &document.files[&FileRole::Document];
    let (message, brought) = brings(&world, 1, &document);
    let nothing = MessageId::generate(world.clock.now(), &SeededRng::new(9));
    // Before the message, and after it.
    send_piece(&mut world, &message, 0, &bytes[..50_000]);
    end.send(&mut world, brought);
    let asked = Body::FileGet(FileGet {
        message_id: message.to_string(),
        part: FilePart::Whole.into(),
        offset: 0,
    });
    assert_eq!(about_files(&mut world, &end), asked);
    send_piece(&mut world, &nothing, 0, &bytes[..10]);
    send_piece(&mut world, &message, 50_000, &bytes[50_000..]);
    send_piece(&mut world, &message, 0, &[]);
    let nonsense = files.clone();
    world.call(async move { nonsense.send(b"nonsense".to_vec()).await.unwrap() });
    send_piece(&mut world, &message, 0, &bytes[..50_000]);
    send_piece(&mut world, &message, 0, &bytes[..50_000]);
    assert!(here(&mut world, &alice, &chat, &message).is_empty());
    send_piece(&mut world, &message, 50_000, &bytes[50_000..]);
    assert_eq!(here(&mut world, &alice, &chat, &message), document.files);

    // More comes than the message says.
    let (message, brought) = brings(&world, 2, &document);
    end.send(&mut world, brought.clone());
    let asked = about_files(&mut world, &end);
    assert!(matches!(asked, Body::FileGet(_)));
    send_piece(&mut world, &message, 0, &bytes[..50_000]);
    send_piece(&mut world, &message, 50_000, &bytes[..50_001]);
    let stopped = Body::FileStop(FileStop {
        message_id: message.to_string(),
        part: FilePart::Whole.into(),
        gone: false,
    });
    assert_eq!(about_files(&mut world, &end), stopped);
    assert!(records(&mut world, &alice, &chat, &message).is_empty());
    let shown = coming(&mut world, &alice, &chat);
    assert!(matches!(shown.get(&message), Some(FileState::Failed(_))), "{shown:?}");
    // It counts, and does not come again with its message.
    end.send(&mut world, brought);
    assert_eq!(heard(&mut world, &end), []);
}
