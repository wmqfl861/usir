// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of the keys in a backup file (C7 `backup.md`): the account's
//! private keys and the room keys, out of one device and into another. Who
//! wrote a file is WP4's business; these files are all the account's own,
//! or plainly somebody else's.

use usir_types::crypto::{PrivateKeys, RoomKeysImported};

use super::*;

/// The private keys that `account` holds.
pub(super) async fn private_keys(account: &TestAccount) -> PrivateKeys {
    account
        .crypto
        .export_private_keys()
        .await
        .expect("export the private keys")
}

/// The room keys that `account` has.
pub(super) async fn room_keys(account: &TestAccount) -> Vec<Value> {
    let room_keys = account.crypto.export_room_keys().await.expect("export the room keys");
    room_keys.try_collect().await.expect("read the room keys")
}

/// `keys` are refused with `Conflict` `code`, and `account` holds the same
/// private keys as before.
async fn keys_refused(account: &TestAccount, keys: &PrivateKeys, code: &str) {
    let before = private_keys(account).await;
    let refused = account
        .crypto
        .import_private_keys(keys)
        .await
        .expect_err("not keys to take");
    assert_eq!((refused.kind, refused.code.as_str()), (ErrorKind::Conflict, code));
    assert_eq!(private_keys(account).await, before, "nothing changed");
}

/// The private keys go to the account's next phone in a backup file, as
/// secret storage has them. The new phone then holds the account's identity
/// and signs itself, and it has the key of the key backup.
pub async fn private_keys_go_to_another_phone(harness: &dyn MatrixHarness) {
    let phone = cross_signed_account(harness).await;
    let without_backup = private_keys(&phone).await;
    assert!(without_backup.cross_signing.is_some(), "cross-signing is set up");
    assert_eq!(without_backup.key_backup, None, "no key backup yet");
    let recovery = new_recovery_key(&phone);
    phone.crypto.enable_recovery(&recovery).await.expect("enable recovery");
    phone.crypto.reset_key_backup(&recovery).await.expect("a key backup");

    let keys = private_keys(&phone).await;
    assert_eq!(keys.cross_signing, without_backup.cross_signing);
    let current = harness.key_backup(&phone, None).await.expect("the key backup");
    let key_backup = keys.key_backup.as_ref().expect("the key of the key backup");
    assert_eq!(key_backup.version, current.version);
    let master = phone.crypto.cross_signing_master_secret(&recovery).await;
    assert_eq!(
        master.expect("read secret storage"),
        keys.cross_signing.as_ref().map(|keys| keys.master.clone()),
        "the same text as in secret storage"
    );

    let next = harness.new_device(&phone).await;
    assert_eq!(private_keys(&next).await, PrivateKeys::default(), "nothing on it yet");
    let own = next.crypto.own_cross_signing().await.expect("own cross-signing");
    assert!(!own.has_private_keys && !own.device_signed);
    // The second time is after a stop halfway, for one.
    for _ in 0..2 {
        let outcome = next.crypto.import_private_keys(&keys).await.expect("take the keys");
        assert_eq!(outcome, RecoveryOutcome::Complete);
        let own = next.crypto.own_cross_signing().await.expect("own cross-signing");
        assert!(own.has_private_keys && own.device_signed);
        assert_eq!(private_keys(&next).await, keys, "handed on as they came");
    }
}

