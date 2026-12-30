// SPDX-License-Identifier: AGPL-3.0-only

//! A large file goes straight from phone to phone and breaks off three times
//! on the way (WP5 acceptance item 12): with whole apps, their archives on
//! disk, and a channel between them. First one phone loses its network, then
//! the app of either side ends. Each time the file goes on from where it was.
//!
//! `USIR_DEV_LARGE_FILE_MIB` says how large it is. The acceptance item asks
//! for 1024, which takes some minutes. No server takes a file of that size;
//! one that would fit there is kept away from it by the user's choice. With
//! `--nocapture` the test says how long the file took, and how much memory the
//! two apps had. What else can go wrong on the way is tested with fakes
//! (`usir-dm/tests/engine/files.rs`).
//!
//! One that goes through a server takes little memory (WP3 acceptance item 9).
//! That item asks for 100 MiB, the most that a server takes.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::Command;

use sha2::{Digest as _, Sha256};
use usir_community::Role;
use usir_core::files::export;
use usir_core::online::Connection;
use usir_dm::delivery::{Delivery, OutgoingState, OutgoingStatus, Path as Way, RECORD_MODULE};
use usir_media::{NewFile, TakenIn, here};
use usir_types::archive::FileRecord;
use usir_types::{Archive as _, ConversationId, MessageId, NetworkState};

use super::account::Phone;
use super::apps::{STEP, eventually, run};
use super::files::media_of;
use super::online::App;
use super::*;

const MIB: u64 = 1 << 20;

/// How much of a file that breaks off comes once more at most: the archive
/// keeps the pieces that it has all of.
const PIECE: u64 = 64 << 10;

/// Large enough for the user to have to ask for it, and for something to be
/// left of it by the time that an app has ended.
const LARGE: u64 = 32 * MIB;

fn size() -> u64 {
    let given = std::env::var("USIR_DEV_LARGE_FILE_MIB").ok();
    given.map_or(LARGE, |mib| mib.parse::<u64>().expect("a number") * MIB)
}

/// Writes a file of `size` bytes that nothing makes smaller, and returns its
/// hash.
fn write_noise(path: &Path, size: u64) -> [u8; 32] {
    let (mut file, mut hash) = (std::fs::File::create(path).unwrap(), Sha256::new());
    let mut piece = vec![0; MIB as usize];
    for _ in 0..size / MIB {
        OsRng.fill_bytes(&mut piece);
        hash.update(&piece);
        file.write_all(&piece).unwrap();
    }
    hash.finalize().into()
}

fn hash_of(path: &Path) -> [u8; 32] {
    let (mut file, mut hash) = (std::fs::File::open(path).unwrap(), Sha256::new());
    let mut piece = vec![0; MIB as usize];
    loop {
        match file.read(&mut piece).unwrap() {
            0 => return hash.finalize().into(),
            read => hash.update(&piece[..read]),
        }
    }
}

fn since(start: Timestamp) -> Duration {
    SystemClock.now().checked_duration_since(start).unwrap_or_default()
}

/// The memory of this process, as Linux counts it. It is 0 on other systems.
#[derive(Default)]
struct Memory {
    now: u64,
    /// At most since it was last looked at.
    most: u64,
}

impl Memory {
    fn look() -> Self {
        if !cfg!(target_os = "linux") {
            return Self::default();
        }
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let bytes = |name: &str| {
            let line = status.lines().find_map(|line| line.strip_prefix(name)).unwrap();
            line.trim().strip_suffix(" kB").unwrap().parse::<u64>().unwrap() * 1024
        };
        let looked = Self {
            now: bytes("VmRSS:"),
            most: bytes("VmHWM:"),
        };
        // Starts to count anew.
        std::fs::write("/proc/self/clear_refs", "5").unwrap();
        looked
    }
}

impl std::fmt::Display for Memory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} MiB of memory, at most {}", self.now / MIB, self.most / MIB)
    }
}

impl App {
    async fn sends_file(&self, chat: &ConversationId, path: &Path) -> MessageId {
        let name = "large.bin".to_owned();
        let sent = self.online.with(|modules| async move {
            let taken: TakenIn = modules.media.take_in(path, NewFile::Other { name }).await?;
            let Value::Object(content) = taken.content.clone() else {
                unreachable!()
            };
            let belong = move |chat: &ConversationId, id: &MessageId| taken.belong_to(chat, id);
            modules.chats.send_files(chat, content, None, belong).await
        });
        sent.await.unwrap()
    }

