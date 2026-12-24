// SPDX-License-Identifier: AGPL-3.0-only

//! What only a storage can get wrong with the files of messages: what is left
//! of them after the app was killed or something on the storage was damaged,
//! what others can read there, and what several do at once.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;

use common::{TestArchive, conversation, message};
use futures::FutureExt;
use serde_json::json;
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::block_on;
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{FileOwner, FileRecord, FileRole, FileWriter, Mutation, codes};
use usir_types::{Archive, ConversationId, ErrorKind, FileId, MessageId, Rng, SecretBytes, SecretStore};

/// What stands in the file of the message with this number.
fn content(number: usize) -> Vec<u8> {
    let mut content = vec![0; number * 37_123 % 500_000];
    SeededRng::new(number as u64).fill_bytes(&mut content);
    content
}

fn name(number: usize) -> String {
    format!("m{number}")
}

fn owner(number: usize) -> FileOwner {
    FileOwner::Message {
        conversation: ConversationId::new("c"),
        id: MessageId::new(name(number)),
        role: FileRole::Picture,
    }
}

fn put(id: &FileId, number: usize) -> Mutation {
    Mutation::PutFile {
        id: id.clone(),
        owner: owner(number),
    }
}

fn insert(number: usize) -> Mutation {
    Mutation::InsertMessage(message("c", &name(number), number as i64, "a picture"))
}

fn delete(number: usize) -> Mutation {
    Mutation::DeleteMessage {
        conversation: ConversationId::new("c"),
        id: MessageId::new(name(number)),
    }
}

/// Opens the archive and adds the messages with these numbers, if they are
/// not there.
async fn open(place: &TestArchive, numbers: std::ops::Range<usize>) -> SqlArchive {
    let archive = place.open().await.unwrap();
    let start = [Mutation::PutConversation(conversation("c", 0))].into_iter();
    archive
        .commit(start.chain(numbers.map(insert)).collect())
        .await
        .unwrap();
    archive
}

/// Adds the complete file of the message with this number.
async fn add(archive: &dyn Archive, number: usize) -> FileId {
    let content = content(number);
    let mut writer = archive.create_file(Some(content.len() as u64)).await.unwrap();
    writer.write(&content).await.unwrap();
    writer.finish().await.unwrap();
    archive.commit(vec![put(writer.id(), number)]).await.unwrap();
    writer.id().clone()
}

/// Begins the file of the message with this number, of which `len` bytes are
/// there.
async fn begin(archive: &dyn Archive, number: usize, len: usize) -> Box<dyn FileWriter> {
    let mut writer = archive.create_file(None).await.unwrap();
    writer.write(&content(number)[..len]).await.unwrap();
    archive.commit(vec![put(writer.id(), number)]).await.unwrap();
    writer
}

async fn read(archive: &dyn Archive, id: &FileId) -> usir_types::Result<Vec<u8>> {
    archive.open_file(id).await?.read_at(0, usize::MAX).await
}

/// The files of the messages up to this number, by the number.
async fn records(archive: &dyn Archive, numbers: usize) -> BTreeMap<usize, FileRecord> {
    let messages: Vec<_> = (0..numbers).map(|number| MessageId::new(name(number))).collect();
    let files = archive.files_of(&ConversationId::new("c"), &messages).await.unwrap();
    let number = |file: &FileRecord| (0..numbers).find(|number| owner(*number) == file.owner);
    files.into_iter().map(|file| (number(&file).unwrap(), file)).collect()
}

/// Closes the archive once it has done what it does after it was opened.
async fn close(archive: SqlArchive) {
    // Comes after the look at what is there.
    drop(archive.create_file(None).await.unwrap());
}

/// Everything that the archive says is there is, with nothing missing. Of the
/// files that are not complete there is a beginning, and somebody can go on
/// from there. And there is nothing besides.
async fn check(place: &TestArchive, numbers: usize) -> BTreeSet<usize> {
    let archive = place.open().await.unwrap();
    let files = records(&archive, numbers).await;
    let mut complete = BTreeSet::new();
    for (number, file) in &files {
        let content = content(*number);
        if file.size.is_some() {
            assert_eq!(file.size, Some(content.len() as u64));
            assert!(read(&archive, &file.id).await.unwrap() == content, "{number}");
            complete.insert(*number);
        } else {
            let there = read(&archive, &file.id).await.unwrap();
            assert!(content.starts_with(&there), "{number}");
            let mut writer = archive.resume_file(&file.id).await.unwrap();
            assert_eq!(writer.size(), there.len() as u64);
            writer.write(&content[there.len()..]).await.unwrap();
            writer.finish().await.unwrap();
            assert!(read(&archive, &file.id).await.unwrap() == content, "{number}");
        }
    }
    close(archive).await;
    let names: Vec<_> = place.contents().into_keys().collect();
    let mut expected: Vec<_> = files.values().map(|file| file.id.to_string()).collect();
    expected.sort();
    assert_eq!(names, expected);
    complete
}