/// Only the three private keys of the account's current identity are taken,
/// all of them or none, and nothing changes otherwise. A key of the key
/// backup alone needs a device that holds them.
pub async fn private_keys_need_the_accounts_identity(harness: &dyn MatrixHarness) {
    let phone = cross_signed_account(harness).await;
    let next = harness.new_device(&phone).await;
    let own = private_keys(&phone).await;
    let others = private_keys(&cross_signed_account(harness).await).await;

    let mut mixed = own.clone();
    let other_keys = others.cross_signing.as_ref().expect("the other account's keys");
    mixed.cross_signing.as_mut().expect("own keys").user_signing = other_keys.user_signing.clone();
    let mut garbled = own.clone();
    garbled.cross_signing.as_mut().expect("own keys").self_signing = SecretBytes::new(vec![0xff; 43]);
    for refused in [&others, &mixed, &garbled] {
        keys_refused(&next, refused, codes::CROSS_SIGNING_MISMATCH).await;
        keys_refused(&phone, refused, codes::CROSS_SIGNING_MISMATCH).await;
    }
    keys_refused(&next, &PrivateKeys::default(), codes::CROSS_SIGNING_KEYS_MISSING).await;

    // While a key rotation pauses a device, its private keys are about to
    // go, and nothing from a file replaces them.
    phone.crypto.pause_for_key_rotation().await.expect("pause");
    let refused = [
        phone.crypto.export_private_keys().await.map(|_| ()),
        phone.crypto.import_private_keys(&own).await.map(|_| ()),
    ];
    for refused in refused {
        let refused = refused.expect_err("a key rotation is under way");
        assert_eq!(refused.code, codes::KEY_ROTATION_UNDER_WAY);
    }
    phone.crypto.resume_after_key_rotation().await.expect("resume");
    assert_eq!(private_keys(&phone).await, own, "still there");
}

/// The key of a key backup is taken only when it is the one of the server's
/// current version. An older file leaves it out, and does not replace the
/// one that the device has.
pub async fn backup_keys_need_the_current_key_backup(harness: &dyn MatrixHarness) {
    let phone = cross_signed_account(harness).await;
    let recovery = new_recovery_key(&phone);
    phone.crypto.enable_recovery(&recovery).await.expect("enable recovery");
    phone.crypto.reset_key_backup(&recovery).await.expect("a key backup");
    let older = private_keys(&phone).await;
    phone
        .crypto
        .reset_key_backup(&recovery)
        .await
        .expect("the next version");
    let newer = private_keys(&phone).await;
    assert_ne!(older.key_backup, newer.key_backup);

    let next = harness.new_device(&phone).await;
    let outcome = next.crypto.import_private_keys(&older).await.expect("take the keys");
    assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);
    let held = private_keys(&next).await;
    assert_eq!(
        held,
        PrivateKeys {
            key_backup: None,
            ..newer.clone()
        }
    );

    let only_backup = PrivateKeys {
        cross_signing: None,
        ..newer.clone()
    };
    for keys in [&only_backup, &older] {
        let outcome = next.crypto.import_private_keys(keys).await.expect("take the keys");
        assert_eq!(outcome, RecoveryOutcome::Complete);
        assert_eq!(private_keys(&next).await, newer);
    }
}

/// A device that takes the key of the next version of the key backup, from a
/// file or from secret storage, uploads to that one from then on: all the
/// room keys it has, and those it gets later. The server refuses the version
/// before, which a device with nothing left to upload does not notice.
pub async fn room_keys_go_to_the_key_backup_taken_last(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let phone = cross_signed_account(harness).await;
    let recovery = new_recovery_key(&phone);
    phone.crypto.enable_recovery(&recovery).await.expect("enable recovery");
    phone.crypto.reset_key_backup(&recovery).await.expect("a key backup");
    let room = encrypted_room(harness, &operator, &[&phone]).await;
    let next = recovered_device(harness, &phone, &recovery).await;
    set_rule(harness, &next, &room, its_own_space(&room)).await;

    // In the first round it has no room key at all, in the second one it has
    // uploaded all of them. The phone, which does not sync again, has none.
    for (room_keys, from_a_file) in [(1, true), (2, false)] {
        let before = harness.key_backup(&next, None).await.expect("a key backup");
        phone
            .crypto
            .reset_key_backup(&recovery)
            .await
            .expect("the next version");
        let outcome = if from_a_file {
            next.crypto.import_private_keys(&private_keys(&phone).await).await
        } else {
            next.crypto.recover(&recovery).await
        };
        assert_eq!(outcome.expect("take the keys"), RecoveryOutcome::Complete);

        next.crypto.discard_outbound_room_keys().await.expect("a new session");
        send_text(&next, &room, "in the next version").await;
        let current = backed_up(harness, &next, room_keys).await;
        assert_ne!(current.version, before.version);
        assert_eq!(current.count, room_keys);
    }
}

