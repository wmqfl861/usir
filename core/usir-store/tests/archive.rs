// SPDX-License-Identifier: AGPL-3.0-only

//! The SQLCipher archive: the conformance suite, the same answers as the
//! archive in memory to any sequence of commits, and what only a file on
//! disk can get wrong.

mod common;

use std::fs;
use std::sync::Arc;

use async_trait::async_trait;
use common::{TestArchive, conversation, message};
use futures::StreamExt;
use serde_json::Value;
use usir_store::SqlArchive;
use usir_testkit::archive::conformance::ArchiveHarness;
use usir_testkit::block_on;
use usir_types::archive::{ArchiveChange, Mutation, Window, codes};
use usir_types::secret_store::codes::LOCKED;
use usir_types::{Archive, ConversationId, ErrorKind, SecretAccess, SecretBytes, SecretStore};

/// Opens each archive in a new directory, which stays until the harness
/// goes.
#[derive(Default)]
struct SqlHarness {
    dirs: std::sync::Mutex<Vec<TestArchive>>,
}

#[async_trait]
impl ArchiveHarness for SqlHarness {
    async fn open(&self) -> Arc<dyn Archive> {
        let place = TestArchive::new();
        let archive = place.open().await.expect("open a new archive");
        self.dirs.lock().unwrap().push(place);
        Arc::new(archive)
    }
}

usir_testkit::archive_conformance_tests!(SqlHarness::default());

/// Everything is there again after the archive was closed.
#[test]
fn reopening_shows_everything_again() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        archive
            .commit(vec![
                Mutation::PutConversation(conversation("c", 5)),
                Mutation::InsertMessage(message("c", "m1", 1, "first")),
                Mutation::InsertMessage(message("c", "m2", 2, "second")),
                Mutation::SetUnread {
                    conversation: ConversationId::new("c"),
                    count: 2,
                },
                Mutation::SetSetting {
                    key: "privacy.never_use_server".into(),
                    value: Some(true.into()),
                },
                Mutation::SetRecord {
                    module: "dm".into(),
                    key: "known/!r".into(),
                    value: Some(vec![0, 255]),
                },
            ])
            .await
            .unwrap();
        drop(archive);

        let archive = place.open().await.unwrap();
        let c = ConversationId::new("c");
        assert_eq!(archive.conversations().await.unwrap(), [conversation("c", 5)]);
        assert_eq!(
            archive.messages(&c, Window::Latest { limit: 10 }).await.unwrap(),
            [message("c", "m1", 1, "first"), message("c", "m2", 2, "second")]
        );
        assert_eq!(archive.unread(&c).await.unwrap(), 2);
        let setting = archive.setting("privacy.never_use_server").await.unwrap();
        assert_eq!(setting, Some(true.into()));
        assert_eq!(archive.record("dm", "known/!r").await.unwrap(), Some(vec![0, 255]));
    });
}

/// The files show nothing of what is in them, and only the key opens them.
#[test]
fn the_files_are_encrypted() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        archive
            .commit(vec![
                Mutation::PutConversation(conversation("geheim-conversation", 1)),
                Mutation::InsertMessage(message("geheim-conversation", "geheim-id", 1, "geheim-body")),
                Mutation::SetRecord {
                    module: "dm".into(),
                    key: "known/geheim-key".into(),
                    value: Some(b"geheim-value".to_vec()),
                },
            ])
            .await
            .unwrap();
        // Before and after the WAL has moved into the file.
        place.assert_unreadable("geheim");
        drop(archive);
        place.assert_unreadable("geheim");
        place.assert_unreadable("archive_message");

        for wrong in [vec![7; 48], vec![7; 47]] {
            place.keys.put(TestArchive::KEY, SecretBytes::new(wrong)).await.unwrap();
            let err = place.open().await.err().expect("the wrong key");
            assert_eq!((err.kind, err.code.as_str()), (ErrorKind::Internal, codes::UNREADABLE));
        }
    });
}

