// SPDX-License-Identifier: AGPL-3.0-only

//! Key identities sign up and log in on a phone with a fake server.

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use usir_security::key_reauth;
use usir_security::seed::IdentitySeed;
use usir_testkit::clock::ManualClock;
use usir_types::error::codes as error_codes;
use usir_types::error_codes::{
    USIR_AUTH_INVITE_CODE_INVALID, USIR_AUTH_INVITE_CODE_REQUIRED, USIR_AUTH_KEY_NOT_REGISTERED,
    USIR_AUTH_KEY_SIGNATURE_INVALID, USIR_AUTH_KEY_SUPERSEDED, USIR_AUTH_METHOD_DISABLED,
};
use usir_types::identity::{MnemonicLanguage, ReauthPurpose};
use usir_types::server_api::{CodeAddress, ReauthProof, ReauthScope, ReauthSigner};
use usir_types::{Clock, SecretStore, Timestamp, UserId};

use super::*;
use crate::account::{Account, LoginIdentity, Phase, Reason};
use crate::test_phone::{
    ALICE, KEY, KEY_NAME, NAME, NEW_KEY, Phone, SEED_NAME, Then, World, devices_of, eventually, from_words, has_note,
    key_identity, stands, take_note,
};

const MINUTE: Duration = Duration::from_secs(60);

/// A phone without an account, and where it logs in.
async fn new_phone(world: &World) -> (Phone, Account, Logins) {
    let phone = Phone::new(world);
    let account = phone.open().await;
    let logins = logins(world, &phone, &account);
    (phone, account, logins)
}

fn logins(world: &World, phone: &Phone, account: &Account) -> Logins {
    Logins::new(account, phone.edge.clone(), Arc::new(world.clock.clone()))
}

/// Makes a key on the phone of `account`, whose user writes it down.
async fn make_key(account: &Account) -> UserId {
    let key = account.create_key(NAME, MnemonicLanguage::English).await.unwrap();
    account.key_is_backed_up(key.user_id()).await.unwrap();
    key.user_id().clone()
}

/// The account of [`KEY`] is on the server, and on no phone.
fn sign_up(world: &World) -> UserId {
    let key = IdentitySeed::from_bytes(KEY).identity_key().public_key();
    let user = world.server.add_key_account(&[public_key(&key)]);
    assert_eq!(user, key_identity(KEY));
    user
}

fn public_key(key: &[u8; 32]) -> usir_types::identity::IdentityPublicKey {
    usir_types::identity::IdentityPublicKey::new(usir_security::b64::encode(key))
}

/// A phone that is logged in to the account of [`KEY`] and has messages.
async fn keys_phone(world: &World) -> (Phone, Account, Logins) {
    sign_up(world);
    let (phone, account, logins) = new_phone(world).await;
    logins.log_in_with_key(from_words(KEY)).await.unwrap();
    take_note(&account).await;
    (phone, account, logins)
}

fn code<T>(result: Result<T>) -> String {
    result.err().expect("an error").code
}

#[tokio::test]
async fn a_key_is_an_account_once_there_is_a_backup() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    assert_eq!(code(logins.register_key(None).await), identity_codes::NO_KEY_IDENTITY);
    let key = account.create_key(NAME, MnemonicLanguage::English).await.unwrap();
    let words = key.words().unwrap().join(" ");
    let user = key.user_id().clone();
    assert_eq!(code(logins.register_key(None).await), codes::BACKUP_UNCHECKED);
    account.key_is_backed_up(&user).await.unwrap();
    logins.register_key(None).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(account.state().account.unwrap().user_id, user);
    assert_eq!(account.login_identity().await.unwrap(), Some(LoginIdentity::Key));
    let key = StoredKey::read(&*phone.edge).await.unwrap().unwrap();
    assert!(*key.user_id() == user && !key.is_new());
    // Nothing waits any more, and the account logs in once.
    assert_eq!(code(logins.register_key(None).await), identity_codes::NO_KEY_IDENTITY);
    assert_eq!(
        code(logins.log_in_again_with_key().await),
        identity_codes::NO_KEY_IDENTITY
    );

    // The words are all that another phone needs.
    let (_new, on_new, logins) = new_phone(&world).await;
    let key = StoredKey::from_mnemonic(&words, NAME).unwrap();
    logins.log_in_with_key(key).await.unwrap();
    assert_eq!(stands(&on_new), (Phase::TakeoverPending, None));
    assert_eq!(on_new.state().account.unwrap().user_id, user);
    assert_eq!(devices_of(&account.state().login.unwrap()).await.len(), 2);
}

