// SPDX-License-Identifier: AGPL-3.0-only

//! What the user has to hear about the account's own identity, and when its
//! QR code is shown ([`DeviceIdentity::standing`]).

use usir_testkit::archive::MemoryArchive;

use super::moving::{backup_of, restored, take};
use super::*;
use crate::backup::origin::Origin;

type Real<'a> = Phone<'a, RealIdentityHarness>;

const FOREIGN: OwnDeclaration = OwnDeclaration::Foreign {
    names_master_key: false,
};
const SHARED: OwnDeclaration = OwnDeclaration::Foreign { names_master_key: true };

fn standing(concerns: &[Concern], shows_qr_code: bool) -> Standing {
    Standing {
        concerns: concerns.to_vec(),
        shows_qr_code,
    }
}

/// The server shows, as the declaration of the account on `phone`, one of
/// `chain` that names `master_key`.
fn show(harness: &RealIdentityHarness, phone: &Real<'_>, chain: &[IdentityPublicKey], master_key: &MasterKey) {
    let signed = FakeDeclaration::Signed {
        user_id: phone.user_id(),
        chain: chain.to_vec(),
        master_key: master_key.clone(),
        master_signed: true,
        ts: START,
    };
    harness.network.set_declaration(&phone.user_id(), Some(signed));
}

/// Somebody else rotated the current key. The user hears of that until they
/// have replaced it, whatever the profile shows by then and also after a
/// restart, and nobody sees the QR code.
#[test]
fn a_leaked_key_is_said_until_it_is_replaced() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1400).await;
        let ours = harness.network.profile(&alice.user_id());
        assert_eq!(alice.identity.standing().await.unwrap(), standing(&[], true));

        let chain = [alice.chain().await[0].clone(), setup.stranger_key(1401).await];
        show(&harness, &alice, &chain, &setup.master_key("other"));
        // Publishing alone finds it too, before it covers it up.
        alice.identity.publish_declaration().await.unwrap();
        assert_eq!(harness.network.profile(&alice.user_id()), ours);
        for phone in [&alice.identity, &restarted(&alice.identity)] {
            let found = phone.check_own_declaration().await.unwrap();
            assert_eq!(found, OwnDeclaration::Published);
            phone.was_read(Concern::OldKeyUsed).await.unwrap();
            let leaked = standing(&[Concern::KeyLeaked], false);
            assert_eq!(phone.standing().await.unwrap(), leaked);
        }

        setup.rotate(&alice).await;
        assert_eq!(alice.identity.standing().await.unwrap(), standing(&[], true));
    });
}

/// Somebody used a key that was replaced. That is said once each time, and
/// not again while this phone has not covered it up yet. The QR code is shown:
/// meeting in person is what helps contacts who saw it.
#[test]
fn each_use_of_a_replaced_key_is_said_once() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1410).await;
        setup.rotate(&alice).await;
        let chain = [alice.chain().await[0].clone(), setup.stranger_key(1411).await];
        let other = setup.master_key("other");
        let used = standing(&[Concern::OldKeyUsed], true);
        let fine = standing(&[], true);
        for is_read_first in [true, false, true] {
            show(&harness, &alice, &chain, &other);
            assert_eq!(alice.identity.check_own_declaration().await.unwrap(), FOREIGN);
            assert_eq!(alice.identity.standing().await.unwrap(), used);
            if is_read_first {
                alice.identity.was_read(Concern::OldKeyUsed).await.unwrap();
                assert_eq!(alice.identity.check_own_declaration().await.unwrap(), FOREIGN);
                assert_eq!(alice.identity.standing().await.unwrap(), fine);
            }
            alice.identity.publish_declaration().await.unwrap();
            assert_eq!(
                alice.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Published
            );
            if !is_read_first {
                assert_eq!(restarted(&alice.identity).standing().await.unwrap(), used);
                alice.identity.was_read(Concern::OldKeyUsed).await.unwrap();
            }
            assert_eq!(alice.identity.standing().await.unwrap(), fine);
        }
    });
}

