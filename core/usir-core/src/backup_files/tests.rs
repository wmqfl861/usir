// SPDX-License-Identifier: AGPL-3.0-only

//! Files that are read as they were written, that others wrote, and that are
//! not whole.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use futures::{FutureExt as _, StreamExt as _};
use serde_json::json;
use tempfile::TempDir;
use usir_security::backup::body::LineKind;
use usir_security::backup::codes;
use usir_security::backup::import::Imported;
use usir_security::mnemonic::{self, Language};
use usir_security::seed::IdentitySeed;
use usir_security::stored_key::StoredKey;
use usir_store::{ArchiveConfig, SqlArchive};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{
    ArchiveRow, ConversationKind, ConversationRecord, FileOwner, FileRole, MessageRecord, Mutation,
};
use usir_types::{Archive, ConversationId, ErrorKind, MessageId, SecretBytes, SecretStore as _, Timestamp, UserId};

use super::*;
use crate::test_phone::eventually;

pub(crate) const PASSWORD: &str = "a boat on the lake";

/// What is in the key file of the key with this seed.
fn key_file() -> Front {
    let words = mnemonic::to_text(&IdentitySeed::from_bytes([7; 16]), Language::English);
    let key = StoredKey::from_mnemonic(&words, "fake.usir.test").unwrap();
    key.key_file(Timestamp::from_millis(1_800_000_000_000))
}

/// Writes a file with `front` and `records` records of the archive. Its
/// password takes less time than that of a real one.
pub(crate) fn write(dir: &TempDir, front: &Front, records: usize) -> PathBuf {
    let params = KdfParams::new(19_456, 2).unwrap();
    let password = Password::new(PASSWORD);
    let mut writer = BackupWriter::to_file(front, &password, params, &SeededRng::new(1)).unwrap();
    for n in 0..records {
        let record = json!({ "key": n, "value": "x".repeat(1000) });
        assert!(writer.archive(LineKind::Record, record.as_object().unwrap()));
    }
    let path = dir.path().join("a.usir");
    fs::write(&path, writer.finish()).unwrap();
    path
}

/// Puts a file with this content to a message.
pub(crate) async fn put_file(
    archive: &dyn Archive,
    conversation: &ConversationId,
    message: &str,
    role: FileRole,
    content: &[u8],
) {
    let mut writer = archive.create_file(None).await.unwrap();
    writer.write(content).await.unwrap();
    writer.finish().await.unwrap();
    let owner = FileOwner::Message {
        conversation: conversation.clone(),
        id: MessageId::new(message),
        role,
    };
    let id = writer.id().clone();
    archive.commit(vec![Mutation::PutFile { id, owner }]).await.unwrap();
}

async fn open(path: &Path) -> Result<BackupFile, UsirError> {
    BackupFile::open(path.to_owned(), PASSWORD).await
}

fn code<T>(result: Result<T, UsirError>) -> String {
    result.err().expect("an error").code
}

fn names(dir: &TempDir) -> Vec<String> {
    names_in(dir.path())
}

fn names_in(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test]
async fn a_key_file_is_written_once_and_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("key.usir");
    let rng: Arc<dyn Rng> = Arc::new(SeededRng::new(1));
    let weak = write_front(path.clone(), key_file(), "123456", Arc::clone(&rng)).await;
    assert_eq!(code(weak), codes::PASSWORD_WEAK);
    assert!(names(&dir).is_empty());
    write_front(path.clone(), key_file(), PASSWORD, Arc::clone(&rng))
        .await
        .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let file = open(&path).await.unwrap();
    assert!(file.is_key_file());
    assert_eq!(*file.front(), key_file());
    file.check(|_| Ok(())).await.unwrap();

    // What is there stays.
    let written = fs::read(&path).unwrap();
    let again = write_front(path.clone(), key_file(), PASSWORD, rng).await;
    assert_eq!(again.unwrap_err().kind, ErrorKind::Internal);
    assert_eq!(fs::read(&path).unwrap(), written);
    assert_eq!(names(&dir), ["key.usir"]);
}

