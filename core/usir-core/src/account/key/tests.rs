// SPDX-License-Identifier: AGPL-3.0-only

//! What becomes of the key while phones are closed, logged in and out, and
//! lose their power.

use std::fs;

use usir_types::secret_store::codes as store_codes;
use usir_types::{SecretBytes, SecretStore};

use super::*;
use crate::login::codes;
use crate::test_phone::{
    ALICE, KEY, KEY_NAME, NAME, Phone, SEED_NAME, Then, World, eventually, from_words, has_note, key_identity, stands,
    take_note,
};

const ENGLISH: MnemonicLanguage = MnemonicLanguage::English;

/// The server lets the owner of `key` in, and the phone of `account` logs in.
async fn enter(world: &World, account: &Account, key: StoredKey) -> Result<()> {
    let granted = world.server.let_in(key.user_id());
    account.enter_with_key(&world.address(), &granted, key).await
}

/// A phone that is logged in to the key identity [`KEY`] and has messages.
async fn keys_phone(world: &World) -> (Phone, Account) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    enter(world, &account, from_words(KEY)).await.unwrap();
    take_note(&account).await;
    (phone, account)
}

/// The app is closed and starts again.
async fn restart(phone: &Phone, account: Account) -> Account {
    phone.close(account).await;
    phone.open().await
}

/// Who waits on the phone of `account`, and whether that one is new.
async fn waits(account: &Account) -> Option<(UserId, bool)> {
    let key = account.waiting_key().await.unwrap()?;
    Some((key.user_id().clone(), key.is_new()))
}

fn code<T>(result: Result<T>) -> (ErrorKind, String) {
    let error = result.err().expect("an error");
    (error.kind, error.code)
}

fn error(kind: ErrorKind, code: &str) -> (ErrorKind, String) {
    (kind, code.to_owned())
}

fn invalid_input() -> (ErrorKind, String) {
    code::<()>(Err(UsirError::invalid_input("")))
}

fn not_found() -> (ErrorKind, String) {
    code::<()>(Err(UsirError::not_found("")))
}

fn exists() -> (ErrorKind, String) {
    error(ErrorKind::Conflict, identity_codes::KEY_IDENTITY_EXISTS)
}

fn in_use() -> (ErrorKind, String) {
    error(ErrorKind::Conflict, identity_codes::KEY_IDENTITY_IN_USE)
}

/// Something that is no key, and what a later version of the app may store.
const DAMAGED: [u8; 1] = [2];
const NEWER: [u8; 40] = [3; 40];

/// Puts `secret` where all of the key is but its seed.
async fn put(phone: &Phone, secret: &[u8]) {
    let secret = SecretBytes::new(secret.to_vec());
    phone.edge.secrets.put(KEY_NAME, secret).await.unwrap();
}

/// Nobody can read the key any more: the storage has lost it, or `all` that
/// is known of it is damaged.
async fn lose(phone: &Phone, all: bool) {
    match all {
        true => put(phone, &DAMAGED).await,
        false => phone.edge.secrets.lose(SEED_NAME),
    }
}

#[tokio::test]
async fn a_new_key_waits_until_it_is_dropped() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    assert_eq!(waits(&account).await, None);
    for no_name in ["", "Fake.usir.test", "https://fake.usir.test"] {
        let refused = account.create_key(no_name, ENGLISH).await;
        assert_eq!(code(refused), invalid_input(), "{no_name}");
    }
    assert_eq!(phone.key().await, None);

    let key = account.create_key(NAME, ENGLISH).await.unwrap();
    let new = Some((key.user_id().clone(), true));
    assert!(!key.is_backed_up());
    assert_eq!(waits(&account).await, new);
    assert_eq!(code(account.create_key(NAME, ENGLISH).await), exists());
    let account = restart(&phone, account).await;
    assert_eq!(waits(&account).await, new);
    // Logging out is for accounts.
    account.log_out(false).await.unwrap();
    assert_eq!(waits(&account).await, new);

    for _ in 0..2 {
        account.discard_key().await.unwrap();
        assert_eq!((waits(&account).await, phone.key().await), (None, None));
    }
    let next = account.create_key(NAME, ENGLISH).await.unwrap();
    assert!(!next.is_same_as(&key));
}