#[test]
fn nothing_on_the_storage_says_what_is_there() {
    block_on(async {
        let place = TestArchive::new();
        let archive = open(&place, 0..2).await;
        let words = "both of us at the lake, ";
        let mut ids = Vec::new();
        for number in 0..2 {
            let mut writer = archive.create_file(None).await.unwrap();
            writer.write(words.repeat(4000).as_bytes()).await.unwrap();
            writer.finish().await.unwrap();
            let what = Mutation::SetFileNote {
                id: writer.id().clone(),
                module: "media".to_owned(),
                value: Some(json!({ "to": "mxc://a.usir.test/abc" })),
            };
            archive.commit(vec![put(writer.id(), number), what]).await.unwrap();
            ids.push(writer.id().to_string());
        }
        for text in [words, "mxc://", "media", "picture"] {
            place.assert_unreadable(text);
        }
        // The names say nothing either, and what is the same does not look so.
        let contents = place.contents();
        assert_eq!(
            contents.keys().cloned().collect::<BTreeSet<_>>(),
            ids.iter().cloned().collect()
        );
        assert!(
            ids.iter()
                .all(|id| id.len() == 32 && id.chars().all(|c| c.is_ascii_hexdigit()))
        );
        assert_ne!(contents[&ids[0]][..100], contents[&ids[1]][..100]);
        drop(archive);
        place.assert_unreadable(words);
    });
}

/// Whatever the app has come to when it is killed: what is complete stays, and
/// what is not goes on or away.
#[test]
fn the_app_is_killed_after_any_step() {
    block_on(async {
        let place = TestArchive::new();
        let archive = open(&place, 0..4).await;
        let killed_now = async |step: &str, expected: &[usize]| {
            let complete = check(&place.copy().await, 4).await;
            assert_eq!(complete.into_iter().collect::<Vec<_>>(), expected, "{step}");
        };
        killed_now("nothing", &[]).await;
        let mut writer = archive.create_file(None).await.unwrap();
        killed_now("a new file", &[]).await;
        writer.write(&content(1)[..30_000]).await.unwrap();
        killed_now("half of one", &[]).await;
        writer.write(&content(1)[30_000..]).await.unwrap();
        writer.finish().await.unwrap();
        killed_now("one that belongs to nothing", &[]).await;
        archive.commit(vec![put(writer.id(), 1)]).await.unwrap();
        killed_now("one of a message", &[1]).await;

        let mut writer = begin(&archive, 9 - 7, 0).await;
        killed_now("a new one of a message", &[1]).await;
        writer.write(&content(2)).await.unwrap();
        killed_now("almost another one", &[1]).await;
        writer.finish().await.unwrap();
        killed_now("another one", &[1, 2]).await;

        drop(begin(&archive, 3, 100_000).await);
        killed_now("one that nobody writes", &[1, 2]).await;
        archive.commit(vec![delete(1), delete(3)]).await.unwrap();
        killed_now("two that are gone", &[2]).await;
        // It was killed before it came to that.
        let mut contents = place.contents();
        contents.insert("0123456789abcdef".to_owned(), vec![1; 100]);
        let copy = place.copy().await;
        copy.put_contents(&contents);
        assert_eq!(check(&copy, 4).await, BTreeSet::from([2]));
        let deleted = Mutation::DeleteConversation(ConversationId::new("c"));
        archive.commit(vec![deleted]).await.unwrap();
        killed_now("everything is gone", &[]).await;
    });
}

/// Set for the process that writes until it is killed: the archive's
/// directory, and its key in hexadecimal.
const DIR: &str = "USIR_TEST_ARCHIVE_DIR";
const KEY: &str = "USIR_TEST_ARCHIVE_KEY";