#[tokio::test]
async fn a_backup_with_more_in_it_is_no_key_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut with_secret = key_file();
    with_secret.secrets.key_backup = Some("c2VjcmV0".to_owned().into());
    let mut without_key = key_file();
    without_key.identity = None;
    for (front, records) in [(key_file(), 1), (with_secret, 0), (without_key, 0)] {
        let path = write(&dir, &front, records);
        let file = open(&path).await.unwrap();
        assert!(!file.is_key_file());
        assert_eq!(*file.front(), front);
        file.check(|_| Ok(())).await.unwrap();
    }
    let path = write(&dir, &key_file(), 0);
    assert!(open(&path).await.unwrap().is_key_file());
}

#[tokio::test]
async fn a_file_that_cannot_be_read_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(&dir, &key_file(), 0);
    let whole = fs::read(&path).unwrap();
    let wrong = BackupFile::open(path.clone(), "a boot on the lake").await;
    assert_eq!(code(wrong), codes::WRONG_PASSWORD);
    let missing = open(&dir.path().join("b.usir")).await;
    assert_eq!(missing.err().unwrap().kind, ErrorKind::NotFound);
    let is_a_directory = open(dir.path()).await;
    assert_eq!(is_a_directory.err().unwrap().kind, ErrorKind::Internal);
    for (bytes, expected) in [
        (&b""[..], codes::NOT_A_BACKUP),
        (&b"some text"[..], codes::NOT_A_BACKUP),
        (&whole[..HEADER_BYTES - 1], codes::DAMAGED),
        (&whole[..HEADER_BYTES], codes::DAMAGED),
        (&whole[..whole.len() - 1], codes::DAMAGED),
    ] {
        fs::write(&path, bytes).unwrap();
        assert_eq!(code(open(&path).await), expected, "{} bytes", bytes.len());
    }
}

#[tokio::test]
async fn the_rest_of_a_file_is_only_read_when_it_is_checked() {
    let dir = tempfile::tempdir().unwrap();
    // Several chunks of 64 KiB.
    let path = write(&dir, &key_file(), 300);
    let whole = fs::read(&path).unwrap();
    let file = open(&path).await.unwrap();
    file.check(|_| Ok(())).await.unwrap();
    let mut changed = whole.clone();
    changed[whole.len() - 1000] ^= 1;
    for bytes in [&whole[..whole.len() / 2], &changed] {
        fs::write(&path, bytes).unwrap();
        for file in [&file, &open(&path).await.unwrap()] {
            assert!(!file.is_key_file());
            assert_eq!(code(file.check(|_| Ok(())).await), codes::DAMAGED);
        }
    }
    // It can be read as often as it takes.
    fs::write(&path, &whole).unwrap();
    file.check(|_| Ok(())).await.unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(file.check(|_| Ok(())).await.unwrap_err().kind, ErrorKind::NotFound);
}

fn chat() -> ConversationId {
    ConversationId::new("dm/!room:fake.usir.test")
}

/// An archive with more messages than are read or written at once, and all
/// else that there can be but files.
async fn full_archive() -> Arc<MemoryArchive> {
    let chat = chat();
    let mut mutations = vec![
        Mutation::SetSetting {
            key: "privacy.hide_ip".to_owned(),
            value: Some(json!(true)),
        },
        Mutation::SetRecord {
            module: "community".to_owned(),
            key: "space/!space:fake.usir.test".to_owned(),
            value: Some(b"the names in it".to_vec()),
        },
        Mutation::SetRecord {
            module: "dm".to_owned(),
            key: "known/@bob:fake.usir.test".to_owned(),
            value: Some(b"{}".to_vec()),
        },
        Mutation::PutConversation(ConversationRecord {
            id: chat.clone(),
            kind: ConversationKind::Direct,
            room_id: None,
            last_activity: Timestamp::from_millis(2_000),
            data: json!({ "peer": "@bob:fake.usir.test" }),
        }),
    ];
    mutations.extend((0..2_000).map(|n| {
        Mutation::PutMessage(MessageRecord {
            conversation: chat.clone(),
            id: MessageId::new(format!("message {n}")),
            sender: UserId::new("@bob:fake.usir.test"),
            timestamp: Timestamp::from_millis(n),
            event_id: None,
            content: json!({ "body": "x".repeat(1_000) }),
        })
    }));
    let archive = MemoryArchive::new();
    archive.commit(mutations).await.unwrap();
    Arc::new(archive)
}

