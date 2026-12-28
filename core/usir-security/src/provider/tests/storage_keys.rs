// SPDX-License-Identifier: AGPL-3.0-only

//! What a phone remembers of the recovery keys and passwords that a regular
//! account has had (`provider/storage_keys.rs`): that none of them recovers a
//! later identity, whichever phone it was used on, and that none is refused
//! without need.

use std::collections::BTreeSet;

use usir_types::crypto::RecoveryOutcome;

use super::moving::{backup_of, next_phone, take};
use super::recovering::{
    OTHER_PASSWORD, PASSWORD, Real, TYPED, alices_phone, brings_back, has, known, new_phone, opens_nothing, typed,
};
use super::resetting::{reused, start_over};
use super::setting_up::{DEFAULT_KEY, MASTER_SECRET};
use super::*;
use crate::backup::origin::Origin;
use crate::storage_keys::{STORAGE_KEYS_SECRET, StorageKeys};

/// What Alice takes later.
const NEXT: &str = "what Alice takes after that";

/// What `phone` remembers, as another phone gets it.
pub(super) async fn remembered(phone: &DeviceIdentity) -> Json {
    let kept = phone.archive.record(MODULE, "storage_keys").await.unwrap();
    let kept = kept.map(|kept| serde_json::from_slice::<StorageKeys>(&kept).unwrap());
    serde_json::from_str(&kept.unwrap_or_default().to_secret()).unwrap()
}

/// The keys that `phone` remembers because the user used them, each by its
/// check value and with the identity that it recovered.
pub(super) async fn used(phone: &DeviceIdentity) -> BTreeSet<(String, String)> {
    let remembered = remembered(phone).await;
    let keys = remembered["keys"].as_array().unwrap().iter();
    let used = keys.filter(|key| key["from"] == "used");
    let text = |key: &Json, field: &str| key[field].as_str().unwrap().to_owned();
    used.map(|key| (text(key, "mac"), text(key, "identity"))).collect()
}

/// The phone does not remember any of them any more.
async fn forget(phone: &DeviceIdentity) {
    let gone = ["storage_keys", "typed_keys"].map(|key| Mutation::SetRecord {
        module: MODULE.to_owned(),
        key: key.to_owned(),
        value: None,
    });
    phone.archive.commit(gone.to_vec()).await.unwrap();
}

/// All that the server has in the secret storage of the account of `phone`, by
/// the names of the account data.
async fn storage_of(setup: &Setup<'_, RealIdentityHarness>, phone: &Real<'_>) -> Vec<(String, Json)> {
    let id = phone.client.default_recovery_key_id().await.unwrap().unwrap();
    let description = format!("m.secret_storage.key.{id}");
    let names = [
        DEFAULT_KEY,
        &description,
        MASTER_SECRET,
        "m.cross_signing.self_signing",
        "m.cross_signing.user_signing",
        "m.megolm_backup.v1",
        RECORD_KEY_SECRET,
        STORAGE_KEYS_SECRET,
    ];
    let user = phone.user_id();
    let content = |name: &str| setup.server.account_data(&user, name).expect(name);
    names.map(|name| (name.to_owned(), content(name))).to_vec()
}

/// `secret` will not do for a new identity of the account of `phone`.
async fn is_refused(phone: &Real<'_>, secret: &str, what: &str) {
    let refused = phone.identity.start_reset(Some(secret)).await.expect_err(what);
    assert_eq!(code(refused), reused(), "{what}");
}

/// Every way to know the keys that a secret opens, together with keys that it
/// does not open: what decides is whether it has recovered the identity that
/// the phone holds, or may have recovered another one.
#[test]
fn what_is_remembered_decides_whether_a_secret_will_do() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2100).await;
        let now = alice.master_key().await;
        let before = MasterKey::new("before".to_owned());
        let new_key = || RecoverySecret::Key(alice.client.generate_recovery_key().unwrap());
        let (secret, other) = (new_key(), new_key());
        for opened in 0..1_u32 << 6 {
            let is_opened = |way: usize| opened & (1 << way) != 0;
            let mut keys = StorageKeys::default();
            for way in 0..6 {
                let of = if is_opened(way) { &secret } else { &other };
                let check = alice.client.recovery_key_check(of).await.unwrap();
                keys = match way {
                    0 => keys.used(check, before.clone(), &[]),
                    1 => keys.used(check, now.clone(), &[]),
                    2 => keys.shown(check, Some(now.clone())),
                    3 => keys.shown(check, Some(before.clone())),
                    4 => keys.shown(check, None),
                    _ => keys.typed(check),
                };
            }
            alice.identity.remember_keys(|_| keys).await.unwrap();
            for opens_it in [false, true] {
                let may = alice.identity.may_recover(&now, &secret, opens_it).await.unwrap();
                let is_doubtful = (3..6).any(is_opened);
                let expected = !is_opened(0) && (opens_it || is_opened(1) || !is_doubtful);
                assert_eq!(may, expected, "{opened:06b} {opens_it}");
            }
            // For an identity that is still to come any of them is too much.
            let refused = alice.identity.check_is_new(&secret).await;
            assert_eq!(refused.map_err(code), if opened == 0 { Ok(()) } else { Err(reused()) });
        }
    });
}

