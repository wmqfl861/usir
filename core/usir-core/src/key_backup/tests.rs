// SPDX-License-Identifier: AGPL-3.0-only

//! The user writes the words down or saves a file, and shows that they have
//! it.

use std::fs;

use usir_security::backup::codes;
use usir_testkit::platform::SeededRng;
use usir_types::ErrorKind;
use usir_types::identity::MnemonicLanguage;

use super::*;
use crate::backup_files::tests::{PASSWORD, write};
use crate::test_phone::{KEY, NAME, Phone, World, from_words};

/// A phone with a new key, and its backup.
async fn new_key(world: &World) -> (Phone, Account, KeyBackup, IdentityPublicKey) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    let rng = Arc::new(SeededRng::new(5));
    let backup = KeyBackup::new(Arc::new(account.clone()), Arc::new(world.clock.clone()), rng);
    let key = make_key(&account).await;
    (phone, account, backup, key)
}

async fn make_key(account: &Account) -> IdentityPublicKey {
    let key = account.create_key(NAME, MnemonicLanguage::English).await;
    key.unwrap().public_key()
}

fn kind<T>(result: Result<T>) -> ErrorKind {
    result.err().expect("an error").kind
}

fn code<T>(result: Result<T>) -> String {
    result.err().expect("an error").code
}

/// The words at `places`, which count from 1.
fn words_at(words: &[String], places: &[usize]) -> Vec<String> {
    places.iter().map(|place| words[place - 1].clone()).collect()
}

#[tokio::test]
async fn whoever_has_the_words_can_say_some_of_them() {
    let world = World::new();
    let (_phone, _account, backup, new) = new_key(&world).await;
    let words = backup.words(&new).await.unwrap();
    assert_eq!(words.len(), 12);
    // Nothing was asked yet.
    let early = backup.answer_quiz(&new, &words[..3]).await;
    assert_eq!(kind(early), ErrorKind::InvalidInput);

    let places = backup.quiz(&new).await.unwrap();
    assert_eq!(places.len(), 3);
    assert_eq!(backup.quiz(&new).await.unwrap(), places);
    let right = words_at(&words, &places);
    for wrong_number in [&right[..2], &words[..4], &[]] {
        let refused = backup.answer_quiz(&new, wrong_number).await;
        assert_eq!(kind(refused), ErrorKind::InvalidInput);
    }
    // It still asks for the same.
    assert_eq!(backup.quiz(&new).await.unwrap(), places);

    // One is wrong: others are asked for, and none of the last ones.
    let mut wrong = right.clone();
    wrong.swap(0, 1);
    assert!(!backup.answer_quiz(&new, &wrong).await.unwrap());
    assert!(!backup.is_checked(&new).await.unwrap());
    let next = backup.quiz(&new).await.unwrap();
    assert!(next.iter().all(|place| !places.contains(place)), "{places:?} {next:?}");
    assert!(!backup.answer_quiz(&new, &right).await.unwrap());
    assert_eq!(*backup.words(&new).await.unwrap(), *words);

    let places = backup.quiz(&new).await.unwrap();
    let as_typed: Vec<_> = words_at(&words, &places)
        .iter()
        .map(|word| format!(" {} ", word.to_uppercase()))
        .collect();
    assert!(backup.answer_quiz(&new, &as_typed).await.unwrap());
    assert!(backup.is_checked(&new).await.unwrap());
    // Nothing shows them any more.
    assert_eq!(kind(backup.words(&new).await), ErrorKind::NotFound);
}

