// SPDX-License-Identifier: AGPL-3.0-only

//! The account of a key that has replaced another one, on a phone that has
//! only its 12 words ([`StoredKey::of_account`]).

use usir_types::error::codes as error_codes;
use usir_types::key_rotation::KEY_ROTATION_SECRET;

use super::recovering::Real;
use super::replacing::{QUIET, World};
use super::setting_up::{DEFAULT_KEY, damage, default_key};
use super::*;
use crate::declaration::DECLARATION_CTX;
use crate::mnemonic::Language;
use crate::stored_key::{StoredKey, codes as key_codes};

/// The secrets that say which keys the account has replaced.
const SECRETS: [&str; 2] = [IDENTITY_CHAIN_SECRET, KEY_ROTATION_SECRET];

/// The requests that ask about them and about the profile.
const REQUESTS: [&str; 3] = ["secret", "key_rotation_chain", "profile_field"];

/// `key` as its 12 words give it.
fn by_its_words(key: &StoredKey) -> StoredKey {
    let words = mnemonic::to_text(&key.0.seed, Language::English);
    let brought = StoredKey::from_mnemonic(&words, SERVER).unwrap();
    assert!(!brought.is_same_as(key));
    brought
}

/// Whose `key` is, on a new phone that the server has logged in to `user`.
async fn asks(world: &World<'_>, key: StoredKey, user: &UserId) -> Result<StoredKey> {
    let phone = world.setup.phone(1999);
    phone.log_in(&world.setup.server, user).await;
    let identity = &phone.identity;
    key.of_account(user, &*identity.matrix, &*identity.crypto).await
}

/// Which places of an account say what keys it has replaced: the two secrets
/// and the profile.
struct Places<'a> {
    world: &'a World<'a>,
    user: UserId,
    secrets: Vec<Json>,
    declaration: Json,
}

impl<'a> Places<'a> {
    /// All of them do, for `phone`, which has replaced its key.
    fn of(world: &'a World<'a>, phone: &Real<'_>) -> Self {
        let (setup, user) = (&world.setup, phone.user_id());
        let kept = SECRETS.map(|secret| setup.server.account_data(&user, secret));
        Self {
            world,
            secrets: kept.map(|content| content.expect("a secret")).to_vec(),
            declaration: setup.harness.network.profile(&user).expect("a declaration"),
            user,
        }
    }

    /// The server shows only some of them.
    fn show(&self, places: [bool; 3]) {
        let setup = &self.world.setup;
        for ((secret, content), is_there) in SECRETS.iter().zip(&self.secrets).zip(places) {
            let content = is_there.then(|| content.clone());
            setup.server.set_account_data(&self.user, secret, content).unwrap();
        }
        match places[2] {
            true => setup.harness.network.set_profile(&self.user, self.declaration.clone()),
            false => setup.harness.set_declaration(&self.user, None),
        }
    }
}

/// `places` without all but the one at `index`.
fn only(index: usize) -> [bool; 3] {
    [0, 1, 2].map(|place| place == index)
}

fn told<T: std::fmt::Debug>(result: Result<T>) -> (ErrorKind, String) {
    let error = result.unwrap_err();
    (error.kind, error.code)
}

/// From the moment that the server lets the user in with the new key, its 12
/// words are all that another phone needs, wherever the replacement stopped.
#[test]
fn the_words_are_enough_wherever_the_replacement_stopped() {
    block_on(async {
        for is_heard in [true, false] {
            let mut stopped = 0;
            for answered in 0.. {
                let what = format!("{answered} answered, {is_heard}");
                let harness = RealIdentityHarness::new();
                let world = World::new(&harness);
                let replacing = world.about_to_replace(1900).await;
                let phone = &replacing.before.phone;
                harness.network.break_after(answered, is_heard);
                let replaced = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
                let is_done = harness.network.is_whole();
                if !is_done && world.lets_in(&replacing.new).await.is_err() {
                    continue;
                }
                let key = asks(&world, by_its_words(&replacing.new), &phone.user_id()).await;
                assert!(key.expect(&what).is_same_as(&replacing.new), "{what}");
                if is_done {
                    assert_eq!(replaced, Ok(SetUp::Ready), "{what}");
                    break;
                }
                stopped += 1;
            }
            assert!(stopped > 20, "{stopped}");
        }
    });
}