/// Whoever has an old phone of the account, and works with the server, has the
/// account's identity from before a reset, and everything that the storage of
/// that time held. What the user takes for the new one does not open it when
/// it is put back, on whichever phone they type it.
#[test]
fn what_the_server_puts_back_does_not_open() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2110).await;
        let user = alice.user_id();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let old = setup.server.shown_identity(&user).unwrap();
        let old_key = alice.master_key().await;
        let saved = storage_of(&setup, &alice).await;

        // Alice goes on with another password, and starts over later.
        alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
        for typed in [PASSWORD, TYPED, OTHER_PASSWORD] {
            is_refused(&alice, typed, typed).await;
        }
        start_over(&setup, &alice, Some(NEXT)).await.unwrap();
        brings_back(&setup, &alice, NEXT, &[], "the new one").await;

        for (name, content) in saved {
            setup.server.set_account_data(&user, &name, Some(content)).unwrap();
        }
        setup.server.show_identity(&user, &old).unwrap();
        let new = new_phone(&setup, &alice, 2111).await;
        let refused = new.identity.restore_keys(Some(NEXT)).await.unwrap_err();
        assert_eq!(refused.code, matrix_codes::RECOVERY_SECRET_WRONG);
        assert_eq!(new.client.held_master_key().await.unwrap(), None);
        // The first one would have opened it.
        let another = new_phone(&setup, &alice, 2112).await;
        another.identity.restore_keys(Some(PASSWORD)).await.unwrap();
        assert_eq!(another.master_key().await, old_key);
    });
}

/// A phone that remembers nothing any more still sees that a secret opens
/// another identity than the account's, as long as the server has that.
#[test]
fn what_opens_another_identity_will_not_do() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2115).await;
        let user = alice.user_id();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let saved = storage_of(&setup, &alice).await;
        start_over(&setup, &alice, Some(NEXT)).await.unwrap();
        for (name, content) in saved {
            setup.server.set_account_data(&user, &name, Some(content)).unwrap();
        }
        forget(&alice.identity).await;
        let refused = alice.identity.set_recovery(PASSWORD).await.unwrap_err();
        assert_eq!(code(refused), reused());
        // The account may have got yet another one meanwhile, which this phone
        // does not hold.
        harness.network.slow_down("cross_signing_master_secret");
        let another = async {
            harness.network.slow_request().await;
            setup.server.show_identity(&user, &MasterKey::new("another")).unwrap();
        };
        let (set, ()) = join(alice.identity.set_recovery(PASSWORD), another).await;
        assert_eq!(set.unwrap_err().code, codes::CROSS_SIGNING_NOT_HELD);
    });
}

/// The server can hide what it has while the user starts over. The phone knows
/// all the same what was used on it.
#[test]
fn a_server_that_hides_its_storage_changes_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2120).await;
        let key = alice.client.generate_recovery_key().unwrap().expose().to_owned();
        for secret in [PASSWORD, &key] {
            alice.identity.set_recovery(secret).await.unwrap();
        }
        let user = alice.user_id();
        for name in [DEFAULT_KEY, MASTER_SECRET] {
            setup.server.set_account_data(&user, name, None).unwrap();
        }
        for name in [
            "m.cross_signing.self_signing",
            "m.cross_signing.user_signing",
            "m.megolm_backup.v1",
        ] {
            setup.server.set_account_data(&user, name, None).unwrap();
        }
        for name in [RECORD_KEY_SECRET, STORAGE_KEYS_SECRET, "org.usir.secret_names"] {
            setup.server.set_account_data(&user, name, None).unwrap();
        }
        assert!(!alice.client.opens_recovery_key(&typed(&key, &alice)).await.unwrap());
        for phone in [&alice.identity, &restarted(&alice.identity)] {
            for secret in [PASSWORD, TYPED, &key, &key.replace(' ', "")] {
                let refused = phone.start_reset(Some(secret)).await.unwrap_err();
                assert_eq!(code(refused), reused(), "{secret}");
            }
        }
        start_over(&setup, &alice, Some(NEXT)).await.unwrap();
        brings_back(&setup, &alice, NEXT, &[], "with a new one").await;
    });
}

