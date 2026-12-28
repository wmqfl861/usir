// SPDX-License-Identifier: AGPL-3.0-only

//! How long a large backup takes, and how much memory, as a file and from
//! phone to phone: `docs/verification/09-migration-and-recovery.md`.
//!
//! Each step is a run of its own, so that the peak memory is that of the
//! step:
//!
//! ```sh
//! cargo run --release -p usir-security --example backup_bench -- fill DIR 1000000 4000
//! cargo run --release -p usir-security --example backup_bench -- export DIR
//! cargo run --release -p usir-security --example backup_bench -- import DIR
//! cargo run --release -p usir-security --example backup_bench -- look DIR
//! ```
//!
//! `look` opens the file only to read it: the messages go to an archive of
//! their own, and the pictures stay in the file.
//!
//! With two more numbers `fill` puts pictures to the first messages: how many,
//! and how many bytes each has. `names DIR` then does what the two phones of a
//! migration do about them before the first byte moves.
//!
//! Each phone is a run of its own as well. The new one prints the link of its QR code,
//! which the old one gets while the new one is still running:
//!
//! ```sh
//! cargo run --release -p usir-security --example backup_bench -- receive DIR
//! cargo run --release -p usir-security --example backup_bench -- send DIR LINK
//! ```
//!
//! The archives are real ones on the disk, and so is the connection between
//! the phones, over an interface of this machine with a private address. Only
//! the server is not: the keys of an account take no more room in a large
//! backup than in a small one.

#![allow(clippy::disallowed_methods, reason = "it measures real time")]

use std::collections::HashSet;
use std::fs::File;
use std::future::pending;
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::FileExt as _;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use futures::StreamExt as _;
use serde_json::json;
use usir_p2p::local::{LanConnector, LanTimeouts};
use usir_security::backup::body::index::Indexing;
use usir_security::backup::body::{BackupReader, BackupWriter, Entry};
use usir_security::backup::export::Export;
use usir_security::backup::file::{FileReader, HEADER_BYTES, Header, ReadAt};
use usir_security::backup::files::{OwnFiles, bytes_in_backup};
use usir_security::backup::import::{Check, Import};
use usir_security::links::{Link, Site};
use usir_security::migration::{Migration, NewPhone, OldPhone, Rest, State};
use usir_security::password::{KdfParams, Password};
use usir_security::provider::DeviceIdentity;
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::block_on;
use usir_testkit::devlogin::DevClock;
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{
    ArchiveRow, ConversationKind, ConversationRecord, FileOwner, FileRole, ImportSource, MessageRecord, ModuleImport,
    ModuleImported, Mutation,
};
use usir_types::identity::{IdentityProvider as _, MnemonicLanguage};
use usir_types::{
    Archive, ConversationId, EventId, MatrixGateway as _, MessageId, Result, Rng as _, SecretBytes, SecretStore as _,
    Timestamp, UserId, UsirError,
};

const CONVERSATIONS: usize = 200;
/// Messages in one commit while the archive is filled.
const BATCH: usize = 1000;
/// Three years of messages, up to 2026-12-22.
const START: i64 = 1_703_203_200_000;
const YEARS: i64 = 3 * 365 * 24 * 3_600_000;
/// How much of the file is read at a time.
const PIECE: usize = 256 * 1024;
const PASSWORD: &str = "a password for the benchmark";
const FILE: &str = "backup.usir";
const SERVER: &str = "hs1.usir.test";
/// The account of both phones: a test vector of BIP39.
const MNEMONIC: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let number = |text: &str| -> usize { text.parse().expect("a number") };
    match args[..] {
        ["fill", dir, messages, bytes] => block_on(fill(dir.as_ref(), number(messages), number(bytes))),
        ["fill", dir, messages, bytes, pictures, size] => block_on(async {
            fill(dir.as_ref(), number(messages), number(bytes)).await;
            put_pictures(dir.as_ref(), number(messages), number(pictures), number(size)).await;
        }),
        ["names", dir] => block_on(names(dir.as_ref())),
        ["export", dir] => block_on(export(dir.as_ref())),
        ["import", dir] => block_on(import(dir.as_ref())),
        ["look", dir] => block_on(look(dir.as_ref())),
        ["receive", dir] => block_on(receive(dir.as_ref())),
        ["send", dir, link] => block_on(send(dir.as_ref(), link)),
        _ => panic!(
            "fill DIR MESSAGES BYTES [PICTURES BYTES] | names DIR | export DIR | import DIR | look DIR | receive DIR | \
             send DIR LINK"
        ),
    }
}