/// Without its key an archive cannot be read, but a new key must not take
/// its place: the user may still bring the old one back.
#[test]
fn a_lost_key_leaves_the_archive_alone() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        archive
            .commit(vec![Mutation::PutConversation(conversation("c", 5))])
            .await
            .unwrap();
        drop(archive);
        let key = place.keys.get(TestArchive::KEY).await.unwrap().expect("the key");
        let files = place.files();

        // Either way nobody will ever read it again.
        place.keys.lose(TestArchive::KEY);
        let missing = (ErrorKind::NotFound, codes::KEY_MISSING.to_owned());
        assert_eq!(refusal(&place).await, missing);
        place.keys.delete(TestArchive::KEY).await.unwrap();
        assert_eq!(refusal(&place).await, missing);
        assert_eq!(place.keys.get(TestArchive::KEY).await.unwrap(), None);
        assert_eq!(place.files(), files);

        place.keys.put(TestArchive::KEY, key).await.unwrap();
        let archive = place.open().await.unwrap();
        assert_eq!(archive.conversations().await.unwrap(), [conversation("c", 5)]);
    });
}

/// Why the archive at `place` does not open.
async fn refusal(place: &TestArchive) -> (ErrorKind, String) {
    let error = place.open().await.err().expect("it does not open");
    (error.kind, error.code)
}

/// As long as the phone is locked that says nothing about the archive.
#[test]
fn a_key_that_cannot_be_read_yet_is_not_missing() {
    block_on(async {
        let place = TestArchive::new();
        drop(place.open().await.unwrap());
        let key = place.keys.get(TestArchive::KEY).await.unwrap().expect("the key");
        let access = SecretAccess::WhileUnlocked;
        place.keys.put_with_access(TestArchive::KEY, key, access).await.unwrap();
        let files = place.files();

        place.keys.set_locked(true);
        let locked = (ErrorKind::Unavailable, LOCKED.to_owned());
        assert_eq!(refusal(&place).await, locked);
        assert_eq!(place.files(), files);
        place.keys.set_locked(false);
        place.open().await.unwrap();

        // Without an archive nothing is lost with it, and there is a new one.
        let place = TestArchive::with_key_of(&place).await;
        place.keys.lose(TestArchive::KEY);
        for _ in 0..2 {
            place.open().await.unwrap();
        }
    });
}

/// A caller that gives up on a commit does not stop it half way.
#[test]
fn an_archive_is_open_once_in_a_process() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        for _ in 0..2 {
            let err = place.open().await.err().expect("it is open");
            assert_eq!((err.kind, err.code.as_str()), (ErrorKind::Unavailable, codes::BUSY));
        }
        // Another one has nothing to do with it.
        TestArchive::new().open().await.unwrap();
        archive
            .commit(vec![Mutation::PutConversation(conversation("c", 5))])
            .await
            .unwrap();
        drop(archive);
        let archive = place.open().await.unwrap();
        assert_eq!(archive.conversations().await.unwrap().len(), 1);
    });
}

#[test]
fn a_commit_nobody_waits_for_still_happens() {
    block_on(async {
        let place = TestArchive::new();
        let archive = Arc::new(place.open().await.unwrap());
        let mut changes = archive.changes();
        let paused = archive.pause().await.unwrap();
        let commit = archive.commit(vec![Mutation::PutConversation(conversation("c", 5))]);
        // Polled once, then dropped.
        assert!(futures::poll!(commit).is_pending());
        drop(paused);
        let seen = changes.next().await.expect("the commit");
        assert_eq!(
            seen,
            [ArchiveChange::ConversationPut {
                id: ConversationId::new("c")
            }]
        );
        assert_eq!(archive.conversations().await.unwrap(), [conversation("c", 5)]);
    });
}