    /// The user asks for the file of a message.
    async fn asks_for(&self, chat: &ConversationId, message: &MessageId) {
        let archive = self.account.state().archive.unwrap();
        let is_here = async || archive.message(chat, message).await.unwrap().is_some();
        eventually("the message does not come", is_here).await;
        let asked = self
            .online
            .with(|modules| async move { modules.chats.download(chat, message).await });
        asked.await.unwrap();
    }

    async fn file_of(&self, chat: &ConversationId, message: &MessageId) -> Option<FileRecord> {
        let archive = self.account.state().archive.unwrap();
        let files = archive.files_of(chat, std::slice::from_ref(message)).await;
        files.unwrap().pop()
    }

    /// How much of the file of a message is on the phone.
    async fn has_got(&self, chat: &ConversationId, message: &MessageId) -> u64 {
        let Some(file) = self.file_of(chat, message).await else {
            return 0;
        };
        let archive = self.account.state().archive.unwrap();
        archive.open_file(&file.id).await.unwrap().size()
    }

    /// Waits until the phone has at least `enough` of the file, of which it
    /// has had `before`: that much never comes again.
    async fn gets_to(&self, chat: &ConversationId, message: &MessageId, before: u64, enough: u64) -> u64 {
        let (mut has, mut last, mut pause) = (before, SystemClock.now(), Duration::ZERO);
        loop {
            let now_has = self.has_got(chat, message).await;
            assert!(now_has + PIECE >= has, "of {has} bytes {now_has} are left");
            if now_has > has {
                pause = pause.max(since(last));
                (has, last) = (now_has, SystemClock.now());
            }
            if has >= enough {
                println!("{has} bytes, after a pause of {pause:?}");
                return has;
            }
            assert!(since(last) < STEP, "it stops at {has} bytes");
            SystemClock.sleep(Duration::from_millis(10)).await;
        }
    }
}

#[test]
fn a_large_file_breaks_off_three_times() {
    run(async {
        let first = Arc::new(SynapseHarness::new().await);
        let second = Arc::new(SynapseHarness::with(DevServer::second_from_env()).await);
        let (alices, bobs) = (Phone::new(&first), Phone::new(&second));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &first),
            App::of_new_account(&bobs, &second)
        );
        let chat = &alice.start_chat(&bob).await;
        let chosen = alice
            .online
            .with(|modules| async move { modules.chats.set_never_server(chat, Some(true)).await });
        chosen.await.unwrap();

        let (size, dir) = (size(), tempfile::tempdir().unwrap());
        let chosen = dir.path().join("chosen");
        let hash = write_noise(&chosen, size);
        println!("before it: {}", Memory::look());
        let start = SystemClock.now();
        let message = &alice.sends_file(chat, &chosen).await;
        std::fs::remove_file(&chosen).unwrap();
        println!("taken in: {:?}, {}", since(start), Memory::look());
        bob.asks_for(chat, message).await;
        let start = SystemClock.now();

        // His phone has no network for a while.
        bob.gets_to(chat, message, 0, size / 8).await;
        bob.host.set_network(NetworkState::Offline);
        bob.shows(Connection::NoNetwork).await;
        SystemClock.sleep(Duration::from_secs(1)).await;
        let has = bob.has_got(chat, message).await;
        SystemClock.sleep(Duration::from_secs(1)).await;
        assert_eq!(bob.has_got(chat, message).await, has, "it still comes");
        bob.host.set_network(NetworkState::Wifi);

        // Her app ends, and starts again.
        let has = bob.gets_to(chat, message, has, size / 4).await;
        drop(alice);
        let alice = App::open(&alices).await;

        // And his.
        let has = bob.gets_to(chat, message, has, size / 2).await;
        assert!(has < size, "it has come before it could break off");
        drop(bob);
        let bob = App::open(&bobs).await;
        bob.gets_to(chat, message, has, size).await;
        let is_whole = async || bob.file_of(chat, message).await.unwrap().size == Some(size);
        eventually("it does not get whole", is_whole).await;
        println!("over there: {:?}, {}", since(start), Memory::look());

        let archive = bob.account.state().archive.unwrap();
        let file = bob.file_of(chat, message).await.unwrap();
        let saved = dir.path().join("saved");
        export(&*archive, &file, saved.clone()).await.unwrap();
        assert!(hash_of(&saved) == hash, "it is another file");
        println!("saved: {}", Memory::look());

        // It went straight there: nothing of it was on a server.
        let archive = alice.account.state().archive.unwrap();
        let has_arrived = async || {
            let key = Delivery::outgoing_key(chat, message);
            let status = archive.record(RECORD_MODULE, &key).await.unwrap().unwrap();
            let status: OutgoingStatus = serde_json::from_slice(&status).unwrap();
            assert_eq!(status.paths.iter().collect::<Vec<_>>(), [&Way::Direct]);
            status.state == OutgoingState::Delivered
        };
        eventually("nobody tells her that it is there", has_arrived).await;
        let server = &alice.account.state().login.unwrap().server;
        assert_eq!(server.media_usage(None).await.unwrap().account.used, 0);
    });
}

