// SPDX-License-Identifier: AGPL-3.0-only

//! How fast a large archive is: `docs/verification/08-local-archive.md`.
//!
//! Each step is a run of its own, so that `start` measures an app that has
//! just been started:
//!
//! ```sh
//! cargo run --release -p usir-store --example archive_bench -- fill DIR 1000000
//! cargo run --release -p usir-store --example archive_bench -- start DIR
//! cargo run --release -p usir-store --example archive_bench -- killed DIR
//! cargo run --release -p usir-store --example archive_bench -- use DIR
//! cargo run --release -p usir-store --example archive_bench -- files DIR
//! ```

#![allow(clippy::disallowed_methods, reason = "it measures real time")]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::executor::block_on;
use serde_json::{Value, json};
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{
    ArchiveRow, ConversationKind, ConversationRecord, FileOwner, FileRole, MessageRecord, Mutation, Window,
};
use usir_types::{
    Archive, ConversationId, EventId, FileId, MessageId, Rng, SecretBytes, SecretStore, Timestamp, UserId,
};

const CONVERSATIONS: usize = 500;
/// Messages that a screen shows at once, and that one step up brings.
const PAGE: usize = 50;
/// Conversations that a screen shows at once.
const SCREEN: usize = 15;
/// One commit while history comes in.
const BATCH: usize = 200;
/// Three years of messages, up to 2026-12-22.
const START: i64 = 1_703_203_200_000;
const YEARS: i64 = 3 * 365 * 24 * 3_600_000;

fn main() {
    let started = Instant::now();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["fill", dir, messages] => block_on(fill(dir.as_ref(), messages.parse().expect("a number"))),
        ["start", dir] => block_on(start(dir.as_ref(), started)),
        ["killed", dir] => block_on(killed(dir.as_ref())),
        ["use", dir] => block_on(measure_use(dir.as_ref())),
        ["files", dir] => block_on(measure_files(dir.as_ref())),
        _ => panic!("fill DIR MESSAGES | start DIR | killed DIR | use DIR | files DIR"),
    }
}

/// The key of the archive is always the same: `keys` is the phone's key
/// storage, which outlives the process there.
async fn open(dir: &Path) -> SqlArchive {
    let keys = MemorySecretStore::default();
    let mut key = vec![0; 48];
    SeededRng::new(1).fill_bytes(&mut key);
    keys.put("archive", SecretBytes::new(key)).await.expect("the key");
    let config = ArchiveConfig {
        dir: dir.to_owned(),
        key_name: "archive".to_owned(),
    };
    SqlArchive::open(&config, &keys, Arc::new(SeededRng::new(1)))
        .await
        .expect("open the archive")
}

// -- the content ------------------------------------------------------------------

struct Dice(SeededRng);

impl Dice {
    fn below(&self, limit: usize) -> usize {
        let mut bytes = [0; 8];
        self.0.fill_bytes(&mut bytes);
        usize::try_from(u64::from_le_bytes(bytes) % limit as u64).expect("below the limit")
    }

    /// Text of a few characters mostly, now and then of some hundred.
    fn text(&self) -> String {
        const CHARACTERS: &str =
            "今天晚上一起读书吗好的我们在图书馆门口见面周末去爬山怎么样可以啊记得带水天气不错谢谢大家收到明白没问题";
        let characters: Vec<char> = CHARACTERS.chars().collect();
        let length = match self.below(20) {
            0 => 100 + self.below(500),
            1..=4 => 30 + self.below(70),
            _ => 2 + self.below(28),
        };
        (0..length).map(|_| characters[self.below(characters.len())]).collect()
    }
}

fn conversation_id(number: usize) -> ConversationId {
    ConversationId::new(format!("!conversation{number:04}abcdefghijklm:usir.test"))
}

fn conversation(number: usize, last_activity: i64) -> ConversationRecord {
    ConversationRecord {
        id: conversation_id(number),
        kind: if number.is_multiple_of(3) {
            ConversationKind::Channel
        } else {
            ConversationKind::Direct
        },
        room_id: None,
        last_activity: Timestamp::from_millis(last_activity),
        data: json!({ "name": format!("会话 {number}"), "avatar": null, "muted": false }),
    }
}