#[tokio::test]
async fn no_key_waits_beside_an_account() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    let made = account.create_key(NAME, ENGLISH).await.unwrap();
    let made = made.user_id().clone();
    // The user has thought better of it and logs in with their mail address.
    world.log_in(&account, ALICE).await.unwrap();
    for _ in 0..2 {
        assert_eq!(waits(&account).await, None);
        assert_eq!(code(account.create_key(NAME, ENGLISH).await), invalid_input());
        assert_eq!(code(account.key_is_backed_up(&made).await), not_found());
        assert!(account.key_to_log_in_again().await.unwrap().is_none());
        account.log_out(true).await.unwrap();
    }
    account.log_out(false).await.unwrap();
    assert_eq!(waits(&account).await, Some((made, true)));

    world.log_in(&account, ALICE).await.unwrap();
    account.discard_key().await.unwrap();
    assert_eq!(phone.key().await, None);
}

#[tokio::test]
async fn a_key_that_is_to_go_does_not_wait() {
    let world = World::new();
    for stuck in ["delete identity.seed", "delete identity.key"] {
        let (phone, account) = keys_phone(&world).await;
        phone.fail_at(stuck);
        account.log_out(false).await.unwrap_err();
        // Nobody is offered the key of somebody who has logged out.
        assert_eq!(code(account.waiting_key().await).0, ErrorKind::Internal);
        assert_eq!(code(account.create_key(NAME, ENGLISH).await).0, ErrorKind::Internal);
        phone.drop_hook();
        assert_eq!((waits(&account).await, phone.key().await), (None, None));
        assert_eq!(phone.edge.secrets.names(), [""; 0], "{stuck}");
    }

    // Nor does it take the next one along.
    let (phone, account) = keys_phone(&world).await;
    phone.fail_at("delete identity.key");
    account.log_out(false).await.unwrap_err();
    phone.drop_hook();
    let key = account.create_key(NAME, ENGLISH).await.unwrap();
    let account = restart(&phone, account).await;
    assert_eq!(waits(&account).await, Some((key.user_id().clone(), true)));

    // It keeps nobody out who has another one.
    let (phone, account) = keys_phone(&world).await;
    phone.fail_at("delete identity.key");
    account.log_out(false).await.unwrap_err();
    phone.drop_hook();
    enter(&world, &account, from_words([8; 16])).await.unwrap();
    assert_eq!(phone.key().await, Some(key_identity([8; 16])));

    // And it still goes when somebody without a key has logged in meanwhile.
    let (phone, account) = keys_phone(&world).await;
    phone.fail_at("delete identity.key");
    account.log_out(false).await.unwrap_err();
    world.log_in(&account, ALICE).await.unwrap();
    phone.drop_hook();
    let account = restart(&phone, account).await;
    assert_eq!((stands(&account), phone.key().await), ((Phase::SignedIn, None), None));
}

#[tokio::test]
async fn the_phone_remembers_that_there_is_a_backup() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    let nobody = key_identity(KEY);
    assert_eq!(code(account.key_is_backed_up(&nobody).await), not_found());
    let key = account.create_key(NAME, ENGLISH).await.unwrap();
    assert_eq!(code(account.key_is_backed_up(&nobody).await), not_found());
    assert!(!account.waiting_key().await.unwrap().unwrap().is_backed_up());
    account.key_is_backed_up(key.user_id()).await.unwrap();
    let account = restart(&phone, account).await;
    let waiting = account.waiting_key().await.unwrap().unwrap();
    assert!(waiting.is_same_as(&key) && waiting.is_new() && waiting.is_backed_up());
}