/// What is in `archive` that a file brings to somebody who only reads it.
async fn to_be_read(archive: &dyn Archive) -> Vec<ArchiveRow> {
    let mut rows = archive.export(None, usize::MAX).await.unwrap();
    rows.retain(|row| match row {
        ArchiveRow::Setting { .. } | ArchiveRow::Unread { .. } => false,
        ArchiveRow::Record { module, .. } => module == "community",
        ArchiveRow::Conversation(_) | ArchiveRow::Message(_) => true,
    });
    rows
}

/// Writes everything in `archive` to `path`, and stops with an error once
/// `steps` of it are done.
async fn write_all(
    path: PathBuf,
    archive: Arc<dyn Archive>,
    steps: usize,
) -> Result<(Exported, Vec<Progress>), UsirError> {
    let heard = Mutex::new(Vec::new());
    let step = |progress| {
        let mut heard = heard.lock().unwrap();
        if heard.len() == steps {
            return Err(UsirError::closed("enough"));
        }
        heard.push(progress);
        Ok(())
    };
    let room_keys = futures::stream::iter((0..3).map(|n| Ok(json!({ "session_id": n })))).boxed();
    let rest = |writer| Export::new(writer, Some(room_keys), archive);
    let rng = Arc::new(SeededRng::new(1));
    let written = super::write(path, key_file(), Password::new(PASSWORD), rng, rest, step).await;
    Ok((written?, heard.into_inner().unwrap()))
}