/// The most memory this process has had since the last call, all of it: what
/// it reads and writes of files is not in there.
fn peak_memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux");
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    let kib = line.and_then(|line| line.split_whitespace().next());
    let bytes = 1024.0 * kib.and_then(|kib| kib.parse::<f64>().ok()).expect("the peak");
    std::fs::write("/proc/self/clear_refs", "5").expect("Linux");
    format!("内存峰值 {:.0} MB", bytes / 1e6)
}

/// The key of the archive is always the same: a phone keeps it.
async fn open(dir: &Path) -> Arc<SqlArchive> {
    let keys = MemorySecretStore::default();
    let mut key = vec![0; 48];
    SeededRng::new(1).fill_bytes(&mut key);
    keys.put("archive", SecretBytes::new(key)).await.expect("the key");
    let config = ArchiveConfig {
        dir: dir.to_owned(),
        key_name: "archive".to_owned(),
    };
    let archive = SqlArchive::open(&config, &keys, Arc::new(SeededRng::new(1))).await;
    Arc::new(archive.expect("open the archive"))
}

fn conversation_id(number: usize) -> ConversationId {
    ConversationId::new(format!("!conversation{number:04}abcdefghijklm:usir.test"))
}

fn message_id(number: usize) -> MessageId {
    MessageId::new(format!("019b2a4e-7c1d-7a3b-0000-{number:012x}"))
}

/// A new archive in which every conversation has as many messages, each with
/// a text of `bytes` bytes.
async fn fill(dir: &Path, messages: usize, bytes: usize) {
    const CHARACTERS: &str =
        "今天晚上一起读书吗好的我们在图书馆门口见面周末去爬山怎么样可以啊记得带水天气不错谢谢大家收到明白没问题";
    let archive = open(&dir.join("old")).await;
    let characters: Vec<char> = CHARACTERS.chars().collect();
    let rng = SeededRng::new(2);
    let begin = Instant::now();
    let each = messages.div_ceil(CONVERSATIONS);
    for conversation in 0..CONVERSATIONS {
        let numbers = conversation * each..messages.min((conversation + 1) * each);
        let mut mutations = vec![Mutation::PutConversation(ConversationRecord {
            id: conversation_id(conversation),
            kind: ConversationKind::Channel,
            room_id: None,
            last_activity: Timestamp::from_millis(START + YEARS),
            data: json!({ "name": format!("会话 {conversation}") }),
        })];
        for number in numbers {
            let at = START + YEARS / messages as i64 * number as i64;
            let id = message_id(number);
            let text: String = (0..bytes / 3)
                .map(|_| characters[(rng.next_u64() % characters.len() as u64) as usize])
                .collect();
            mutations.push(Mutation::InsertMessage(MessageRecord {
                conversation: conversation_id(conversation),
                id: id.clone(),
                sender: UserId::new(format!("@member{:05}:usir.test", rng.next_u64() % 2000)),
                timestamp: Timestamp::from_millis(at),
                event_id: Some(EventId::new(format!("$event{number:038}"))),
                content: json!({
                    "msgtype": "m.text",
                    "body": text,
                    "org.usir.dm": { "v": 1, "id": id.as_str(), "seq": number, "epoch": 0, "clock": at },
                }),
            }));
            if mutations.len() >= BATCH {
                let batch = std::mem::take(&mut mutations);
                archive.commit(batch).await.expect("add messages");
            }
        }
        archive.commit(mutations).await.expect("add messages");
    }
    println!(
        "写入 {messages} 条: {:.0} 秒，{}",
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );
}