/// The message `number` of the archive, as one that came through a server.
fn message(dice: &Dice, conversation: usize, number: usize, at: i64) -> MessageRecord {
    let id = format!("019b2a4e-7c1d-7a3b-{:04x}-{number:012x}", dice.below(1 << 16));
    let content = json!({
        "msgtype": "m.text",
        "body": dice.text(),
        "org.usir.dm": { "v": 1, "id": id, "seq": number, "epoch": 0, "clock": at },
    });
    MessageRecord {
        conversation: conversation_id(conversation),
        id: MessageId::new(id),
        sender: UserId::new(format!("@member{:05}:usir.test", dice.below(2000))),
        timestamp: Timestamp::from_millis(at),
        event_id: Some(EventId::new(format!("$event{number:038}"))),
        content,
    }
}

/// A few conversations have most of the messages: conversation `n` gets
/// about one part in `n + 1`.
fn pick_conversation(dice: &Dice, shares: &[usize]) -> usize {
    let point = dice.below(*shares.last().expect("conversations"));
    shares.partition_point(|&share| share <= point)
}

fn shares() -> Vec<usize> {
    let mut sum = 0;
    (0..CONVERSATIONS)
        .map(|n| {
            sum += 1_000_000 / (n + 1);
            sum
        })
        .collect()
}

// -- the steps --------------------------------------------------------------------

/// Fills a new archive in the order the messages came in: all conversations
/// mixed.
async fn fill(dir: &Path, messages: usize) {
    let archive = open(dir).await;
    let dice = Dice(SeededRng::new(2));
    let shares = shares();
    let new = (0..CONVERSATIONS).map(|n| Mutation::PutConversation(conversation(n, START)));
    archive.commit(new.collect()).await.expect("add the conversations");
    let mut writing = Duration::ZERO;
    let mut slowest = Duration::ZERO;
    let mut number = 0;
    while number < messages {
        let batch: Vec<Mutation> = (number..messages.min(number + BATCH))
            .map(|number| {
                let at = START + YEARS / messages as i64 * number as i64;
                Mutation::InsertMessage(message(&dice, pick_conversation(&dice, &shares), number, at))
            })
            .collect();
        number += batch.len();
        let begin = Instant::now();
        archive.commit(batch).await.expect("add messages");
        slowest = slowest.max(begin.elapsed());
        writing += begin.elapsed();
    }
    // The list shows the conversations with the latest message first.
    let mut latest = Vec::new();
    for n in 0..CONVERSATIONS {
        let window = Window::Latest { limit: 1 };
        if let [last] = &archive.messages(&conversation_id(n), window).await.expect("read")[..] {
            latest.push(Mutation::PutConversation(conversation(n, last.timestamp.as_millis())));
            latest.push(Mutation::SetUnread {
                conversation: conversation_id(n),
                count: (n % 4) as u32,
            });
        }
    }
    archive.commit(latest).await.expect("update the list");
    let begin = Instant::now();
    drop(archive);
    let size: u64 = std::fs::read_dir(dir)
        .expect("list the files")
        .map(|entry| entry.and_then(|entry| entry.metadata()).expect("a file").len())
        .sum();
    println!("写入 {messages} 条（每次提交 {BATCH} 条）: {}", rate(messages, writing));
    println!("最慢的一次提交: {}", millis(slowest));
    println!("关闭: {}", millis(begin.elapsed()));
    println!(
        "文件: {:.0} MB，平均每条 {} 字节",
        size as f64 / 1e6,
        size / messages as u64
    );
}

/// From the start of the process to the conversation list, and then the
/// first look at a conversation.
async fn start(dir: &Path, started: Instant) {
    let archive = open(dir).await;
    let opened = started.elapsed();
    let list = archive.conversations().await.expect("the list");
    archive.total_unread().await.expect("the unread count");
    for conversation in &list[..SCREEN] {
        archive.unread(&conversation.id).await.expect("the unread count");
        preview(&archive, &conversation.id).await;
    }
    let listed = started.elapsed();
    println!("启动到打开存档: {}", millis(opened));
    println!(
        "启动到会话列表（一屏 {SCREEN} 个会话带最新一条）: {}，读文件 {} 次",
        millis(listed),
        reads()
    );

    let (begin, before) = (Instant::now(), reads());
    for conversation in &list[SCREEN..] {
        archive.unread(&conversation.id).await.expect("the unread count");
        preview(&archive, &conversation.id).await;
    }
    println!(
        "其余 {} 个会话的最新一条: {}，读文件 {} 次",
        list.len() - SCREEN,
        millis(begin.elapsed()),
        reads() - before
    );

    let largest = conversation_id(0);
    let (begin, before) = (Instant::now(), reads());
    archive
        .conversation(&largest)
        .await
        .expect("read")
        .expect("the largest one");
    let shown = page(&archive, &largest, Window::Latest { limit: PAGE }).await;
    println!(
        "第一次打开最大的会话（{PAGE} 条）: {}，读文件 {} 次",
        millis(begin.elapsed()),
        reads() - before
    );
    let (begin, before) = (Instant::now(), reads());
    let anchor = shown[0].id.clone();
    page(&archive, &largest, Window::Before { anchor, limit: PAGE }).await;
    println!(
        "第一次向上翻一页（{PAGE} 条）: {}，读文件 {} 次",
        millis(begin.elapsed()),
        reads() - before
    );
}