#[tokio::test]
async fn a_backup_is_written_and_read_piece_by_piece() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.usir");
    let archive = full_archive().await;
    let (exported, heard) = write_all(path.clone(), archive.clone(), usize::MAX).await.unwrap();
    assert_eq!(
        exported,
        Exported {
            conversations: 1,
            messages: 2_000,
            room_keys: 3,
            ..Exported::default()
        }
    );
    let size = fs::metadata(&path).unwrap().len();
    let [first, .., last] = heard[..] else {
        panic!("{heard:?}")
    };
    assert_eq!((first.stage, first.done), (Stage::Keys, 0));
    assert_eq!((last.stage, last.done), (Stage::Messages, size));
    assert!(heard.is_sorted_by_key(|progress| progress.done));
    assert!(heard.iter().all(|progress| progress.total.is_none()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    let phone = tempfile::tempdir().unwrap();
    let file = open(&path).await.unwrap();
    let heard = Mutex::new(Vec::new());
    let step = |progress| {
        heard.lock().unwrap().push(progress);
        Ok(())
    };
    let read = file
        .read(phone.path(), Arc::new(SeededRng::new(2)), step)
        .await
        .unwrap();
    let heard = heard.into_inner().unwrap();
    let progress = |done| Progress {
        stage: Stage::Messages,
        done,
        total: Some(size),
    };
    assert_eq!(heard.first(), Some(&progress(HEADER_BYTES as u64)));
    assert_eq!(heard.last(), Some(&progress(size)));
    assert!(heard.len() > 3 && heard.is_sorted_by_key(|progress| progress.done));
    assert_eq!(read.user_id(), &key_file().user_id);
    assert_eq!((read.imported().messages, read.imported().damaged), (2_000, false));
    assert_eq!(to_be_read(&**read.archive()).await, to_be_read(&*archive).await);

    // Once more in a file, which has no keys.
    let again = dir.path().join("b.usir");
    let rng = Arc::new(SeededRng::new(3));
    let rest = |writer| read.export(writer);
    super::write(again.clone(), read.front(), Password::new(PASSWORD), rng, rest, |_| {
        Ok(())
    })
    .await
    .unwrap();
    let again = open(&again).await.unwrap();
    let without_keys = Front {
        identity: None,
        ..key_file()
    };
    assert_eq!(*again.front(), without_keys);
    let both = again
        .read(phone.path(), Arc::new(SeededRng::new(4)), |_| Ok(()))
        .await
        .unwrap();
    assert_eq!(names(&phone), ["reading"]);
    assert_eq!(fs::read_dir(phone.path().join("reading")).unwrap().count(), 2);
    assert_eq!(to_be_read(&**both.archive()).await, to_be_read(&*archive).await);

    drop((read, both));
    let is_empty = || fs::read_dir(phone.path().join("reading")).unwrap().next().is_none();
    eventually(is_empty).await;
}

/// They come last, and from there on it is known about how large the file
/// will be.
#[tokio::test]
async fn the_pictures_come_last() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.usir");
    let archive = full_archive().await;
    for (message, megabytes) in [("message 7", 3), ("message 9", 5)] {
        let (picture, small) = (vec![7; megabytes << 20], [8; 900]);
        put_file(&*archive, &chat(), message, FileRole::Picture, &picture).await;
        put_file(&*archive, &chat(), message, FileRole::Small, &small).await;
    }
    let (exported, heard) = write_all(path.clone(), archive, usize::MAX).await.unwrap();
    assert_eq!((exported.messages, exported.files, exported.left_out), (2_000, 2, 0));
    let size = fs::metadata(&path).unwrap().len();
    assert_eq!(heard.last().unwrap().done, size);
    let is_at_files = |progress: &Progress| progress.stage == Stage::Files;
    let (before, files) = heard.split_at(heard.iter().position(is_at_files).unwrap());
    assert_eq!(before.last().unwrap().stage, Stage::Messages);
    assert!(before.iter().all(|progress| progress.total.is_none()));
    assert!(files.len() > 5 && files.iter().all(is_at_files));
    for progress in files {
        let total = progress.total.unwrap();
        // The first bytes of a file may have come with the last messages, or
        // the end of these may not be a whole chunk yet.
        let is_about_right = (size - 70_000..size + (2 << 20)).contains(&total);
        assert!(total >= progress.done && is_about_right, "{progress:?}: {size}");
    }

    // Who reads it has the messages in an archive, and the pictures from the
    // file.
    let file = open(&path).await.unwrap();
    file.check(|_| Ok(())).await.unwrap();
    let heard = Mutex::new(Vec::new());
    let step = |progress: Progress| {
        assert_eq!(progress.total, Some(size));
        heard.lock().unwrap().push((progress.stage, progress.done));
        Ok(())
    };
    let read = file.read(dir.path(), Arc::new(SeededRng::new(2)), step);
    let read = read.await.unwrap();
    let imported = Imported {
        conversations: 1,
        messages: 2_000,
        files: 2,
        ..Imported::default()
    };
    assert_eq!(read.imported(), imported);
    let heard = heard.into_inner().unwrap();
    assert!(heard.is_sorted_by_key(|(_, done)| *done));
    assert!(heard.is_sorted_by_key(|(stage, _)| *stage == Stage::Files));
    assert_eq!(heard.last(), Some(&(Stage::Files, size)));
    assert!(read.archive().message_files(None, 10).await.unwrap().is_empty());
    let pictures = read.with_files().message_files(None, 10).await.unwrap();
    let mut sizes: Vec<_> = pictures.iter().filter_map(|file| file.size).collect();
    sizes.sort_unstable();
    assert_eq!(sizes, [900, 900, 3 << 20, 5 << 20]);
}