#[tokio::test]
async fn a_new_account_needs_what_the_server_asks_for() {
    let world = World::new();
    world.server.set_info(|info| info.invite_code_required = true);
    world.server.add_invite_code("welcome", 1);
    let (_phone, account, logins) = new_phone(&world).await;
    make_key(&account).await;
    let check = logins.prepare_human_check(NAME, LoginMethod::Key).await.unwrap();
    check.solved().await.unwrap();
    for no_code in [None, Some(" ")] {
        assert_eq!(code(logins.register_key(no_code).await), USIR_AUTH_INVITE_CODE_REQUIRED);
    }
    assert_eq!(
        code(logins.register_key(Some("hello")).await),
        USIR_AUTH_INVITE_CODE_INVALID
    );
    // The puzzle is still good, until the server wants a harder one.
    assert!(
        logins
            .prepare_human_check(NAME, LoginMethod::Key)
            .await
            .unwrap()
            .is(&check)
    );
    world.server.set_difficulty(3);
    logins.register_key(Some(" welcome ")).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));

    // Whoever has an account needs neither, even if the server lets nobody
    // in any more.
    world.server.set_info(|info| info.sign_up_methods.clear());
    world.server.set_difficulty(60);
    account.log_out(false).await.unwrap();
    sign_up(&world);
    logins.log_in_with_key(from_words(KEY)).await.unwrap();
    account.log_out(false).await.unwrap();
    world.server.set_info(|info| info.login_methods.clear());
    let refused = logins.log_in_with_key(from_words(KEY)).await;
    assert_eq!(code(refused), USIR_AUTH_METHOD_DISABLED);
}

#[tokio::test]
async fn signing_up_goes_on_where_it_stopped() {
    let world = World::new();
    world.server.set_info(|info| info.invite_code_required = true);
    world.server.add_invite_code("welcome", 1);
    let (phone, account, logins) = new_phone(&world).await;
    let user = make_key(&account).await;
    world.server.set_reachable(false);
    let refused = logins.register_key(Some("welcome")).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    world.server.set_reachable(true);

    // The server makes the account, and its answer is lost: the one after
    // that with the challenge.
    let check = logins.prepare_human_check(NAME, LoginMethod::Key).await.unwrap();
    check.solved().await.unwrap();
    world.server.lose_answer_after(1);
    let lost = logins.register_key(Some("welcome")).await.unwrap_err();
    assert_eq!(lost.kind, ErrorKind::Network);
    assert_eq!(stands(&account), (Phase::SignedOut, None));
    assert!(account.waiting_key().await.unwrap().unwrap().is_new());

    // The code is used up, and the account does not need it any more. The
    // app may have been closed.
    drop(logins);
    phone.close(account).await;
    let account = phone.open().await;
    let logins = self::logins(&world, &phone, &account);
    phone.fail_at("open the stores");
    logins.register_key(None).await.unwrap_err();
    phone.drop_hook();
    // Now the phone knows, and asks for no puzzle.
    assert!(!account.waiting_key().await.unwrap().unwrap().is_new());
    world.server.set_difficulty(60);
    logins.register_key(None).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(account.state().account.unwrap().user_id, user);
}

#[tokio::test]
async fn words_make_no_account() {
    let world = World::new();
    let (phone, account, logins) = new_phone(&world).await;
    for _ in 0..2 {
        let refused = logins.log_in_with_key(from_words(KEY)).await;
        assert_eq!(code(refused), USIR_AUTH_KEY_NOT_REGISTERED);
    }
    assert_eq!((stands(&account), phone.key().await), ((Phase::SignedOut, None), None));
    assert_eq!(phone.places(), (0, 0, 0));
    // Nor does the key of an account that the server had once.
    phone.put_key(KEY).await;
    assert_eq!(code(logins.register_key(None).await), USIR_AUTH_KEY_NOT_REGISTERED);
    assert_eq!(phone.key().await, Some(key_identity(KEY)));
}

#[tokio::test]
async fn a_key_that_was_replaced_says_so() {
    let world = World::new();
    let [first, second] = [KEY, NEW_KEY].map(|seed| {
        let key = IdentitySeed::from_bytes(seed).identity_key();
        public_key(&key.public_key())
    });
    let user = world.server.add_key_account(&[first, second]);
    let (phone, account, logins) = new_phone(&world).await;
    let refused = logins.log_in_with_key(from_words(KEY)).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SUPERSEDED);
    // The words of the present one do not say whose they are, nor does this
    // server show it.
    for _ in 0..2 {
        let refused = logins.log_in_with_key(from_words(NEW_KEY)).await;
        assert_eq!(code(refused), codes::KEY_HISTORY_MISSING);
    }
    assert_eq!((stands(&account), phone.key().await), ((Phase::SignedOut, None), None));
    assert_eq!(phone.places(), (0, 0, 0));
    assert_eq!(user, key_identity(KEY));

    world.replace_key().await;
    logins.log_in_with_key(from_words(NEW_KEY)).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(account.state().account.unwrap().user_id, user);
    assert_eq!(phone.key().await, Some(user));
}

