// SPDX-License-Identifier: AGPL-3.0-only

//! Any sequence of commits and imports gives the same answers, changes and
//! errors in the SQLCipher archive as in the one in memory, which the other
//! modules are tested with.

mod common;

use std::collections::BTreeMap;

use common::TestArchive;
use futures::stream::BoxStream;
use futures::{FutureExt, StreamExt};
use proptest::prelude::*;
use serde_json::{Value, json};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::block_on;
use usir_types::archive::{
    ArchiveChange, ArchiveRow, ConversationKind, ConversationRecord, FileOwner, FileRecord, FileRole, FileWriter,
    MessageRecord, Mutation, Window,
};
use usir_types::{
    Archive, ConversationId, ErrorKind, EventId, FileId, MessageId, Result, RoomId, Timestamp, UserId, UsirError,
};

/// Few of each, so that the mutations of a case meet the same rows. The
/// texts sort differently by byte, by code point and by locale, and have
/// what SQL's patterns would take for wildcards.
const CONVERSATIONS: [&str; 4] = ["b", "a", "Ä", "!room:hs1.usir.test"];
const MESSAGES: [&str; 6] = ["m1", "m10", "m2", "M2", "é", "\u{10ffff}"];
const KEYS: [&str; 9] = ["", "a", "a%", "a_", "a_b", "ab", "b", "é", "\u{10ffff}"];
/// What the keys start with: kinds that backup files take along, kinds that
/// they do not, one of these about conversations, and one that no archive
/// takes.
const RECORDS: [(&str, &str); 6] = [
    ("dm", "known/"),
    ("dm", "out/"),
    ("community", "space/"),
    ("community", "device/"),
    ("conversation", "draft/"),
    ("dm", "no_such/"),
];
const SETTINGS: [&str; 3] = ["privacy.", "device.", "no_such."];
/// The names of copies, and the modules that have something to do with files.
const COPIES: [&str; 2] = ["mxc://a/1", "mxc://a/2"];
const MODULES: [&str; 2] = ["media", "community"];
/// So many files the steps are about, at most.
const FILES: usize = 6;

fn conversation_id() -> impl Strategy<Value = ConversationId> {
    prop::sample::select(&CONVERSATIONS[..]).prop_map(ConversationId::new)
}

fn message_id() -> impl Strategy<Value = MessageId> {
    prop::sample::select(&MESSAGES[..]).prop_map(MessageId::new)
}

fn setting_key() -> impl Strategy<Value = String> {
    (prop::sample::select(&SETTINGS[..]), prop::sample::select(&KEYS[..]))
        .prop_map(|(prefix, key)| format!("{prefix}{key}"))
}

fn record_key() -> impl Strategy<Value = (String, String)> {
    (prop::sample::select(&RECORDS[..]), prop::sample::select(&KEYS[..]))
        .prop_map(|((module, prefix), key)| (module.to_owned(), format!("{prefix}{key}")))
}

fn bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..2)
}

fn time() -> impl Strategy<Value = Timestamp> {
    prop_oneof![
        4 => -2..3_i64,
        1 => prop::sample::select(&[i64::MIN, i64::MAX][..]),
    ]
    .prop_map(Timestamp::from_millis)
}

fn json_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        Just(Value::Null),
        any::<f64>()
            .prop_filter("finite, and not -0", |f| f.is_finite() && *f != 0.0)
            .prop_map(|f| json!(f)),
        any::<u64>().prop_map(|n| json!(n)),
        "\\PC{0,8}".prop_map(|text| json!({ "body": text, "a": [1, true] })),
        prop::sample::select(&["x", "y"][..]).prop_map(|text| json!(text)),
        Just(json!({ "org.usir.recalled": "sender" })),
    ]
}

prop_compose! {
    fn conversation()(
        id in conversation_id(),
        direct in any::<bool>(),
        room in prop::option::of("[a-z]{1,3}"),
        last_activity in time(),
        data in json_value(),
    ) -> ConversationRecord {
        let kind = if direct { ConversationKind::Direct } else { ConversationKind::Channel };
        ConversationRecord { id, kind, room_id: room.map(RoomId::new), last_activity, data }
    }
}

prop_compose! {
    fn message()(
        conversation in conversation_id(),
        id in message_id(),
        sender in "[ab]",
        timestamp in time(),
        event_id in prop::option::of("[a-z]{1,3}"),
        content in json_value(),
    ) -> MessageRecord {
        MessageRecord {
            conversation, id, sender: UserId::new(sender), timestamp, event_id: event_id.map(EventId::new), content,
        }
    }
}

