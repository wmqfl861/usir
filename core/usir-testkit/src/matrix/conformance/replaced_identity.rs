// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of an identity that the account has replaced (ADR 0010, point
//! 18): a server that shows it again brings no device back to it that knows
//! better, neither with the user's own old backup file nor with the secret
//! storage of that time.

use super::backup_file::private_keys;
use super::rotation::reset_cross_signing;
use super::*;

/// The identity whose private keys the device of `account` held last.
async fn last_held(account: &TestAccount) -> Option<MasterKey> {
    let last = account.crypto.last_held_master_key().await;
    last.expect("the master key held last")
}

/// The identity of `account` as its own device last saw it.
async fn last_seen(account: &TestAccount) -> Option<MasterKey> {
    let seen = account.crypto.peer_cross_signing(&account.user_id).await;
    seen.expect("the identity of the account itself").master_key
}

/// What the server has of the identity of an account: the public keys, and
/// the private ones in secret storage.
struct Shown {
    identity: Value,
    secret_storage: Vec<(String, Value)>,
}

impl Shown {
    async fn now(harness: &dyn MatrixHarness, account: &TestAccount) -> Self {
        let key_id = default_key_id(harness, account).await;
        let mut secret_storage = Vec::new();
        for event_type in [DEFAULT_KEY, &description_type(&key_id)]
            .into_iter()
            .chain(CROSS_SIGNING_SECRETS)
        {
            let content = harness.account_data(account, event_type).await;
            secret_storage.push((event_type.to_owned(), content.expect("secret storage is set up")));
        }
        Self {
            identity: harness.shown_identity(account).await,
            secret_storage,
        }
    }

    /// The server shows this again.
    async fn again(&self, harness: &dyn MatrixHarness, account: &TestAccount) {
        harness.show_identity(account, &self.identity).await;
        for (event_type, content) in &self.secret_storage {
            harness.put_account_data(account, event_type, content.clone()).await;
        }
    }
}

/// `account` stops, starts again and syncs.
async fn restarted(harness: &dyn MatrixHarness, account: TestAccount) -> TestAccount {
    let account = harness.restart(account).await;
    account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    account
}

/// The phone that reset the account's identity goes back to no earlier one:
/// it takes the old private keys neither from a backup file nor from secret
/// storage, and does not store them again under a new recovery secret or
/// sign with them. That holds after a restart as well, and once the server
/// shows the current identity again the phone gets its keys back.
pub async fn replaced_identities_do_not_come_back(harness: &dyn MatrixHarness) {
    let mut phone = harness.new_deceivable_account().await;
    assert_eq!(last_held(&phone).await, None);
    let set_up = phone.crypto.bootstrap_cross_signing().await;
    set_up.expect("set up cross-signing");
    let recovery = new_recovery_key(&phone);
    phone.crypto.enable_recovery(&recovery).await.expect("enable recovery");
    let first = held_master_key(&phone).await;
    assert!(first.is_some());
    assert_eq!(last_held(&phone).await, first);
    let old_file = private_keys(&phone).await;
    let earlier = Shown::now(harness, &phone).await;

    let second = Some(reset_cross_signing(harness, &phone).await);
    assert_ne!(second, first);
    phone
        .crypto
        .enable_recovery(&recovery)
        .await
        .expect("store the new keys");
    assert_eq!(last_held(&phone).await, second);
    let file = private_keys(&phone).await;
    let current = Shown::now(harness, &phone).await;

    earlier.again(harness, &phone).await;
    for after_restart in [false, true] {
        if after_restart {
            phone = restarted(harness, phone).await;
        }
        let crypto = &phone.crypto;
        let refused = [
            ("a file", crypto.import_private_keys(&old_file).await.map(|_| ())),
            ("secret storage", crypto.recover(&recovery).await.map(|_| ())),
            ("another phone", crypto.request_verification().await.map(|_| ())),
            (
                "a new recovery secret",
                crypto
                    .change_recovery_secret(&recovery, &new_recovery_key(&phone))
                    .await,
            ),
            (
                "a signature",
                crypto.cross_signing_master_secret(&recovery).await.map(|_| ()),
            ),
        ];
        for (what, refused) in refused {
            assert_refused(refused, ErrorKind::Conflict, codes::CROSS_SIGNING_MISMATCH, what);
        }
        let own = crypto.own_cross_signing().await.expect("own cross-signing");
        assert_eq!(own.master_key, first, "what the server shows");
        assert!(!own.has_private_keys);
        assert_eq!(last_seen(&phone).await, first);
        assert_eq!(held_master_key(&phone).await, None);
        assert_eq!(last_held(&phone).await, second);
    }
    let after = Shown::now(harness, &phone).await;
    assert_eq!(after.secret_storage, earlier.secret_storage, "nothing was written");

    current.again(harness, &phone).await;
    // The phone has dropped its keys, and yet the identity is its own.
    let own = phone.crypto.own_cross_signing().await.expect("own cross-signing");
    assert!(!own.has_private_keys);
    assert_eq!(last_seen(&phone).await, second);
    assert_eq!(last_held(&phone).await, second);
    let outcome = phone.crypto.recover(&recovery).await.expect("recover");
    assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);
    let own = phone.crypto.own_cross_signing().await.expect("own cross-signing");
    assert_eq!(own.master_key, second);
    assert!(own.has_private_keys && own.device_signed);
    assert_eq!(private_keys(&phone).await, file);
    phone.crypto.import_private_keys(&file).await.expect("the current file");
}

/// A backup file brings a device that has held an identity of the account no
/// other one, whatever the server shows: the file can be from before a
/// reset. The device learns a new identity from secret storage, and then
/// takes files of that one. A phone that came after the reset never held the
/// earlier identity, and refuses its file all the same.
pub async fn backup_files_bring_no_other_identity(harness: &dyn MatrixHarness) {
    let phone = harness.new_deceivable_account().await;
    let set_up = phone.crypto.bootstrap_cross_signing().await;
    set_up.expect("set up cross-signing");
    let recovery = new_recovery_key(&phone);
    phone.crypto.enable_recovery(&recovery).await.expect("enable recovery");
    let old_file = private_keys(&phone).await;
    let earlier = Shown::now(harness, &phone).await;
    let other = harness.new_device(&phone).await;
    other.crypto.recover(&recovery).await.expect("recover");
    let first = last_held(&other).await;
    assert_eq!(first, last_held(&phone).await);

    let second = Some(reset_cross_signing(harness, &phone).await);
    phone
        .crypto
        .enable_recovery(&recovery)
        .await
        .expect("store the new keys");
    let file = private_keys(&phone).await;
    let refused = |result| {
        assert_refused(
            result,
            ErrorKind::Conflict,
            codes::CROSS_SIGNING_MISMATCH,
            "a file of another identity",
        );
    };
    refused(other.crypto.import_private_keys(&file).await);
    assert_eq!(last_held(&other).await, first);
    other.crypto.recover(&recovery).await.expect("recover the new identity");
    assert_eq!(last_held(&other).await, second);
    other.crypto.import_private_keys(&file).await.expect("the current file");

    let mut later = harness.new_device(&phone).await;
    assert_eq!(last_held(&later).await, None);
    later
        .crypto
        .import_private_keys(&file)
        .await
        .expect("a file on a new phone");
    assert_eq!(last_held(&later).await, second);
    earlier.again(harness, &phone).await;
    for after_restart in [false, true] {
        if after_restart {
            later = restarted(harness, later).await;
        }
        refused(later.crypto.import_private_keys(&old_file).await);
        assert_eq!(last_held(&later).await, second);
    }
}
