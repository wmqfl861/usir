// SPDX-License-Identifier: AGPL-3.0-only

//! What a new phone gets back from the server
//! ([`DeviceIdentity::restore_keys`]) with what the user typed, or with the
//! seed of a key identity; what it makes anew where the account lacks it; and
//! what it says when nothing opens. Whether it is everything, the tests of the
//! recovery key check as well (`recovering.rs`).

use std::collections::BTreeSet;
use std::pin::pin;

use futures::future::{Either, select};
use futures::{FutureExt as _, poll};
use usir_types::crypto::RecoveryOutcome;
use usir_types::secret_store::codes as store_codes;

use super::network::turn;
use super::recovering::{
    OTHER_PASSWORD, PASSWORD, Real, TYPED, alices_phone, brings_back, has, known, new_phone, typed,
};
use super::resetting::{NEXT, start_over};
use super::setting_up::{
    BACKUP_SECRET, DAY, DEFAULT_KEY, MASTER_SECRET, damage, default_key, reads_message, registered, with_the_words_of,
    write_message,
};
use super::storage_keys::used;
use super::*;

/// What stops the user, and what the app tells them for it.
type Refused = (ErrorKind, String);

fn conflict(code: &str) -> Refused {
    (ErrorKind::Conflict, code.to_owned())
}

fn wrong(code: &str) -> Refused {
    (ErrorKind::InvalidInput, code.to_owned())
}

async fn refused(phone: &Real<'_>, secret: Option<&str>) -> Refused {
    code(phone.identity.restore_keys(secret).await.unwrap_err())
}

/// Everything, as the app does it. Gives how many room keys have come.
async fn restore(phone: &Real<'_>, secret: Option<&str>) -> Result<Option<u64>> {
    match phone.identity.restore_keys(secret).await? {
        RecoveryOutcome::Complete => phone.identity.restore_room_keys().await,
        RecoveryOutcome::WithoutKeyBackup => Ok(None),
    }
}

/// A text that opens nothing is refused with what the user can do about it:
/// look at the recovery key again, type another one, or nothing. The phone
/// has nothing from it.
#[test]
fn what_opens_nothing_says_why() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1600).await;
        let new = new_phone(&setup, &alice, 1601).await;
        let key = || alice.client.generate_recovery_key().unwrap().expose().to_owned();
        let (own, another) = (key(), key());
        let cut_off = &own[..own.len() - 1];

        let disabled = conflict(matrix_codes::RECOVERY_DISABLED);
        for text in ["", "too short", PASSWORD, cut_off, &own] {
            assert_eq!(refused(&new, Some(text)).await, disabled, "{text}: nothing is set");
        }
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        for text in ["", "too short", OTHER_PASSWORD, cut_off, &own] {
            let expected = wrong(matrix_codes::RECOVERY_SECRET_WRONG);
            assert_eq!(refused(&new, Some(text)).await, expected, "{text}: a password is set");
        }
        alice.identity.set_recovery(&own).await.unwrap();
        for text in ["", "too short", PASSWORD, cut_off] {
            let expected = wrong(matrix_codes::RECOVERY_KEY_MALFORMED);
            assert_eq!(refused(&new, Some(text)).await, expected, "{text}: a key is set");
        }
        let expected = wrong(matrix_codes::RECOVERY_SECRET_WRONG);
        assert_eq!(refused(&new, Some(&another)).await, expected);

        // What no phone of this app has written counts as nothing.
        let description = default_key(&setup, &alice.user_id());
        let written = setup.server.account_data(&alice.user_id(), &description).unwrap();
        let mut made_up = written.clone();
        made_up["passphrase"] = json!({ "algorithm": "m.pbkdf2", "salt": "salt", "iterations": 4_000_000_000_u64 });
        let describe = |description_now: Json| {
            let described = setup
                .server
                .set_account_data(&alice.user_id(), &description, Some(description_now));
            described.unwrap();
        };
        describe(made_up);
        let rejected = conflict(matrix_codes::RECOVERY_PARAMS_REJECTED);
        for (text, expected) in [("too short", disabled), (PASSWORD, rejected.clone()), (&own, rejected)] {
            assert_eq!(
                refused(&new, Some(text)).await,
                expected,
                "{text}: with made-up parameters"
            );
        }
        describe(written);

        assert_eq!(new.client.held_master_key().await.unwrap(), None);
        assert_eq!(refused(&new, None).await, conflict(codes::CROSS_SIGNING_NOT_HELD));
        assert_eq!(new.identity.restore_room_keys().await.unwrap(), None);
        assert!(restore(&new, Some(&own)).await.unwrap().is_some());
    });
}