#[tokio::test]
async fn whoever_has_the_file_can_open_it() {
    let world = World::new();
    let (phone, account, backup, new) = new_key(&world).await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("key.usir");
    let weak = backup.save_file(&new, path.clone(), "12345678").await;
    assert_eq!(code(weak), codes::PASSWORD_WEAK);
    backup.save_file(&new, path.clone(), PASSWORD).await.unwrap();
    // That it is written says nothing about the user.
    assert!(!backup.is_checked(&new).await.unwrap());

    let whole = fs::read(&path).unwrap();
    let wrong = backup.check_file(&new, path.clone(), "a boot on the lake").await;
    assert_eq!(code(wrong), codes::WRONG_PASSWORD);
    let missing = backup.check_file(&new, dir.path().join("other"), PASSWORD).await;
    assert_eq!(kind(missing), ErrorKind::NotFound);
    fs::write(&path, &whole[..whole.len() - 1]).unwrap();
    let cut_short = backup.check_file(&new, path.clone(), PASSWORD).await;
    assert_eq!(code(cut_short), codes::DAMAGED);
    assert!(!backup.is_checked(&new).await.unwrap());

    // The file of another key.
    account.discard_key().await.unwrap();
    let other = make_key(&account).await;
    assert_ne!(other, new);
    fs::write(&path, &whole).unwrap();
    assert!(!backup.check_file(&other, path.clone(), PASSWORD).await.unwrap());
    assert!(!backup.is_checked(&other).await.unwrap());

    let path = dir.path().join("second.usir");
    backup.save_file(&other, path.clone(), PASSWORD).await.unwrap();
    assert!(backup.check_file(&other, path, PASSWORD).await.unwrap());
    assert!(backup.is_checked(&other).await.unwrap());
    // It is kept like the key itself.
    drop(backup);
    phone.close(account).await;
    let account = phone.open().await;
    assert!(account.waiting_key().await.unwrap().unwrap().is_backed_up());
}

#[tokio::test]
async fn a_whole_backup_will_do_if_all_of_it_can_be_read() {
    let world = World::new();
    let (_phone, account, backup, new) = new_key(&world).await;
    let front = account
        .waiting_key()
        .await
        .unwrap()
        .unwrap()
        .key_file(world.clock.now());
    let dir = tempfile::tempdir().unwrap();
    // Several chunks of 64 KiB.
    let path = write(&dir, &front, 300);
    let whole = fs::read(&path).unwrap();
    let mut changed = whole.clone();
    changed[whole.len() - 1000] ^= 1;
    fs::write(&path, changed).unwrap();
    let damaged = backup.check_file(&new, path.clone(), PASSWORD).await;
    assert_eq!(code(damaged), codes::DAMAGED);
    assert!(!backup.is_checked(&new).await.unwrap());
    fs::write(&path, whole).unwrap();
    assert!(backup.check_file(&new, path, PASSWORD).await.unwrap());
    assert!(backup.is_checked(&new).await.unwrap());
}

#[tokio::test]
async fn only_the_key_that_waits_has_a_backup_here() {
    let world = World::new();
    let (_phone, account, backup, new) = new_key(&world).await;
    let words = backup.words(&new).await.unwrap();
    let places = backup.quiz(&new).await.unwrap();
    let path = tempfile::tempdir().unwrap().path().join("key.usir");
    let nobody = from_words(KEY).public_key();
    let all_fail = async |of: &IdentityPublicKey| {
        assert_eq!(kind(backup.is_checked(of).await), ErrorKind::NotFound);
        assert_eq!(kind(backup.words(of).await), ErrorKind::NotFound);
        assert_eq!(kind(backup.quiz(of).await), ErrorKind::NotFound);
        let answer = words_at(&words, &places);
        assert_eq!(kind(backup.answer_quiz(of, &answer).await), ErrorKind::NotFound);
        let saved = backup.save_file(of, path.clone(), PASSWORD).await;
        assert_eq!(kind(saved), ErrorKind::NotFound);
        let checked = backup.check_file(of, path.clone(), PASSWORD).await;
        assert_eq!(kind(checked), ErrorKind::NotFound);
    };
    all_fail(&nobody).await;
    account.discard_key().await.unwrap();
    all_fail(&new).await;

    // The next one is asked for its own words.
    let next = make_key(&account).await;
    let early = backup.answer_quiz(&next, &words_at(&words, &places)).await;
    assert_eq!(kind(early), ErrorKind::InvalidInput);
    assert_ne!(backup.quiz(&next).await.unwrap(), places);
}
