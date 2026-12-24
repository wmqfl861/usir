// SPDX-License-Identifier: AGPL-3.0-only

//! Key identities, from what the app calls to the session that it hears of.

use usir_core::backup_files;
use usir_security::backup::body::{BackupSecrets, Front};
use usir_security::backup::codes as backup_codes;
use usir_security::stored_key::codes as key_codes;
use usir_types::error_codes::{USIR_AUTH_INVITE_CODE_REQUIRED, USIR_AUTH_KEY_NOT_REGISTERED};
use usir_types::identity::codes as identity_codes;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{UserId, UsirError};

use super::security::nobody;
use super::settings::shows;
use super::*;
use crate::api::auth::MnemonicLanguage;
use crate::api::backup::{BackupApi, BackupInfo, BackupOrigin};
use crate::api::security::{
    EncryptionState, KeyBackupCheck, KeyReplacement, NewKey, RecoveryState, SecurityAlert, SecurityApi, SecurityState,
};

const PASSWORD: &str = "a boat on the lake";

impl Phone {
    async fn new_key(&self) -> NewKey {
        let language = MnemonicLanguage::English;
        self.auth
            .create_key_identity(SERVER.to_owned(), language)
            .await
            .unwrap()
    }

    /// Makes a key identity on this phone and signs up with it. Gives its
    /// words.
    pub(crate) async fn sign_up(&self) -> Vec<String> {
        let key = self.new_key().await;
        let words = key.words().await.unwrap();
        let answer = words_at(&words, &key.quiz().await.unwrap());
        assert!(key.answer_quiz(answer).await.unwrap());
        self.auth.register_key_identity(None).await.unwrap();
        words
    }

    async fn log_in_with(&self, words: &str) -> Result<(), UsirError> {
        self.auth
            .log_in_with_mnemonic(SERVER.to_owned(), words.to_owned())
            .await
    }

    pub(crate) fn backup(&self) -> BackupApi {
        BackupApi::new(self.core.clone())
    }

    /// A path on this phone.
    pub(crate) fn file(&self, name: &str) -> String {
        self._dir.path().join(name).to_string_lossy().into_owned()
    }
}

/// The words at `places`, which count from 1.
fn words_at(words: &[String], places: &[u32]) -> Vec<String> {
    places.iter().map(|place| words[*place as usize - 1].clone()).collect()
}

/// Writes a backup of the account `user` that has no key in it, as that of
/// an account with an email address.
async fn write_without_key(path: &str, user: &str, world: &World) {
    let front = Front {
        user_id: UserId::new(user),
        created: world.clock.now(),
        identity: None,
        secrets: BackupSecrets::default(),
    };
    let rng = Arc::new(SeededRng::new(1));
    let written = backup_files::write_front(path.into(), front, PASSWORD, rng);
    written.await.unwrap();
}

fn code<T>(result: Result<T, UsirError>) -> String {
    result.err().expect("an error").code
}

#[tokio::test]
async fn a_key_identity_signs_up_and_comes_back_with_its_words() {
    let world = World::new();
    world.server.set_info(|info| info.invite_code_required = true);
    world.server.add_invite_code("welcome", 1);
    let old = world.phone().await;
    assert!(old.auth.unregistered_key_identity().await.unwrap().is_none());
    let key = old.new_key().await;
    let user = key.user_id();
    assert!(
        user.starts_with("@k") && user.ends_with(&format!(":{SERVER}")),
        "{user}"
    );
    assert_eq!((key.server_name(), key.registered()), (SERVER.to_owned(), false));
    let puzzle = old.auth.prepare_human_check(SERVER.to_owned(), auth::LoginMethod::Key);
    puzzle.await.unwrap().wait().await.unwrap();
    let too_early = old.auth.register_key_identity(None).await;
    assert_eq!(code(too_early), key_codes::BACKUP_UNCHECKED);

    let words = key.words().await.unwrap();
    assert_eq!(words.len(), 12);
    let places = key.quiz().await.unwrap();
    assert!(places.is_sorted() && places.len() == 3, "{places:?}");
    let mut wrong = words_at(&words, &places);
    wrong[2] = "zoo zoo".to_owned();
    assert!(!key.answer_quiz(wrong).await.unwrap());
    assert!(!key.backed_up().await.unwrap());
    let answer = words_at(&words, &key.quiz().await.unwrap());
    assert!(key.answer_quiz(answer).await.unwrap());
    assert!(key.backed_up().await.unwrap());
    assert_eq!(key.words().await.unwrap_err().kind, ErrorKind::NotFound);

    // After the app was closed it is still there.
    let same = old.auth.unregistered_key_identity().await.unwrap().unwrap();
    assert_eq!((same.user_id(), same.registered()), (user.clone(), false));
    assert!(same.backed_up().await.unwrap());
    let without_a_code = old.auth.register_key_identity(Some(String::new())).await;
    assert_eq!(code(without_a_code), USIR_AUTH_INVITE_CODE_REQUIRED);
    let invited = old.auth.register_key_identity(Some("welcome".to_owned()));
    invited.await.unwrap();
    old.hears(state(SessionPhase::SignedIn, Some(&user), None)).await;
    assert!(old.auth.login_identity().await.unwrap() == Some(auth::LoginIdentity::Key));
    assert!(old.auth.unregistered_key_identity().await.unwrap().is_none());
    assert_eq!(key.backed_up().await.unwrap_err().kind, ErrorKind::NotFound);

    let new = world.phone().await;
    let typed = words.join("\n").to_uppercase();
    new.log_in_with(&typed).await.unwrap();
    new.hears(state(SessionPhase::TakeoverPending, Some(&user), None)).await;
    new.auth.complete_takeover().await.unwrap();
    new.hears(state(SessionPhase::SignedIn, Some(&user), None)).await;

    let too_short = new.log_in_with(&words[1..].join(" ")).await;
    assert_eq!(code(too_short), identity_codes::MNEMONIC_WORD_COUNT);
}