async fn preview(archive: &SqlArchive, conversation: &ConversationId) -> Vec<MessageRecord> {
    page(archive, conversation, Window::Latest { limit: 1 }).await
}

async fn page(archive: &SqlArchive, conversation: &ConversationId, window: Window) -> Vec<MessageRecord> {
    archive.messages(conversation, window).await.expect("a page")
}

/// Takes in messages and ends as an app does that the system stops: without
/// closing the archive, so that the next start finds the last commits in
/// the WAL. Most starts on a phone are like that.
async fn killed(dir: &Path) {
    let archive = open(dir).await;
    // Other messages each time it runs.
    let numbers = SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970");
    let numbers = usize::try_from(numbers.as_millis()).expect("64 bits");
    let mut times = receive(&archive, &Dice(SeededRng::new(4)), numbers).await;
    report("收到一条消息（一次提交）", &mut times);
    let wal = std::fs::metadata(dir.join("archive.db-wal")).expect("the WAL");
    println!("没有关闭就结束，留下写前日志 {:.1} MB", wal.len() as f64 / 1e6);
    std::process::abort();
}

/// One commit for each of 500 messages, as they come in.
async fn receive(archive: &SqlArchive, dice: &Dice, numbers: usize) -> Vec<Duration> {
    let mut times = Vec::new();
    for n in 0..500 {
        times.push(receive_one(archive, dice, dice.below(CONVERSATIONS), numbers, n).await);
    }
    times
}

/// Receives the `n`th message of those that begin at `numbers`.
async fn receive_one(archive: &SqlArchive, dice: &Dice, to: usize, numbers: usize, n: usize) -> Duration {
    let now = START + YEARS + n as i64;
    let record = message(dice, to, numbers + n, now);
    let begin = Instant::now();
    archive
        .commit(vec![
            Mutation::InsertMessage(record),
            Mutation::PutConversation(conversation(to, now)),
            Mutation::SetUnread {
                conversation: conversation_id(to),
                count: n as u32,
            },
        ])
        .await
        .expect("add a message");
    begin.elapsed()
}

/// What the user does after that. Deletes the largest conversation in the
/// end, so it needs a new archive for the next run.
async fn measure_use(dir: &Path) {
    let archive = open(dir).await;
    let dice = Dice(SeededRng::new(3));

    let mut times = Vec::new();
    for n in 0..CONVERSATIONS {
        let begin = Instant::now();
        page(&archive, &conversation_id(n), Window::Latest { limit: PAGE }).await;
        times.push(begin.elapsed());
    }
    report("打开一个会话", &mut times);

    let largest = conversation_id(0);
    let mut times = Vec::new();
    let mut anchors = Vec::new();
    let mut anchor = page(&archive, &largest, Window::Latest { limit: 1 }).await.remove(0).id;
    loop {
        let begin = Instant::now();
        let window = Window::Before {
            anchor: anchor.clone(),
            limit: PAGE,
        };
        let shown = page(&archive, &largest, window).await;
        times.push(begin.elapsed());
        let Some(first) = shown.into_iter().next() else {
            break;
        };
        anchor = first.id;
        anchors.push(anchor.clone());
    }
    report("在最大的会话里一直翻到头，每页", &mut times);

    let mut times = Vec::new();
    for _ in 0..500 {
        let anchor = anchors[dice.below(anchors.len())].clone();
        let begin = Instant::now();
        page(&archive, &largest, Window::After { anchor, limit: PAGE }).await;
        times.push(begin.elapsed());
    }
    report("跳到最大的会话的任意一处", &mut times);

    // What a channel does with every message that it receives.
    let mut times = Vec::new();
    for number in 0..100 {
        let event = EventId::new(format!("$new{number}"));
        let begin = Instant::now();
        let there = archive.message_of_event(&largest, &event).await.expect("look");
        times.push(begin.elapsed());
        assert_eq!(there, None);
    }
    report("在最大的会话里看一个事件收过没有", &mut times);

    let mut times = receive(&archive, &dice, 1 << 40).await;
    report("收到一条消息（一次提交）", &mut times);

    copy_to(&archive, &open(&dir.join("copy")).await).await;

    let begin = Instant::now();
    archive
        .commit(vec![Mutation::DeleteConversation(largest)])
        .await
        .expect("delete");
    println!("删除最大的会话: {}", millis(begin.elapsed()));
    give_back(&archive, &dice).await;
}

