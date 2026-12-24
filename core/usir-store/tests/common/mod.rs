// SPDX-License-Identifier: AGPL-3.0-only

//! An archive in a directory of its own, and the rows to fill it with.

#![allow(dead_code, reason = "each test file uses a part of it")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord};
use usir_types::{ConversationId, MessageId, Result, SecretStore as _, Timestamp, UserId};

/// The place of an archive: its directory, and the phone's key storage.
pub struct TestArchive {
    dir: tempfile::TempDir,
    pub keys: MemorySecretStore,
    /// Another one in each place, which goes on from one opening to the next:
    /// no two files have the same name.
    rng: Arc<SeededRng>,
}

impl TestArchive {
    pub const KEY: &str = "archive-key";

    pub fn new() -> Self {
        static PLACES: AtomicU64 = AtomicU64::new(1);
        Self {
            dir: tempfile::tempdir().expect("temporary directory"),
            keys: MemorySecretStore::default(),
            rng: Arc::new(SeededRng::new(PLACES.fetch_add(1, Ordering::Relaxed))),
        }
    }

    /// Another place, with the same key in the key storage.
    pub async fn with_key_of(other: &Self) -> Self {
        let place = Self::new();
        let key = other.keys.get(Self::KEY).await.expect("read").expect("a key");
        place.keys.put(Self::KEY, key).await.expect("store");
        place
    }

    pub fn config(&self) -> ArchiveConfig {
        ArchiveConfig {
            dir: self.dir.path().to_owned(),
            key_name: Self::KEY.to_owned(),
        }
    }

    pub async fn open(&self) -> Result<SqlArchive> {
        SqlArchive::open(&self.config(), &self.keys, self.rng.clone()).await
    }

    pub async fn open_to_read(&self) -> Result<Option<SqlArchive>> {
        SqlArchive::open_to_read(&self.config(), &self.keys).await
    }

    pub fn dir(&self) -> &Path {
        self.dir.path()
    }

    /// The database file itself.
    pub fn file(&self) -> PathBuf {
        self.dir.path().join("archive.db")
    }

    /// Where the archive keeps what is in the files of messages.
    pub fn contents_dir(&self) -> PathBuf {
        self.dir.path().join("files")
    }

    /// The content of every file by its name, but for the files of messages.
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        files_in(self.dir.path())
    }

    /// What is in the files of messages, as it lies there, by its name.
    pub fn contents(&self) -> BTreeMap<String, Vec<u8>> {
        match self.contents_dir().exists() {
            true => files_in(&self.contents_dir()),
            false => BTreeMap::new(),
        }
    }

    /// Puts these files there.
    pub fn put(&self, files: &BTreeMap<String, Vec<u8>>) {
        put_into(self.dir.path(), files);
    }

    /// Puts these files of messages there, in the place of all others.
    pub fn put_contents(&self, contents: &BTreeMap<String, Vec<u8>>) {
        let _ = std::fs::remove_dir_all(self.contents_dir());
        std::fs::create_dir(self.contents_dir()).expect("make the directory");
        put_into(&self.contents_dir(), contents);
    }

    /// Another place with all that is here at this moment: what is left when
    /// the app is killed now.
    pub async fn copy(&self) -> Self {
        let copy = Self::with_key_of(self).await;
        copy.put(&self.files());
        copy.put_contents(&self.contents());
        copy
    }

    /// Fails if `text` stands in one of the files.
    pub fn assert_unreadable(&self, text: &str) {
        let mut files = self.files();
        files.extend(self.contents());
        assert!(
            files.values().any(|content| content.len() > 4096),
            "nothing was written"
        );
        for (name, content) in files {
            let found = content.windows(text.len()).any(|bytes| bytes == text.as_bytes());
            assert!(!found, "{text} stands in {name}");
        }
    }
}

fn files_in(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let entries = std::fs::read_dir(dir).expect("list the files");
    entries
        .map(|entry| entry.expect("an entry"))
        .filter(|entry| entry.file_type().expect("its kind").is_file())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, std::fs::read(entry.path()).expect("read a file"))
        })
        .collect()
}

fn put_into(dir: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (name, content) in files {
        std::fs::write(dir.join(name), content).expect("write a file");
    }
}

pub fn conversation(id: &str, last_activity: i64) -> ConversationRecord {
    ConversationRecord {
        id: ConversationId::new(id),
        kind: ConversationKind::Channel,
        room_id: None,
        last_activity: Timestamp::from_millis(last_activity),
        data: json!({ "name": id }),
    }
}

pub fn message(conversation: &str, id: &str, at: i64, body: &str) -> MessageRecord {
    MessageRecord {
        conversation: ConversationId::new(conversation),
        id: MessageId::new(id),
        sender: UserId::new("@alice:a.usir.test"),
        timestamp: Timestamp::from_millis(at),
        event_id: None,
        content: json!({ "body": body }),
    }
}