/// The connection breaks before the account has said whose the words are. The
/// user tries again, and is alone with the phone.
#[tokio::test]
async fn nothing_is_left_of_words_that_nobody_knows_yet() {
    let world = World::new();
    let user = world.replace_key().await;
    let (phone, account, logins) = new_phone(&world).await;
    let server = world.server.clone();
    phone.set_hook(move |step| {
        if step == "have logged in" {
            server.set_reachable(false);
        }
        Then::GoOn
    });
    for _ in 0..2 {
        world.server.set_reachable(true);
        let refused = logins.log_in_with_key(from_words(NEW_KEY)).await;
        assert_eq!(refused.unwrap_err().kind, ErrorKind::Network);
        assert_eq!((stands(&account), phone.key().await), ((Phase::SignedOut, None), None));
        assert_eq!(phone.places(), (0, 0, 0));
    }

    phone.drop_hook();
    world.server.set_reachable(true);
    logins.log_in_with_key(from_words(NEW_KEY)).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(phone.key().await, Some(user));
}

/// Whoever asks this clock has to wait for six minutes. It is right.
struct SlowToAnswer(ManualClock);

#[async_trait]
impl Clock for SlowToAnswer {
    fn now(&self) -> Timestamp {
        self.0.advance(6 * MINUTE);
        self.0.now()
    }

    async fn sleep(&self, duration: Duration) {
        self.0.sleep(duration).await;
    }
}

#[tokio::test]
async fn a_wrong_clock_is_told_from_a_wrong_key() {
    let world = World::new();
    sign_up(&world);
    for (off, is_in_time) in [(9, true), (11, false)] {
        for is_early in [false, true] {
            let phone = Phone::new(&world);
            let account = phone.open().await;
            world.clock.advance(20 * MINUTE);
            let now = world.clock.now();
            let there = match is_early {
                true => now.saturating_sub(off * MINUTE),
                false => now.saturating_add(off * MINUTE),
            };
            let clock = Arc::new(ManualClock::new(there));
            let logins = Logins::new(&account, phone.edge.clone(), clock);
            let result = logins.log_in_with_key(from_words(KEY)).await;
            if is_in_time {
                result.unwrap();
                account.log_out(false).await.unwrap();
            } else {
                let refused = result.unwrap_err();
                let expected = (ErrorKind::Conflict, codes::CLOCK_WRONG);
                assert_eq!((refused.kind, refused.code.as_str()), expected);
                assert_eq!(phone.key().await, None);
            }
        }
    }

    // Nothing is wrong with this one, but the challenge is over by then.
    let phone = Phone::new(&world);
    let account = phone.open().await;
    let logins = Logins::new(
        &account,
        phone.edge.clone(),
        Arc::new(SlowToAnswer(world.clock.clone())),
    );
    let refused = logins.log_in_with_key(from_words(KEY)).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_SIGNATURE_INVALID);
}

/// The server ends every login of `user`, who may log in again, and the phone
/// of `account` hears of it.
async fn expire(world: &World, account: &Account, user: &UserId) {
    world.server.matrix().expire_logins(user);
    let login = account.state().login.unwrap();
    let refusal = login.server.takeover().await.unwrap_err();
    account.refused(&login.device_id, &refusal).await;
    assert_eq!(stands(account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
}

#[tokio::test]
async fn logging_in_again_needs_no_words() {
    let world = World::new();
    let (phone, account, logins) = keys_phone(&world).await;
    let user = key_identity(KEY);
    expire(&world, &account, &user).await;
    world.server.set_reachable(false);
    let refused = logins.log_in_again_with_key().await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
    world.server.set_reachable(true);
    logins.log_in_again_with_key().await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);

    // Its archive is lost.
    drop(logins);
    phone.close(account).await;
    let (_, secret) = phone.place("archive");
    phone.edge.secrets.delete(&secret).await.unwrap();
    let account = phone.open().await;
    let logins = self::logins(&world, &phone, &account);
    logins.log_in_again_with_key().await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(!has_note(&account).await);

    // Whoever has logged out needs them.
    take_note(&account).await;
    account.log_out(true).await.unwrap();
    let refused = logins.log_in_again_with_key().await;
    assert_eq!(code(refused), identity_codes::NO_KEY_IDENTITY);
    logins.log_in_with_key(from_words(KEY)).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert!(has_note(&account).await);
    assert_eq!(phone.key().await, Some(user));
}

#[tokio::test]
async fn logging_in_again_makes_no_account() {
    let world = World::new();
    let (_phone, account, logins) = new_phone(&world).await;
    let user = key_identity(KEY);
    let granted = world.server.let_in(&user);
    let key = from_words(KEY);
    account.enter_with_key(&world.address(), &granted, key).await.unwrap();
    expire(&world, &account, &user).await;
    // The server has lost the account. A new one would have nothing of it.
    let refused = logins.log_in_again_with_key().await;
    assert_eq!(code(refused), USIR_AUTH_KEY_NOT_REGISTERED);
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::LogInAgain)));
}

