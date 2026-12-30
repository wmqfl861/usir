// SPDX-License-Identifier: AGPL-3.0-only

//! A scan in person that did not fit: how it is kept, and that it comes along
//! with a backup. What it says afterwards is in the suite.

use super::moving::{backup_of, restored, take};
use super::*;
use crate::backup::origin::Origin;

/// The code of another phone than the one of `real`.
fn another(setup: &Setup<'_, RealIdentityHarness>, real: &ScannedIdentity) -> ScannedIdentity {
    ScannedIdentity {
        master_key: setup.master_key("another"),
        ..real.clone()
    }
}

/// What is kept of a scan of `user` that did not fit.
async fn kept(identity: &DeviceIdentity, user: &UserId) -> Option<Json> {
    let name = format!("mismatch/{user}");
    let bytes = identity.archive.record("identity", &name).await.unwrap();
    bytes.map(|bytes| serde_json::from_slice(&bytes).unwrap())
}

/// Backups and later versions of the app have it by this name. A restart
/// keeps it, and only the user ends it.
#[test]
fn a_scan_that_did_not_fit_is_kept_until_the_user_decides() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1950).await;
        let carol = setup.regular_account("carol", 1951).await;
        let bob = setup.regular_account("bob", 1952).await;
        for contact in [&alice, &carol] {
            let user = contact.user_id();
            let real = contact.scan().await;
            let wrong = another(&setup, &real);
            let mut scanned = json!({
                "master_key": wrong.master_key.as_str(),
                "from": { "kind": "in_person" },
            });
            if let Some(key) = &real.current_key {
                scanned["key"] = json!(key.as_str());
            }

            let asks = does_not_fit(&bob, &user, &wrong).await;
            assert!(asks.not_as_scanned);
            assert_eq!(kept(&bob.identity, &user).await.as_ref(), Some(&scanned));
            let again = restarted(&bob.identity);
            assert_eq!(again.last_check(&user).await.unwrap().as_ref(), Some(&asks));
            assert_eq!(again.check_contact(&user).await.unwrap(), asks);
            assert_eq!(kept(&again, &user).await, Some(scanned));

            bob.confirm(&asks).await;
            assert_eq!(kept(&bob.identity, &user).await, None);
            does_not_fit(&bob, &user, &wrong).await;
            assert!(kept(&bob.identity, &user).await.is_some());
            bob.identity.verify_in_person(&user, &real).await.unwrap();
            assert_eq!(kept(&bob.identity, &user).await, None);
        }
    });
}

/// Without an answer of the server nobody knows whether it fits. What cannot
/// be written is not there after all.
#[test]
fn a_scan_that_was_not_compared_says_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1955).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 1956).await;
        let before = Some(bob.check(&alice_id).await);
        let before = async |why: &str| {
            assert_eq!(kept(&bob.identity, &alice_id).await, None, "{why}");
            let last = bob.identity.last_check(&alice_id).await.unwrap();
            assert_eq!(
                last.map(|check| check.verdict()),
                before.as_ref().map(IdentityCheck::verdict)
            );
        };
        let wrong = another(&setup, &alice.scan().await);
        let mut events = bob.identity.subscribe();

        harness.set_reachable(SERVER, false);
        let offline = bob.identity.verify_in_person(&alice_id, &wrong).await.unwrap_err();
        assert_eq!(offline.kind, ErrorKind::Network);
        harness.set_reachable(SERVER, true);
        before("offline").await;

        let of_no_key_identity = ScannedIdentity {
            current_key: None,
            ..wrong.clone()
        };
        let refused = bob.identity.verify_in_person(&alice_id, &of_no_key_identity).await;
        assert_eq!(refused.unwrap_err().kind, ErrorKind::InvalidInput);
        before("not the code of such an account").await;

        harness.archive(&bob.identity).archive.fail_next_commit();
        let unwritten = bob.identity.verify_in_person(&alice_id, &wrong).await.unwrap_err();
        assert_eq!(unwritten.kind, ErrorKind::Internal);
        before("not written").await;
        assert_eq!(drain(&mut events), []);
    });
}

/// The new phone has looked at the contact before the user's backup is there,
/// and had no objection. The user hears of it once, and decides once.
#[test]
fn a_backup_brings_a_scan_that_did_not_fit() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(1960).await;
        let bob = setup.key_account(1961).await;
        let bob_id = bob.user_id();
        alice.confirm(&alice.check(&bob_id).await).await;
        does_not_fit(&alice, &bob_id, &another(&setup, &bob.scan().await)).await;
        let body = backup_of(&alice).await;

        let new = restored(&setup, &body, 1962).await;
        let seen = new.check_contact(&bob_id).await.unwrap();
        assert_eq!(seen.verdict(), IdentityVerdict::NoObjection);
        let mut events = new.subscribe();
        take(&new, &body, Origin::Own).await.unwrap();
        let asks = new.last_check(&bob_id).await.unwrap().unwrap();
        assert!(asks.not_as_scanned);
        assert_eq!(asks.verdict(), IdentityVerdict::Changed);
        assert_eq!(drain(&mut events), [IdentityEvent::ContactChanged(asks.clone())]);
        assert_eq!(new.check_contact(&bob_id).await.unwrap(), asks);

        let shown = asks.shown().unwrap();
        let confirmed = new.confirm_contact(&bob_id, &shown).await.unwrap();
        assert_eq!(confirmed.verdict(), IdentityVerdict::NoObjection);
        drain(&mut events);
        let new = Arc::new(restarted(&new));
        take(&new, &body, Origin::Own).await.unwrap();
        assert_eq!(new.check_contact(&bob_id).await.unwrap(), confirmed);
        assert_eq!(kept(&new, &bob_id).await, None);
        assert_eq!(drain(&mut events), []);

        // On another phone the user has scanned something else themselves,
        // before the backup was there. That stays.
        let other = restored(&setup, &body, 1963).await;
        let own = ScannedIdentity {
            master_key: setup.master_key("one more"),
            ..bob.scan().await
        };
        let mismatch = other.verify_in_person(&bob_id, &own).await.unwrap_err();
        assert_eq!(mismatch.code, codes::IN_PERSON_MISMATCH);
        let scanned = kept(&other, &bob_id).await;
        assert!(scanned.is_some());
        take(&other, &body, Origin::Own).await.unwrap();
        assert_eq!(kept(&other, &bob_id).await, scanned);
    });
}