/// A file is read and written piece by piece on its way to the server and
/// back: neither phone ever has half of it in its memory. This is for a process
/// of its own, or the other tests would count as well.
#[test]
fn a_file_takes_little_memory() {
    const ALONE: &str = "USIR_DEV_ALONE";
    if std::env::var_os(ALONE).is_none() {
        let mut alone = Command::new(std::env::current_exe().unwrap());
        alone.args(["--exact", "large_files::a_file_takes_little_memory", "--nocapture"]);
        let done = alone.env(ALONE, "yes").output().unwrap();
        let [said, failures] = [&done.stdout, &done.stderr].map(|text| String::from_utf8_lossy(text));
        println!("{said}{failures}");
        assert!(done.status.success());
        return;
    }
    run(async {
        let server = Arc::new(SynapseHarness::new().await);
        let (alices, bobs) = (Phone::new(&server), Phone::new(&server));
        let (alice, bob) = tokio::join!(
            App::of_new_account(&alices, &server),
            App::of_new_account(&bobs, &server)
        );
        let community = alice.create_community(JoinMode::Approval).await;
        alice.has_community(&community, Role::Owner).await;
        bob.apply(&community).await;
        alice.approve(&community, &bob.user()).await;
        bob.has_community(&community, Role::Member).await;
        let room = &alice.general(&community).await;
        let chat = &ConversationId::of_channel(room);
        let his = bob.account.state().archive.unwrap();
        let is_in = async || his.conversation(chat).await.unwrap().is_some();
        eventually("Bob does not get into the channel", is_in).await;

        let most = server.server().server_info().await.unwrap().limits.file_bytes;
        let size = size().min(most.unwrap());
        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("chosen");
        let hash = write_noise(&chosen, size);
        let name = "large.bin".to_owned();
        let (before, start) = (Memory::look(), SystemClock.now());
        let media = media_of(&alice).await;
        let taken = media.take_in(&chosen, NewFile::Other { name }).await.unwrap();
        let files = |id: &MessageId| [taken.belong_to(chat, id), taken.to_upload()].concat();
        let own = &alice.submits_with(room, taken.content.clone(), files).await;
        let sent = alice.has_sent(room, own).await;
        let after = Memory::look();
        println!(
            "{} MiB up: {:?}, {after}, {} before",
            size / MIB,
            since(start),
            before.now / MIB
        );
        assert!(after.most.saturating_sub(before.now) < size / 2);

        let message = &MessageId::of_event(&sent);
        let is_there = async || his.message(chat, message).await.unwrap().is_some();
        eventually("the message does not come", is_there).await;
        let (before, start) = (Memory::look(), SystemClock.now());
        media_of(&bob).await.fetch(chat, message).await.unwrap();
        let is_here = async || here::file(&*his, chat, message).await.unwrap().is_some();
        eventually("the file does not come", is_here).await;
        let after = Memory::look();
        println!("and back: {:?}, {after}, {} before", since(start), before.now / MIB);
        assert!(after.most.saturating_sub(before.now) < size / 2);

        let file = here::file(&*his, chat, message).await.unwrap().unwrap();
        let saved = dir.path().join("saved");
        export(&*his, &file, saved.clone()).await.unwrap();
        assert!(hash_of(&saved) == hash, "it is another file");
    });
}