/// The user hears it before the disk is full, and can leave them out.
#[tokio::test]
async fn pictures_that_do_not_fit_are_not_begun() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.usir");
    let archive = full_archive().await;
    put_file(&*archive, &chat(), "message 7", FileRole::Picture, b"a picture").await;
    archive.claim_a_picture(1 << 60);
    let write = |export: fn(BackupWriter, Arc<dyn Archive>) -> Export| {
        let archive = archive.clone();
        let step = |progress: Progress| {
            assert!(progress.stage != Stage::Files && progress.total.is_none());
            Ok(())
        };
        let (rng, password) = (Arc::new(SeededRng::new(1)), Password::new(PASSWORD));
        let rest = move |writer| export(writer, archive);
        super::write(path.clone(), key_file(), password, rng, rest, step)
    };
    let refused = write(|writer, archive| Export::new(writer, None, archive));
    let refused = refused.await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Conflict);
    assert_eq!(refused.code, codes::FILES_DO_NOT_FIT);
    assert!(names(&dir).is_empty());

    let without = write(|writer, archive| Export::new(writer, None, archive).without_files());
    let exported = without.await.unwrap();
    assert_eq!((exported.messages, exported.files, exported.left_out), (2_000, 0, 0));
    open(&path).await.unwrap().check(|_| Ok(())).await.unwrap();
}

/// The files of the messages can be left out, and nothing else can.
#[test]
fn a_full_disk_says_what_did_not_fit() {
    let says = |stage, error| code(up_to(stage, Err::<(), _>(error)));
    let full = || UsirError::new(ErrorKind::Conflict, STORAGE_FULL, "the disk is full");
    assert_eq!(says(Stage::Keys, full()), STORAGE_FULL);
    assert_eq!(says(Stage::Messages, full()), STORAGE_FULL);
    assert_eq!(says(Stage::Files, full()), codes::FILES_DO_NOT_FIT);
    let gone = UsirError::internal("the disk is gone");
    assert_eq!(says(Stage::Files, gone.clone()), gone.code);
}

/// Nobody but the app that has it open can open what a file was read into.
#[tokio::test]
async fn the_key_of_what_is_read_is_kept_nowhere() {
    let dir = tempfile::tempdir().unwrap();
    let file = open(&write(&dir, &key_file(), 1)).await.unwrap();
    let read = file
        .read(dir.path(), Arc::new(SeededRng::new(2)), |_| Ok(()))
        .await
        .unwrap();
    let there = fs::read_dir(dir.path().join("reading"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    let copy = tempfile::tempdir().unwrap();
    for entry in fs::read_dir(there.path()).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), copy.path().join(entry.file_name())).unwrap();
    }
    drop(read);
    let config = ArchiveConfig {
        dir: copy.path().to_owned(),
        key_name: "archive".to_owned(),
    };
    let secrets = MemorySecretStore::new();
    let refused = SqlArchive::open(&config, &secrets, Arc::new(SeededRng::new(3))).await;
    assert_eq!(code(refused), usir_types::archive::codes::KEY_MISSING);
    secrets.put("archive", SecretBytes::new(vec![0; 32])).await.unwrap();
    assert!(
        SqlArchive::open(&config, &secrets, Arc::new(SeededRng::new(3)))
            .await
            .is_err()
    );
}

