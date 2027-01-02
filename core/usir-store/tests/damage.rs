// SPDX-License-Identifier: AGPL-3.0-only

//! What is left of an archive after the app was killed or the flash memory
//! lost a page.

mod common;

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;

use common::{TestArchive, conversation, message};
use futures::FutureExt;
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::block_on;
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{FileOwner, FileRole, Mutation, Window, codes};
use usir_types::{Archive, ConversationId, ErrorKind, MessageId, SecretBytes, SecretStore};

const PAGE: u64 = 4096;

/// Overwrites some bytes in the middle of the file's page `number`, counted
/// from 0.
fn damage(place: &TestArchive, number: u64) {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(place.file())
        .unwrap();
    file.seek(SeekFrom::Start(number * PAGE + PAGE / 2)).unwrap();
    let mut bytes = [0; 16];
    file.read_exact(&mut bytes).unwrap();
    file.seek_relative(-16).unwrap();
    file.write_all(&bytes.map(|byte| !byte)).unwrap();
}

/// One lost page: what stood there is reported as unreadable, and never
/// shown as something else or as nothing. The rest of the archive can still
/// be read, and it says that there is something to repair.
#[test]
fn a_damaged_page_loses_only_what_stood_there() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        let mut history = vec![Mutation::PutConversation(conversation("c", 5))];
        history
            .extend((0..5000).map(|n| Mutation::InsertMessage(message("c", &format!("m{n:04}"), n, "from the past"))));
        archive.commit(history).await.unwrap();
        drop(archive);
        let pages = std::fs::metadata(place.file()).unwrap().len() / PAGE;
        damage(&place, pages / 2);

        let archive = place.open().await.expect("open");
        let c = ConversationId::new("c");
        let all = Window::Latest { limit: 5000 };
        archive.messages(&c, Window::Latest { limit: 1 }).await.unwrap();
        assert_eq!(archive.damage().now_or_never(), None);
        for _ in 0..5 {
            let err = archive.messages(&c, all.clone()).await.expect_err("the damaged page");
            assert_eq!(
                (err.kind, err.code.as_str()),
                (ErrorKind::Internal, codes::UNREADABLE),
                "{err}"
            );
            assert_eq!(archive.conversations().await.unwrap(), [conversation("c", 5)]);
            assert_eq!(
                archive.messages(&c, Window::Latest { limit: 1 }).await.unwrap(),
                [message("c", "m4999", 4999, "from the past")]
            );
        }
        archive
            .commit(vec![Mutation::InsertMessage(message("c", "new", 6000, "still there?"))])
            .await
            .expect("write");
        assert!(archive.damage().await && archive.damage().await);
        drop(archive);

        let config = place.config();
        let repaired = SqlArchive::repair(&config, &place.keys, |_, _| Ok(()), |_| Vec::new()).await;
        let archive = place.open().await.unwrap();
        let there = archive.messages(&c, all).await.unwrap().len();
        assert_eq!(there as u64, repaired.unwrap().messages);
        let damage = archive.damage();
        drop(archive);
        assert!(!damage.await);
    });
}

/// When it was opened, the archive looks by itself for files that nobody
/// needs. A damaged page that it finds there costs nobody an answer that
/// stands on another one.
#[test]
fn a_damaged_page_that_nobody_asked_for_costs_no_answer() {
    block_on(async {
        const MESSAGES: usize = 200;
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        let mut history = vec![Mutation::PutConversation(conversation("c", 5))];
        let name = |number: usize| format!("m{number:03}");
        history.extend((0..MESSAGES).map(|n| Mutation::InsertMessage(message("c", &name(n), n as i64, "a picture"))));
        archive.commit(history).await.unwrap();
        for number in 0..MESSAGES {
            let writer = archive.create_file(None).await.unwrap();
            let owner = FileOwner::Message {
                conversation: ConversationId::new("c"),
                id: MessageId::new(name(number)),
                role: FileRole::Picture,
            };
            let id = writer.id().clone();
            archive.commit(vec![Mutation::PutFile { id, owner }]).await.unwrap();
        }
        drop(archive);
        let (whole, contents) = (std::fs::read(place.file()).unwrap(), place.contents());
        let mut looks = 0;
        for page in 1..whole.len() as u64 / PAGE {
            let copy = TestArchive::with_key_of(&place).await;
            std::fs::write(copy.file(), &whole).unwrap();
            copy.put_contents(&contents);
            damage(&copy, page);
            let Ok(archive) = copy.open().await else {
                continue;
            };
            looks += 1;
            // Comes after it has read the names of the files.
            drop(archive.create_file(None).await.unwrap());
            let mut answers = Vec::new();
            for _ in 0..10 {
                answers.push(archive.conversations().await.is_ok());
            }
            answers.dedup();
            assert_eq!(answers.len(), 1, "{page}");
        }
        assert!(looks > 0);
    });
}