/// Puts a picture of `size` bytes to each of the first messages, of which
/// there are `messages`.
async fn put_pictures(dir: &Path, messages: usize, pictures: usize, size: usize) {
    let archive = open(&dir.join("old")).await;
    let each = messages.div_ceil(CONVERSATIONS);
    let mut content = vec![0; size];
    SeededRng::new(5).fill_bytes(&mut content);
    let begin = Instant::now();
    let mut puts = Vec::new();
    for number in 0..pictures {
        let mut picture = archive.create_file(Some(size as u64)).await.expect("a new file");
        picture.write(&content).await.expect("write");
        picture.finish().await.expect("write");
        puts.push(Mutation::PutFile {
            id: picture.id().clone(),
            owner: FileOwner::Message {
                conversation: conversation_id(number / each),
                id: message_id(number),
                role: FileRole::Picture,
            },
        });
        if puts.len() == 100 || number + 1 == pictures {
            archive.commit(std::mem::take(&mut puts)).await.expect("add pictures");
        }
    }
    println!(
        "写入 {pictures} 张图片，每张 {size} 字节: {:.0} 秒，{}",
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );
}

/// The new phone tells the names of its files, and the old one looks for what
/// is missing there.
async fn names(dir: &Path) {
    let archive: Arc<dyn Archive> = open(&dir.join("old")).await;
    let begin = Instant::now();
    let mut files = OwnFiles::of(archive.clone());
    let mut there = HashSet::new();
    while let Some(file) = files.next().await.expect("the next file") {
        there.insert(file.name());
    }
    println!(
        "{} 个文件的名字: {:.1} 秒，{}",
        there.len(),
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );
    let begin = Instant::now();
    assert_eq!(bytes_in_backup(&archive, &there).await.expect("how much"), 0);
    println!(
        "和自己的比对一遍: {:.1} 秒，{}",
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );
}

/// The identity of a phone with `archive`, and its client.
fn phone(archive: &Arc<SqlArchive>) -> (FakeMatrix, FakeMatrixClient, DeviceIdentity) {
    let server = FakeMatrix::new(SERVER);
    let client = server.client();
    let identity = DeviceIdentity::new(
        Arc::new(client.clone()),
        Arc::new(client.clone()),
        Arc::new(MemorySecretStore::default()),
        archive.clone(),
        Arc::new(DevClock),
        Arc::new(SeededRng::new(3)),
    );
    (server, client, identity)
}

async fn log_in(server: &FakeMatrix, client: &FakeMatrixClient, user: &UserId) {
    let login = server.login_token(user.localpart().expect("an account"));
    let logged_in = client.login_with_token(&login.login_token, &login.device_id);
    logged_in.await.expect("log in");
}

async fn export(dir: &Path) {
    let archive = open(&dir.join("old")).await;
    let (server, client, identity) = phone(&archive);
    let own = identity.create_key_identity(SERVER, MnemonicLanguage::English);
    let user = own.await.expect("a key identity").identity.user_id;
    log_in(&server, &client, &user).await;
    println!("打开存档: {}", peak_memory());

    let begin = Instant::now();
    let front = identity.backup_front(&user).await.expect("the beginning");
    let password = Password::new(PASSWORD);
    let writer = BackupWriter::to_file(&front, &password, KdfParams::EXPORT, &SeededRng::new(4));
    let writer = writer.expect("a new file");
    println!(
        "由密码算出密钥: {:.1} 秒，{}",
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );
    let begin = Instant::now();
    let mut file = File::create(dir.join(FILE)).expect("the file");
    let mut size = 0;
    let mut export = Export::new(writer, None, archive);
    while let Some(bytes) = export.next().await.expect("the next bytes") {
        file.write_all(&bytes).expect("write");
        size += bytes.len();
    }
    file.sync_all().expect("write");
    let seconds = begin.elapsed().as_secs_f64();
    println!(
        "导出 {:.2} GB: {seconds:.0} 秒，每秒 {:.0} MB，{}",
        size as f64 / 1e9,
        size as f64 / 1e6 / seconds,
        peak_memory()
    );
    println!("{:?}", export.exported());
}