/// What the user sets on one phone another one learns also when no message
/// reaches it, from the server: it knows it again after a reset, and does not
/// mind it before.
#[test]
fn what_another_phone_has_set_is_known_as_well() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2130).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let other = new_phone(&setup, &alice, 2131).await;
        other.identity.restore_keys(Some(PASSWORD)).await.unwrap();
        alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
        // As it does once a day.
        other.identity.look_at_recovery().await.unwrap();
        alice.identity.set_recovery(NEXT).await.unwrap();
        other.identity.look_at_recovery().await.unwrap();
        assert_eq!(known(&other).await, has(Recovery::Password));

        // It reads what the first one has put there once it has the secret.
        other.identity.set_recovery(NEXT).await.unwrap();
        assert_eq!(used(&other.identity).await, used(&alice.identity).await);
        // While the account has the same identity, any of them will do.
        for secret in [OTHER_PASSWORD, PASSWORD, NEXT] {
            other.identity.set_recovery(secret).await.unwrap();
        }
        let last = "a password of the other phone";
        alice.identity.set_recovery(last).await.unwrap();
        // It asks what there is right when it starts over.
        for secret in [PASSWORD, OTHER_PASSWORD, NEXT, last] {
            is_refused(&other, secret, secret).await;
        }
        let new = "the first of the new identity";
        start_over(&setup, &other, Some(new)).await.unwrap();
        for secret in [PASSWORD, OTHER_PASSWORD, NEXT, last] {
            let refused = other.identity.set_recovery(secret).await.unwrap_err();
            assert_eq!(code(refused), reused(), "{secret}");
        }
        brings_back(&setup, &other, new, &[], "after they were refused").await;
    });
}

/// A new phone has only what the user types on it. With that it learns as
/// well what they had before.
#[test]
fn a_new_phone_learns_what_was_used_before() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2140).await;
        let key = alice.client.generate_recovery_key().unwrap().expose().to_owned();
        for secret in [PASSWORD, &key, OTHER_PASSWORD, &key] {
            alice.identity.set_recovery(secret).await.unwrap();
        }
        let first = used(&alice.identity).await;
        assert_eq!(first.len(), 3, "each once: {first:?}");

        let new = new_phone(&setup, &alice, 2141).await;
        new.identity.restore_keys(Some(&key)).await.unwrap();
        assert_eq!(used(&new.identity).await, first);
        // And hands it on, together with what it adds.
        new.identity.set_recovery(NEXT).await.unwrap();
        let next = new_phone(&setup, &alice, 2142).await;
        next.identity.restore_keys(Some(NEXT)).await.unwrap();
        assert!(used(&next.identity).await.is_superset(&first));
        for secret in [PASSWORD, &key, OTHER_PASSWORD, NEXT] {
            is_refused(&next, secret, secret).await;
        }
        let last = "a password of the last phone";
        start_over(&setup, &next, Some(last)).await.unwrap();
        // The same on a phone that comes after the reset.
        let after = new_phone(&setup, &alice, 2143).await;
        after.identity.restore_keys(Some(last)).await.unwrap();
        for secret in [PASSWORD, &key, OTHER_PASSWORD, NEXT] {
            let refused = after.identity.set_recovery(secret).await.unwrap_err();
            assert_eq!(code(refused), reused(), "{secret}");
            is_refused(&after, secret, secret).await;
        }
    });
}