fn mutation() -> impl Strategy<Value = Mutation> {
    prop_oneof![
        4 => conversation().prop_map(Mutation::PutConversation),
        1 => conversation_id().prop_map(Mutation::DeleteConversation),
        6 => message().prop_map(Mutation::InsertMessage),
        4 => message().prop_map(Mutation::PutMessage),
        2 => (conversation_id(), message_id())
            .prop_map(|(conversation, id)| Mutation::DeleteMessage { conversation, id }),
        2 => (conversation_id(), 0..3_u32).prop_map(|(conversation, count)| Mutation::SetUnread { conversation, count }),
        2 => (setting_key(), prop::option::of(json_value()))
            .prop_map(|(key, value)| Mutation::SetSetting { key, value }),
        4 => (record_key(), prop::option::of(bytes()))
            .prop_map(|((module, key), value)| Mutation::SetRecord { module, key, value }),
    ]
}

fn row() -> impl Strategy<Value = ArchiveRow> {
    prop_oneof![
        2 => conversation().prop_map(ArchiveRow::Conversation),
        4 => message().prop_map(ArchiveRow::Message),
        1 => (conversation_id(), 0..3_u32)
            .prop_map(|(conversation, count)| ArchiveRow::Unread { conversation, count }),
        1 => (setting_key(), json_value()).prop_map(|(key, value)| ArchiveRow::Setting { key, value }),
        1 => (record_key(), bytes()).prop_map(|((module, key), value)| ArchiveRow::Record { module, key, value }),
    ]
}

/// A mutation that is about a file, by its number: it has another name in
/// each archive.
#[derive(Clone, Debug)]
enum FileMutation {
    Put(FileOwner),
    Note(&'static str, Option<Value>),
    Delete,
}

/// What happens to an archive in one step.
#[derive(Clone, Debug)]
enum Step {
    Commit(Vec<Write>),
    Import(Vec<ArchiveRow>),
    /// Begins the next file.
    Create,
    /// Writes a few bytes into this file.
    Append(usize, Vec<u8>),
    Finish(usize),
    /// Whoever writes this file stops.
    Stop(usize),
    Resume(usize),
}

#[derive(Clone, Debug)]
enum Write {
    Any(Mutation),
    OfFile(usize, FileMutation),
}

fn owner() -> impl Strategy<Value = FileOwner> {
    prop_oneof![
        5 => (conversation_id(), message_id(), prop::sample::select(&FileRole::ALL[..]))
            .prop_map(|(conversation, id, role)| FileOwner::Message { conversation, id, role }),
        1 => prop::sample::select(&COPIES[..]).prop_map(|name| FileOwner::Copy { name: name.to_owned() }),
    ]
}

fn file_mutation() -> impl Strategy<Value = FileMutation> {
    prop_oneof![
        6 => owner().prop_map(FileMutation::Put),
        3 => (prop::sample::select(&MODULES[..]), prop::option::of(json_value()))
            .prop_map(|(module, value)| FileMutation::Note(module, value)),
        1 => Just(FileMutation::Delete),
    ]
}

fn write() -> impl Strategy<Value = Write> {
    prop_oneof![
        8 => mutation().prop_map(Write::Any),
        1 => (conversation_id(), prop::sample::select(&FileRole::ALL[..]))
            .prop_map(|(conversation, role)| Write::Any(Mutation::ClearFiles { conversation, role })),
        1 => (0..8_u64).prop_map(|bytes| Write::Any(Mutation::TrimCopies { bytes })),
        8 => (0..FILES, file_mutation()).prop_map(|(file, mutation)| Write::OfFile(file, mutation)),
    ]
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        12 => prop::collection::vec(write(), 0..6).prop_map(Step::Commit),
        3 => prop::collection::vec(row(), 0..8).prop_map(Step::Import),
        6 => Just(Step::Create),
        4 => (0..FILES, bytes()).prop_map(|(file, bytes)| Step::Append(file, bytes)),
        6 => (0..FILES).prop_map(Step::Finish),
        2 => (0..FILES).prop_map(Step::Stop),
        2 => (0..FILES).prop_map(Step::Resume),
    ]
}

/// One of the archives, and what the steps have made there.
struct Side {
    archive: Box<dyn Archive>,
    changes: BoxStream<'static, Vec<ArchiveChange>>,
    /// The names of the files by their numbers.
    ids: Vec<FileId>,
    writers: BTreeMap<usize, Box<dyn FileWriter>>,
}