/// Room keys go to the account's next phone in a backup file, in the format
/// of the Matrix specification. It then reads the messages from before it
/// logged in, for whose senders nobody vouches. What it cannot read is
/// counted and keeps nothing else out.
pub async fn room_keys_go_to_another_phone(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let from_alice = send_text(&alice, &room, "from alice").await;
    sees(harness, &bob, &from_alice).await;
    let from_bob = send_text(&bob, &room, "from bob").await;
    sees(harness, &bob, &from_bob).await;

    let exported = room_keys(&bob).await;
    let texts = |name: &str| -> Vec<String> {
        let text = |key: &Value| key[name].as_str().expect("a text").to_owned();
        exported.iter().map(text).collect()
    };
    for event in [&from_alice, &from_bob] {
        let session = harness.session_of(&bob, &room, event).await;
        assert!(texts("session_id").contains(&session));
    }
    assert!(texts("room_id").iter().all(|id| id == room.as_str()));
    assert!(texts("algorithm").iter().all(|name| name == "m.megolm.v1.aes-sha2"));

    let next = harness.new_device(&bob).await;
    next.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert_eq!(room_keys(&next).await, Vec::<Value>::new());
    fetches_ciphertext(&next, &room, &from_alice).await;

    let mut other_algorithm = exported[0].clone();
    other_algorithm["algorithm"] = json!("org.usir.test.algorithm");
    let mut cut_short = exported[0].clone();
    cut_short["session_key"] = json!("AQAAAAA");
    // Taken, it would keep the real key of that session out for good.
    let mut under_another_id = exported[0].clone();
    under_another_id["session_id"] = exported[1]["session_id"].clone();
    let mut given = vec![
        json!({}),
        json!("a room key"),
        other_algorithm,
        cut_short,
        under_another_id,
    ];
    let unreadable = u64::try_from(given.len()).expect("a count");
    given.extend(exported.iter().cloned());
    let imported = next.crypto.import_room_keys(given).await.expect("take the room keys");
    let taken = u64::try_from(exported.len()).expect("a count");
    assert_eq!(imported, RoomKeysImported { taken, unreadable });
    for (event, body) in [(&from_alice, "from alice"), (&from_bob, "from bob")] {
        fetches(&next, &room, event, body).await;
        let got = next.matrix.event(&room, event).await.expect("fetch the message");
        assert!(
            matches!(
                got.encryption,
                EventEncryption::Decrypted {
                    sender_master_key: None,
                    ..
                }
            ),
            "nobody vouches for a room key from a file: {:?}",
            got.encryption
        );
    }
    let again = next.crypto.import_room_keys(exported.clone()).await;
    assert_eq!(again.expect("take them again"), RoomKeysImported::default());
    assert_eq!(room_keys(&next).await.len(), exported.len());
}

/// Also those of a room that the account has left, and from there on to the
/// phone after that, which never was in any of the rooms.
pub async fn the_room_keys_of_every_room_go_along(harness: &dyn MatrixHarness) {
    let (alice, bob, left) = shared_encrypted_room(harness).await;
    let other = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &other).await;
    let mut all = BTreeSet::new();
    for room in [&left, &other] {
        let event = send_text(&alice, room, "from alice").await;
        sees(harness, &bob, &event).await;
        all.insert(harness.session_of(&bob, room, &event).await);
    }
    for room in [&left, &other] {
        bob.matrix.leave(room).await.expect("leave");
    }

    let mut phone = bob;
    for _ in 0..3 {
        let exported = room_keys(&phone).await;
        let sessions = exported.iter().map(|key| key["session_id"].as_str().expect("an ID"));
        assert_eq!(sessions.map(ToOwned::to_owned).collect::<BTreeSet<_>>(), all);
        phone = harness.new_device(&phone).await;
        let imported = phone.crypto.import_room_keys(exported).await;
        assert_eq!(imported.expect("take the room keys").taken, 2);
    }
}