#[tokio::test]
async fn a_key_comes_with_the_login_or_not_at_all() {
    let world = World::new();
    // The steps that can fail on the phone; the last one is the first of
    // the login that a key does not come along with.
    for step in [
        "put identity.seed",
        "have put identity.seed",
        "put identity.key",
        "have put identity.key",
        "open the stores",
    ] {
        // One that the user has brought along.
        let phone = Phone::new(&world);
        let account = phone.open().await;
        phone.fail_at(step);
        enter(&world, &account, from_words(KEY)).await.unwrap_err();
        phone.drop_hook();
        assert_eq!((stands(&account), phone.key().await), ((Phase::SignedOut, None), None));
        assert!(phone.written()["forget_key"].is_null(), "{step}");
        assert_eq!(phone.edge.secrets.names(), [""; 0], "{step}");
        enter(&world, &account, from_words(KEY)).await.unwrap();
        let account = restart(&phone, account).await;
        assert_eq!(phone.key().await, Some(key_identity(KEY)), "{step}");
        assert_eq!(account.login_identity().await.unwrap(), Some(LoginIdentity::Key));
        account.log_out(false).await.unwrap();

        // One that this phone has made, and which stays where it is. Now the
        // server has the account.
        if step.ends_with(SEED_NAME) {
            continue;
        }
        let made = account.create_key(NAME, ENGLISH).await.unwrap();
        let user = made.user_id().clone();
        phone.fail_at(step);
        enter(&world, &account, made).await.unwrap_err();
        phone.drop_hook();
        let is_new = step == "put identity.key";
        assert_eq!(waits(&account).await, Some((user.clone(), is_new)), "{step}");
        let waiting = account.waiting_key().await.unwrap().unwrap();
        enter(&world, &account, waiting).await.unwrap();
        assert_eq!(phone.key().await, Some(user), "{step}");
        assert!(!StoredKey::read(&*phone.edge).await.unwrap().unwrap().is_new());
    }

    // When the phone cannot even take it away again, the next start does.
    let phone = Phone::new(&world);
    let account = phone.open().await;
    phone.set_hook(|step| match step {
        "open the stores" | "delete identity.key" => Then::Fail,
        _ => Then::GoOn,
    });
    enter(&world, &account, from_words(KEY)).await.unwrap_err();
    assert_eq!(phone.key().await, Some(key_identity(KEY)));
    phone.drop_hook();
    let account = restart(&phone, account).await;
    assert_eq!((stands(&account).0, phone.key().await), (Phase::SignedOut, None));
}

#[tokio::test]
async fn a_power_cut_leaves_no_key_without_its_login() {
    for is_made_here in [false, true] {
        let mut steps = Vec::new();
        loop {
            let world = World::new();
            let phone = Phone::new(&world);
            let account = phone.open().await;
            let key = match is_made_here {
                true => account.create_key(NAME, ENGLISH).await.unwrap(),
                false => from_words(KEY),
            };
            let user = key.user_id().clone();
            let login = {
                let (world, account) = (world.clone(), account.clone());
                async move { enter(&world, &account, key).await }
            };
            let Some((step, cut)) = phone.cut_off(steps.len(), login).await else {
                break;
            };
            let account = cut.open().await;
            if account.state().phase == Phase::SignedOut {
                let waiting = is_made_here.then_some((user.clone(), step == "put identity.key"));
                assert_eq!(waits(&account).await, waiting, "{step}");
                let again = account.waiting_key().await.unwrap().unwrap_or_else(|| from_words(KEY));
                enter(&world, &account, again).await.unwrap();
            }
            assert_eq!(stands(&account), (Phase::SignedIn, None), "{step}");
            assert_eq!(cut.key().await, Some(user), "{step}");
            eventually(|| cut.places() == (1, 1, 4)).await;
            steps.push(step);
        }
        // Those of any login, before and after what is known of the key, and
        // before and after its seed where that comes along.
        assert_eq!(steps.len(), if is_made_here { 9 } else { 11 }, "{steps:?}");
    }
}

/// While `account.json` cannot be read, nothing can say in it that the key of
/// a login goes when that is cut off. So the key stays, and the user finds it:
/// they log in with it, or start over, which deletes it.
#[tokio::test]
async fn a_power_cut_beside_a_damaged_account_leaves_a_key_that_the_user_finds() {
    for starts_over in [false, true] {
        let mut steps = Vec::new();
        loop {
            let world = World::new();
            let phone = Phone::new(&world);
            let account = phone.open().await;
            world.log_in(&account, ALICE).await.unwrap();
            phone.close(account).await;
            fs::write(phone.file(), "{").unwrap();
            let account = phone.open().await;
            let login = {
                let (world, account) = (world.clone(), account.clone());
                async move { enter(&world, &account, from_words(KEY)).await }
            };
            let Some((step, cut)) = phone.cut_off(steps.len(), login).await else {
                break;
            };
            let account = cut.open().await;
            steps.push(step.clone());
            if stands(&account) == (Phase::SignedIn, None) {
                // Only what was here before has still to go.
                assert_eq!(cut.key().await, Some(key_identity(KEY)), "{step}");
                eventually(|| cut.places() == (1, 1, 4)).await;
                continue;
            }
            assert_eq!(stands(&account).0, Phase::ArchiveUnavailable, "{step}");
            let is_known = !step.ends_with(SEED_NAME) && step != "put identity.key";
            let user = is_known.then(|| key_identity(KEY));
            assert_eq!(cut.key().await, user, "{step}");
            let identity = account.login_identity().await.unwrap();
            assert_eq!(identity, user.as_ref().map(|_| LoginIdentity::Key), "{step}");
            let again = account.key_to_log_in_again().await.unwrap();
            assert_eq!(again.as_ref().map(StoredKey::user_id), user.as_ref(), "{step}");
            if starts_over {
                account.log_out(false).await.unwrap();
                assert_eq!((waits(&account).await, cut.key().await), (None, None), "{step}");
                assert_eq!(cut.places(), (0, 0, 0), "{step}");
            } else {
                let key = again.unwrap_or_else(|| from_words(KEY));
                enter(&world, &account, key).await.unwrap();
                assert_eq!(cut.key().await, Some(key_identity(KEY)), "{step}");
                eventually(|| cut.places() == (1, 1, 4)).await;
            }
        }
        // Those of any login, and before and after both parts of the key.
        // What was here goes in the background, and may do so after the login.
        assert!(steps.len() >= 11, "{steps:?}");
    }
}