/// The first bytes of the file are neither encrypted nor checked by
/// SQLCipher. With a wrong one, an archive could be read, and new messages
/// would go into the middle of old ones; so it is not opened at all, and is
/// whole again once the byte is put right.
#[test]
fn a_file_with_a_changed_start_is_left_alone() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        let row = Mutation::PutConversation(conversation("c", 5));
        archive.commit(vec![row]).await.unwrap();
        drop(archive);
        let whole = place.files();
        for byte in 0..24 {
            let mut start = whole["archive.db"].clone();
            start[byte] ^= 1;
            std::fs::write(place.file(), &start).unwrap();
            let err = place.open().await.err().expect("not the start of an archive");
            assert_eq!((err.kind, err.code.as_str()), (ErrorKind::Internal, codes::UNREADABLE));
            assert_eq!(
                place.files().values().collect::<Vec<_>>(),
                [&start],
                "nothing was written"
            );
        }
        std::fs::write(place.file(), &whole["archive.db"]).unwrap();
        let archive = place.open().await.unwrap();
        assert_eq!(archive.conversations().await.unwrap(), [conversation("c", 5)]);
    });
}

/// An app that was killed while it created its archive had nothing in it,
/// and begins again.
#[test]
fn an_archive_that_was_never_finished_starts_anew() {
    block_on(async {
        let place = TestArchive::new();
        std::fs::write(place.file(), []).unwrap();
        let archive = place.open().await.unwrap();
        let row = Mutation::PutConversation(conversation("c", 5));
        archive.commit(vec![row]).await.unwrap();
        drop(archive);
        assert_eq!(place.open().await.unwrap().conversations().await.unwrap().len(), 1);
    });
}

/// Once the log is moved into the file, the file alone has what was
/// written, and no longer what was deleted.
#[test]
fn a_settled_archive_has_everything_in_its_file() {
    block_on(async {
        let place = TestArchive::new();
        let archive = place.open().await.unwrap();
        let rows = ["a", "b"].map(|id| Mutation::PutConversation(conversation(id, 1)));
        archive.commit(rows.to_vec()).await.unwrap();
        let gone = Mutation::DeleteConversation(ConversationId::new("a"));
        archive.commit(vec![gone]).await.unwrap();
        assert!(!place.files()["archive.db-wal"].is_empty());
        archive.settle().await.unwrap();
        let files = place.files();
        assert!(files["archive.db-wal"].is_empty());

        // The file alone, as if the log was lost.
        let copy = TestArchive::with_key_of(&place).await;
        std::fs::write(copy.file(), &files["archive.db"]).unwrap();
        let there = copy.open().await.unwrap().conversations().await.unwrap();
        assert_eq!(there, [conversation("b", 1)]);
    });
}