#[tokio::test]
async fn a_key_that_waits_can_be_dropped() {
    let world = World::new();
    let phone = world.phone().await;
    let key = phone.new_key().await;
    let words = key.words().await.unwrap().join(" ");
    let language = MnemonicLanguage::ChineseSimplified;
    let second = phone.auth.create_key_identity(SERVER.to_owned(), language).await;
    assert_eq!(code(second), identity_codes::KEY_IDENTITY_EXISTS);
    let log_in = phone.log_in_with(&words).await;
    assert_eq!(code(log_in), identity_codes::KEY_IDENTITY_EXISTS);

    phone.auth.discard_key_identity().await.unwrap();
    phone.auth.discard_key_identity().await.unwrap();
    assert!(phone.auth.unregistered_key_identity().await.unwrap().is_none());
    assert_eq!(key.words().await.unwrap_err().kind, ErrorKind::NotFound);
    let log_in = phone.log_in_with(&words).await;
    assert_eq!(code(log_in), USIR_AUTH_KEY_NOT_REGISTERED);
    let key = phone
        .auth
        .create_key_identity(SERVER.to_owned(), language)
        .await
        .unwrap();
    let words = key.words().await.unwrap();
    assert!(words.iter().all(|word| word.chars().count() == 1), "{words:?}");
}

#[tokio::test]
async fn a_key_file_logs_in() {
    let world = World::new();
    let old = world.phone().await;
    let key = old.new_key().await;
    let path = old.file("key.usir");
    key.save_key_file(path.clone(), PASSWORD.to_owned()).await.unwrap();
    assert!(!key.backed_up().await.unwrap());
    let password = PASSWORD.to_owned();
    assert!(key.check_key_file(path.clone(), password).await.unwrap());
    old.auth.register_key_identity(None).await.unwrap();
    let user = key.user_id();

    let new = world.phone().await;
    let open = async |path: String, password: &str| new.backup().open_backup(path, password.to_owned()).await;
    let wrong = open(path.clone(), "a boot on the lake").await;
    assert_eq!(code(wrong), backup_codes::WRONG_PASSWORD);
    let missing = open(new.file("key.usir"), PASSWORD).await;
    assert_eq!(missing.err().unwrap().kind, ErrorKind::NotFound);
    let file = open(path, PASSWORD).await.unwrap();
    let info = file.info();
    let of_nobody = BackupInfo {
        user_id: user.clone(),
        created_at_ms: world.clock.now().as_millis(),
        key_file: true,
        origin: BackupOrigin::Unknown,
        can_log_in: true,
    };
    assert_eq!(info, of_nobody);
    // Anybody can write one that names the account.
    let forged = new.file("forged.usir");
    write_without_key(&forged, &user, &world).await;
    let forged = open(forged, PASSWORD).await.unwrap();

    file.log_in().await.unwrap();
    assert_eq!(forged.info().origin, BackupOrigin::NotChecked);
    forged.check_origin().await.unwrap();
    assert_eq!(forged.info().origin, BackupOrigin::Unknown);
    new.hears(state(SessionPhase::TakeoverPending, Some(&user), None)).await;
    let own = BackupInfo {
        origin: BackupOrigin::Own,
        can_log_in: false,
        ..of_nobody.clone()
    };
    assert_eq!(file.info(), own);
    new.auth.complete_takeover().await.unwrap();
    assert_eq!(file.info(), own);

    // The messages of this account can go on with it, and those of nobody
    // else.
    new.auth.log_out(true).await.unwrap();
    assert_eq!(file.info(), of_nobody);
    file.log_in().await.unwrap();
    assert_eq!(file.info(), own);
    new.auth.log_out(false).await.unwrap();
    new.log_in(&world, "alice@mail.test").await;
    let of_another = BackupInfo {
        can_log_in: false,
        ..of_nobody
    };
    assert_eq!(file.info(), of_another);
    new.auth.log_out(true).await.unwrap();
    assert_eq!(file.info(), of_another);
}