/// The key of another account than the one whose archive is lost is not
/// announced as going with it, and does not.
#[tokio::test]
async fn a_key_of_another_account_waits_after_starting_over() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    // Its account stayed on the user's other phone.
    phone.put_key(KEY).await;
    let waiting = Some((key_identity(KEY), false));
    assert_eq!(waits(&account).await, waiting);
    world.log_in(&account, ALICE).await.unwrap();
    phone.close(account).await;
    phone.edge.secrets.delete(&phone.place("archive").1).await.unwrap();
    let account = phone.open().await;
    assert_eq!(
        stands(&account),
        (Phase::ArchiveUnavailable, Some(Reason::ArchiveKeyMissing))
    );
    assert_eq!(account.login_identity().await.unwrap(), None);
    account.log_out(false).await.unwrap();
    assert_eq!(waits(&account).await, waiting);
    account.discard_key().await.unwrap();
    assert_eq!(phone.key().await, None);
}

#[tokio::test]
async fn the_key_of_the_account_is_not_dropped() {
    let world = World::new();
    let (phone, account) = keys_phone(&world).await;
    assert_eq!(code(account.discard_key().await), in_use());
    // It is only the storage that has lost it, and the login goes on.
    for all in [false, true] {
        lose(&phone, all).await;
        assert_eq!(code(account.discard_key().await), in_use());
    }
    put(&phone, &NEWER).await;
    let newer = error(ErrorKind::Unsupported, identity_codes::KEY_IDENTITY_NEWER);
    assert_eq!(code(account.discard_key().await), newer);
    phone.put_key(KEY).await;

    // Its archive is lost, and maybe nobody can tell whose account it is.
    phone.close(account).await;
    let written = fs::read(phone.file()).unwrap();
    for damaged in [false, true] {
        match damaged {
            true => fs::write(phone.file(), "{").unwrap(),
            false => fs::write(phone.place("archive").0.join("archive.db"), [7; 8192]).unwrap(),
        }
        let account = phone.open().await;
        assert_eq!(
            stands(&account),
            (Phase::ArchiveUnavailable, Some(Reason::ArchiveDamaged))
        );
        assert_eq!(account.state().account.is_none(), damaged);
        assert_eq!(code(account.discard_key().await), in_use());
        // Nobody can use this one any more.
        let others = phone.edge.secrets.names().len() - 2;
        for all in [false, true] {
            lose(&phone, all).await;
            account.discard_key().await.unwrap();
            assert_eq!(phone.edge.secrets.names().len(), others);
            phone.put_key(KEY).await;
        }
        phone.close(account).await;
        fs::write(phone.file(), &written).unwrap();
    }
}