impl Side {
    fn new(archive: impl Archive + 'static) -> Self {
        Self {
            changes: archive.changes(),
            archive: Box::new(archive),
            ids: Vec::new(),
            writers: BTreeMap::new(),
        }
    }

    /// The name of the file with this number; one that is not there if there
    /// is none yet.
    fn id(&self, file: usize) -> FileId {
        self.ids.get(file).cloned().unwrap_or_else(|| FileId::new("none"))
    }

    fn number(&self, id: &FileId) -> usize {
        self.ids
            .iter()
            .position(|this| this == id)
            .expect("a file of this archive")
    }

    fn mutation(&self, write: Write) -> Mutation {
        match write {
            Write::Any(mutation) => mutation,
            Write::OfFile(file, mutation) => {
                let id = self.id(file);
                match mutation {
                    FileMutation::Put(owner) => Mutation::PutFile { id, owner },
                    FileMutation::Note(module, value) => Mutation::SetFileNote {
                        id,
                        module: module.to_owned(),
                        value,
                    },
                    FileMutation::Delete => Mutation::DeleteFile { id },
                }
            }
        }
    }

    /// What a step answers, as far as archives must agree on it.
    async fn take(&mut self, step: Step) -> std::result::Result<String, (ErrorKind, String)> {
        let answer = match step {
            Step::Commit(writes) => {
                let mutations = writes.into_iter().map(|write| self.mutation(write)).collect();
                self.archive
                    .commit(mutations)
                    .await
                    .map(|changes| format!("{changes:?}"))
            }
            Step::Import(rows) => self.archive.import(rows).await.map(|imported| format!("{imported:?}")),
            Step::Create => self.archive.create_file(None).await.map(|writer| {
                self.ids.push(writer.id().clone());
                self.writers.insert(self.ids.len() - 1, writer);
                String::new()
            }),
            Step::Append(file, bytes) => match self.writers.get_mut(&file) {
                Some(writer) => writer.write(&bytes).await.map(|()| writer.size().to_string()),
                None => Ok("nobody writes it".to_owned()),
            },
            Step::Finish(file) => match self.writers.get_mut(&file) {
                Some(writer) => {
                    let finished = writer.finish().await;
                    if finished.is_ok() {
                        self.writers.remove(&file);
                    }
                    finished.map(|()| String::new())
                }
                None => Ok("nobody writes it".to_owned()),
            },
            Step::Stop(file) => {
                self.writers.remove(&file);
                // Comes after what that hands over.
                self.archive.commit(Vec::new()).await.map(|_| String::new())
            }
            Step::Resume(file) => self.archive.resume_file(&self.id(file)).await.map(|writer| {
                let size = writer.size();
                self.writers.insert(file, writer);
                size.to_string()
            }),
        };
        answer.map_err(|err| (err.kind, err.code))
    }

    /// Nobody writes any more, and the files that belong to nothing go, as
    /// they do when the app ends.
    async fn end(&mut self) {
        self.writers.clear();
        for id in self.ids.clone() {
            let note = Mutation::SetFileNote {
                id: id.clone(),
                module: MODULES[0].to_owned(),
                value: None,
            };
            let belongs_to_nothing = |err: UsirError| err.kind == ErrorKind::InvalidInput;
            // Without a change if it belongs to something: a note that is
            // there stays.
            let failing = Mutation::DeleteMessage {
                conversation: ConversationId::new("none"),
                id: MessageId::new("none"),
            };
            if self
                .archive
                .commit(vec![note, failing])
                .await
                .is_err_and(belongs_to_nothing)
            {
                self.archive.commit(vec![Mutation::DeleteFile { id }]).await.unwrap();
            }
        }
    }

    /// The files, by their numbers in the place of their IDs.
    fn files(&self, mut files: Vec<FileRecord>) -> Vec<FileRecord> {
        for file in &mut files {
            file.id = FileId::new(self.number(&file.id).to_string());
        }
        files
    }