/// The system kills an app whenever it likes, also in the middle of a step.
#[test]
fn complete_files_outlive_a_killed_app() {
    if let (Some(dir), Ok(key)) = (std::env::var_os(DIR), std::env::var(KEY)) {
        let config = ArchiveConfig {
            dir: dir.into(),
            key_name: TestArchive::KEY.to_owned(),
        };
        return block_on(write_until_killed(config, &key));
    }
    block_on(async {
        let place = TestArchive::new();
        drop(open(&place, 0..1).await);
        let key = place.keys.get(TestArchive::KEY).await.unwrap().expect("the key");
        let key: String = key.expose().iter().map(|byte| format!("{byte:02x}")).collect();
        for round in 0..4 {
            let mut app = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "complete_files_outlive_a_killed_app", "--nocapture"])
                .env(DIR, place.dir())
                .env(KEY, &key)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut confirmed = BufReader::new(app.stdout.take().unwrap())
                .lines()
                .filter_map(|line| line.unwrap().rsplit_once("confirmed ")?.1.parse::<usize>().ok());
            assert!(confirmed.nth(10 + round).is_some());
            app.kill().unwrap();
            app.wait().unwrap();
            let last = confirmed.last().unwrap_or(0);

            let numbers = last.max(1000) + 2;
            let before = records(&place.open().await.unwrap(), numbers).await;
            let complete = check(&place, numbers).await;
            let newest = *before.keys().last().unwrap();
            assert!((last..=last + 1).contains(&newest) || last == 0, "{last} {newest}");
            // All of the last ones, but perhaps for the newest.
            let expected = newest.saturating_sub(KEPT - 2).max(1)..newest;
            assert!(
                expected.clone().all(|number| complete.contains(&number)),
                "{expected:?}"
            );
        }
    });
}

/// So many messages [`write_until_killed`] leaves there.
const KEPT: usize = 5;

/// Adds messages with a file each, says so when that is complete, and deletes
/// what came long ago.
async fn write_until_killed(config: ArchiveConfig, key: &str) {
    let keys = MemorySecretStore::default();
    let key: Vec<u8> = (0..key.len() / 2)
        .map(|n| u8::from_str_radix(&key[2 * n..2 * n + 2], 16).unwrap())
        .collect();
    keys.put(&config.key_name, SecretBytes::new(key)).await.unwrap();
    // Another one each time: no two files have the same name.
    let seed = u64::from(std::process::id());
    let archive = SqlArchive::open(&config, &keys, Arc::new(SeededRng::new(seed)))
        .await
        .unwrap();
    let c = ConversationId::new("c");
    for number in archive.unread(&c).await.unwrap() + 1..=u32::MAX {
        let count = Mutation::SetUnread {
            conversation: c.clone(),
            count: number,
        };
        let number = number as usize;
        let mut writer = archive.create_file(None).await.unwrap();
        archive
            .commit(vec![insert(number), put(writer.id(), number), count])
            .await
            .unwrap();
        for piece in content(number).chunks(100_000) {
            writer.write(piece).await.unwrap();
        }
        writer.finish().await.unwrap();
        println!("confirmed {number}");
        if number > KEPT {
            archive.commit(vec![delete(number - KEPT)]).await.unwrap();
        }
    }
}

/// Whoever reads a file gets what was written there, or hears that it is
/// damaged. All others can still be read.
#[test]
fn a_damaged_file_is_reported() {
    block_on(async {
        let place = TestArchive::new();
        let archive = open(&place, 0..4).await;
        let (id, other) = (add(&archive, 3).await, add(&archive, 2).await);
        let path = place.contents_dir().join(id.as_str());
        let whole = fs::read(&path).unwrap();
        let mut changed = whole.clone();
        changed[70_000] ^= 1;
        let last = &whole[..whole.len() - 1];
        for damaged in [Some(&changed[..]), Some(last), Some(&[]), None] {
            match damaged {
                Some(damaged) => fs::write(&path, damaged).unwrap(),
                None => fs::remove_file(&path).unwrap(),
            }
            let err = read(&archive, &id).await.unwrap_err();
            assert_eq!(
                (err.kind, err.code.as_str()),
                (ErrorKind::Internal, codes::FILE_DAMAGED)
            );
            assert!(read(&archive, &other).await.unwrap() == content(2));
        }
        // It is still there for the archive, until somebody deletes it.
        assert_eq!(records(&archive, 4).await.len(), 2);
        close(archive).await;
        assert_eq!(records(&place.open().await.unwrap(), 4).await.len(), 2);
        fs::write(&path, &whole).unwrap();
        assert!(read(&place.open().await.unwrap(), &id).await.unwrap() == content(3));
    });
}

