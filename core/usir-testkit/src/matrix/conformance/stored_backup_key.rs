// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of a key backup whose key secret storage has, and which a device
//! is about to replace without taking that key: the private keys next to it
//! are of an identity that the account does not have any more, or it is of a
//! version before the current one. The room keys come back all the same
//! ([`CryptoGateway::restore_room_keys_with`]).

use usir_types::crypto::EARLIER_KEY_BACKUPS;

use super::rotation::{reset_cross_signing, resettable_account};
use super::*;

/// `alice` writes a message in a new room, and has uploaded its room key to a
/// new key backup, whose key the recovery key that this gives opens.
async fn with_a_backed_up_message(
    harness: &dyn MatrixHarness,
    alice: &TestAccount,
) -> (RecoverySecret, RoomId, EventId) {
    let key = new_recovery_key(alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let room = encrypted_room(harness, alice, &[]).await;
    set_rule(harness, alice, &room, its_own_space(&room)).await;
    let sent = send_text(alice, &room, "from the first device").await;
    backed_up(harness, alice, 1).await;
    (key, room, sent)
}

/// Another device of `alice`, with nothing but what its first sync brought.
async fn bare_device(harness: &dyn MatrixHarness, alice: &TestAccount) -> TestAccount {
    let device = harness.new_device(alice).await;
    device.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    device
}

/// That there is no key of the key backup for `device`.
async fn restores_nothing_with(device: &TestAccount, secret: &RecoverySecret, what: &str) {
    assert_refused(
        device.crypto.restore_room_keys_with(secret).await,
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        what,
    );
}

/// A device restores the room keys with nothing but what opens secret
/// storage, and has neither the identity nor the key of the key backup
/// afterwards. That works as well when the account has another identity by
/// now, whose private keys nobody stored: this device can then make yet
/// another one, and the new key backup gets the room keys from before.
pub async fn room_keys_come_back_with_the_stored_backup_key(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let (key, room, sent) = with_a_backed_up_message(harness, &alice).await;

    let second = harness.new_device(&alice).await;
    assert_refused(
        second.crypto.restore_room_keys_with(&key).await,
        ErrorKind::Conflict,
        codes::NOT_SYNCED,
        "before the first sync",
    );
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    fetches_ciphertext(&second, &room, &sent).await;
    assert_eq!(second.crypto.restore_room_keys_with(&key).await, Ok(1));
    fetches(&second, &room, &sent, "from the first device").await;
    let restored = second.matrix.event(&room, &sent).await.expect("fetch the message");
    assert_eq!(sender_of(restored), (None, None), "nobody vouches for it");
    assert_eq!(second.crypto.restore_room_keys_with(&key).await, Ok(0), "again");
    let own = second.crypto.own_cross_signing().await.expect("own cross-signing");
    assert!(!own.has_private_keys && !own.device_signed, "{own:?}");
    assert_refused(
        second.crypto.restore_room_keys_from_backup().await,
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "it did not take the key",
    );

    reset_cross_signing(harness, &alice).await;
    let third = bare_device(harness, &alice).await;
    assert_refused(
        third.crypto.recover(&key).await,
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_MISMATCH,
        "the keys of the identity from before",
    );
    assert_eq!(third.crypto.restore_room_keys_with(&key).await, Ok(1));
    let made = reset_cross_signing(harness, &third).await;
    let crypto = &third.crypto;
    let new = new_recovery_key(&third);
    crypto
        .create_default_recovery_key(&new)
        .await
        .expect("a new default key");
    crypto
        .store_cross_signing_keys(&new, &made)
        .await
        .expect("store the keys");
    crypto.reset_key_backup(&new).await.expect("a new key backup");
    backed_up(harness, &third, 1).await;
    let fourth = recovered_device(harness, &alice, &new).await;
    assert_eq!(fourth.crypto.restore_room_keys_from_backup().await, Ok(1));
    fetches(&fourth, &room, &sent, "from the first device").await;
}

/// The stored key may be of a version before the current one, as after a new
/// one was started whose key nobody stored: of one that the server still has,
/// and that is not too long ago.
pub async fn stored_backup_keys_open_earlier_versions(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let (key, room, sent) = with_a_backed_up_message(harness, &alice).await;
    let first = harness.key_backup(&alice, None).await.expect("the first version");
    let gone = harness.add_key_backup(&alice).await;
    for _ in 1..EARLIER_KEY_BACKUPS {
        harness.add_key_backup(&alice).await;
    }
    harness.delete_key_backup(&alice, &gone).await;
    let one_more = harness.add_key_backup(&alice).await;

    let second = bare_device(harness, &alice).await;
    assert_eq!(second.crypto.recover(&key).await, Ok(RecoveryOutcome::WithoutKeyBackup));
    restores_nothing_with(&second, &key, "with a key from too long ago").await;
    harness.delete_key_backup(&alice, &one_more).await;
    assert_eq!(second.crypto.restore_room_keys_with(&key).await, Ok(1));
    fetches(&second, &room, &sent, "from the first device").await;

    // They are in what this device starts then.
    second
        .crypto
        .reset_key_backup(&key)
        .await
        .expect("a version of its own");
    backed_up(harness, &second, 1).await;
    let third = bare_device(harness, &alice).await;
    assert_eq!(third.crypto.restore_room_keys_with(&key).await, Ok(1));
    fetches(&third, &room, &sent, "from the first device").await;

    harness.add_key_backup(&alice).await;
    harness.delete_key_backup(&alice, &first.version).await;
    let fourth = bare_device(harness, &alice).await;
    assert_eq!(fourth.crypto.restore_room_keys_with(&key).await, Ok(1), "the last one");
}

/// The secret may open several keys of secret storage, as when another one took
/// its place and it was taken again, and each may have the key of another
/// version. The last one of these counts.
pub async fn the_last_of_several_stored_backup_keys_counts(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let (key, room, _) = with_a_backed_up_message(harness, &alice).await;
    let (mut descriptions, mut copies) = (Vec::new(), Map::new());
    for count in 1..=3 {
        backed_up(harness, &alice, count).await;
        let stored = harness.account_data(&alice, BACKUP_SECRET).await.expect("the key");
        copies.extend(stored["encrypted"].as_object().expect("a copy").clone());
        let description = description_type(&default_key_id(harness, &alice).await);
        let described = harness.account_data(&alice, &description).await.expect("a key");
        // As if there were none that it opens.
        harness.put_account_data(&alice, &description, json!({})).await;
        descriptions.push((description, described));
        if count < 3 {
            let crypto = &alice.crypto;
            crypto.create_default_recovery_key(&key).await.expect("another key");
            crypto.reset_key_backup(&key).await.expect("another version");
            crypto.discard_outbound_room_keys().await.expect("a new session");
            send_text(&alice, &room, "only in the later ones").await;
        }
    }
    assert_eq!(copies.len(), 3);
    let copies = json!({ "encrypted": copies });
    harness.put_account_data(&alice, BACKUP_SECRET, copies).await;
    for (description, described) in descriptions {
        harness.put_account_data(&alice, &description, described).await;
    }
    harness.add_key_backup(&alice).await;

    let second = bare_device(harness, &alice).await;
    assert_eq!(second.crypto.restore_room_keys_with(&key).await, Ok(3));
}

/// The key of a new version takes the place of the one that led to the room
/// keys until then. So they are in the new version by then: whoever loses the
/// phone right after that has them.
pub async fn new_key_backups_have_the_room_keys_first(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let (key, room, sent) = with_a_backed_up_message(harness, &alice).await;
    let first = harness.key_backup(&alice, None).await.expect("the first version");
    alice.crypto.reset_key_backup(&key).await.expect("another version");
    let second = harness.key_backup(&alice, None).await.expect("the second version");
    assert_ne!(second.version, first.version);
    assert_eq!(second.count, first.count);
    let device = recovered_device(harness, &alice, &key).await;
    assert_eq!(device.crypto.restore_room_keys_from_backup().await, Ok(1));
    fetches(&device, &room, &sent, "from the first device").await;
}

/// The room keys in use are in the version before, whose key others may have.
/// So what is written once there is a new one gets other room keys.
pub async fn new_key_backups_begin_new_sessions(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let (key, room, _) = with_a_backed_up_message(harness, &alice).await;
    let before = send_text(&alice, &room, "with one room key").await;
    let again = send_text(&alice, &room, "with the same").await;
    alice.crypto.reset_key_backup(&key).await.expect("another version");
    let after = send_text(&alice, &room, "with another one").await;
    let session = harness.session_of(&alice, &room, &before).await;
    assert_eq!(harness.session_of(&alice, &room, &again).await, session);
    assert_ne!(harness.session_of(&alice, &room, &after).await, session);
}

/// Without a key backup it says so, and otherwise that there is no key: when
/// secret storage has none, when that cannot be read or another secret was
/// given, and when the server shows a version that the key does not belong to.
pub async fn stored_backup_keys_have_to_open(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let other = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&other).await.expect("enable recovery");
    let second = bare_device(harness, &alice).await;
    assert_refused(
        second.crypto.restore_room_keys_with(&other).await,
        ErrorKind::NotFound,
        M_NOT_FOUND,
        "without a key backup",
    );
    harness.add_key_backup(&alice).await;
    restores_nothing_with(&second, &other, "with nothing stored").await;

    let (key, room, sent) = with_a_backed_up_message(harness, &alice).await;
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    restores_nothing_with(&second, &other, "with the secret from before").await;
    let stored = harness.account_data(&alice, BACKUP_SECRET).await.expect("the key");
    let mut damaged = stored.clone();
    let copies = damaged["encrypted"].as_object_mut().expect("the copies");
    for copy in copies.values_mut() {
        copy["mac"] = json!("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    }
    harness.put_account_data(&alice, BACKUP_SECRET, damaged).await;
    restores_nothing_with(&second, &key, "with a damaged key").await;
    harness.put_account_data(&alice, BACKUP_SECRET, stored).await;
    let current = harness.key_backup(&alice, None).await.expect("the version");
    harness.swap_backup_key(&alice, &current.version).await;
    restores_nothing_with(&second, &key, "of a version with another key").await;
    fetches_ciphertext(&second, &room, &sent).await;
}