/// It only reads as long as nothing is missing: the old phone still has the
/// account, and it goes on there when the user calls the new one off.
#[test]
fn it_changes_nothing_that_works() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1605).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let message = write_message(&alice).await;
        let new = new_phone(&setup, &alice, 1606).await;
        harness.network.requests();
        assert_eq!(restore(&new, Some(TYPED)).await.unwrap(), Some(1));
        let asked = [
            "secret",
            "secret",
            "recover",
            "recovery_note",
            "default_recovery_key_id",
            "restore_room_keys_from_backup",
        ];
        assert_eq!(harness.network.requests(), asked);
        assert!(reads_message(&new, &message).await);
        // It has them all by now, and the identity: nothing is to be typed.
        assert_eq!(restore(&new, None).await.unwrap(), Some(0));
        assert_eq!(harness.network.requests(), asked[5..]);
    });
}

/// Where the account lacks the record key, or a key backup that opens with
/// what the user typed, the new phone asks for that all the same, and makes
/// one. That text brings back everything from then on, and the user hears that
/// the room keys are lost, unless it still opens the key backup before the
/// present one, which another app of the user has started: then they come from
/// there. When the user goes on with the old phone after all, that backs up
/// nowhere, and says so.
#[test]
fn what_the_account_lacks_is_made_anew() {
    block_on(async {
        let (complete, without) = (RecoveryOutcome::Complete, RecoveryOutcome::WithoutKeyBackup);
        for (lacks, outcome, comes, on_the_old_phone) in [
            ("the key backup", without, 0, Recovery::Missing),
            ("its key", without, 0, Recovery::Missing),
            // They have come before the new key backup took its place.
            ("the key of a later one", complete, 0, Recovery::Missing),
            ("the record key", complete, 1, Recovery::Password),
            ("one that can be read", complete, 1, Recovery::Password),
        ] {
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let alice = alices_phone(&setup, 1610).await;
            let user = alice.user_id();
            alice.identity.set_recovery(PASSWORD).await.unwrap();
            let message = write_message(&alice).await;
            let new = new_phone(&setup, &alice, 1611).await;
            let lose_it = || match lacks {
                "the key backup" => {
                    let version = setup.server.key_backup(&user, None).unwrap().version;
                    setup.server.delete_key_backup(&user, &version).unwrap();
                }
                "its key" => setup.server.set_account_data(&user, BACKUP_SECRET, None).unwrap(),
                "the key of a later one" => drop(setup.server.add_key_backup(&user).unwrap()),
                "the record key" => setup.server.set_account_data(&user, RECORD_KEY_SECRET, None).unwrap(),
                _ => damage(&setup, &user, RECORD_KEY_SECRET),
            };
            lose_it();
            new.identity.look_at_recovery().await.unwrap();
            assert_eq!(known(&new).await, has(Recovery::Password), "{lacks}");
            assert_eq!(
                new.identity.restore_keys(Some(TYPED)).await.expect(lacks),
                outcome,
                "{lacks}"
            );
            let is_complete = outcome == complete;
            let room_keys = new.identity.restore_room_keys().await;
            assert_eq!(room_keys.unwrap(), Some(comes), "{lacks}");
            assert_eq!(reads_message(&new, &message).await, is_complete, "{lacks}");
            assert_eq!(known(&new).await, has(Recovery::Password), "{lacks}");
            let earlier = [&message];
            brings_back(&setup, &new, PASSWORD, &earlier[..usize::from(is_complete)], lacks).await;

            alice.identity.look_at_recovery().await.unwrap();
            assert_eq!(known(&alice).await.unwrap().has, on_the_old_phone, "{lacks}");
            lose_it();
            alice.identity.set_recovery(PASSWORD).await.expect(lacks);
            brings_back(&setup, &alice, PASSWORD, &earlier, lacks).await;
        }
    });
}