/// The archive only throws away what it knows that nobody needs. Whatever page
/// of the database is lost, no file goes with it.
#[test]
fn a_damaged_database_costs_no_file() {
    block_on(async {
        let place = TestArchive::new();
        let archive = open(&place, 0..4).await;
        for number in 1..4 {
            add(&archive, number).await;
        }
        close(archive).await;
        let (database, contents) = (fs::read(place.file()).unwrap(), place.contents());
        assert_eq!(contents.len(), 3);
        let mut left_behind = contents.clone();
        left_behind.insert("left-behind".to_owned(), vec![0; 10]);
        let (mut thrown_away, mut kept) = (0, 0);
        for page in 0..database.len() / 4096 {
            let copy = TestArchive::with_key_of(&place).await;
            let mut damaged = database.clone();
            damaged[page * 4096 + 2000] ^= 1;
            fs::write(copy.file(), damaged).unwrap();
            copy.put_contents(&left_behind);
            if let Ok(archive) = copy.open().await {
                close(archive).await;
            }
            let mut there = copy.contents();
            match there.remove("left-behind") {
                Some(_) => kept += 1,
                None => thrown_away += 1,
            }
            assert!(there == contents, "{page}");
        }
        assert!(thrown_away > 0 && kept > 0, "{thrown_away} {kept}");
    });
}

/// However many files go at once, none of them stays on the storage.
#[test]
fn a_long_conversation_goes_with_all_its_files() {
    block_on(async {
        const FILES: usize = 150;
        let place = TestArchive::new();
        let archive = open(&place, 0..FILES + 1).await;
        let mut there = Vec::new();
        for number in 0..FILES {
            let mut writer = archive.create_file(None).await.unwrap();
            writer.finish().await.unwrap();
            there.push(put(writer.id(), number));
        }
        archive.commit(there).await.unwrap();
        assert_eq!(place.contents().len(), FILES);
        let clear = Mutation::ClearFiles {
            conversation: ConversationId::new("c"),
            role: FileRole::Picture,
        };
        assert_eq!(archive.commit(vec![clear]).await.unwrap().len(), FILES);
        drop(archive);
        assert!(place.contents().is_empty());
    });
}

/// Whoever waits for something can give up at any moment, for one because the
/// user goes to another page.
#[test]
fn a_dropped_call_ends_its_writer() {
    block_on(async {
        let place = TestArchive::new();
        let archive = open(&place, 0..10).await;
        let long = content(9);
        assert!(long.len() > 300_000);
        let mut writer = begin(&archive, 9, 0).await;
        assert!(writer.write(&long).now_or_never().is_none());
        assert!(writer.write(b"more").await.is_err());
        assert!(writer.finish().await.is_err());
        let id = writer.id().clone();
        let mut again = archive.resume_file(&id).await.unwrap();
        drop(writer);
        let there = usize::try_from(again.size()).unwrap();
        assert!(there > 0 && there < long.len());
        again.write(&long[there..]).await.unwrap();
        assert!(again.finish().now_or_never().is_none());
        drop(again);
        // It may have become complete all the same.
        if let Ok(mut writer) = archive.resume_file(&id).await {
            let there = usize::try_from(writer.size()).unwrap();
            writer.write(&long[there..]).await.unwrap();
            writer.finish().await.unwrap();
        }
        assert!(read(&archive, &id).await.unwrap() == long);

        let mut writer = archive.create_file(None).await.unwrap();
        assert!(writer.write(&long).now_or_never().is_none());
        drop(writer);
        assert!(archive.create_file(None).now_or_never().is_none());
        close(archive).await;
        assert_eq!(place.contents().into_keys().collect::<Vec<_>>(), [id.to_string()]);
    });
}

/// The archive can be closed while somebody still has a file of it. Nothing
/// hangs, and nothing is lost that was complete.
#[test]
fn whoever_has_a_file_does_not_keep_the_archive_open() {
    block_on(async {
        let place = TestArchive::new();
        let archive = open(&place, 0..10).await;
        let id = add(&archive, 1).await;
        let reader = archive.open_file(&id).await.unwrap();
        let mut writers = [
            begin(&archive, 9, 200_000).await,
            archive.create_file(None).await.unwrap(),
        ];
        drop(archive);
        let archive = place.open().await.unwrap();
        for writer in &mut writers {
            assert!(writer.write(&[1; 300_000]).await.is_err());
            assert!(writer.finish().await.is_err());
        }
        drop(writers);
        assert!(reader.read_at(0, 1).await.is_err());
        close(archive).await;
        assert_eq!(check(&place, 10).await, BTreeSet::from([1]));
    });
}

