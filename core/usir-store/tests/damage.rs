// SPDX-License-Identifier: AGPL-3.0-only

//! What is left of an archive after the app was killed or the flash memory
//! lost a page.

mod common;

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::process::{Command, Stdio};

use common::{TestArchive, conversation, message};
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::block_on;
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{Mutation, Window, codes};
use usir_types::{Archive, ConversationId, ErrorKind, SecretBytes, SecretStore};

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
/// be read.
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
    let archive = SqlArchive::open(&config, &keys, &SeededRng::new(1)).await.unwrap();
    let c = ConversationId::new("c");
    let body = "long enough for the log to move into the file now and then ".repeat(100);
    for number in archive.unread(&c).await.unwrap() + 1.. {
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