/// The server gives the record key as it was under the password before this
/// one, and names the key of that one as the default. What the user types
/// opens the identity all the same, so it is not wrong.
#[test]
fn a_record_key_under_an_earlier_password_is_made_anew() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1640).await;
        let user = alice.user_id();
        alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
        let key = default_key(&setup, &user);
        let earlier = [DEFAULT_KEY, &key, RECORD_KEY_SECRET].map(|kind| (kind, setup.server.account_data(&user, kind)));
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        for (kind, content) in earlier {
            setup.server.set_account_data(&user, kind, content).unwrap();
        }
        let message = write_message(&alice).await;

        let new = new_phone(&setup, &alice, 1641).await;
        assert_eq!(restore(&new, Some(PASSWORD)).await.unwrap(), Some(1));
        assert!(reads_message(&new, &message).await);
        brings_back(&setup, &new, PASSWORD, &[&message], "after a mixture").await;
    });
}

/// Wherever the connection breaks, the user types the same once more. The room
/// keys come unless the account has nothing left that opens them.
#[test]
fn it_goes_on_wherever_the_connection_broke() {
    block_on(async {
        for (lacks, heard) in ["nothing", "two secrets", "the key of a later key backup"]
            .into_iter()
            .flat_map(|lacks| [(lacks, false), (lacks, true)])
        {
            let has_messages = lacks != "two secrets";
            for answered in 0.. {
                let what = format!("without {lacks}, {answered} answered, heard: {heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let alice = alices_phone(&setup, 1615).await;
                alice.identity.set_recovery(PASSWORD).await.unwrap();
                let message = write_message(&alice).await;
                let user = alice.user_id();
                match lacks {
                    "nothing" => {}
                    "two secrets" => {
                        for secret in [RECORD_KEY_SECRET, BACKUP_SECRET] {
                            setup.server.set_account_data(&user, secret, None).unwrap();
                        }
                    }
                    _ => drop(setup.server.add_key_backup(&user).unwrap()),
                }
                let mut new = new_phone(&setup, &alice, 1616).await;
                harness.network.requests();
                harness.network.break_after(answered, heard);
                let restored = restore(&new, Some(PASSWORD)).await;
                if harness.network.is_whole() {
                    restored.unwrap();
                    assert!(answered >= if lacks == "nothing" { 3 } else { 8 }, "{what}");
                    break;
                }
                match restored {
                    // The old phone finds the new record key by itself.
                    Ok(_) => {
                        let lost = harness.network.requests()[answered];
                        assert!(["devices", "send_to_device"].contains(&lost), "{what}: {lost}");
                    }
                    Err(error) => assert!(error.is_retryable(), "{what}: {error:?}"),
                }
                if answered % 2 == 0 {
                    new.identity = restarted(&new.identity);
                }
                restore(&new, Some(PASSWORD)).await.expect(&what);
                assert_eq!(reads_message(&new, &message).await, has_messages, "{what}");
                let earlier = [&message];
                let earlier = &earlier[..usize::from(has_messages)];
                brings_back(&setup, &new, PASSWORD, earlier, &what).await;
            }
        }
    });
}

/// A phone that has the identity asks the user for nothing any more, who may
/// not type it once more then. Wherever the connection broke or the app was
/// closed, everything else is there, or this phone gets it by itself. Only
/// when the account lacked some of it, the user hears that they have to set it
/// again.
#[test]
fn whoever_has_the_identity_need_not_type_it_again() {
    let lacks = [
        "nothing",
        "the record key",
        "a record key that opens",
        "the key of a later key backup",
    ];
    block_on(async {
        for (lacks, heard) in lacks.into_iter().flat_map(|lacks| [(lacks, false), (lacks, true)]) {
            let is_whole = lacks == "nothing";
            let [mut has_identity, mut is_to_set] = [0; 2];
            for answered in 0.. {
                let what = format!("without {lacks}, {answered} answered, heard: {heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let alice = alices_phone(&setup, 1617).await;
                for password in [OTHER_PASSWORD, PASSWORD] {
                    alice.identity.set_recovery(password).await.unwrap();
                }
                let message = write_message(&alice).await;
                let user = alice.user_id();
                match lacks {
                    "nothing" => {}
                    "the record key" => setup.server.set_account_data(&user, RECORD_KEY_SECRET, None).unwrap(),
                    "a record key that opens" => damage(&setup, &user, RECORD_KEY_SECRET),
                    _ => drop(setup.server.add_key_backup(&user).unwrap()),
                }
                let mut new = new_phone(&setup, &alice, 1618).await;
                harness.network.requests();
                harness.network.break_after(answered, heard);
                let restored = restore(&new, Some(PASSWORD)).await;
                if harness.network.is_whole() {
                    restored.unwrap();
                    break;
                }
                match restored {
                    // The other phones were not told of the new record key.
                    Ok(_) => assert!(!is_whole, "{what}"),
                    Err(error) => assert!(error.is_retryable(), "{what}: {error:?}"),
                }
                if answered % 2 == 0 {
                    new.identity = restarted(&new.identity);
                }
                if new.identity.set_up().await.expect(&what) == SetUp::NotHeld {
                    assert_eq!(cannot_seal(&new.identity).await, waits(), "{what}");
                    continue;
                }
                has_identity += 1;
                new.identity.look_at_recovery().await.expect(&what);
                if known(&new).await.unwrap().has == Recovery::Missing {
                    is_to_set += 1;
                    new.identity.set_recovery(PASSWORD).await.expect(&what);
                }
                assert_eq!(known(&new).await, has(Recovery::Password), "{what}");
                assert!(reads_message(&new, &message).await, "{what}");
                assert_eq!(used(&new.identity).await, used(&alice.identity).await, "{what}");
                if is_whole {
                    let the_same = sealed_with(&alice.identity).await;
                    assert_eq!(can_seal_with(&new.identity).await, Ok(the_same), "{what}");
                }
                brings_back(&setup, &new, PASSWORD, &[&message], &what).await;
            }
            assert!(has_identity > 1, "without {lacks}, heard: {heard}: {has_identity}");
            assert_eq!(is_to_set == 0, is_whole, "without {lacks}, heard: {heard}: {is_to_set}");
        }
    });
}

/// Neither need whoever has started over on another phone, and goes on with one
/// that held the identity before.
#[test]
fn a_phone_of_before_need_not_have_it_typed_again_either() {
    block_on(async {
        for is_closed in [false, true] {
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let alice = alices_phone(&setup, 1660).await;
            alice.identity.set_recovery(PASSWORD).await.unwrap();
            let mut other = new_phone(&setup, &alice, 1661).await;
            restore(&other, Some(PASSWORD)).await.unwrap();
            assert_eq!(other.identity.set_up().await.unwrap(), SetUp::Ready);
            let before = sealed_with(&other.identity).await;
            start_over(&setup, &alice, Some(NEXT)).await.unwrap();
            assert_eq!(other.identity.set_up().await.unwrap(), SetUp::NotHeld);

            harness.network.break_at("recover", true);
            let broken = restore(&other, Some(NEXT)).await.unwrap_err();
            assert!(broken.is_retryable(), "{broken:?}");
            if is_closed {
                other.identity = restarted(&other.identity);
            }
            let now = sealed_with(&other.identity).await;
            assert_eq!(now, sealed_with(&alice.identity).await, "closed: {is_closed}");
            assert_ne!(now, before, "closed: {is_closed}");
        }
    });
}

/// A new phone does not know the rooms yet whose room keys it would fetch.
/// Until it does, no key backup takes the place of another.
#[test]
fn nothing_takes_the_place_of_what_can_still_come() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1617).await;
        let user = alice.user_id();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let message = write_message(&alice).await;
        let theirs = setup.server.add_key_backup(&user).unwrap();
        let is_there = || setup.server.key_backup(&user, None).unwrap().version;

        let client = setup.server.logged_in_client(user.localpart().unwrap()).await;
        let new = setup.phone_of(client, 1618);
        assert_eq!(refused(&new, Some(PASSWORD)).await, conflict(matrix_codes::NOT_SYNCED));
        assert_eq!(is_there(), theirs);
        new.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(restore(&new, Some(PASSWORD)).await.unwrap(), Some(0));
        assert_ne!(is_there(), theirs);
        assert!(reads_message(&new, &message).await);
        brings_back(&setup, &new, PASSWORD, &[&message], "in the end").await;
    });
}

