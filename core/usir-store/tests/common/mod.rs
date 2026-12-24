// SPDX-License-Identifier: AGPL-3.0-only

//! An archive in a directory of its own, and the rows to fill it with.

#![allow(dead_code, reason = "each test file uses a part of it")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::json;
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord};
use usir_types::{ConversationId, MessageId, Result, SecretStore as _, Timestamp, UserId};

/// The place of an archive: its directory, and the phone's key storage.
pub struct TestArchive {
    dir: tempfile::TempDir,
    pub keys: MemorySecretStore,
}

impl TestArchive {
    pub const KEY: &str = "archive-key";

    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("temporary directory"),
            keys: MemorySecretStore::default(),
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
        SqlArchive::open(&self.config(), &self.keys, &SeededRng::new(1)).await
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

    /// The content of every file by its name.
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        let entries = std::fs::read_dir(self.dir.path()).expect("list the files");
        entries
            .map(|entry| {
                let entry = entry.expect("a file");
                let name = entry.file_name().to_string_lossy().into_owned();
                (name, std::fs::read(entry.path()).expect("read a file"))
            })
            .collect()
    }

    /// Puts these files there.
    pub fn put(&self, files: &BTreeMap<String, Vec<u8>>) {
        for (name, content) in files {
            std::fs::write(self.dir.path().join(name), content).expect("write a file");
        }
    }

    /// Fails if `text` stands in one of the files.
    pub fn assert_unreadable(&self, text: &str) {
        let files = self.files();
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