/// One place is enough. Without any the words are no use, and that is only
/// said when every place has answered.
#[test]
fn each_place_says_whose_it_is() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1910).await;
        let phone = &replacing.before.phone;
        // Everything is new, and what led to the last key backup still there.
        harness.network.break_at("finish_key_rotation", false);
        let stopped = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
        assert_eq!(stopped.unwrap_err().kind, ErrorKind::Network);
        let places = Places::of(&world, phone);
        let asks = || asks(&world, by_its_words(&replacing.new), &places.user);
        let is_found = |key: Result<StoredKey>| key.unwrap().is_same_as(&replacing.new);

        assert!(is_found(asks().await));
        for (index, request) in REQUESTS.into_iter().enumerate() {
            places.show(only(index));
            assert!(is_found(asks().await), "{request}");
            // What does not get an answer may be there.
            harness.network.break_at(request, false);
            assert_eq!(told(asks().await).0, ErrorKind::Network, "{request}");
        }
        for (index, request) in REQUESTS.into_iter().take(2).enumerate() {
            // It does not matter when the next place has it.
            places.show(only(index + 1));
            harness.network.break_at(request, false);
            assert!(is_found(asks().await), "{request}");
        }
        for (index, secret) in SECRETS.into_iter().enumerate() {
            places.show(only(index));
            damage(&world.setup, &places.user, secret);
            assert_eq!(told(asks().await).1, key_codes::KEY_HISTORY_MISSING, "{secret}");
        }
        places.show([false; 3]);
        let missing = (ErrorKind::NotFound, key_codes::KEY_HISTORY_MISSING.to_owned());
        assert_eq!(told(asks().await), missing);
        // Nor does the server say what opens the secrets.
        places.show([true, true, false]);
        let fake = &world.setup.server;
        fake.set_account_data(&places.user, DEFAULT_KEY, None).unwrap();
        for secret in SECRETS {
            fake.set_account_data(&places.user, secret, None).unwrap();
        }
        assert_eq!(told(asks().await), missing);
    });
}

/// The server says that the key is of another account, and shows there
/// whatever it has of the right one.
#[test]
fn the_server_cannot_say_whose_it_is() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1920).await;
        let phone = &replacing.before.phone;
        harness.network.break_at("finish_key_rotation", false);
        let stopped = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
        assert_eq!(stopped.unwrap_err().kind, ErrorKind::Network);
        let user = phone.user_id();
        let other = world.setup.key_account(1921).await;
        let theirs = other.user_id();
        let missing = (ErrorKind::NotFound, key_codes::KEY_HISTORY_MISSING.to_owned());
        assert_eq!(told(asks(&world, by_its_words(&replacing.new), &theirs).await), missing);

        let fake = &world.setup.server;
        let default = default_key(&world.setup, &user);
        for name in [DEFAULT_KEY, &default].into_iter().chain(SECRETS) {
            let content = fake.account_data(&user, name);
            assert!(content.is_some(), "{name}");
            fake.set_account_data(&theirs, name, content).unwrap();
        }
        let declaration = harness.network.profile(&user).unwrap();
        harness.network.set_profile(&theirs, declaration);
        assert_eq!(told(asks(&world, by_its_words(&replacing.new), &theirs).await), missing);

        // On another server the account would sign for that one. And a file
        // says whose its key is.
        let elsewhere = UserId::new(user.as_str().replace(SERVER, "hs9.usir.test"));
        let file = StoredKey::from_backup(&replacing.new.key_file(harness.clock.now())).unwrap();
        let identity = &phone.identity;
        for (key, account) in [(by_its_words(&replacing.new), &elsewhere), (file, &theirs)] {
            harness.network.requests();
            let refused = key.of_account(account, &*identity.matrix, &*identity.crypto).await;
            assert_eq!(
                told(refused),
                (ErrorKind::Unavailable, error_codes::M_UNKNOWN.to_owned())
            );
            assert_eq!(harness.network.requests(), [""; 0]);
        }
        // The words of a key that never replaced another say it themselves.
        let own = StoredKey::read(&*other.identity.secrets).await.unwrap().unwrap();
        let same = own.of_account(&theirs, &*identity.matrix, &*identity.crypto).await;
        assert_eq!(same.unwrap().user_id(), &theirs);
        assert_eq!(harness.network.requests(), [""; 0]);
    });
}