#[tokio::test]
async fn whoever_is_logged_in_with_a_key_checks_their_backup() {
    let world = World::new();
    let (phone, other) = (world.phone().await, world.phone().await);
    let words = phone.sign_up().await.join(" ");
    let of_another = other.sign_up().await.join(" ");
    let api = SecurityApi::new(phone.core.clone());
    let path = phone.file("another.usir");
    let password = || PASSWORD.to_owned();
    api.save_key_file(path.clone(), password()).await.unwrap();
    let good = KeyBackupCheck::Current;
    assert_eq!(api.check_key_file(path.clone(), password()).await.unwrap(), good);
    assert_eq!(api.check_mnemonic_backup(words.clone()).await.unwrap(), good);
    let found = api.check_mnemonic_backup(of_another).await.unwrap();
    assert_eq!(found, KeyBackupCheck::Other);
    let others = SecurityApi::new(other.core.clone());
    let found = others.check_key_file(path.clone(), password()).await.unwrap();
    assert_eq!(found, KeyBackupCheck::Other);

    let regular = world.phone().await;
    regular.log_in(&world, "alice@mail.test").await;
    let api = SecurityApi::new(regular.core.clone());
    for refusal in [
        code(api.check_mnemonic_backup(words).await),
        code(api.check_key_file(path, password()).await),
        code(api.save_key_file(regular.file("key.usir"), password()).await),
    ] {
        assert_eq!(refusal, identity_codes::NO_KEY_IDENTITY);
    }
}

/// What the app hears of a key identity when all is well.
fn all_is_well() -> SecurityState {
    SecurityState {
        key_identity: true,
        encryption: EncryptionState::Ready,
        recovery: RecoveryState::IdentityBackup,
        ..nobody()
    }
}

#[tokio::test]
async fn the_user_puts_a_new_key_in_place() {
    let world = World::new();
    let phone = world.phone().await;
    let words = phone.sign_up().await.join(" ");
    let api = SecurityApi::new(phone.core.clone());
    let mut shown = phone.security();
    shows(&mut shown, all_is_well()).await;
    assert_eq!(api.replace_key().await.err().unwrap().kind, ErrorKind::NotFound);
    assert!(api.new_key().await.unwrap().is_none());

    let language = MnemonicLanguage::English;
    let key = api.prepare_key_replacement(language).await.unwrap();
    let waits = SecurityState {
        key_replacement: KeyReplacement::Prepared,
        ..all_is_well()
    };
    shows(&mut shown, waits.clone()).await;
    assert_eq!(Some(key.user_id()), phone.core.user_id());
    assert_eq!(key.server_name(), SERVER);
    let second = api.prepare_key_replacement(language).await;
    assert_eq!(code(second), identity_codes::KEY_IDENTITY_EXISTS);
    assert_eq!(code(api.replace_key().await), key_codes::BACKUP_UNCHECKED);
    let (path, password) = (phone.file("next.usir"), || PASSWORD.to_owned());
    key.save_key_file(path.clone(), password()).await.unwrap();
    assert!(key.check_key_file(path.clone(), password()).await.unwrap());
    let same = api.new_key().await.unwrap().unwrap();
    assert!(same.backed_up().await.unwrap());
    let backups = async || {
        let file = api.check_key_file(path.clone(), password()).await.unwrap();
        [api.check_mnemonic_backup(words.clone()).await.unwrap(), file]
    };
    assert_eq!(backups().await, [KeyBackupCheck::Current, KeyBackupCheck::Next]);

    // The user thinks better of it at the last moment.
    let task = api.replace_key().await.unwrap();
    task.cancel().await.unwrap();
    assert_eq!(task.wait().await.unwrap_err().kind, ErrorKind::Cancelled);
    assert_eq!(backups().await, [KeyBackupCheck::Current, KeyBackupCheck::Next]);

    api.replace_key().await.unwrap().wait().await.unwrap();
    let replaced = SecurityState {
        alerts: vec![SecurityAlert::KeyReplaced],
        ..all_is_well()
    };
    shows(&mut shown, replaced).await;
    assert_eq!(backups().await, [KeyBackupCheck::Earlier, KeyBackupCheck::Current]);
    for key in [key, same] {
        assert_eq!(key.backed_up().await.unwrap_err().kind, ErrorKind::NotFound);
    }
    api.dismiss_alert(SecurityAlert::KeyReplaced).await.unwrap();
    shows(&mut shown, all_is_well()).await;

    // Another one can be dropped.
    let key = api.prepare_key_replacement(language).await.unwrap();
    shows(&mut shown, waits).await;
    api.discard_new_key().await.unwrap();
    shows(&mut shown, all_is_well()).await;
    assert_eq!(key.words().await.unwrap_err().kind, ErrorKind::NotFound);
}