/// The seed of a key identity opens what the server has. This happens before
/// the phone has the account, so it publishes nothing, and makes nothing in
/// the place of what is missing: that comes with [`DeviceIdentity::set_up`].
#[test]
fn a_key_identity_has_nothing_to_type() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1620).await;
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let (room, record) = dm();
        let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
        let message = write_message(&alice).await;

        let next = with_the_words_of(&setup, &alice, 1621).await;
        next.client.sync_once(Duration::ZERO).await.unwrap();
        let unsupported = (ErrorKind::Unsupported, client_codes::UNSUPPORTED.to_owned());
        assert_eq!(refused(&next, Some(PASSWORD)).await, unsupported);
        harness.network.requests();
        assert_eq!(restore(&next, None).await.unwrap(), Some(1));
        let asked = ["own_cross_signing", "recover", "restore_room_keys_from_backup"];
        assert_eq!(harness.network.requests(), asked);
        assert!(reads_message(&next, &message).await);
        assert_eq!(next.master_key().await, alice.master_key().await);
        let opened = next.identity.unseal(CTX, &room, &sealed).await.unwrap();
        assert_eq!(opened, Unsealed::Record(record));

        // Once it is set up, there is nothing left to take for a day.
        assert_eq!(next.identity.set_up().await.unwrap(), SetUp::Ready);
        for asked in [&asked[2..], &asked[..]] {
            harness.network.requests();
            assert_eq!(restore(&next, None).await.unwrap(), Some(0));
            assert_eq!(harness.network.requests(), asked);
            harness.clock.advance(DAY);
        }

        let version = setup.server.key_backup(&alice.user_id(), None).unwrap().version;
        setup.server.delete_key_backup(&alice.user_id(), &version).unwrap();
        let last = with_the_words_of(&setup, &alice, 1622).await;
        last.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(restore(&last, None).await.unwrap(), None);
        assert_eq!(setup.server.key_backup(&alice.user_id(), None), None);
    });
}