/// How long it takes until the phone has the space of the largest conversation
/// back, and what a message waits meanwhile.
async fn give_back(archive: &SqlArchive, dice: &Dice) {
    /// The end is where the size stays as it is for so many messages.
    const STAYS: usize = 20;
    let begin = Instant::now();
    let full = archive.bytes().await.expect("the size");
    let (mut size, mut took, mut times, mut stays) = (full, Duration::ZERO, Vec::new(), 0);
    while stays < STAYS {
        let to = 1 + dice.below(CONVERSATIONS - 1);
        times.push(receive_one(archive, dice, to, 1 << 41, times.len()).await);
        let now = archive.bytes().await.expect("the size");
        stays += 1;
        if now < size {
            (size, took, stays) = (now, begin.elapsed(), 0);
        }
    }
    times.truncate(times.len() - STAYS);
    let [full, size] = [full, size].map(|bytes| bytes >> 20);
    println!("归还它的空间: {}，从 {full} MB 到 {size} MB", millis(took));
    report("同时收到一条消息", &mut times);
}

/// Takes everything out as for a backup file, and into the archive of
/// another phone.
async fn copy_to(archive: &SqlArchive, other: &SqlArchive) {
    let (mut exporting, mut importing) = (Duration::ZERO, Duration::ZERO);
    let (mut count, mut bytes) = (0, 0);
    let mut last = None;
    loop {
        let begin = Instant::now();
        let rows = archive.export(last.as_ref(), 1000).await.expect("export");
        exporting += begin.elapsed();
        if rows.is_empty() {
            break;
        }
        count += rows.len();
        bytes += rows
            .iter()
            .map(|row| match row {
                ArchiveRow::Message(message) => size_of_json(&message.content),
                _ => 0,
            })
            .sum::<usize>();
        last = rows.last().cloned();
        let begin = Instant::now();
        let imported = other.import(rows).await.expect("import");
        importing += begin.elapsed();
        assert_eq!(imported.skipped, 0);
    }
    let megabytes = bytes as f64 / 1e6;
    println!(
        "导出全部 {count} 行（正文 {megabytes:.0} MB），每批 1000 行: {}",
        rate(count, exporting)
    );
    println!("导入一个空的存档，每批 1000 行: {}", rate(count, importing));
}

// -- files ------------------------------------------------------------------------

/// The largest file that goes through a server.
const LARGE: usize = 100 << 20;
/// As much of a file as comes from the network at once.
const PIECE: usize = 16 << 10;
/// The pictures of a conversation, each as large as a compressed photo.
const PICTURES: usize = 2000;
const PICTURE: usize = 300_000;