/// The app was started while nobody has unlocked the phone, by a push for
/// example. The account is there all the same, and only a login needs the key.
#[tokio::test]
async fn a_locked_phone_has_the_account_of_its_key() {
    let world = World::new();
    let (phone, account) = keys_phone(&world).await;
    phone.edge.secrets.set_locked(true);
    let account = restart(&phone, account).await;
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(account.login_identity().await.unwrap(), Some(LoginIdentity::Key));
    assert!(has_note(&account).await);

    account.log_out(false).await.unwrap();
    assert_eq!(phone.places(), (0, 0, 0));
    let locked = error(ErrorKind::Unavailable, store_codes::LOCKED);
    assert_eq!(code(account.create_key(NAME, ENGLISH).await), locked);
    assert_eq!(code(enter(&world, &account, from_words(KEY)).await), locked);
    assert_eq!((stands(&account).0, phone.places()), (Phase::SignedOut, (0, 0, 0)));
    phone.edge.secrets.set_locked(false);
    enter(&world, &account, from_words(KEY)).await.unwrap();
}

/// The phone of `account` hears from the server that its login is over.
async fn hear_that_it_is_over(account: &Account) {
    let login = account.state().login.unwrap();
    let refusal = login.server.takeover().await.unwrap_err();
    account.refused(&login.device_id, &refusal).await;
}

/// Somebody removes the phone of `account` from the server.
async fn remove(account: &Account) {
    let login = account.state().login.unwrap();
    login.device.matrix.log_out().await.unwrap();
    hear_that_it_is_over(account).await;
}

#[tokio::test]
async fn whose_key_is_still_here_may_use_it_again() {
    let world = World::new();
    let (phone, account) = keys_phone(&world).await;
    let may = async |account: &Account| account.key_to_log_in_again().await.unwrap().is_some();
    assert!(!may(&account).await);

    world.server.matrix().expire_logins(&key_identity(KEY));
    hear_that_it_is_over(&account).await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
    let account = restart(&phone, account).await;
    let key = account.key_to_log_in_again().await.unwrap().unwrap();
    assert!(key.is_same_as(&from_words(KEY)));
    // The page is open, and the phone is locked in the user's hand.
    phone.edge.secrets.set_locked(true);
    let locked = error(ErrorKind::Unavailable, store_codes::LOCKED);
    assert_eq!(code(account.key_to_log_in_again().await), locked);
    phone.edge.secrets.set_locked(false);
    assert!(may(&account).await);
    // What is in the storage is of somebody else, or of nobody.
    phone.put_key([8; 16]).await;
    assert!(!may(&account).await);
    lose(&phone, true).await;
    let unreadable = error(ErrorKind::Internal, identity_codes::KEY_IDENTITY_UNREADABLE);
    assert_eq!(code(account.key_to_log_in_again().await), unreadable);
    account.discard_key().await.unwrap();
    assert!(!may(&account).await);
    // Whose key was lost is known, and their words bring it back at once.
    phone.put_key(KEY).await;
    lose(&phone, false).await;
    assert_eq!(code(account.key_to_log_in_again().await), unreadable);

    // It does not matter for the messages which way it comes back.
    enter(&world, &account, from_words(KEY)).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);
    assert!(StoredKey::read(&*phone.edge).await.unwrap().is_some());

    // Whoever has logged out needs the backup, and so does the owner of a
    // phone that somebody has removed.
    account.log_out(true).await.unwrap();
    phone.put_key(KEY).await;
    assert!(!may(&account).await);
    enter(&world, &account, from_words(KEY)).await.unwrap();
    remove(&account).await;
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::DeviceGone)));
    assert!(phone.key().await.is_some() && !may(&account).await);
}

#[tokio::test]
async fn a_lost_archive_does_not_lose_the_account() {
    for account_is_known in [true, false] {
        let world = World::new();
        let (phone, account) = keys_phone(&world).await;
        phone.close(account).await;
        match account_is_known {
            true => phone.edge.secrets.delete(&phone.place("archive").1).await.unwrap(),
            false => fs::write(phone.file(), "{").unwrap(),
        }
        let account = phone.open().await;
        assert_eq!(stands(&account).0, Phase::ArchiveUnavailable);
        let key = account.key_to_log_in_again().await.unwrap().unwrap();
        phone.fail_at("open the stores");
        let (again, key) = (from_words(KEY), key);
        enter(&world, &account, key).await.unwrap_err();
        assert!(phone.key().await.is_some());

        // The key is gone as well, and the user has their words.
        phone.drop_hook();
        stored_key::delete(&*phone.edge, None).await.unwrap();
        assert!(account.key_to_log_in_again().await.unwrap().is_none());
        account.may_enter_with_key(&world.address(), &again).await.unwrap();
        assert!(account.is_open_to_key_of(again.user_id()));
        assert_eq!(account.is_open_to_key_of(&key_identity([8; 16])), !account_is_known);
        phone.fail_at("open the stores");
        enter(&world, &account, from_words(KEY)).await.unwrap_err();
        phone.drop_hook();
        assert_eq!(
            (stands(&account).0, phone.key().await),
            (Phase::ArchiveUnavailable, None)
        );
        enter(&world, &account, again).await.unwrap();
        assert!(!has_note(&account).await);
        assert_eq!(phone.key().await, Some(key_identity(KEY)));
        let account = restart(&phone, account).await;
        assert!(account.state().login.is_some());
        assert_eq!(phone.key().await, Some(key_identity(KEY)));
    }
}