/// The user tries the passwords that they remember before they start over.
/// One that did not work may have been the account's earlier: this phone does
/// not take it, unless it turns out to be the present one.
#[test]
fn what_the_user_typed_in_vain_will_not_do() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2150).await;
        let key = alice.client.generate_recovery_key().unwrap().expose().to_owned();
        for secret in [PASSWORD, &key, OTHER_PASSWORD] {
            alice.identity.set_recovery(secret).await.unwrap();
        }
        let new = new_phone(&setup, &alice, 2151).await;
        for wrong in [PASSWORD, &key, TYPED] {
            let error = new.identity.restore_keys(Some(wrong)).await.unwrap_err();
            assert_eq!(error.code, matrix_codes::RECOVERY_SECRET_WRONG, "{wrong}");
        }
        // The connection breaks when they come to the right one.
        harness.network.break_after(0, false);
        let error = new.identity.restore_keys(Some(OTHER_PASSWORD)).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Network);
        assert!(!harness.network.is_whole());
        for secret in [PASSWORD, &key, OTHER_PASSWORD] {
            for phone in [&new.identity, &restarted(&new.identity)] {
                let refused = phone.start_reset(Some(secret)).await.unwrap_err();
                assert_eq!(code(refused), reused(), "{secret}");
            }
        }
        // The account does not get what was only typed.
        assert_eq!(remembered(&new.identity).await["keys"].as_array().unwrap().len(), 1);

        // Nothing is wrong with the right one after all.
        new.identity.restore_keys(Some(OTHER_PASSWORD)).await.unwrap();
        new.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
        brings_back(&setup, &new, OTHER_PASSWORD, &[], "the right one").await;
        // By now it knows the others from the account.
        new.identity.set_recovery(PASSWORD).await.unwrap();

        // A phone that the old one verified knows nothing more than what was
        // typed.
        let verified = new_phone(&setup, &alice, 2152).await;
        let error = verified.identity.restore_keys(Some(&key)).await.unwrap_err();
        assert_eq!(error.code, matrix_codes::RECOVERY_SECRET_WRONG);
        let keys = private_keys_of(&alice).await;
        verified.client.import_private_keys(&keys).await.unwrap();
        let refused = verified.identity.set_recovery(&key).await.unwrap_err();
        assert_eq!(code(refused), reused());
        verified.identity.set_recovery(NEXT).await.unwrap();
        brings_back(&setup, &verified, NEXT, &[], "on the phone that was verified").await;
        // It has seen the key of the one before.
        is_refused(&verified, PASSWORD, "the one before").await;

        // Whatever was in the way of the right one, it opens what the phone
        // has got by now.
        let verified = new_phone(&setup, &alice, 2153).await;
        harness.network.break_after(0, false);
        let error = verified.identity.restore_keys(Some(NEXT)).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Network);
        is_refused(&verified, NEXT, "for a new identity").await;
        verified.client.import_private_keys(&keys).await.unwrap();
        verified.identity.set_recovery(NEXT).await.unwrap();
    });
}

pub(super) async fn private_keys_of(phone: &Real<'_>) -> usir_types::crypto::PrivateKeys {
    phone.client.export_private_keys().await.unwrap()
}

/// What the server shows can only add to what a phone does not take: it cannot
/// have it forget that something may be from before.
#[test]
fn the_server_cannot_talk_it_away() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2160).await;
        let user = alice.user_id();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let id = alice.client.default_recovery_key_id().await.unwrap().unwrap();
        let description = format!("m.secret_storage.key.{id}");
        let old = [DEFAULT_KEY, &description].map(|name| (name, setup.server.account_data(&user, name)));
        // A phone on which the user typed the old one after a reset.
        start_over(&setup, &alice, Some(NEXT)).await.unwrap();
        let new = new_phone(&setup, &alice, 2161).await;
        new.identity.restore_keys(Some(PASSWORD)).await.unwrap_err();
        // It got the new identity from the old phone, so not what that has
        // remembered.
        let keys = private_keys_of(&alice).await;
        new.client.import_private_keys(&keys).await.unwrap();
        let refused = new.identity.set_recovery(PASSWORD).await.unwrap_err();
        assert_eq!(code(refused), reused());

        let present = [DEFAULT_KEY, &description].map(|name| (name, setup.server.account_data(&user, name)));
        for (name, content) in old {
            setup.server.set_account_data(&user, name, content).unwrap();
        }
        for phone in [&new, &alice] {
            phone.identity.look_at_recovery().await.unwrap();
        }
        for (name, content) in present {
            setup.server.set_account_data(&user, name, content).unwrap();
        }
        for phone in [&new, &alice] {
            let refused = phone.identity.set_recovery(PASSWORD).await.unwrap_err();
            assert_eq!(code(refused), reused());
        }
        opens_nothing(&new, PASSWORD, "after a reset").await;
    });
}