#[tokio::test]
async fn a_deleted_account_says_so() {
    let world = World::new();
    let (phone, account, logins) = keys_phone(&world).await;
    let user = key_identity(KEY);
    account.log_out(true).await.unwrap();

    // The user has deleted it on another phone.
    let server = world.server.api(None);
    let started = server.start_signed_reauth(&ReauthScope::Deactivate, &user, ReauthSigner::Key);
    let reauth_id = started.await.unwrap().reauth_id;
    let key = IdentitySeed::from_bytes(KEY).identity_key();
    let signature = key_reauth::key_reauth(&key, NAME, &reauth_id, ReauthPurpose::Deactivate, world.clock.now());
    let signature = signature.unwrap().to_json();
    let proof = ReauthProof::Key { reauth_id, signature };
    let credential = server.verify_reauth(&proof).await.unwrap().credential;
    server.deactivate(&credential).await.unwrap();

    let refused = logins.log_in_with_key(from_words(KEY)).await;
    assert_eq!(code(refused), error_codes::M_USER_DEACTIVATED);
    assert_eq!(stands(&account), (Phase::ReadOnly, Some(Reason::AccountGone)));
    assert_eq!(phone.key().await, None);
    assert!(has_note(&account).await);

    // It says nothing about the account of somebody else.
    let (_phone, account, logins) = new_phone(&world).await;
    let refused = logins.log_in_with_key(from_words(KEY)).await;
    assert_eq!(code(refused), error_codes::M_USER_DEACTIVATED);
    assert_eq!(stands(&account), (Phase::SignedOut, None));
}

/// Has a code sent to Alice and reads it.
async fn code_for_alice(world: &World, logins: &Logins) -> String {
    let to = CodeAddress::Email(ALICE.to_owned());
    logins.send_code(NAME, &to, None).await.unwrap();
    world.server.last_code(&to).unwrap()
}

#[tokio::test]
async fn the_latest_login_counts() {
    let world = World::new();
    sign_up(&world);
    let (phone, account, logins) = new_phone(&world).await;

    // The words are on their way when the user goes back and has a code sent.
    let mut with_key = pin!(logins.log_in_with_key(from_words(KEY)));
    assert!(futures::poll!(&mut with_key).is_pending());
    let mail_code = code_for_alice(&world, &logins).await;
    assert_eq!(code(with_key.await), error_codes::CANCELLED);
    assert_eq!((stands(&account), phone.key().await), ((Phase::SignedOut, None), None));

    // The other way round. The code is still there as long as the key has
    // not let anybody in.
    let refused = logins.log_in_with_key(from_words([8; 16])).await;
    assert_eq!(code(refused), USIR_AUTH_KEY_NOT_REGISTERED);
    logins.log_in_with_key(from_words(KEY)).await.unwrap();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    account.log_out(false).await.unwrap();
    let refused = logins.log_in_with_code(&mail_code, None).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::InvalidInput);

    // Twice the same.
    let mut first = pin!(logins.log_in_with_key(from_words(KEY)));
    assert!(futures::poll!(&mut first).is_pending());
    logins.log_in_with_key(from_words(KEY)).await.unwrap();
    first.await.unwrap_err();
    assert_eq!(stands(&account), (Phase::SignedIn, None));
    assert_eq!(phone.key().await, Some(key_identity(KEY)));
    eventually(|| phone.places() == (1, 1, 4)).await;
}

#[tokio::test]
async fn a_key_that_nobody_can_read_is_in_the_way() {
    let world = World::new();
    sign_up(&world);
    let (phone, account, logins) = new_phone(&world).await;
    for only_the_seed in [true, false] {
        phone.put_key([8; 16]).await;
        match only_the_seed {
            true => phone.edge.secrets.lose(SEED_NAME),
            false => phone.edge.secrets.lose(KEY_NAME),
        }
        for refused in [
            logins.register_key(None).await,
            logins.log_in_with_key(from_words(KEY)).await,
        ] {
            assert_eq!(code(refused), identity_codes::KEY_IDENTITY_UNREADABLE);
        }
        account.discard_key().await.unwrap();
    }
    logins.log_in_with_key(from_words(KEY)).await.unwrap();
}