/// The task fails for lack of an answer. The app says how it stands, and the
/// phone comes to the end of it without the user.
#[tokio::test]
async fn a_new_key_gets_in_place_without_the_user() {
    let world = World::new();
    let phone = world.phone().await;
    phone.sign_up().await;
    let api = SecurityApi::new(phone.core.clone());
    let mut shown = phone.security();
    shows(&mut shown, all_is_well()).await;
    let language = MnemonicLanguage::English;
    let key = api.prepare_key_replacement(language).await.unwrap();
    let answer = words_at(&key.words().await.unwrap(), &key.quiz().await.unwrap());
    assert!(key.answer_quiz(answer).await.unwrap());

    world.server.set_reachable(false);
    let failed = api.replace_key().await.unwrap().wait().await.unwrap_err();
    assert_eq!(failed.kind, ErrorKind::Network);
    let under_way = SecurityState {
        encryption: EncryptionState::SettingUp,
        key_replacement: KeyReplacement::UnderWay,
        ..all_is_well()
    };
    shows(&mut shown, under_way).await;
    let password = || PASSWORD.to_owned();
    for refused in [
        code(api.prepare_key_replacement(language).await),
        code(api.discard_new_key().await),
        code(
            phone
                .backup()
                .export_backup(phone.file("all.usir"), password(), true)
                .await,
        ),
    ] {
        assert_eq!(refused, matrix_codes::KEY_ROTATION_UNDER_WAY);
    }
    assert!(api.new_key().await.unwrap().is_none());

    world.server.set_reachable(true);
    let replaced = SecurityState {
        alerts: vec![SecurityAlert::KeyReplaced],
        ..all_is_well()
    };
    let time_goes_by = async {
        loop {
            SystemClock.sleep(Duration::from_millis(10)).await;
            world.clock.advance(Duration::from_secs(5));
        }
    };
    tokio::select! {
        () = shows(&mut shown, replaced) => {}
        () = time_goes_by => {}
    }
}

#[tokio::test]
async fn only_a_key_logs_in() {
    let world = World::new();
    let phone = world.phone().await;
    let path = phone.file("backup.usir");
    write_without_key(&path, "@uaaaaaaaaaaaaaaaa:fake.usir.test", &world).await;
    let backup = phone.backup();
    let file = backup.open_backup(path.clone(), PASSWORD.to_owned()).await.unwrap();
    assert!(!file.info().can_log_in && !file.info().key_file);
    assert_eq!(code(file.log_in().await), backup_codes::NO_KEY);

    phone.log_in(&world, "alice@mail.test").await;
    let file = backup.open_backup(path, PASSWORD.to_owned()).await.unwrap();
    assert_eq!(file.info().origin, BackupOrigin::Unknown);
}

#[tokio::test]
async fn a_key_whose_account_the_server_has_waits_as_registered() {
    let world = World::new();
    let old = world.phone().await;
    let words = old.sign_up().await.join(" ");
    let user = old.core.user_id().unwrap();
    let new = world.phone().await;
    new.log_in_with(&words).await.unwrap();

    // The old phone does not let it have the account.
    let login = new.core.account.state().login.unwrap();
    login.device.matrix.log_out().await.unwrap();
    let refusal = login.server.takeover().await.unwrap_err();
    new.core.account.refused(&login.device_id, &refusal).await;
    drop(login);
    let ended = Some(SessionReason::TakeoverEnded);
    new.hears(state(SessionPhase::SignedOut, None, ended)).await;

    let key = new.auth.unregistered_key_identity().await.unwrap().unwrap();
    assert_eq!((key.user_id(), key.registered()), (user.clone(), true));
    assert!(key.backed_up().await.unwrap());
    assert_eq!(key.words().await.unwrap_err().kind, ErrorKind::NotFound);
    // It takes no puzzle.
    world.server.set_difficulty(60);
    new.auth.register_key_identity(None).await.unwrap();
    new.hears(state(SessionPhase::TakeoverPending, Some(&user), None)).await;
}