/// A password is made into a key once for each that may speak against it, and
/// not for the others.
#[test]
fn it_is_tried_on_as_few_as_can_be() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2170).await;
        let sets = async |secret: &str, times: usize| {
            let before = setup.server.derivations();
            alice.identity.set_recovery(secret).await.unwrap();
            assert_eq!(setup.server.derivations() - before, times, "{secret}");
        };
        sets(PASSWORD, 1).await;
        // Whether it opens what is there, and then a key of its own.
        sets(OTHER_PASSWORD, 2).await;
        sets(OTHER_PASSWORD, 1).await;
        let before = setup.server.derivations();
        let refused = alice.identity.start_reset(Some(PASSWORD)).await.unwrap_err();
        assert_eq!(code(refused), reused());
        assert_eq!(setup.server.derivations() - before, 2);
        let before = setup.server.derivations();
        start_over(&setup, &alice, Some(NEXT)).await.unwrap();
        assert_eq!(setup.server.derivations() - before, 3);
        // From now on the two of the identity before always count.
        sets("the fourth password of Alice", 1 + 2 + 1).await;
        sets("the fourth password of Alice", 1 + 2).await;
        sets("the fifth password of Alice", 1 + 2 + 1).await;
    });
}

/// Whoever types the same wrong one again does not wait for it again. A phone
/// remembers it once, and keeps none of them in its memory when it has the
/// right one.
#[test]
fn the_same_wrong_one_costs_nothing_more() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2175).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let new = new_phone(&setup, &alice, 2176).await;
        let key = alice.client.generate_recovery_key().unwrap().expose().to_owned();
        // Whether it opens what is there, and then a key of its own.
        for (wrong, times) in [(OTHER_PASSWORD, 2), (OTHER_PASSWORD, 0), (&key, 0), (&key, 0)] {
            let before = setup.server.derivations();
            let error = new.identity.restore_keys(Some(wrong)).await.unwrap_err();
            assert_eq!(error.code, matrix_codes::RECOVERY_SECRET_WRONG);
            assert_eq!(setup.server.derivations() - before, times, "{wrong}");
        }
        let typed = new.identity.archive.record(MODULE, "typed_keys").await.unwrap();
        let typed: Json = serde_json::from_slice(&typed.unwrap()).unwrap();
        assert_eq!(typed["keys"].as_array().unwrap().len(), 2);
        assert!(lock(&new.identity.typed_last).is_some());
        new.identity.restore_keys(Some(PASSWORD)).await.unwrap();
        assert!(lock(&new.identity.typed_last).is_none());
    });
}

/// The server may have got it when the answer does not arrive, and the phone
/// remembers it before it goes on.
#[test]
fn one_that_was_set_by_half_is_known_again() {
    for heard in [false, true] {
        let harness = RealIdentityHarness::new();
        let setup = Setup::new(&harness);
        block_on(async {
            let alice = alices_phone(&setup, 2178).await;
            harness.network.break_at("enable_recovery", heard);
            let error = alice.identity.set_recovery(PASSWORD).await.unwrap_err();
            assert_eq!(error.kind, ErrorKind::Network);
            assert_eq!(used(&alice.identity).await.len(), 1, "{heard}");
            setup
                .server
                .set_account_data(&alice.user_id(), DEFAULT_KEY, None)
                .unwrap();
            is_refused(&alice, PASSWORD, "whether or not the server has it").await;
        });
    }
}

/// What a phone remembers goes with its archive: to the next phone, together
/// with everything else, and to the next login. What the user has only typed
/// stays where it was.
#[test]
fn a_backup_takes_it_along() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2180).await;
        for secret in [PASSWORD, OTHER_PASSWORD] {
            alice.identity.set_recovery(secret).await.unwrap();
        }
        alice.identity.restore_keys(Some(TYPED)).await.unwrap_err();
        is_refused(&alice, TYPED, "where it was typed").await;
        let body = backup_of(&alice).await;
        let new = next_phone(&setup, &alice.user_id(), 2181).await;
        // It has seen the last one by itself.
        new.look_at_recovery().await.unwrap();
        for _ in 0..2 {
            assert_eq!(take(&new, &body, Origin::Own).await.unwrap().left_out, 0);
            assert_eq!(used(&new).await, used(&alice.identity).await);
        }
        for secret in [PASSWORD, OTHER_PASSWORD] {
            let refused = new.start_reset(Some(secret)).await.unwrap_err();
            assert_eq!(code(refused), reused(), "{secret}");
        }
        assert_eq!(new.archive.record(MODULE, "typed_keys").await.unwrap(), None);
        // One that has more keeps that, and all of it is newer.
        alice.identity.set_recovery(NEXT).await.unwrap();
        let all = remembered(&alice.identity).await;
        assert_eq!(all["keys"].as_array().unwrap().len(), 3);
        let alice = Arc::new(restarted(&alice.identity));
        take(&alice, &body, Origin::Own).await.unwrap();
        assert_eq!(remembered(&alice).await, all);
    });
}