    /// Every answer that an archive can give about its files.
    async fn everything_about_files(&self) -> Vec<String> {
        let archive = &self.archive;
        let mut answers = vec![shown(archive.copied_bytes().await)];
        for (number, id) in self.ids.iter().enumerate() {
            let read = async { archive.open_file(id).await?.read_at(0, usize::MAX).await };
            answers.push(format!("{number} {}", shown(read.await)));
        }
        for conversation in CONVERSATIONS.map(ConversationId::new) {
            let files = archive
                .files_of(&conversation, &MESSAGES.map(MessageId::new))
                .await
                .unwrap();
            let mut files = self.files(files);
            files.sort_by_key(|file| file.id.clone());
            answers.push(format!("{files:?}"));
            for message in MESSAGES.map(MessageId::new) {
                let files = archive.files_of(&conversation, &[message.clone(), message]).await;
                answers.push(files.unwrap().len().to_string());
            }
        }
        for name in COPIES {
            let copy = archive.copied_file(name).await.unwrap();
            answers.push(format!("{:?}", self.files(copy.into_iter().collect())));
        }
        for module in MODULES {
            let noted = archive.noted_files(module).await.unwrap();
            answers.push(format!("{:?}", self.files(noted)));
        }
        let mut of_messages = self.files(archive.message_files(None, usize::MAX).await.unwrap());
        of_messages.sort_by_key(|file| file.id.clone());
        answers.push(format!("{of_messages:?}"));
        let mut space = archive.file_space().await.unwrap();
        space.sort_by_key(|space| (space.conversation.clone(), space.role));
        // One of them counts what is on the disk already, the other one all.
        for space in &mut space {
            space.begun_bytes = 0;
        }
        answers.push(format!("{space:?}"));
        answers
    }
}

fn shown<T: std::fmt::Debug>(answer: Result<T>) -> String {
    match answer {
        Ok(answer) => format!("{answer:?}"),
        Err(err) => format!("{:?} {}", err.kind, err.code),
    }
}

/// Every answer that an archive can give about these rows.
async fn everything(archive: &dyn Archive) -> Vec<String> {
    let mut answers = vec![
        shown(archive.conversations().await),
        shown(archive.total_unread().await),
    ];
    for conversation in CONVERSATIONS.map(ConversationId::new) {
        answers.push(shown(archive.conversation(&conversation).await));
        answers.push(shown(archive.unread(&conversation).await));
        for limit in [0, 1, 3, usize::MAX] {
            answers.push(shown(archive.messages(&conversation, Window::Latest { limit }).await));
        }
        for anchor in MESSAGES.map(MessageId::new) {
            answers.push(shown(archive.message(&conversation, &anchor).await));
            for limit in [1, usize::MAX] {
                let (before, after) = (anchor.clone(), anchor.clone());
                answers.push(shown(
                    archive
                        .messages(&conversation, Window::Before { anchor: before, limit })
                        .await,
                ));
                answers.push(shown(
                    archive
                        .messages(&conversation, Window::After { anchor: after, limit })
                        .await,
                ));
            }
        }
    }
    for key in KEYS {
        for prefix in SETTINGS {
            answers.push(shown(archive.setting(&format!("{prefix}{key}")).await));
        }
        for (module, prefix) in RECORDS {
            let key = format!("{prefix}{key}");
            answers.push(shown(archive.record(module, &key).await));
            answers.push(shown(archive.records(module, &key).await));
        }
    }
    answers.push(shown(archive.records("dm", "").await));
    answers.push(shown(archive.export(None, usize::MAX).await));
    let mut last = None;
    while let Ok(rows) = archive.export(last.as_ref(), 3).await
        && let Some(row) = rows.last()
    {
        answers.push(format!("{rows:?}"));
        last = Some(row.clone());
    }
    answers
}

/// 64 cases in CI; `PROPTEST_CASES` asks for more.
fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok());
    ProptestConfig {
        cases: cases.unwrap_or(64),
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn any_steps_give_the_same_answers(steps in prop::collection::vec(step(), 1..16)) {
        block_on(async {
            let place = TestArchive::new();
            let mut sql = Side::new(place.open().await.unwrap());
            let mut memory = Side::new(MemoryArchive::new());
            let half = steps.len() / 2;
            for (n, step) in steps.into_iter().enumerate() {
                if n == half {
                    // The storage holds everything there is.
                    let ids = sql.ids;
                    drop((sql.archive, sql.writers));
                    sql = Side { ids, ..Side::new(place.open().await.unwrap()) };
                    memory.end().await;
                }
                prop_assert_eq!(sql.take(step.clone()).await, memory.take(step).await);
                prop_assert_eq!(sql.changes.next().now_or_never(), memory.changes.next().now_or_never());
                prop_assert_eq!(everything(&*sql.archive).await, everything(&*memory.archive).await);
                prop_assert_eq!(sql.everything_about_files().await, memory.everything_about_files().await);
            }
            Ok(())
        })?;
    }
}