/// What the seed opens on another phone it does not open here: the user of a
/// key identity cannot type anything about that, but hears whether somebody
/// else may have changed something.
#[test]
fn a_seed_that_opens_nothing_says_why() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1630).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let next = with_the_words_of(&setup, &alice, 1631).await;
        let key = default_key(&setup, &user);
        for gone in [key.as_str(), MASTER_SECRET] {
            let shown = setup.server.account_data(&user, gone);
            setup.server.set_account_data(&user, gone, None).unwrap();
            assert_eq!(
                refused(&next, None).await,
                conflict(matrix_codes::RECOVERY_INCOMPLETE),
                "{gone}"
            );
            setup.server.set_account_data(&user, gone, shown).unwrap();
        }

        // The key on this phone is of another account.
        let other = setup.phone(1632);
        let another = other.identity.create_key_identity(SERVER, MnemonicLanguage::English);
        another.await.unwrap();
        other.log_in(&setup.server, &user).await;
        harness.network.requests();
        assert_eq!(refused(&other, None).await, conflict(codes::OTHER_ACCOUNT));
        assert_eq!(harness.network.requests(), [""; 0]);

        harness.set_phone_locked(&next.identity, true);
        assert_eq!(
            refused(&next, None).await,
            (ErrorKind::Unavailable, store_codes::LOCKED.to_owned())
        );
        harness.set_phone_locked(&next.identity, false);
        next.client.pause_for_key_rotation().await.unwrap();
        assert_eq!(
            refused(&next, None).await,
            (ErrorKind::Unavailable, matrix_codes::KEY_ROTATION_UNDER_WAY.to_owned())
        );
        next.client.resume_after_key_rotation().await.unwrap();

        let own = setup.server.shown_identity(&user).expect("an identity");
        setup.server.show_identity(&user, &MasterKey::new("another")).unwrap();
        // The one phone has held the identity, the other one has not.
        for phone in [&alice, &next] {
            let mismatch = conflict(matrix_codes::CROSS_SIGNING_MISMATCH);
            assert_eq!(refused(phone, None).await, mismatch);
        }
        setup.server.show_identity(&user, &own).unwrap();
        // The seed finds its key also when the server names none.
        setup.server.set_account_data(&user, DEFAULT_KEY, None).unwrap();
        assert_eq!(
            next.identity.restore_keys(None).await.unwrap(),
            RecoveryOutcome::Complete
        );
    });
}

