// SPDX-License-Identifier: AGPL-3.0-only

//! An archive that is opened only to look something up, beside the app that
//! has it open, in the same process or in another one.

mod common;

use std::env::{current_exe, var, var_os};
use std::process::Command;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use common::{TestArchive, conversation, message};
use futures::stream::BoxStream;
use futures::{FutureExt, StreamExt};
use serde_json::Value;
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::archive::conformance::ArchiveHarness;
use usir_testkit::block_on;
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{
    ArchiveChange, ArchiveRow, ConversationRecord, FileReader, FileRecord, FileSpace, FileWriter, Imported,
    MessageRecord, Mutation, Window, codes,
};
use usir_types::{Archive, ConversationId, ErrorKind, EventId, FileId, MessageId, Result, SecretBytes, SecretStore};

/// What the app writes, read through another archive that is open beside it.
struct Beside {
    app: SqlArchive,
    look: SqlArchive,
}

#[async_trait]
impl Archive for Beside {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        self.app.commit(mutations).await
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>> {
        self.look.conversation(id).await
    }

    async fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        self.look.conversations().await
    }

    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>> {
        self.look.message(conversation, id).await
    }

    async fn message_of_event(&self, conversation: &ConversationId, event: &EventId) -> Result<Option<MessageRecord>> {
        self.look.message_of_event(conversation, event).await
    }

    async fn messages_stamped(&self, conversation: &ConversationId, stamp: &str) -> Result<Vec<MessageRecord>> {
        self.look.messages_stamped(conversation, stamp).await
    }

    async fn messages(&self, conversation: &ConversationId, window: Window) -> Result<Vec<MessageRecord>> {
        self.look.messages(conversation, window).await
    }

    async fn unread(&self, conversation: &ConversationId) -> Result<u32> {
        self.look.unread(conversation).await
    }

    async fn total_unread(&self) -> Result<u64> {
        self.look.total_unread().await
    }

    async fn setting(&self, key: &str) -> Result<Option<Value>> {
        self.look.setting(key).await
    }

    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>> {
        self.look.record(module, key).await
    }

    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>> {
        self.look.records(module, prefix).await
    }

    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        self.app.changes()
    }

    async fn export(&self, after: Option<&ArchiveRow>, limit: usize) -> Result<Vec<ArchiveRow>> {
        self.look.export(after, limit).await
    }

    async fn import(&self, rows: Vec<ArchiveRow>) -> Result<Imported> {
        self.app.import(rows).await
    }

    async fn create_file(&self, size: Option<u64>) -> Result<Box<dyn FileWriter>> {
        self.app.create_file(size).await
    }

    async fn resume_file(&self, id: &FileId) -> Result<Box<dyn FileWriter>> {
        self.app.resume_file(id).await
    }

    /// Only the app knows of a file that belongs to nothing.
    async fn open_file(&self, id: &FileId) -> Result<Arc<dyn FileReader>> {
        match self.look.open_file(id).await {
            Err(e) if e.kind == ErrorKind::NotFound => self.app.open_file(id).await,
            opened => opened,
        }
    }

    async fn files_of(&self, conversation: &ConversationId, messages: &[MessageId]) -> Result<Vec<FileRecord>> {
        self.look.files_of(conversation, messages).await
    }

    async fn copied_file(&self, name: &str) -> Result<Option<FileRecord>> {
        self.look.copied_file(name).await
    }

    async fn noted_files(&self, module: &str) -> Result<Vec<FileRecord>> {
        self.look.noted_files(module).await
    }

    async fn message_files(&self, after: Option<&FileId>, limit: usize) -> Result<Vec<FileRecord>> {
        self.look.message_files(after, limit).await
    }

    async fn bytes(&self) -> Result<u64> {
        self.look.bytes().await
    }

    async fn file_space(&self) -> Result<Vec<FileSpace>> {
        self.look.file_space().await
    }

    async fn copied_bytes(&self) -> Result<u64> {
        self.look.copied_bytes().await
    }
}

/// Opens each in a new directory, which stays until the harness goes.
#[derive(Default)]
struct BesideHarness {
    dirs: Mutex<Vec<TestArchive>>,
}

#[async_trait]
impl ArchiveHarness for BesideHarness {
    async fn open(&self) -> Arc<dyn Archive> {
        let place = TestArchive::new();
        let app = place.open().await.expect("open a new archive");
        let look = place
            .open_to_read()
            .await
            .expect("open it to read")
            .expect("it is there");
        self.dirs.lock().unwrap().push(place);
        Arc::new(Beside { app, look })
    }
}

mod reads_as_the_app_does {
    usir_testkit::archive_conformance_tests!(super::BesideHarness::default());
}

fn put(id: &str) -> Vec<Mutation> {
    vec![Mutation::PutConversation(conversation(id, 1))]
}