#[tokio::test]
async fn a_key_that_the_user_brings_does_not_push_another_out() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    let address = world.address();
    let may_enter = async |account: &Account, key: &StoredKey| account.may_enter_with_key(&address, key).await;
    let is_open_to = |keys: [&StoredKey; 2]| keys.map(|key| account.is_open_to_key_of(key.user_id()));
    let (own, other) = (from_words(KEY), from_words([8; 16]));
    may_enter(&account, &own).await.unwrap();

    // One is not registered yet, and it does not help to have its words.
    let made = account.create_key(NAME, ENGLISH).await.unwrap();
    let words = made.words().unwrap().join(" ");
    let same = StoredKey::from_mnemonic(&words, NAME).unwrap();
    for key in [&own, &same] {
        assert_eq!(code(may_enter(&account, key).await), exists());
    }
    assert_eq!(code(enter(&world, &account, from_words(KEY)).await), exists());
    assert_eq!(waits(&account).await, Some((made.user_id().clone(), true)));
    assert_eq!(phone.places(), (0, 0, 2));
    account.discard_key().await.unwrap();

    // One is left of an account that the server has.
    phone.put_key(KEY).await;
    assert_eq!(waits(&account).await, Some((key_identity(KEY), false)));
    may_enter(&account, &own).await.unwrap();
    assert_eq!(code(may_enter(&account, &other).await), exists());
    assert_eq!(is_open_to([&own, &other]), [true, true]);

    // The messages here are of another account.
    enter(&world, &account, from_words(KEY)).await.unwrap();
    assert_eq!(code(may_enter(&account, &other).await), invalid_input());
    assert_eq!(is_open_to([&own, &other]), [false, false]);
    account.log_out(true).await.unwrap();
    assert_eq!(is_open_to([&own, &other]), [true, false]);
    let other_account = error(ErrorKind::Conflict, codes::OTHER_ACCOUNT);
    assert_eq!(code(may_enter(&account, &other).await), other_account);
    assert_eq!(code(enter(&world, &account, other).await), other_account);
    assert_eq!(phone.key().await, None);
    may_enter(&account, &from_words(KEY)).await.unwrap();
}

#[tokio::test]
async fn only_the_account_of_the_key_gets_in_with_it() {
    let world = World::new();
    let phone = Phone::new(&world);
    let account = phone.open().await;
    // As a server answers when this key has replaced an earlier one.
    let granted = world.server.let_in(&key_identity([8; 16]));
    let refused = account
        .enter_with_key(&world.address(), &granted, from_words(KEY))
        .await;
    assert_eq!(code(refused).0, ErrorKind::Unsupported);
    assert_eq!((phone.key().await, phone.places()), (None, (0, 0, 0)));
}

#[tokio::test]
async fn a_takeover_that_comes_to_nothing_leaves_the_key() {
    let world = World::new();
    let (_old_phone, _on_old) = keys_phone(&world).await;
    let phone = Phone::new(&world);
    let account = phone.open().await;
    enter(&world, &account, from_words(KEY)).await.unwrap();
    assert_eq!(stands(&account), (Phase::TakeoverPending, None));

    // The old phone keeps the account.
    remove(&account).await;
    assert_eq!(stands(&account), (Phase::SignedOut, Some(Reason::TakeoverEnded)));
    let account = restart(&phone, account).await;
    let waiting = account.waiting_key().await.unwrap().unwrap();
    assert!(!waiting.is_new() && waiting.is_backed_up() && waiting.words().is_none());
    enter(&world, &account, waiting).await.unwrap();
    assert_eq!(stands(&account), (Phase::TakeoverPending, None));

    // Giving it up is the user's word.
    account.log_out(false).await.unwrap();
    assert_eq!((waits(&account).await, phone.key().await), (None, None));
}