/// What is known beforehand not to fit is not even begun.
#[test]
fn a_file_that_is_too_large_is_refused() {
    block_on(async {
        let place = TestArchive::new();
        let archive = open(&place, 0..2).await;
        for size in [u64::MAX, 1 << 60] {
            let err = archive.create_file(Some(size)).await.err().unwrap();
            assert_eq!(
                (err.kind, err.code.as_str()),
                (ErrorKind::Conflict, codes::STORAGE_FULL)
            );
        }
        add(&archive, 1).await;
        close(archive).await;
        assert_eq!(place.contents().len(), 1);
    });
}

/// Whoever only looks something up reads files as well, and nothing more.
#[test]
fn a_look_reads_files_and_leaves_them() {
    block_on(async {
        let place = TestArchive::new();
        let archive = open(&place, 0..10).await;
        let id = add(&archive, 1).await;
        let writer = begin(&archive, 9, 300_000).await;
        let nothings = archive.create_file(None).await.unwrap();
        let before = place.contents();

        let look = place.open_to_read().await.unwrap().unwrap();
        assert!(read(&look, &id).await.unwrap() == content(1));
        let there = read(&look, writer.id()).await.unwrap();
        assert!(!there.is_empty() && content(9).starts_with(&there));
        let unknown = look.open_file(nothings.id()).await.err().unwrap();
        assert_eq!(unknown.kind, ErrorKind::NotFound);
        for refused in [look.create_file(None).await, look.resume_file(writer.id()).await] {
            assert_eq!(refused.err().unwrap().kind, ErrorKind::Unsupported);
        }
        drop(look);
        assert!(place.contents() == before);
    });
}

/// While the archive is paused files can be read and written; what says that
/// one is complete waits.
#[test]
fn a_paused_archive_takes_files() {
    block_on(async {
        let place = TestArchive::new();
        let archive = Arc::new(open(&place, 0..10).await);
        let mut writer = begin(&*archive, 9, 0).await;
        let id = add(&*archive, 1).await;
        let paused = archive.pause().await.unwrap();
        writer.write(&content(9)).await.unwrap();
        assert!(read(&*archive, &id).await.unwrap() == content(1));
        let mut finish = writer.finish();
        assert!(finish.as_mut().now_or_never().is_none());
        assert_eq!(records(&*archive, 10).await[&9].size, None);
        drop(paused);
        finish.await.unwrap();
        assert!(records(&*archive, 10).await[&9].size.is_some());
    });
}

/// Files come and go while others are written and read, and in the end those
/// are there that belong to something.
#[test]
fn everybody_works_at_once() {
    const EACH: usize = 12;
    let place = TestArchive::new();
    let archive = Arc::new(block_on(open(&place, 0..4 * EACH)));
    let write = |first: usize| {
        let archive = Arc::clone(&archive);
        thread::spawn(move || {
            block_on(async {
                for number in (first..4 * EACH).step_by(4) {
                    let content = content(number);
                    let mut writer = begin(&*archive, number, content.len() / 2).await;
                    let id = writer.id().clone();
                    if number % 3 == 0 {
                        drop(writer);
                        writer = archive.resume_file(&id).await.unwrap();
                    }
                    let there = usize::try_from(writer.size()).unwrap();
                    writer.write(&content[there..]).await.unwrap();
                    // Somebody else deletes the message in the same moment.
                    if number % 5 == 0 {
                        let deleted = archive.commit(vec![delete(number)]);
                        let (finished, deleted) = futures::join!(writer.finish(), deleted);
                        deleted.unwrap();
                        assert!(finished.is_ok_and(|()| number > 0) || archive.open_file(&id).await.is_err());
                    } else {
                        writer.finish().await.unwrap();
                        assert!(read(&*archive, &id).await.unwrap() == content, "{number}");
                    }
                }
            });
        })
    };
    let threads: Vec<_> = (0..4).map(write).collect();
    for thread in threads {
        thread.join().unwrap();
    }
    block_on(async {
        close(Arc::into_inner(archive).unwrap()).await;
        let there = check(&place, 4 * EACH).await;
        assert_eq!(there, (0..4 * EACH).filter(|number| number % 5 != 0).collect());
    });
}

/// What comes right after the archive was opened is not taken for something
/// that an earlier run left behind.
#[test]
fn new_files_are_not_left_behind() {
    block_on(async {
        let place = TestArchive::new();
        for number in 1..15 {
            let archive = open(&place, number..number + 1).await;
            fs::write(place.contents_dir().join("left-behind"), []).ok();
            add(&archive, number).await;
        }
        assert_eq!(check(&place, 15).await.len(), 14);
    });
}