/// A large file and many small ones, in a new archive.
async fn measure_files(dir: &Path) {
    let archive = open(dir).await;
    let dice = Dice(SeededRng::new(5));
    let chat = conversation_id(1);
    let start = (0..CONVERSATIONS).map(|n| Mutation::PutConversation(conversation(n, START)));
    let messages = (0..PICTURES).map(|n| Mutation::InsertMessage(message(&dice, 1, n, START + n as i64)));
    archive.commit(start.chain(messages).collect()).await.expect("fill it");

    let before = most_memory();
    let begin = Instant::now();
    let large = write_file(&archive, LARGE).await;
    println!("写入一个 100 MB 的文件: {}", speed(LARGE, begin.elapsed()));
    let reader = archive.open_file(&large).await.expect("open it");
    let begin = Instant::now();
    for offset in (0..LARGE).step_by(1 << 20) {
        reader.read_at(offset as u64, 1 << 20).await.expect("read it");
    }
    println!("从头读到尾，每次 1 MB: {}", speed(LARGE, begin.elapsed()));
    let mut times = Vec::new();
    for _ in 0..500 {
        let offset = dice.below(LARGE - PIECE) as u64;
        let begin = Instant::now();
        reader.read_at(offset, PIECE).await.expect("read it");
        times.push(begin.elapsed());
    }
    report("从任意一处读 16 KB", &mut times);
    println!("内存的峰值多了 {:.1} MB", (most_memory() - before) as f64 / 1024.0);

    // Messages come in while a file does.
    let mut times = receive(&archive, &dice, 1 << 40).await;
    report("收到一条消息（一次提交）", &mut times);
    let (_, mut times) = futures::join!(write_file(&archive, LARGE), receive(&archive, &dice, 1 << 41));
    report("同上，同时写着一个 100 MB 的文件", &mut times);

    let begin = Instant::now();
    let window = Window::Latest { limit: usize::MAX };
    let ids: Vec<MessageId> = page(&archive, &chat, window).await.into_iter().map(|m| m.id).collect();
    for id in &ids[..PICTURES] {
        let owner = FileOwner::Message {
            conversation: chat.clone(),
            id: id.clone(),
            role: FileRole::Picture,
        };
        let id = write_file(&archive, PICTURE).await;
        archive
            .commit(vec![Mutation::PutFile { id, owner }])
            .await
            .expect("put it");
    }
    let each = begin.elapsed() / PICTURES as u32;
    println!("写入 {PICTURES} 张各 300 KB 的图片，每张: {}", millis(each));
    let mut times = Vec::new();
    for ids in ids.chunks(PAGE) {
        let begin = Instant::now();
        archive.files_of(&chat, ids).await.expect("the files of a page");
        times.push(begin.elapsed());
    }
    report("一页消息（50 条）各有什么文件", &mut times);
    let begin = Instant::now();
    archive.file_space().await.expect("the space");
    println!("算出每个会话占了多少空间: {}", millis(begin.elapsed()));
    let begin = Instant::now();
    let role = FileRole::Picture;
    let clear = Mutation::ClearFiles {
        conversation: chat,
        role,
    };
    archive.commit(vec![clear]).await.expect("clear them");
    println!("清理这 {PICTURES} 张图片: {}", millis(begin.elapsed()));
    let begin = Instant::now();
    drop(archive);
    println!("关闭（等文件删完）: {}", millis(begin.elapsed()));
}

/// Writes a file in pieces, as they come from the network.
async fn write_file(archive: &SqlArchive, len: usize) -> FileId {
    let piece = vec![7; PIECE];
    let mut writer = archive.create_file(Some(len as u64)).await.expect("begin a file");
    let mut left = len;
    while left > 0 {
        let now = left.min(PIECE);
        writer.write(&piece[..now]).await.expect("write a file");
        left -= now;
    }
    writer.finish().await.expect("finish a file");
    writer.id().clone()
}

// -- numbers ----------------------------------------------------------------------

/// How much memory this process had at most so far, in KB.
fn most_memory() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux");
    let most = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    let most = most.and_then(|most| most.trim().strip_suffix(" kB")).expect("the peak");
    most.parse().expect("a number")
}

fn speed(bytes: usize, time: Duration) -> String {
    let seconds = time.as_secs_f64();
    format!("{seconds:.2} 秒，每秒 {:.0} MB", bytes as f64 / 1e6 / seconds)
}

/// How often this process has read from a file so far, a page of 4 KB each
/// time: how much a step costs says more about another phone than how long
/// it took here.
fn reads() -> u64 {
    let counters = std::fs::read_to_string("/proc/self/io").expect("Linux");
    let reads = counters.lines().find_map(|line| line.strip_prefix("syscr: "));
    reads.expect("the counter").parse().expect("a number")
}

fn size_of_json(value: &Value) -> usize {
    value.to_string().len()
}

fn millis(time: Duration) -> String {
    format!("{:.1} 毫秒", time.as_secs_f64() * 1000.0)
}

fn rate(count: usize, time: Duration) -> String {
    let seconds = time.as_secs_f64();
    format!("{seconds:.1} 秒，每秒 {:.0} 条", count as f64 / seconds)
}

fn report(what: &str, times: &mut [Duration]) {
    times.sort();
    let at = |part: f64| millis(times[((times.len() - 1) as f64 * part) as usize]);
    println!(
        "{what}（{} 次）: 中位数 {}，95% 在 {} 以内，最慢 {}",
        times.len(),
        at(0.5),
        at(0.95),
        at(1.0)
    );
}
