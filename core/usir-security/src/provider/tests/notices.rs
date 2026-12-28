// SPDX-License-Identifier: AGPL-3.0-only

//! The notice that a key was replaced: what a restart of the app, a check that
//! is under way and a phone that cannot write have to do with it. What it
//! says, and what it changes, is in the suite.

use usir_testkit::identity::conformance::notice_of;
use usir_types::identity::{ChainComparison, MasterKeyBinding};

use super::*;

/// The notice of `phone`, as it comes to a contact.
async fn notice(phone: &Phone<'_, RealIdentityHarness>) -> ToDeviceEvent {
    let notice = phone.identity.rotation_notice().await.unwrap();
    notice_of(&phone.user_id(), notice.expect("a replaced key").content)
}

/// The contacts look at the profile as soon as they hear: the app knows only
/// from the server that it shows the present key, and asks after each start.
#[test]
fn each_run_of_the_app_looks_at_the_profile_first() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1900).await;
        setup.rotate(&alice).await;
        let expected = alice.identity.rotation_notice().await;
        assert!(matches!(expected, Ok(Some(_))));
        for _ in 0..2 {
            let again = restarted(&alice.identity);
            let mut events = again.subscribe();
            harness.set_reachable(SERVER, false);
            again.check_own_declaration().await.unwrap_err();
            assert_eq!(again.rotation_notice().await, Ok(None));
            harness.set_reachable(SERVER, true);
            assert_eq!(again.check_own_declaration().await, Ok(OwnDeclaration::Published));
            assert_eq!(drain(&mut events), [IdentityEvent::RotationDeclared]);
            assert_eq!(again.rotation_notice().await, expected);
        }
    });
}

/// The contact replaces its key while this phone looks at its profile: what
/// that shows is out of date once the notice has come, and no warning.
#[test]
fn a_check_under_way_asks_again_after_a_notice() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1910).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 1911).await;
        bob.check(&alice_id).await;
        let mut events = bob.identity.subscribe();
        harness.network.slow_down("profile_field");
        let (rotated, ()) = join(bob.check(&alice_id), async {
            harness.network.slow_request().await;
            setup.rotate(&alice).await;
            harness.receive(&bob.identity, &notice(&alice).await).await;
        })
        .await;
        let (chain, master_key) = (ChainComparison::Extended, MasterKeyBinding::Changed);
        assert_eq!(valid(&rotated), (chain, master_key));
        let heard = drain(&mut events);
        let [
            IdentityEvent::ContactChanged(updating),
            IdentityEvent::DevicesChanged { .. },
            IdentityEvent::ContactChanged(changed),
        ] = &heard[..]
        else {
            panic!("{heard:?}");
        };
        assert_eq!(reason(updating), "master_key_mismatch");
        assert_eq!(*changed, rotated);

        // The same one once more is no reason to ask.
        harness.network.requests();
        harness.network.slow_down("profile_field");
        let (again, ()) = join(bob.check(&alice_id), async {
            harness.network.slow_request().await;
            harness.receive(&bob.identity, &notice(&alice).await).await;
        })
        .await;
        assert_eq!(again, rotated);
        assert_eq!(harness.network.requests(), ["profile_field"]);
    });
}

/// The two meet while the contact's phone is not done with the replacement
/// yet: its QR code has the new key already, and its profile not.
#[test]
fn a_meeting_during_the_replacement_is_no_mismatch() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1920).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 1921).await;
        bob.check(&alice_id).await;
        harness.rotate_key(&setup.server, &alice.identity).await;
        let made = setup.reset_cross_signing(&alice).await;
        harness.store_cross_signing_keys(&alice.identity, &made).await;
        let scanned = alice.scan().await;
        let refused = bob.identity.verify_in_person(&alice_id, &scanned).await.unwrap_err();
        assert_eq!(refused.code, codes::IN_PERSON_MISMATCH);

        harness.network.slow_down("profile_field");
        let (verified, ()) = join(bob.identity.verify_in_person(&alice_id, &scanned), async {
            harness.network.slow_request().await;
            alice.identity.publish_declaration().await.unwrap();
            harness.receive(&bob.identity, &notice(&alice).await).await;
        })
        .await;
        assert_eq!(verified.unwrap().verdict(), IdentityVerdict::NoObjection);
    });
}

/// The sync loop brings a message again that this device could not take.
#[test]
fn a_notice_that_cannot_be_kept_comes_again() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1930).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 1931).await;
        bob.check(&alice_id).await;
        let before = bob.identity.last_check(&alice_id).await.unwrap();
        setup.rotate(&alice).await;
        let message = SyncItem::ToDevice(notice(&alice).await);
        let mut events = bob.identity.subscribe();
        harness.archive(&bob.identity).archive.fail_next_commit();
        bob.identity.handle(&message).await.unwrap_err();
        assert_eq!(bob.identity.last_check(&alice_id).await.unwrap(), before);
        assert_eq!(drain(&mut events), []);
        bob.identity.handle(&message).await.unwrap();
        assert_ne!(bob.identity.last_check(&alice_id).await.unwrap(), before);
        assert_eq!(drain(&mut events).len(), 2);
    });
}
