// SPDX-License-Identifier: AGPL-3.0-only

//! Files that are read as they were written, that others wrote, and that are
//! not whole.

use tempfile::TempDir;
use usir_security::backup::body::LineKind;
use usir_security::backup::codes;
use usir_security::mnemonic::{self, Language};
use usir_security::seed::IdentitySeed;
use usir_security::stored_key::StoredKey;
use usir_testkit::platform::SeededRng;
use usir_types::{ErrorKind, Timestamp};

use super::*;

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
        let record = serde_json::json!({ "key": n, "value": "x".repeat(1000) });
        assert!(writer.archive(LineKind::Record, record.as_object().unwrap()));
    }
    let path = dir.path().join("a.usir");
    fs::write(&path, writer.finish()).unwrap();
    path
}

async fn open(path: &Path) -> Result<BackupFile, UsirError> {
    BackupFile::open(path.to_owned(), PASSWORD).await
}

fn code<T>(result: Result<T, UsirError>) -> String {
    result.err().expect("an error").code
}

fn names(dir: &TempDir) -> Vec<String> {
    let entries = fs::read_dir(dir.path()).unwrap();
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
    file.check().await.unwrap();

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
        file.check().await.unwrap();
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
    file.check().await.unwrap();
    let mut changed = whole.clone();
    changed[whole.len() - 1000] ^= 1;
    for bytes in [&whole[..whole.len() / 2], &changed] {
        fs::write(&path, bytes).unwrap();
        for file in [&file, &open(&path).await.unwrap()] {
            assert!(!file.is_key_file());
            assert_eq!(code(file.check().await), codes::DAMAGED);
        }
    }
    // It can be read as often as it takes.
    fs::write(&path, &whole).unwrap();
    file.check().await.unwrap();
    fs::remove_file(&path).unwrap();
    assert_eq!(file.check().await.unwrap_err().kind, ErrorKind::NotFound);
}

#[test]
fn a_file_that_was_not_written_whole_does_not_stay() {
    let dir = tempfile::tempdir().unwrap();
    // No space left, whoever asks.
    #[cfg(target_os = "linux")]
    {
        let full = dir.path().join("full");
        std::os::unix::fs::symlink("/dev/full", &full).unwrap();
        // A link counts as a file that is there.
        assert_eq!(create(&full, b"x").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    }
    let missing = dir.path().join("missing").join("a.usir");
    assert_eq!(create(&missing, b"x").unwrap_err().kind(), io::ErrorKind::NotFound);
}