/// The identity comes a few requests before the record key, and a reset makes
/// a new one after it. The chats ask at any moment: they would show every peer
/// as somebody whom the user has yet to confirm.
#[test]
fn nobody_hears_too_early_that_there_is_no_record_key() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1650).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let new = new_phone(&setup, &alice, 1651).await;
        assert_eq!(cannot_seal(&new.identity).await, waits());
        let (restored, heard) = meanwhile(&new, new.identity.restore_keys(Some(PASSWORD))).await;
        assert_eq!(restored.unwrap(), RecoveryOutcome::Complete);
        assert_eq!(heard, BTreeSet::from([waits().1]));
        assert_eq!(sealed_with(&new.identity).await, sealed_with(&alice.identity).await);

        let (reset, heard) = meanwhile(&new, start_over(&setup, &new, Some(NEXT))).await;
        reset.unwrap();
        assert_eq!(heard, BTreeSet::new());
        // Nothing goes on that would bring one.
        let next = new_phone(&setup, &new, 1652).await;
        next.client.recover(&typed(NEXT, &next)).await.unwrap();
        assert_eq!(cannot_seal(&next.identity).await, has_none());
    });
}

/// The key ID that `provider` seals with, or why it does not.
async fn can_seal_with(provider: &DeviceIdentity) -> std::result::Result<Json, Refused> {
    let (room, record) = dm();
    let sealed = provider.seal(CTX, &room, &record).await;
    sealed.map(|sealed| sealed["kid"].clone()).map_err(code)
}

/// What sealing a record fails with while `work` goes on.
async fn meanwhile<T>(phone: &Real<'_>, work: impl Future<Output = T>) -> (T, BTreeSet<String>) {
    let mut heard = BTreeSet::new();
    let asks = async {
        loop {
            let (room, record) = dm();
            if let Err(error) = phone.identity.seal(CTX, &room, &record).await {
                heard.insert(error.code);
            }
            turn().await;
        }
    };
    let done = match select(pin!(work), pin!(asks)).await {
        Either::Left((done, _)) => done,
        Either::Right(_) => unreachable!("it asks for ever"),
    };
    (done, heard)
}

/// [`DeviceIdentity::set_up`] fetches the room keys for minutes. The user who
/// wants them meanwhile does not wait for that.
#[test]
fn it_does_not_wait_until_the_room_keys_are_here() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1640).await;
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        harness.network.slow_down("restore_room_keys_from_backup");
        let mut set_up = Box::pin(alice.identity.set_up());
        while !harness.network.requests().contains(&"restore_room_keys_from_backup") {
            assert!(poll!(&mut set_up).is_pending());
        }
        let mut restored = Box::pin(alice.identity.restore_keys(None));
        let is_there = (0..100).find_map(|_| restored.as_mut().now_or_never());
        assert_eq!(is_there.expect("at once").unwrap(), RecoveryOutcome::Complete);
        assert_eq!(set_up.await.unwrap(), SetUp::Ready);
    });
}