/// Room keys from a file count as neither backed up nor seen used: the
/// device uploads them to the key backup, and a history invite does not hand
/// them over (ADR 0009).
pub async fn imported_room_keys_are_backed_up_but_not_handed_over(harness: &dyn MatrixHarness) {
    let operator = harness.new_account().await;
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let dave = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &operator, &[&alice, &bob]).await;
    set_rule(harness, &alice, &room, its_own_space(&room)).await;
    set_rule(harness, &bob, &room, its_own_space(&room)).await;
    let earlier = send_text(&bob, &room, "before the cutoff").await;
    sees(harness, &alice, &earlier).await;
    let topic = StateEvent::new("m.room.topic", json!({ "topic": "the cutoff" }));
    let topic = operator.matrix.send_state(&room, topic).await.expect("set the topic");
    let since = sees(harness, &alice, &topic).await.origin_server_ts;

    // The old phone never had a key backup.
    let second = harness.new_device(&alice).await;
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let keys = private_keys(&alice).await;
    let outcome = second.crypto.import_private_keys(&keys).await.expect("take the keys");
    assert_eq!(outcome, RecoveryOutcome::WithoutKeyBackup);
    let recovery = new_recovery_key(&second);
    second.crypto.enable_recovery(&recovery).await.expect("enable recovery");
    second.crypto.reset_key_backup(&recovery).await.expect("a key backup");
    let imported = second.crypto.import_room_keys(room_keys(&alice).await).await;
    assert_eq!(imported.expect("take the room keys").taken, 1);
    assert_eq!(backed_up(harness, &second, 1).await.count, 1, "uploaded");
    fetches(&second, &room, &earlier, "before the cutoff").await;

    set_rule(harness, &second, &room, its_own_space(&room)).await;
    let later = send_text(&second, &room, "after the cutoff").await;
    second
        .matrix
        .invite_with_history(&room, &dave.user_id, since, None)
        .await
        .expect("invite with history");
    join_after_invite(harness, &dave, &room).await;
    fetches(&dave, &room, &later, "after the cutoff").await;
    fetches_ciphertext(&dave, &room, &earlier).await;
}

/// A device still has its keys when its login is over and the server takes
/// nothing from it any more. So the one that the phone logs in as next can take
/// them from there.
pub async fn a_phone_has_its_keys_after_its_login(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let recovery = new_recovery_key(&bob);
    bob.crypto.enable_recovery(&recovery).await.expect("enable recovery");
    bob.crypto.reset_key_backup(&recovery).await.expect("a key backup");
    let from_alice = send_text(&alice, &room, "from alice").await;
    sees(harness, &bob, &from_alice).await;
    let (keys, exported) = (private_keys(&bob).await, room_keys(&bob).await);
    assert!(keys.cross_signing.is_some() && keys.key_backup.is_some());
    assert_eq!(exported.len(), 1);
    let holds = async |device: &TestAccount| {
        let held = device.crypto.held_master_key().await.expect("the identity");
        let last = device.crypto.last_held_master_key().await.expect("the last one");
        assert!(held.is_some() && held == last, "{held:?} and {last:?}");
        held
    };
    let identity = holds(&bob).await;

    bob.matrix.log_out().await.expect("log out");
    let bob = harness.reopen(bob).await;
    let refused = bob.matrix.logged_in_devices().await.expect_err("nobody is logged in");
    assert!(refused.is_login_over(), "{refused}");
    assert_eq!(private_keys(&bob).await, keys);
    assert_eq!(room_keys(&bob).await, exported);
    assert_eq!(holds(&bob).await, identity);

    let next = harness.new_device(&bob).await;
    next.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let outcome = next.crypto.import_private_keys(&private_keys(&bob).await).await;
    assert_eq!(outcome.expect("take the keys"), RecoveryOutcome::Complete);
    let imported = next.crypto.import_room_keys(room_keys(&bob).await).await;
    assert_eq!(imported.expect("take the room keys").taken, 1);
    fetches(&next, &room, &from_alice, "from alice").await;
    assert_eq!(private_keys(&next).await, keys);
}
