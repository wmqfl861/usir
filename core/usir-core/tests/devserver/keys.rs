// SPDX-License-Identifier: AGPL-3.0-only

//! Signing up and logging in with a key identity (WP4), from the 12 words to
//! the account: with the real parts, as in [`account`](super::account). What
//! can go wrong in between is tested with fakes (`src/login/key/tests.rs`,
//! `src/account/key/tests.rs`).

use std::path::PathBuf;

use usir_core::KeyBackup;
use usir_core::account::{Account, LoginIdentity, Phase, Reason};
use usir_core::backup_files::BackupFile;
use usir_core::login::Logins;
use usir_security::mnemonic::{self, Language};
use usir_security::stored_key::{StoredKey, codes};
use usir_testkit::block_on;
use usir_types::ErrorKind;
use usir_types::error_codes::USIR_AUTH_KEY_NOT_REGISTERED;
use usir_types::identity::MnemonicLanguage;

use super::account::{Phone, devices_of, eventually, has_note, stands, take_note};
use super::*;

pub(super) const PASSWORD: &str = "a boat on the lake";

pub(super) fn logins(account: &Account, server: &Arc<SynapseHarness>) -> Logins {
    Logins::new(account, server.clone(), Arc::new(SystemClock))
}

/// Makes a key on the phone of `account`, and a backup of it: its words, and
/// a file on `path`.
pub(super) async fn new_key(account: &Account, server_name: &str, path: PathBuf) -> (UserId, String) {
    let language = MnemonicLanguage::ChineseSimplified;
    let key = account.create_key(server_name, language).await.unwrap();
    let backup = KeyBackup::new(Arc::new(account.clone()), Arc::new(SystemClock), Arc::new(OsRng));
    let words = back_up(&backup, &key, path).await;
    (key.user_id().clone(), words)
}

/// The user makes both backups of `key`, a new one, and gets its words.
pub(super) async fn back_up(backup: &KeyBackup, key: &StoredKey, path: PathBuf) -> String {
    let key = key.public_key();
    let words = backup.words(&key).await.unwrap();
    let places = backup.quiz(&key).await.unwrap();
    let answer: Vec<_> = places.iter().map(|place| words[place - 1].clone()).collect();
    assert!(backup.answer_quiz(&key, &answer).await.unwrap());
    backup.save_file(&key, path, PASSWORD).await.unwrap();
    words.join(" ")
}

/// The user of `old` stops `new`, which hears that its device is gone.
async fn stop_takeover(old: &Logins, new: &Account) {
    let login = new.state().login.unwrap();
    assert!(old.remove_device(&login.device_id).await.unwrap().is_none());
    let refusal = login.server.takeover().await.unwrap_err();
    new.refused(&login.device_id, &refusal).await;
}