/// The IDs of the conversations, in order.
async fn ids(archive: &SqlArchive) -> Vec<String> {
    let conversations = archive.conversations().await.unwrap();
    conversations.into_iter().map(|c| c.id.to_string()).collect()
}

/// Set for a process that opens the archive in this directory with this key,
/// in hexadecimal, and closes it again.
const DIR: &str = "USIR_TEST_ARCHIVE_DIR";
const KEY: &str = "USIR_TEST_ARCHIVE_KEY";

/// Has another process open the archive to write, and close it again.
async fn visit_from_another_process(place: &TestArchive) {
    let key = place.keys.get(TestArchive::KEY).await.unwrap().expect("the key");
    let key: String = key.expose().iter().map(|byte| format!("{byte:02x}")).collect();
    let visitor = Command::new(current_exe().unwrap())
        .args(["--exact", "a_visitor"])
        .env(DIR, place.dir())
        .env(KEY, &key)
        .output()
        .unwrap();
    assert!(visitor.status.success(), "{visitor:?}");
}

#[test]
fn a_visitor() {
    let (Some(dir), Ok(key)) = (var_os(DIR), var(KEY)) else {
        return;
    };
    block_on(async {
        let config = ArchiveConfig {
            dir: dir.into(),
            key_name: TestArchive::KEY.to_owned(),
        };
        let digits = |n| u8::from_str_radix(&key[2 * n..2 * n + 2], 16).unwrap();
        let key = (0..key.len() / 2).map(digits).collect();
        let keys = MemorySecretStore::default();
        keys.put(&config.key_name, SecretBytes::new(key)).await.unwrap();
        SqlArchive::open(&config, &keys, Arc::new(SeededRng::new(1)))
            .await
            .unwrap();
    });
}

#[test]
fn shows_what_the_app_writes_meanwhile() {
    block_on(async {
        let place = TestArchive::new();
        let app = place.open().await.unwrap();
        app.commit(put("a")).await.unwrap();
        let look = place.open_to_read().await.unwrap().expect("it is there");
        assert_eq!(ids(&look).await, ["a"]);
        app.commit(put("b")).await.unwrap();
        assert_eq!(ids(&look).await, ["a", "b"]);

        // Any number of them, and only the app can write.
        let another = place.open_to_read().await.unwrap().unwrap();
        assert_eq!(ids(&another).await, ["a", "b"]);
        assert_eq!(place.open().await.err().unwrap().code, codes::BUSY);
        for refused in [
            another.commit(put("c")).await.err(),
            another.import(Vec::new()).await.err(),
            another.settle().await.err(),
        ] {
            assert_eq!(refused.expect("it only reads").kind, ErrorKind::Unsupported);
        }

        // The app is told of its commits, and nobody else.
        let mut changes = look.changes();
        app.commit(put("b")).await.unwrap();
        assert!(changes.next().now_or_never().is_none());

        drop((look, another));
        app.commit(put("c")).await.unwrap();
        drop(app);
        let look = place.open_to_read().await.unwrap().unwrap();
        assert_eq!(ids(&look).await, ["a", "b", "c"]);
    });
}

/// The user opens the app while a notification is on its way.
#[test]
fn the_app_opens_while_somebody_looks() {
    block_on(async {
        let place = TestArchive::new();
        place.open().await.unwrap().commit(put("a")).await.unwrap();
        let look = place.open_to_read().await.unwrap().unwrap();
        let app = place.open().await.unwrap();
        app.commit(put("b")).await.unwrap();
        assert_eq!(ids(&look).await, ["a", "b"]);
        drop(app);
        assert_eq!(ids(&look).await, ["a", "b"]);
        drop(look);
        assert_eq!(ids(&place.open().await.unwrap()).await, ["a", "b"]);
    });
}

/// Whoever closes the archive as the last one moves the log into its file and
/// deletes the log. Another process must not take itself for that one after
/// a look in this process: what the app commits afterwards would be lost.
#[test]
fn a_look_leaves_the_app_its_log() {
    block_on(async {
        let place = TestArchive::new();
        let app = place.open().await.unwrap();
        app.commit(put("a")).await.unwrap();
        // Without opening the files: that would take the locks of SQLite.
        let log = || std::fs::metadata(place.dir().join("archive.db-wal")).unwrap().len();
        let before = log();
        assert!(before > 0);

        // While the app has it open.
        drop(place.open_to_read().await.unwrap());
        visit_from_another_process(&place).await;
        assert!(log() >= before);
        app.commit(put("b")).await.unwrap();
        drop(app);

        // Before the app opens it.
        let look = place.open_to_read().await.unwrap().unwrap();
        let app = place.open().await.unwrap();
        app.commit(put("c")).await.unwrap();
        let before = log();
        visit_from_another_process(&place).await;
        assert!(log() >= before);
        drop((app, look));
        assert_eq!(ids(&place.open().await.unwrap()).await, ["a", "b", "c"]);
    });
}