/// Whoever stops in between, or leaves, has nothing afterwards.
#[tokio::test]
async fn nothing_stays_of_what_was_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.usir");
    let archive = full_archive().await;
    for steps in [0, 1, 2] {
        let stopped = write_all(path.clone(), archive.clone(), steps).await;
        assert_eq!(stopped.unwrap_err().message, "enough", "{steps}");
        assert!(names(&dir).is_empty(), "{steps}");
    }
    let is_there = || path.exists();
    let mut left = Box::pin(write_all(path.clone(), archive.clone(), usize::MAX));
    assert!(left.as_mut().now_or_never().is_none());
    eventually(is_there).await;
    drop(left);
    eventually(|| !is_there()).await;

    put_file(&*archive, &chat(), "message 7", FileRole::Picture, &vec![7; 3 << 20]).await;
    write_all(path.clone(), archive, usize::MAX).await.unwrap();
    let file = open(&path).await.unwrap();
    let phone = tempfile::tempdir().unwrap();
    let is_empty = || !phone.path().join("reading").exists() || names_in(&phone.path().join("reading")).is_empty();
    let stopped_at = Mutex::new(Vec::new());
    for steps in 0.. {
        let left = Mutex::new(steps);
        let step = |progress: Progress| {
            let mut left = left.lock().unwrap();
            let Some(fewer) = usize::checked_sub(*left, 1) else {
                stopped_at.lock().unwrap().push(progress.stage);
                return Err(UsirError::closed("enough"));
            };
            *left = fewer;
            Ok(())
        };
        let read = file.read(phone.path(), Arc::new(SeededRng::new(5)), step).await;
        let read = read.map(|read| read.imported().files);
        eventually(is_empty).await;
        match read {
            Err(stopped) => assert_eq!(stopped.message, "enough", "{steps}"),
            Ok(files) => {
                assert_eq!(files, 1);
                break;
            }
        }
    }
    let stopped_at = stopped_at.into_inner().unwrap();
    assert!(
        stopped_at.ends_with(&[Stage::Messages, Stage::Messages, Stage::Files]),
        "{stopped_at:?}"
    );
    let rng: Arc<dyn Rng> = Arc::new(SeededRng::new(6));
    let mut left = Box::pin(file.read(phone.path(), rng.clone(), |_| Ok(())));
    while is_empty() {
        assert!(left.as_mut().now_or_never().is_none());
        tokio::task::yield_now().await;
    }
    drop(left);
    eventually(is_empty).await;

    // The file has to be there still.
    fs::remove_file(&path).unwrap();
    let gone = file.read(phone.path(), rng.clone(), |_| Ok(())).await;
    assert_eq!(gone.err().unwrap().kind, ErrorKind::NotFound);
    eventually(is_empty).await;
}

/// What comes before the damage can be read, and the user can be told that
/// something is missing.
#[tokio::test]
async fn a_damaged_file_is_read_as_far_as_it_goes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.usir");
    let archive = full_archive().await;
    write_all(path.clone(), archive.clone(), usize::MAX).await.unwrap();
    let whole = fs::read(&path).unwrap();
    let phone = tempfile::tempdir().unwrap();
    let mut before = 1;
    for part in [2, 3, 4] {
        fs::write(&path, &whole[..whole.len() / 4 * part - 10]).unwrap();
        let file = open(&path).await.unwrap();
        let read = file
            .read(phone.path(), Arc::new(SeededRng::new(2)), |_| Ok(()))
            .await
            .unwrap();
        let imported = read.imported();
        assert!(imported.damaged, "{part}");
        assert!((before..=2_000).contains(&imported.messages), "{part}: {imported:?}");
        before = imported.messages;
        let read = to_be_read(&**read.archive()).await;
        let all = to_be_read(&*archive).await;
        assert!(read.iter().all(|row| all.contains(row)), "{part}");
    }
}

#[tokio::test]
async fn what_is_left_of_a_file_goes_with_the_next_start() {
    let phone = tempfile::tempdir().unwrap();
    clear(phone.path()).await.unwrap();
    let left = phone.path().join("reading").join("0123456789abcdef");
    fs::create_dir_all(&left).unwrap();
    fs::write(left.join("archive.db"), b"x").unwrap();
    fs::write(phone.path().join("account.json"), b"{}").unwrap();
    clear(phone.path()).await.unwrap();
    assert_eq!(names(&phone), ["account.json"]);
}