#[test]
fn a_key_made_on_the_phone_is_an_account_on_every_phone() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let name = server.address.name.clone();
        let (old_phone, new_phone) = (Phone::new(&server), Phone::new(&server));
        let file = old_phone.dir.path().join("key.usir");
        let old = old_phone.open().await;
        let (user, words) = new_key(&old, &name, file.clone()).await;
        let nobody = logins(&old, &server);
        let early = nobody.log_in_with_key(StoredKey::from_mnemonic(&words, &name).unwrap());
        assert_eq!(early.await.unwrap_err().kind, ErrorKind::Conflict);
        drop((nobody, old));

        // The app was closed before the account was there.
        let old = old_phone.open().await;
        let on_old = logins(&old, &server);
        let puzzle = on_old.prepare_human_check(&name, LoginMethod::Key).await.unwrap();
        puzzle.solved().await.unwrap();
        on_old.register_key(None).await.unwrap();
        assert_eq!(stands(&old.state()), (Phase::SignedIn, None));
        assert_eq!(old.state().account.unwrap().user_id, user);
        assert_eq!(old.login_identity().await.unwrap(), Some(LoginIdentity::Key));
        take_note(&old).await;

        // The new phone has the words, and at first the old one does not let
        // it have the account.
        let new = new_phone.open().await;
        let on_new = logins(&new, &server);
        let key = StoredKey::from_mnemonic(&words, &name).unwrap();
        on_new.log_in_with_key(key).await.unwrap();
        assert_eq!(stands(&new.state()), (Phase::TakeoverPending, None));
        assert_eq!(devices_of(&old.state()).await.len(), 2);
        stop_takeover(&on_old, &new).await;
        let on_server = old.state().login.unwrap().server;
        assert_eq!(on_server.takeover().await.unwrap(), None);
        assert_eq!(stands(&new.state()), (Phase::SignedOut, Some(Reason::TakeoverEnded)));
        let waiting = new.waiting_key().await.unwrap().unwrap();
        assert!(*waiting.user_id() == user && !waiting.is_new());
        on_new.register_key(None).await.unwrap();
        assert_eq!(stands(&new.state()), (Phase::TakeoverPending, None));
        new.complete_takeover().await.unwrap();
        assert_eq!(stands(&new.state()), (Phase::SignedIn, None));
        assert_eq!(devices_of(&new.state()).await.len(), 1);

        // The old one hears of it, and the key that it still has is no way
        // back. The file is.
        let login = old.state().login.unwrap();
        let refusal = login.server.takeover().await.unwrap_err();
        old.refused(&login.device_id, &refusal).await;
        drop(login);
        assert_eq!(stands(&old.state()), (Phase::ReadOnly, Some(Reason::DeviceGone)));
        assert_eq!(
            on_old.log_in_again_with_key().await.unwrap_err().kind,
            ErrorKind::NotFound
        );
        let file = BackupFile::open(file, PASSWORD).await.unwrap();
        assert_eq!(file.front().user_id, user);
        let key = StoredKey::from_backup(file.front()).unwrap();
        on_old.log_in_with_key(key).await.unwrap();
        old.complete_takeover().await.unwrap();
        assert_eq!(stands(&old.state()), (Phase::SignedIn, None));
        assert!(has_note(&old).await);
        eventually("an earlier device stays on the phone", async || {
            old_phone.places() == (1, 1)
        })
        .await;
    });
}

/// The clock of a phone that nobody has set right.
struct WrongClock;

#[async_trait]
impl Clock for WrongClock {
    fn now(&self) -> Timestamp {
        Timestamp::from_millis(SystemClock.now().as_millis() + 11 * 60_000)
    }

    async fn sleep(&self, duration: Duration) {
        SystemClock.sleep(duration).await;
    }
}

#[test]
fn the_server_tells_when_the_clock_is_wrong() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let name = server.address.name.clone();
        let phone = Phone::new(&server);
        let account = phone.open().await;
        new_key(&account, &name, phone.dir.path().join("key.usir")).await;
        let wrong = Logins::new(&account, server.clone(), Arc::new(WrongClock));
        let refused = wrong.register_key(None).await.unwrap_err();
        assert_eq!(refused.code, codes::CLOCK_WRONG, "{refused}");
        assert_eq!(stands(&account.state()), (Phase::SignedOut, None));

        // It is set, and the key is still there.
        logins(&account, &server).register_key(None).await.unwrap();
        assert_eq!(stands(&account.state()), (Phase::SignedIn, None));
    });
}

#[test]
fn words_that_are_no_account_do_not_become_one() {
    block_on(async {
        let server = Arc::new(SynapseHarness::new().await);
        let phone = Phone::new(&server);
        let account = phone.open().await;
        let logins = logins(&account, &server);
        // As those of a wallet.
        let words = mnemonic::to_text(&IdentitySeed::generate(&OsRng), Language::English);
        for _ in 0..2 {
            let key = StoredKey::from_mnemonic(&words, &server.address.name).unwrap();
            let refused = logins.log_in_with_key(key).await.unwrap_err();
            assert_eq!(refused.code, USIR_AUTH_KEY_NOT_REGISTERED, "{refused}");
        }
        assert_eq!(stands(&account.state()), (Phase::SignedOut, None));
        assert_eq!(
            (phone.places(), account.waiting_key().await.unwrap().is_none()),
            ((0, 0), true)
        );
    });
}