/// Whoever used a replaced key holds the private keys of the present identity
/// as well: until that is reset this phone declares it no more and shows no
/// QR code, also when the server shows something else by then.
#[test]
fn a_master_key_that_somebody_else_holds_is_not_vouched_for() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1420).await;
        let user = alice.user_id();
        setup.rotate(&alice).await;
        let ours = harness.network.profile(&user).expect("a declaration");
        let chain = [alice.chain().await[0].clone(), setup.stranger_key(1421).await];
        show(&harness, &alice, &chain, &alice.master_key().await);
        let theirs = harness.network.profile(&user).expect("the other one");
        let unsound = standing(&[Concern::OldKeyUsed], false);
        for shown in [Some(theirs), Some(ours), None] {
            match &shown {
                Some(shown) => harness.network.set_profile(&user, shown.clone()),
                None => harness.network.set_declaration(&user, None),
            }
            for phone in [&alice.identity, &restarted(&alice.identity)] {
                assert_eq!(phone.check_own_declaration().await.unwrap(), SHARED);
                let refused = phone.publish_declaration().await.unwrap_err();
                assert_eq!(refused.code, codes::CROSS_SIGNING_NOT_RESET);
                assert_eq!(phone.set_up().await.unwrap(), SetUp::NotReset);
                assert_eq!(phone.standing().await.unwrap(), unsound);
            }
            assert_eq!(harness.network.profile(&user), shown);
        }

        setup.go_on_with_rotation(&alice).await;
        let used = standing(&[Concern::OldKeyUsed], true);
        assert_eq!(alice.identity.standing().await.unwrap(), used);
        alice.identity.was_read(Concern::OldKeyUsed).await.unwrap();
        assert_eq!(alice.identity.standing().await.unwrap(), standing(&[], true));
    });
}

/// What cannot be noted is not covered up either.
#[test]
fn nothing_is_covered_up_before_it_is_noted() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1430).await;
        let user = alice.user_id();
        let archive = Arc::new(MemoryArchive::new());
        let mut phone = restarted(&alice.identity);
        phone.archive = archive.clone();
        phone.publish_declaration().await.unwrap();
        let chain = [alice.chain().await[0].clone(), setup.stranger_key(1431).await];
        show(&harness, &alice, &chain, &setup.master_key("other"));
        let theirs = harness.network.profile(&user);
        for publishes in [true, false] {
            archive.fail_next_commit();
            let failed = match publishes {
                true => phone.publish_declaration().await,
                false => phone.check_own_declaration().await.map(drop),
            };
            failed.unwrap_err();
            assert_eq!(harness.network.profile(&user), theirs);
            assert_eq!(phone.standing().await.unwrap(), standing(&[], true));
        }
        phone.publish_declaration().await.unwrap();
        assert_ne!(harness.network.profile(&user), theirs);
        assert_eq!(phone.standing().await.unwrap(), standing(&[Concern::KeyLeaked], false));
    });
}

/// The QR code of a key identity is shown once a check has found nothing
/// wrong with the very keys in it, also without a connection, and not while
/// the key is being replaced.
#[test]
fn the_qr_code_waits_for_a_check() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1440).await;
        let next = setup.on_a_new_phone(&alice, 1441).await;
        let (hidden, shown) = (standing(&[], false), standing(&[], true));
        assert_eq!(
            next.identity.standing().await.unwrap(),
            hidden,
            "it holds no identity yet"
        );
        setup.recover_from(&alice, &next).await;
        assert_eq!(next.identity.standing().await.unwrap(), hidden, "it has not looked yet");
        assert_eq!(
            next.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Published
        );
        harness.network.requests();
        harness.set_reachable(SERVER, false);
        next.identity.check_own_declaration().await.unwrap_err();
        harness.network.requests();
        assert_eq!(restarted(&next.identity).standing().await.unwrap(), shown);
        assert_eq!(harness.network.requests(), [""; 0], "it asks nobody");
        harness.set_reachable(SERVER, true);

        // A declaration that is gone says nothing about the keys.
        harness.network.set_declaration(&alice.user_id(), None);
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::Outdated
        );
        assert_eq!(alice.identity.standing().await.unwrap(), shown);

        alice.client.pause_for_key_rotation().await.unwrap();
        assert_eq!(alice.identity.standing().await.unwrap(), hidden);
        alice.client.resume_after_key_rotation().await.unwrap();
        assert_eq!(alice.identity.standing().await.unwrap(), shown);
        harness.rotate_key(&setup.server, &alice.identity).await;
        assert_eq!(alice.identity.standing().await.unwrap(), hidden, "another key");
        assert_eq!(
            alice.identity.check_own_declaration().await.unwrap(),
            OwnDeclaration::NotReset
        );
        assert_eq!(alice.identity.standing().await.unwrap(), hidden);
        let made = setup.reset_cross_signing(&alice).await;
        assert_eq!(alice.identity.standing().await.unwrap(), hidden, "another identity");
        harness.store_cross_signing_keys(&alice.identity, &made).await;
        alice.identity.publish_declaration().await.unwrap();
        assert_eq!(alice.identity.standing().await.unwrap(), shown);
    });
}