/// The module of the direct chats: nothing goes to it here.
struct NoChats;

#[async_trait]
impl ModuleImport for NoChats {
    async fn import(&self, rows: Vec<ArchiveRow>, _: ImportSource) -> Result<ModuleImported> {
        panic!("{} rows of direct chats", rows.len());
    }
}

/// What the password opens in the file.
fn unlock(dir: &Path) -> FileReader {
    let mut file = File::open(dir.join(FILE)).expect("the file");
    let mut header = [0; HEADER_BYTES];
    file.read_exact(&mut header).expect("the header");
    let begin = Instant::now();
    let opened = Header::parse(&header)
        .expect("a backup")
        .unlock(&Password::new(PASSWORD));
    let opened = opened.expect("the password");
    println!(
        "由密码算出密钥: {:.1} 秒，{}",
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );
    opened
}

async fn import(dir: &Path) {
    let archive = open(&dir.join("new")).await;
    let (server, client, identity) = phone(&archive);
    println!("打开存档: {}", peak_memory());
    let opened = unlock(dir);

    // Whose it is: that comes first.
    let mut file = after_header(dir);
    let mut reader = BackupReader::from_file(opened.again());
    let front = loop {
        reader.push(&read(&mut file).expect("the file ends too early"));
        match reader.next_entry().expect("a sound file") {
            Some(Entry::Front(front)) => break front,
            _ => continue,
        }
    };
    identity.restore_from_backup(&front).await.expect("its key");
    log_in(&server, &client, &front.user_id).await;
    let origin = identity.backup_origin(&front).await.expect("whose it is");

    let begin = Instant::now();
    let mut file = after_header(dir);
    let mut check = Check::new(BackupReader::from_file(opened.again()));
    while let Some(bytes) = read(&mut file) {
        check.push(&bytes).expect("a sound file");
    }
    check.end().expect("a whole file");
    println!(
        "从头到尾读一遍: {:.0} 秒，{}",
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );

    let begin = Instant::now();
    let mut file = after_header(dir);
    let mut import = Import::into_account(
        BackupReader::from_file(opened),
        Arc::new(identity),
        Arc::new(NoChats),
        ImportSource::File,
        origin,
        false,
    );
    while let Some(bytes) = read(&mut file) {
        import.push(&bytes).await.expect("what is in it");
    }
    let imported = import.end().await.expect("what is in it");
    println!("导入: {:.0} 秒，{}", begin.elapsed().as_secs_f64(), peak_memory());
    println!("{imported:?}");
}

/// The file on the disk, from anywhere on.
struct OnDisk(File);

impl ReadAt for OnDisk {
    fn read_exact_at(&self, buffer: &mut [u8], at: u64) -> io::Result<()> {
        self.0.read_exact_at(buffer, at)
    }
}

async fn look(dir: &Path) {
    let archive = open(&dir.join("looked-at")).await;
    let opened = unlock(dir);

    let begin = Instant::now();
    let mut file = after_header(dir);
    let mut import = Import::to_read(BackupReader::from_file(opened.again()), archive, false);
    while let Some(bytes) = read(&mut file) {
        if !import.push(&bytes).await.expect("what is in it") {
            break;
        }
    }
    let imported = import.end().await.expect("what is in it");
    println!(
        "只读打开，消息: {:.1} 秒，{}",
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );
    println!("{imported:?}");

    let begin = Instant::now();
    let size = file.metadata().expect("the file").len();
    let mut indexing = Indexing::new(opened.body(OnDisk(file), size));
    while indexing.step().expect("read") {}
    let found = indexing.finish();
    println!(
        "找到 {} 个文件: {:.1} 秒，{}",
        found.files,
        begin.elapsed().as_secs_f64(),
        peak_memory()
    );

    let begin = Instant::now();
    let mut bytes = 0;
    for number in 0..found.index.count() {
        let file = found.index.file(number).expect("one of them");
        let content = found.index.read(file, 0, file.size as usize);
        bytes += content.expect("a sound file").len();
    }
    let seconds = begin.elapsed().as_secs_f64();
    println!(
        "每个都看一遍，{:.2} GB: {seconds:.1} 秒，每个 {:.1} 毫秒，{}",
        bytes as f64 / 1e9,
        seconds * 1e3 / found.files as f64,
        peak_memory()
    );
}