/// While an archive is paused its files stay as they are. It can be read, and
/// what is to be written waits.
#[test]
fn a_paused_archive_is_only_read() {
    block_on(async {
        let place = TestArchive::new();
        let archive = Arc::new(place.open().await.unwrap());
        let write = |id| archive.commit(vec![Mutation::PutConversation(conversation(id, 1))]);
        write("a").await.unwrap();
        let paused = archive.pause().await.unwrap();
        let files = place.files();
        assert!(files["archive.db-wal"].is_empty());

        let mut later = write("b");
        assert!(later.as_mut().now_or_never().is_none());
        assert_eq!(archive.conversations().await.unwrap(), [conversation("a", 1)]);
        assert_eq!(place.files()["archive.db"], files["archive.db"]);
        assert!(place.files()["archive.db-wal"].is_empty());
        assert!(later.as_mut().now_or_never().is_none());

        drop(paused);
        later.await.unwrap();
        assert_eq!(archive.conversations().await.unwrap().len(), 2);

        // It stays open for as long.
        let paused = archive.pause().await.unwrap();
        drop(archive);
        assert_eq!(place.open().await.err().unwrap().code, codes::BUSY);
        drop(paused);
        place.open().await.unwrap();
    });
}

/// Set for the process that writes until it is killed: the archive's
/// directory, and its key in hexadecimal.
const DIR: &str = "USIR_TEST_ARCHIVE_DIR";
const KEY: &str = "USIR_TEST_ARCHIVE_KEY";

/// The system kills an app whenever it likes. What a commit has confirmed is
/// there afterwards, and of the commit that was running all or nothing: the
/// direct chats confirm a message to its sender after the commit.
#[test]
fn confirmed_commits_outlive_a_killed_app() {
    if let (Some(dir), Ok(key)) = (std::env::var_os(DIR), std::env::var(KEY)) {
        let config = ArchiveConfig {
            dir: dir.into(),
            key_name: TestArchive::KEY.to_owned(),
        };
        return block_on(write_until_killed(config, &key));
    }
    block_on(async {
        let place = TestArchive::new();
        let start = vec![Mutation::PutConversation(conversation("c", 0))];
        place.open().await.unwrap().commit(start).await.unwrap();
        let key = place.keys.get(TestArchive::KEY).await.unwrap().expect("the key");
        let key: String = key.expose().iter().map(|byte| format!("{byte:02x}")).collect();
        let c = ConversationId::new("c");
        let mut there = 0;
        for _ in 0..5 {
            let mut app = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "confirmed_commits_outlive_a_killed_app", "--nocapture"])
                .env(DIR, place.dir())
                .env(KEY, &key)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut confirmed = BufReader::new(app.stdout.take().unwrap())
                .lines()
                .filter_map(|line| line.unwrap().rsplit_once("confirmed ")?.1.parse::<usize>().ok());
            assert_eq!(confirmed.nth(59), Some(there + 60));
            app.kill().unwrap();
            app.wait().unwrap();
            let last = confirmed.last().unwrap_or(there + 60);

            let archive = place.open().await.unwrap();
            let messages = archive
                .messages(&c, Window::Latest { limit: usize::MAX })
                .await
                .unwrap();
            there = messages.len();
            assert!((last..=last + 1).contains(&there), "{last} confirmed, {there} there");
            assert_eq!(archive.unread(&c).await.unwrap(), u32::try_from(there).unwrap());
        }
    });
}

/// Adds one message after the other, and says so after each commit.
async fn write_until_killed(config: ArchiveConfig, key: &str) {
    let keys = MemorySecretStore::default();
    let key: Vec<u8> = (0..key.len() / 2)
        .map(|n| u8::from_str_radix(&key[2 * n..2 * n + 2], 16).unwrap())
        .collect();
    keys.put(&config.key_name, SecretBytes::new(key)).await.unwrap();
    let archive = SqlArchive::open(&config, &keys, Arc::new(SeededRng::new(1)))
        .await
        .unwrap();
    let c = ConversationId::new("c");
    let body = "long enough for the log to move into the file now and then ".repeat(100);
    for number in archive.unread(&c).await.unwrap() + 1..=u32::MAX {
        let commit = archive.commit(vec![
            Mutation::InsertMessage(message("c", &format!("m{number}"), i64::from(number), &body)),
            Mutation::SetUnread {
                conversation: c.clone(),
                count: number,
            },
        ]);
        commit.await.unwrap();
        println!("confirmed {number}");
    }
}