/// Somebody signs that the user's key has replaced theirs, and shows that in
/// their own account, where the server says that the key belongs. It takes the
/// key itself to confirm that.
#[test]
fn nobody_else_can_say_that_it_replaced_theirs() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1940).await;
        let other = world.setup.key_account(1941).await;
        let theirs = other.user_id();
        let first = StoredKey::read(&*other.identity.secrets).await.unwrap().unwrap();
        let [first, key] = [&first, &replacing.new].map(|key| key.0.seed.identity_key());
        let statement = declaration::rotation_statement(&first, &key.public_key(), harness.clock.now()).unwrap();
        let shown = harness.network.profile(&theirs).as_ref().and_then(Value::from_json);
        let Some(Value::Object(mut says)) = shown else {
            panic!("no declaration");
        };
        says.insert("current_key".to_owned(), b64::encode(&key.public_key()).into());
        says.insert("chain".to_owned(), Value::Array(vec![statement]));
        for (signer, counts) in [(&first, false), (&key, true)] {
            signer.sign(&mut says).unwrap();
            let says = Value::Object(says.clone()).to_json();
            harness.network.set_profile(&theirs, says);
            let found = asks(&world, by_its_words(&replacing.new), &theirs).await;
            match counts {
                true => assert_eq!(found.unwrap().user_id(), &theirs),
                false => assert_eq!(told(found).1, key_codes::KEY_HISTORY_MISSING),
            }
        }
    });
}

/// A later version of the app has replaced the key, in a way of its own.
#[test]
fn what_only_a_later_version_can_read_asks_for_the_update() {
    let harness = RealIdentityHarness::new();
    let world = World::new(&harness);
    block_on(async {
        let replacing = world.about_to_replace(1930).await;
        let phone = &replacing.before.phone;
        harness.network.break_at("finish_key_rotation", false);
        let stopped = phone.identity.replace_key(&world.reached_by(phone), QUIET).await;
        assert_eq!(stopped.unwrap_err().kind, ErrorKind::Network);
        let places = Places::of(&world, phone);
        let default = default_key(&world.setup, &places.user);
        let key_id = default.strip_prefix("m.secret_storage.key.").unwrap();
        let recovery = replacing.new.0.recovery().unwrap();
        let asks = || asks(&world, by_its_words(&replacing.new), &places.user);
        let newer = (ErrorKind::Unsupported, codes::KEY_IDENTITY_NEWER.to_owned());
        for index in 0..3 {
            let writes = || match SECRETS.get(index) {
                Some(secret) => {
                    let later = r#"{"later":[],"v":2}"#;
                    let fake = &world.setup.server;
                    fake.write_secret(&places.user, key_id, &recovery, secret, later)
                        .unwrap();
                }
                None => {
                    let later = json!({"ctx": DECLARATION_CTX, "later": [], "v": 2});
                    harness.network.set_profile(&places.user, later);
                }
            };
            places.show([false; 3]);
            writes();
            assert_eq!(told(asks().await), newer, "{index}");
            let another = REQUESTS[(index + 1) % 3];
            harness.network.break_at(another, false);
            assert_eq!(told(asks().await).0, ErrorKind::Network, "{index}");
            places.show([true; 3]);
            writes();
            assert!(asks().await.unwrap().is_same_as(&replacing.new), "{index}");
        }
    });
}