/// The user scrolls while a long history comes in: reads show the last
/// commit and do not wait for the one that is running.
#[test]
fn reads_do_not_wait_for_a_long_write() {
    block_on(async {
        let place = TestArchive::new();
        let archive = Arc::new(place.open().await.unwrap());
        archive
            .commit(vec![Mutation::PutConversation(conversation("c", 5))])
            .await
            .unwrap();
        let mut history: Vec<_> = (0..50_000)
            .map(|n| Mutation::InsertMessage(message("c", &format!("m{n}"), n, "from the past")))
            .collect();
        history.push(Mutation::PutConversation(conversation("c", 6)));
        let writing = tokio::spawn({
            let archive = Arc::clone(&archive);
            async move { archive.commit(history).await }
        });
        let mut reads = 0;
        while !writing.is_finished() {
            let shown = archive.conversations().await.unwrap();
            if shown == [conversation("c", 5)] {
                reads += 1;
            }
        }
        writing.await.unwrap().unwrap();
        assert!(reads > 10, "{reads} reads during the write");
        assert_eq!(archive.conversations().await.unwrap(), [conversation("c", 6)]);
    });
}

/// A conversation of some 12 MB, and what its messages say.
async fn write_a_long_one(archive: &SqlArchive, id: &str) -> Vec<Value> {
    let texts = (0..1000).map(|n| format!("{n} {}", "x".repeat(12_000)));
    let messages: Vec<_> = texts
        .enumerate()
        .map(|(n, text)| message(id, &format!("m{n}"), n as i64, &text))
        .collect();
    let contents = messages.iter().map(|message| message.content.clone()).collect();
    let begin = Mutation::PutConversation(conversation(id, 0));
    let mutations = [begin]
        .into_iter()
        .chain(messages.into_iter().map(Mutation::InsertMessage));
    archive.commit(mutations.collect()).await.unwrap();
    contents
}

/// What was deleted does not take space for ever. It goes in steps, and an app
/// that was ended in between goes on the next time.
#[test]
fn what_a_deleted_conversation_took_goes_back_to_the_phone() {
    let megabytes = |place: &TestArchive| fs::metadata(place.file()).unwrap().len() >> 20;
    let delete = |id: &str| vec![Mutation::DeleteConversation(ConversationId::new(id))];
    let shrinks_to = async |archive: &SqlArchive, place: &TestArchive, most: u64| {
        for _ in 0..100 {
            // After each step.
            archive.settle().await.unwrap();
            if megabytes(place) <= most {
                return;
            }
        }
        panic!("it takes {} MB, not {most}", megabytes(place));
    };
    block_on(async {
        let place = TestArchive::new();
        let archive = Arc::new(place.open().await.unwrap());
        write_a_long_one(&archive, "a").await;
        write_a_long_one(&archive, "b").await;
        let stays = write_a_long_one(&archive, "c").await;
        archive.settle().await.unwrap();
        assert!(megabytes(&place) >= 36, "{}", megabytes(&place));

        archive.commit(delete("a")).await.unwrap();
        shrinks_to(&archive, &place, 26).await;

        let (deleted, paused) = futures::join!(archive.commit(delete("b")), archive.pause());
        deleted.unwrap();
        let place = place.copy().await;
        drop((archive, paused));
        assert!(megabytes(&place) > 13, "all of it went at once");
        let archive = place.open().await.unwrap();
        shrinks_to(&archive, &place, 13).await;

        let latest = Window::Latest { limit: 2000 };
        let left = archive.messages(&ConversationId::new("c"), latest).await.unwrap();
        let contents: Vec<_> = left.into_iter().map(|message| message.content).collect();
        assert!(contents == stays);
        assert_eq!(archive.conversations().await.unwrap().len(), 1);

        // The next messages take the place of a short one.
        let short = message("d", "m1", 1, &"x".repeat(1 << 20));
        let put = Mutation::PutConversation(conversation("d", 1));
        archive.commit(vec![put, Mutation::InsertMessage(short)]).await.unwrap();
        archive.settle().await.unwrap();
        let before = megabytes(&place);
        archive.commit(delete("d")).await.unwrap();
        for _ in 0..3 {
            archive.settle().await.unwrap();
        }
        assert_eq!(megabytes(&place), before);
    });
}