/// A phone that takes the account over cannot find out again what the old one
/// noted, so that comes with the backup: a leaked key, an identity that
/// somebody else holds as well, and what the user has not read yet.
#[test]
fn a_backup_takes_along_what_was_noted() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1470).await;
        let chain = [alice.chain().await[0].clone(), setup.stranger_key(1471).await];
        let other = setup.master_key("other");
        let (used, fine) = (standing(&[Concern::OldKeyUsed], true), standing(&[], true));
        let moves = async |seed: u64, expected: &Standing| {
            let body = backup_of(&alice).await;
            let next = restored(&setup, &body, seed).await;
            take(&next, &body, Origin::Own).await.unwrap();
            next.check_own_declaration().await.unwrap();
            assert_eq!(next.standing().await.unwrap(), *expected);
            // Once more changes nothing.
            take(&next, &body, Origin::Own).await.unwrap();
            assert_eq!(next.standing().await.unwrap(), *expected);
            next
        };
        moves(1472, &fine).await;
        show(&harness, &alice, &chain, &other);
        alice.identity.publish_declaration().await.unwrap();
        moves(1473, &standing(&[Concern::KeyLeaked], false)).await;

        setup.rotate(&alice).await;
        show(&harness, &alice, &chain, &other);
        alice.identity.publish_declaration().await.unwrap();
        let next = moves(1474, &used).await;
        next.was_read(Concern::OldKeyUsed).await.unwrap();
        // What was read here is not said again because the old phone did not
        // know that.
        let body = backup_of(&alice).await;
        show(&harness, &alice, &chain, &other);
        next.check_own_declaration().await.unwrap();
        next.was_read(Concern::OldKeyUsed).await.unwrap();
        take(&next, &body, Origin::Own).await.unwrap();
        assert_eq!(next.standing().await.unwrap(), fine);

        show(&harness, &alice, &chain, &alice.master_key().await);
        assert_eq!(alice.identity.check_own_declaration().await.unwrap(), SHARED);
        harness.network.set_declaration(&alice.user_id(), None);
        moves(1475, &standing(&[Concern::OldKeyUsed], false)).await;
    });
}

/// The account has another encryption identity than the one that this phone
/// held: that is said, for a regular account too, until the phone holds the
/// account's again. A phone that never held one has nothing to compare with.
#[test]
fn another_identity_of_the_account_is_said() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1450).await;
        let bob = setup.regular_account("bob", 1451).await;
        assert_eq!(bob.identity.standing().await.unwrap(), standing(&[], true));
        for phone in [&alice, &bob] {
            let user = phone.user_id();
            let seed = 1452 + u64::from(user == bob.user_id());
            let next = setup.phone(seed);
            next.log_in(&setup.server, &user).await;
            setup.server_master_key(&user).await;
            phone.client.sync_once(Duration::ZERO).await.unwrap();
            let replaced = standing(&[Concern::IdentityReplaced], false);
            assert_eq!(phone.identity.standing().await.unwrap(), replaced);
            let never_held = next.identity.standing().await.unwrap();
            assert!(!never_held.concerns.contains(&Concern::IdentityReplaced));
            phone.client.pause_for_key_rotation().await.unwrap();
            assert_eq!(phone.identity.standing().await.unwrap(), standing(&[], false));
            phone.client.resume_after_key_rotation().await.unwrap();
            setup.reset_cross_signing(phone).await;
            assert_eq!(phone.identity.standing().await.unwrap().concerns, []);
        }
    });
}

/// A device notes whose private keys it is about to take before it has them,
/// and somebody may look just then. Nobody has replaced anything: the identity
/// is the account's. So it is when the server shows it again after another
/// one, for which the device has dropped them.
#[test]
fn an_identity_without_its_private_keys_is_not_another_one() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1455).await;
        let bob = setup.regular_account("bob", 1456).await;
        for phone in [&alice, &bob] {
            let user = phone.user_id();
            let own = setup.server.shown_identity(&user).unwrap();
            setup.server_master_key(&user).await;
            let replaced = standing(&[Concern::IdentityReplaced], false);
            assert_eq!(phone.identity.standing().await.unwrap(), replaced);
            setup.server.show_identity(&user, &own).unwrap();
            assert_eq!(phone.client.held_master_key().await.unwrap(), None);
            assert_eq!(phone.client.last_held_master_key().await.unwrap(), Some(own));
            assert_eq!(phone.identity.standing().await.unwrap(), standing(&[], false));
        }
    });
}