/// The system has ended the app, and what it wrote last is only in the log.
/// The app does with that what it wants when it is opened again.
#[test]
fn a_look_leaves_the_files_as_they_are() {
    block_on(async {
        let app = TestArchive::new();
        let archive = app.open().await.unwrap();
        archive.commit(put("a")).await.unwrap();
        archive.settle().await.unwrap();
        archive.commit(put("b")).await.unwrap();
        let mut left = app.files();
        left.remove("archive.db-shm");

        let place = TestArchive::with_key_of(&app).await;
        place.put(&left);
        let look = place.open_to_read().await.unwrap().unwrap();
        assert_eq!(ids(&look).await, ["a", "b"]);
        drop(look);
        let mut files = place.files();
        files.remove("archive.db-shm");
        assert_eq!(files, left);
        assert_eq!(ids(&place.open().await.unwrap()).await, ["a", "b"]);
    });
}

/// Only the app makes an archive and a key, or deals with a key that is gone.
#[test]
fn where_there_is_nothing_it_makes_nothing() {
    block_on(async {
        let place = TestArchive::new();
        assert!(place.open_to_read().await.unwrap().is_none());
        assert!(place.files().is_empty());
        assert_eq!(place.keys.get(TestArchive::KEY).await.unwrap(), None);
        let nowhere = ArchiveConfig {
            dir: place.dir().join("nowhere"),
            ..place.config()
        };
        let look = SqlArchive::open_to_read(&nowhere, &place.keys).await.unwrap();
        assert!(look.is_none() && !nowhere.dir.exists());

        drop(place.open().await.unwrap());
        let files = place.files();
        let key = place.keys.get(TestArchive::KEY).await.unwrap().unwrap();
        place.keys.lose(TestArchive::KEY);
        assert!(place.open_to_read().await.unwrap().is_none());
        place.keys.delete(TestArchive::KEY).await.unwrap();
        assert!(place.open_to_read().await.unwrap().is_none());
        assert_eq!(place.keys.get(TestArchive::KEY).await.unwrap(), None);
        assert_eq!(place.files(), files);

        place.keys.put(TestArchive::KEY, key).await.unwrap();
        assert!(place.open_to_read().await.unwrap().is_some());
        std::fs::write(place.file(), []).unwrap();
        assert!(place.open_to_read().await.unwrap().is_none());
        assert!(std::fs::read(place.file()).unwrap().is_empty());
    });
}

#[test]
fn what_cannot_be_read_stays_as_it_is() {
    block_on(async {
        let place = TestArchive::new();
        drop(place.open().await.unwrap());
        let mut files = place.files();
        let key = place.keys.get(TestArchive::KEY).await.unwrap().unwrap();
        let wrong = SecretBytes::new(vec![7; key.len()]);
        place.keys.put(TestArchive::KEY, wrong).await.unwrap();
        let err = place.open_to_read().await.err().expect("the wrong key");
        assert_eq!((err.kind, err.code.as_str()), (ErrorKind::Internal, codes::UNREADABLE));
        assert_eq!(place.files(), files);

        place.keys.put(TestArchive::KEY, key).await.unwrap();
        files.get_mut("archive.db").unwrap()[20] ^= 1;
        place.put(&files);
        let err = place.open_to_read().await.err().expect("another start");
        assert_eq!((err.kind, err.code.as_str()), (ErrorKind::Internal, codes::UNREADABLE));
        assert_eq!(place.files(), files);
    });
}

/// Notifications come while the app takes in what is new.
#[test]
fn many_look_while_the_app_writes() {
    block_on(async {
        let place = TestArchive::new();
        let app = place.open().await.unwrap();
        app.commit(put("c")).await.unwrap();
        let c = ConversationId::new("c");
        let write = async {
            for number in 1..=300_u32 {
                let commit = vec![
                    Mutation::InsertMessage(message("c", &format!("m{number}"), i64::from(number), "hello")),
                    Mutation::SetUnread {
                        conversation: c.clone(),
                        count: number,
                    },
                ];
                app.commit(commit).await.unwrap();
            }
        };
        let look = async {
            let mut last = 0;
            while last < 300 {
                let look = place.open_to_read().await.unwrap().unwrap();
                let unread = look.unread(&c).await.unwrap();
                let messages = look.messages(&c, Window::Latest { limit: 1000 }).await.unwrap();
                assert!(unread >= last && messages.len() >= unread as usize);
                last = unread;
            }
        };
        futures::join!(write, look, async {
            for _ in 0..3 {
                visit_from_another_process(&place).await;
            }
        });
        drop(app);
        assert_eq!(place.open().await.unwrap().unread(&c).await.unwrap(), 300);
    });
}