/// What a later version of the app has put into the account stays as it is, and
/// what nobody can read counts as nothing: neither keeps the user from setting
/// what recovers the account.
#[test]
fn what_cannot_be_read_is_in_nobodys_way() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2190).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let secret = typed(PASSWORD, &alice);
        let there = async || {
            let there = alice
                .client
                .secret(&secret, STORAGE_KEYS_SECRET)
                .await
                .unwrap()
                .unwrap();
            String::from_utf8(there.expose().to_vec()).unwrap()
        };
        let ours = there().await;
        for (text, stays) in [
            (r#"{"v":2,"keys":"elsewhere"}"#, true),
            ("[]", false),
            ("not JSON", false),
        ] {
            let value = SecretBytes::new(text.as_bytes().to_vec());
            alice
                .client
                .set_secret(&secret, STORAGE_KEYS_SECRET, &value)
                .await
                .unwrap();
            let new = new_phone(&setup, &alice, 2191).await;
            new.identity.restore_keys(Some(PASSWORD)).await.unwrap();
            assert_eq!(used(&new.identity).await.len(), 1, "{text}");
            alice.identity.set_recovery(PASSWORD).await.unwrap();
            assert_eq!(there().await, if stays { text } else { &ours });
        }

        // And what nobody can decrypt.
        let user = alice.user_id();
        let stored = || setup.server.account_data(&user, STORAGE_KEYS_SECRET).unwrap();
        let mut broken = stored();
        for copy in broken["encrypted"].as_object_mut().unwrap().values_mut() {
            copy["mac"] = json!("AAAA");
        }
        setup
            .server
            .set_account_data(&user, STORAGE_KEYS_SECRET, Some(broken))
            .unwrap();
        let new = new_phone(&setup, &alice, 2191).await;
        new.identity.restore_keys(Some(PASSWORD)).await.unwrap();
        assert_eq!(used(&new.identity).await.len(), 1);
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        assert_eq!(there().await, ours);
        // What is right already is not written again.
        harness.network.requests();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        assert!(!harness.network.requests().contains(&"set_secret"));

        // The same for what the phone itself has kept.
        let damaged = Mutation::SetRecord {
            module: MODULE.to_owned(),
            key: "storage_keys".to_owned(),
            value: Some(b"damaged".to_vec()),
        };
        alice.identity.archive.commit(vec![damaged]).await.unwrap();
        is_refused(&alice, PASSWORD, "by what the server has").await;
        start_over(&setup, &alice, Some(NEXT)).await.unwrap();
        brings_back(&setup, &alice, NEXT, &[], "with a new one").await;
    });
}

/// A phone that cannot write it down still says what is wrong with a password.
/// The right one is typed once more then.
#[test]
fn it_says_what_is_wrong_when_it_cannot_remember() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 2200).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let new = new_phone(&setup, &alice, 2201).await;
        let archive = harness.archive(&new.identity);
        archive.archive.fail_next_commit();
        for is_remembered in [false, true] {
            let error = new.identity.restore_keys(Some(OTHER_PASSWORD)).await.unwrap_err();
            assert_eq!(error.code, matrix_codes::RECOVERY_SECRET_WRONG);
            let typed = new.identity.archive.record(MODULE, "typed_keys").await.unwrap();
            assert_eq!(typed.is_some(), is_remembered);
        }
        archive.archive.fail_next_commit();
        let error = new.identity.restore_keys(Some(PASSWORD)).await.unwrap_err();
        assert_eq!(error.kind, ErrorKind::Internal);
        let restored = new.identity.restore_keys(Some(PASSWORD)).await.unwrap();
        assert_eq!(restored, RecoveryOutcome::Complete);
        assert_eq!(used(&new.identity).await, used(&alice.identity).await);
    });
}