/// The key of another account, which waits on the phone to be used, says
/// nothing about the one that is logged in.
#[test]
fn the_key_of_another_account_does_not_matter() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let bob = setup.regular_account("bob", 1480).await;
        let alice = setup.key_account(1481).await;
        alice.identity.secrets.delete(own::SECRET_NAME).await.unwrap();
        for (phone, concerns, shows_qr_code) in [(&bob, &[][..], true), (&alice, &[Concern::KeyUnreadable], false)] {
            let phone = restarted(&phone.identity);
            phone
                .create_key_identity(SERVER, MnemonicLanguage::English)
                .await
                .unwrap();
            assert_eq!(phone.standing().await.unwrap(), standing(concerns, shows_qr_code));
        }
    });
}

/// A key identity whose key the phone cannot read is not one that has nothing
/// to say.
#[test]
fn an_unreadable_key_is_said() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        for (newer, concern) in [(false, Concern::KeyUnreadable), (true, Concern::UpdateNeeded)] {
            let alice = setup.key_account(1460 + u64::from(newer)).await;
            harness.make_key_identity_unreadable(&alice.identity, newer).await;
            assert_eq!(alice.identity.standing().await.unwrap(), standing(&[concern], false));
        }
        let alice = setup.key_account(1462).await;
        alice.identity.secrets.delete(own::SECRET_NAME).await.unwrap();
        let phone = restarted(&alice.identity);
        assert_eq!(
            phone.standing().await.unwrap(),
            standing(&[Concern::KeyUnreadable], false)
        );
    });
}

/// Before the phone is unlocked for the first time nobody can tell whether the
/// key is there: then nothing is said about it, and nothing deleted.
#[test]
fn a_key_that_cannot_be_read_yet_is_not_a_lost_one() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1463).await;
        let mut started = restarted(&alice.identity);
        started.secrets = Arc::new(Locked);
        for answer in [
            started.standing().await.map(drop),
            started.replacement().await.map(drop),
            crate::stored_key::delete(&Locked, Some(&alice.user_id())).await,
        ] {
            assert_eq!(answer.unwrap_err().code, "LOCKED");
        }
    });
}

/// Only the seed is gone: nobody can log in with this phone's key any more,
/// and the user hears of it as soon as the phone can tell, which it cannot
/// while it is locked. The rest of the identity stands, so the QR code is
/// shown. The words bring the seed back.
#[test]
fn a_lost_seed_is_said_until_it_is_back() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1465).await;
        let secrets = harness.secrets(&alice.identity);
        let fine = standing(&[], true);
        // This is asked after every sync, and reads the seed once at most.
        let phone = restarted(&alice.identity);
        secrets.seed_reads.store(0, Ordering::Relaxed);
        for _ in 0..3 {
            assert_eq!(phone.standing().await.unwrap(), fine);
        }
        assert_eq!(secrets.seed_reads.load(Ordering::Relaxed), 1);

        harness.lose_seed(&alice.identity);
        // Found when something needs it, or after the next start.
        assert_eq!(phone.standing().await.unwrap(), fine);
        phone.recovery_secret().await.unwrap_err();
        let lost = standing(&[Concern::KeyUnreadable], true);
        assert_eq!(phone.standing().await.unwrap(), lost);
        harness.set_phone_locked(&phone, true);
        let phone = restarted(&phone);
        assert_eq!(phone.standing().await.unwrap(), fine);
        harness.set_phone_locked(&phone, false);
        for _ in 0..2 {
            assert_eq!(phone.standing().await.unwrap(), lost);
        }
        let words = alice.mnemonic.as_ref().unwrap();
        phone.restore_key_identity(words, SERVER).await.unwrap();
        assert_eq!(phone.standing().await.unwrap(), fine);

        // One that a later version of the app wrote is not lost.
        let newer = SecretBytes::new(vec![9; 40]);
        phone.secrets.put(own::SEED_NAME, newer).await.unwrap();
        let phone = restarted(&phone);
        let update = standing(&[Concern::UpdateNeeded], true);
        assert_eq!(phone.standing().await.unwrap(), update);
    });
}