/// A phone of the account `MNEMONIC`, with the `archive` that it opened.
async fn phone_of_two(archive: &Arc<SqlArchive>) -> Arc<DeviceIdentity> {
    let (server, client, identity) = phone(archive);
    let own = identity.restore_key_identity(MNEMONIC, SERVER);
    let user = own.await.expect("the key identity").user_id;
    log_in(&server, &client, &user).await;
    println!("打开存档: {}", peak_memory());
    Arc::new(identity)
}

fn connector() -> Arc<LanConnector> {
    let mut seed = [0; 8];
    getrandom::fill(&mut seed).expect("random numbers");
    let rng = Arc::new(SeededRng::new(u64::from_le_bytes(seed)));
    Arc::new(LanConnector::new(Arc::new(DevClock), rng, LanTimeouts::default()))
}

async fn receive(dir: &Path) {
    let archive = open(&dir.join("moved")).await;
    let new = NewPhone {
        connector: connector(),
        identity: phone_of_two(&archive).await,
        direct_chats: Arc::new(NoChats),
        rest: Arc::new(NothingElse),
        site: Site::OFFICIAL,
    };
    follow(new.receive(), "接收").await;
}

async fn send(dir: &Path, link: &str) {
    let Ok(Link::Migration(code)) = Site::OFFICIAL.parse(link) else {
        panic!("not the link of a QR code for moving");
    };
    let archive = open(&dir.join("old")).await;
    let old = OldPhone {
        connector: connector(),
        identity: phone_of_two(&archive).await,
        rest: Arc::new(NothingElse),
    };
    follow(old.send(code), "发送").await;
}

/// Everything else on a phone.
struct NothingElse;

#[async_trait]
impl Rest for NothingElse {
    async fn stop(&self) -> Result<()> {
        Ok(())
    }

    async fn go_on(&self) {}

    async fn over(&self) -> UsirError {
        pending().await
    }
}

async fn follow(migration: Migration, what: &str) {
    let mut states = migration.states();
    let mut begin = Instant::now();
    let mut size = None;
    while let Some(state) = states.next().await {
        match state {
            State::ShowCode { link, .. } => println!("{}", *link),
            State::Transferring { done, .. } => {
                if size.is_none() {
                    begin = Instant::now();
                }
                size = Some(done);
            }
            State::Done { imported } => {
                let seconds = begin.elapsed().as_secs_f64();
                let size = size.expect("it began") as f64;
                println!(
                    "{what} {:.2} GB: {seconds:.0} 秒，每秒 {:.0} MB，{}",
                    size / 1e9,
                    size / 1e6 / seconds,
                    peak_memory()
                );
                println!("{imported:?}");
            }
            State::Failed { error } => panic!("{error}"),
            State::Connecting | State::ShowDigits { .. } | State::EnterDigits => {}
        }
    }
}

fn after_header(dir: &Path) -> File {
    let mut file = File::open(dir.join(FILE)).expect("the file");
    file.read_exact(&mut [0; HEADER_BYTES]).expect("the header");
    file
}

/// The next piece of the file; `None` at its end.
fn read(file: &mut File) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(PIECE);
    file.take(PIECE as u64).read_to_end(&mut bytes).expect("read");
    (!bytes.is_empty()).then_some(bytes)
}
