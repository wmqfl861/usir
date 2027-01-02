// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of a key rotation (C7 `identity.md`, "更换密钥的做法"), step by
//! step, and of the reset of cross-signing that it needs.
//!
//! They look at secret storage and the key backup as the server has them:
//! that no value from before a rotation is ever under the new key, and that
//! nothing old goes before all that is new is in place. The chain in the
//! transition secret is any canonical JSON here; what its statements say is
//! WP4's business.

use usir_types::canonical_json;
use usir_types::crypto::{CrossSigningReset, KeyRotationChain, KeyRotationPrepared, OldKeyBackups};
use usir_types::key_rotation::KEY_ROTATION_SECRET;

use super::*;

/// The secrets in use in these cases.
const IN_USE: [&str; 5] = [
    CROSS_SIGNING_SECRETS[0],
    CROSS_SIGNING_SECRETS[1],
    CROSS_SIGNING_SECRETS[2],
    BACKUP_SECRET,
    RECORD_KEY,
];

/// A rotation chain of `statements` made-up statements.
fn chain(statements: i64) -> canonical_json::Value {
    let statement = |seq| [("seq".to_owned(), canonical_json::Value::Integer(seq))];
    let statements = (1..=statements).map(|seq| canonical_json::Value::Object(statement(seq).into()));
    canonical_json::Value::Array(statements.collect())
}

fn secret_bytes(text: &str) -> SecretBytes {
    SecretBytes::new(text.as_bytes().to_vec())
}

/// An account that can reset cross-signing, with cross-signing set up.
pub(super) async fn resettable_account(harness: &dyn MatrixHarness) -> TestAccount {
    let account = harness.new_reauth_account().await;
    account
        .crypto
        .bootstrap_cross_signing()
        .await
        .expect("set up cross-signing");
    account
}

/// Gives `account` secret storage under a new recovery key, with a key
/// backup and a record key; answers the recovery key.
async fn set_up_secrets(account: &TestAccount) -> RecoverySecret {
    let secret = new_recovery_key(account);
    account.crypto.enable_recovery(&secret).await.expect("enable recovery");
    account.crypto.reset_key_backup(&secret).await.expect("a key backup");
    account
        .crypto
        .set_secret(&secret, RECORD_KEY, &secret_bytes("old record key"))
        .await
        .expect("store the record key");
    secret
}

/// The account of `phone` gets new cross-signing keys with a second
/// verification; answers their master key.
pub(super) async fn reset_cross_signing(harness: &dyn MatrixHarness, phone: &TestAccount) -> MasterKey {
    let made = phone.crypto.start_cross_signing_reset().await.expect("make the keys");
    finish_started_reset(harness, phone).await;
    made
}

/// The account of `phone` gets the cross-signing keys that `phone` has made,
/// with a second verification.
async fn finish_started_reset(harness: &dyn MatrixHarness, phone: &TestAccount) {
    let submitted = phone.crypto.submit_cross_signing_reset().await.expect("submit them");
    let CrossSigningReset::NeedsReauth { uia_session } = submitted else {
        panic!("resetting existing cross-signing needs a second verification");
    };
    let credential = harness.reauth_credential(phone, &uia_session).await;
    phone
        .crypto
        .finish_cross_signing_reset(&credential)
        .await
        .expect("finish the reset");
}

/// Steps 4 to 5.4 of a rotation to `new` on `phone`, which is paused: all
/// that is new is in place then, and all that is old is still there.
async fn replace_the_keys(harness: &dyn MatrixHarness, phone: &TestAccount, new: &RecoverySecret) {
    let crypto = &phone.crypto;
    crypto.set_default_recovery_key(new).await.expect("the new default");
    let made = reset_cross_signing(harness, phone).await;
    crypto
        .store_cross_signing_keys(new, &made)
        .await
        .expect("store the new keys");
    crypto
        .discard_outbound_room_keys()
        .await
        .expect("discard the room keys");
    crypto.reset_key_backup(new).await.expect("a new key backup");
    crypto
        .set_secret(new, RECORD_KEY, &secret_bytes("new record key"))
        .await
        .expect("store the new record key");
    crypto.resume_after_key_rotation().await.expect("resume");
}

/// Prepares a rotation from `current` to `new` on `phone`, with nothing left
/// out, and pauses it: steps 2 and 3.
async fn prepare_and_pause(phone: &TestAccount, current: &RecoverySecret, new: &RecoverySecret) {
    let prepared = phone.crypto.prepare_key_rotation(current, new, &chain(1)).await;
    assert_eq!(prepared.expect("prepare"), KeyRotationPrepared::default());
    phone.crypto.pause_for_key_rotation().await.expect("pause");
}

/// Every secret of `names` has its copies under the keys `key_ids` and no
/// other.
async fn assert_copies(
    harness: &dyn MatrixHarness,
    account: &TestAccount,
    names: &[&str],
    key_ids: &[&String],
    when: &str,
) {
    let mut wanted: Vec<&String> = key_ids.to_vec();
    wanted.sort();
    for name in names {
        let mut found = copy_key_ids(harness, account, name).await;
        found.sort();
        assert_eq!(found.iter().collect::<Vec<_>>(), wanted, "{name} {when}");
    }
}

/// The ID of the only key that the transition secret has a copy under.
async fn prepared_key_id(harness: &dyn MatrixHarness, account: &TestAccount) -> String {
    let ids = copy_key_ids(harness, account, KEY_ROTATION_SECRET).await;
    let [id] = &ids[..] else {
        panic!("one copy of the transition secret: {ids:?}");
    };
    id.clone()
}

/// The chain in the transition secret that `secret` opens.
async fn chain_of(account: &TestAccount, secret: &RecoverySecret) -> KeyRotationChain {
    account.crypto.key_rotation_chain(secret).await.expect("read the chain")
}

/// `account` cannot send to the encrypted `room`, as a key rotation pauses
/// it.
async fn assert_sends_nothing(account: &TestAccount, room: &RoomId, what: &str) {
    let content = json!({ "msgtype": "m.text", "body": "during the pause" });
    assert_refused(
        account.matrix.send_message(room, "m.room.message", content).await,
        ErrorKind::Unavailable,
        codes::KEY_ROTATION_UNDER_WAY,
        what,
    );
}

/// A whole key rotation (C7 `identity.md`, steps 2 to 5.6), on a phone that
/// recovered the keys but not the room keys. In step 2 the new key gets the
/// transition secret alone; it becomes the default with nothing else under
/// it; then come the new cross-signing keys, next to the old ones, and only
/// after them the key of a new key backup and a new record key. At the end
/// the room keys of the old key backup are back and in the new one, the old
/// one is deleted, and nothing is left under the old key. Another phone gets
/// everything with the new secret, and nothing with the old one.
pub async fn key_rotations_leave_only_what_is_new(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let old_id = default_key_id(harness, &alice).await;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &room).await;
    register_peer(harness, &bob, &alice, &room).await;
    let from_alice = send_text(&alice, &room, "from alice").await;
    let from_bob = send_text(&bob, &room, "from bob").await;
    sees_all(harness, &alice, &[&from_alice, &from_bob]).await;
    let sessions = session_count(harness, &alice, &room, &[&from_alice, &from_bob]).await;
    let old_backup = backed_up(harness, &alice, sessions).await;
    let phone = recovered_device(harness, &alice, &old).await;
    let crypto = &phone.crypto;

    let new = new_recovery_key(&alice);
    prepare_and_pause(&phone, &old, &new).await;
    let new_id = prepared_key_id(harness, &alice).await;
    assert_ne!(new_id, old_id);
    assert_eq!(default_key_id(harness, &alice).await, old_id);
    assert_copies(harness, &alice, &IN_USE, &[&old_id], "after step 2").await;

    crypto.set_default_recovery_key(&new).await.expect("the new default");
    crypto.set_default_recovery_key(&new).await.expect("once again");
    assert_eq!(default_key_id(harness, &alice).await, new_id);
    assert_eq!(
        crypto.default_recovery_key_id().await.expect("read it"),
        Some(new_id.clone())
    );
    assert_copies(harness, &alice, &IN_USE, &[&old_id], "after step 4").await;

    let made = reset_cross_signing(harness, &phone).await;
    assert_copies(harness, &alice, &IN_USE, &[&old_id], "after the reset").await;
    for _ in 0..2 {
        crypto
            .store_cross_signing_keys(&new, &made)
            .await
            .expect("store the new keys");
        let both = [&old_id, &new_id];
        assert_copies(harness, &alice, &CROSS_SIGNING_SECRETS, &both, "next to the old ones").await;
        assert_copies(harness, &alice, &IN_USE[3..], &[&old_id], "after step 5.1").await;
    }
    crypto.reset_key_backup(&new).await.expect("a new key backup");
    crypto
        .discard_outbound_room_keys()
        .await
        .expect("discard the room keys");
    crypto
        .set_secret(&new, RECORD_KEY, &secret_bytes("new record key"))
        .await
        .expect("store the new record key");
    assert_copies(harness, &alice, &IN_USE[3..], &[&new_id], "after step 5.2").await;
    crypto.resume_after_key_rotation().await.expect("resume");
    let new_backup = harness.key_backup(&alice, None).await.expect("the new version");
    assert_ne!(new_backup.version, old_backup.version);
    assert_eq!(
        harness.key_backup(&alice, Some(&old_backup.version)).await.as_ref(),
        Some(&old_backup),
        "the old version stays until the end"
    );

    let restored = OldKeyBackups::Restored {
        room_keys: sessions,
        left: Vec::new(),
    };
    assert_eq!(crypto.finish_key_rotation(&new).await.expect("finish"), restored);
    assert_eq!(harness.key_backup(&alice, Some(&old_backup.version)).await, None);
    let new_backup = harness.key_backup(&alice, None).await.expect("the new version");
    assert_eq!(new_backup.count, sessions, "in the new version before the old one goes");
    assert_copies(harness, &alice, &IN_USE, &[&new_id], "at the end").await;
    assert_copies(harness, &alice, &[KEY_ROTATION_SECRET], &[], "at the end").await;
    assert_eq!(
        harness.account_data(&alice, &description_type(&old_id)).await,
        Some(json!({}))
    );
    assert_eq!(recovery_state(&phone).await, RecoveryState::Enabled);
    assert_eq!(
        crypto.finish_key_rotation(&new).await.expect("once again"),
        OldKeyBackups::Missing
    );
    assert_eq!(harness.key_backup(&alice, None).await, Some(new_backup));
    fetches(&phone, &room, &from_alice, "from alice").await;
    fetches(&phone, &room, &from_bob, "from bob").await;

    let next = recovered_device(harness, &alice, &new).await;
    fetches_ciphertext(&next, &room, &from_alice).await;
    assert_eq!(
        next.crypto.restore_room_keys_from_backup().await.expect("restore"),
        sessions
    );
    fetches(&next, &room, &from_alice, "from alice").await;
    fetches(&next, &room, &from_bob, "from bob").await;
    let record = next.crypto.secret(&new, RECORD_KEY).await.expect("read");
    assert_eq!(record.expect("the record key").expose(), b"new record key");
    assert_refused(
        next.crypto.recover(&old).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "the old secret",
    );
}

/// Step 2 of a key rotation leaves everything in use as it is: every secret,
/// the default key, the list of the app's secrets, and what the current
/// secret opens. The new secret opens the chain alone, on every device, and
/// no recovery. Run again it keeps its key, with the chain it is given now.
/// It refuses what is not a chain, and a new secret that opens the default
/// key, and says when nobody has the key of the current key backup.
pub async fn prepared_rotations_change_nothing_in_use(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let old_id = default_key_id(harness, &alice).await;
    let new = new_recovery_key(&alice);
    for not_a_chain in [
        canonical_json::Value::Array(Vec::new()),
        canonical_json::Value::Object([("seq".to_owned(), canonical_json::Value::Integer(1))].into()),
        canonical_json::Value::from("a chain"),
        canonical_json::Value::Array(vec![canonical_json::Value::Integer(i64::MAX)]),
    ] {
        assert_refused(
            alice.crypto.prepare_key_rotation(&old, &new, &not_a_chain).await,
            ErrorKind::InvalidInput,
            INVALID_INPUT,
            &format!("{not_a_chain:?}"),
        );
    }
    assert_refused(
        alice.crypto.prepare_key_rotation(&old, &old, &chain(1)).await,
        ErrorKind::InvalidInput,
        INVALID_INPUT,
        "a rotation to the current secret",
    );
    assert_eq!(harness.account_data(&alice, KEY_ROTATION_SECRET).await, None);
    let mut before = Vec::new();
    for name in IN_USE.iter().chain(&["org.usir.secret_names"]) {
        before.push((*name, harness.account_data(&alice, name).await));
    }

    let second = harness.new_device(&alice).await;
    let mut new_id = None;
    for statements in [2, 1] {
        let chain = chain(statements);
        let prepared = alice.crypto.prepare_key_rotation(&old, &new, &chain).await;
        assert_eq!(prepared.expect("prepare"), KeyRotationPrepared::default());
        let id = prepared_key_id(harness, &alice).await;
        assert_eq!(*new_id.get_or_insert(id.clone()), id, "one new key");
        assert_eq!(chain_of(&second, &new).await, KeyRotationChain::Chain(chain));
    }
    assert_eq!(chain_of(&second, &old).await, KeyRotationChain::Missing);
    assert_refused(
        second.crypto.key_rotation_chain(&new_recovery_key(&alice)).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "a secret that opens no key",
    );

    assert_eq!(default_key_id(harness, &alice).await, old_id);
    for (name, content) in before {
        assert_eq!(harness.account_data(&alice, name).await, content, "{name}");
    }
    assert_refused(
        second.crypto.recover(&new).await,
        ErrorKind::Conflict,
        codes::RECOVERY_INCOMPLETE,
        "a recovery with the new secret",
    );
    assert_refused(
        second.crypto.secret(&new, RECORD_KEY).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "the record key with the new secret",
    );
    assert_eq!(
        second.crypto.recover(&old).await.expect("recover"),
        RecoveryOutcome::Complete
    );

    // A device without the key of the key backup, and a wrong secret.
    let bare = harness.new_device(&alice).await;
    let current = harness.key_backup(&alice, None).await.expect("the key backup");
    let other = new_recovery_key(&alice);
    let wrong = new_recovery_key(&alice);
    let prepared = bare.crypto.prepare_key_rotation(&wrong, &other, &chain(1)).await;
    let unread = KeyRotationPrepared {
        dropped_backups: Vec::new(),
        unreadable_backup: Some(current.version),
    };
    assert_eq!(prepared.expect("prepare"), unread);
    let prepared = bare.crypto.prepare_key_rotation(&old, &other, &chain(1)).await;
    assert_eq!(
        prepared.expect("prepare with the current secret"),
        KeyRotationPrepared::default()
    );
}

/// From step 3 on, a device gives whoever has the old seed nothing new: it
/// sends no encrypted messages, uploads no room key to the old key backup,
/// and stores nothing under the current keys until cross-signing is reset.
/// Then it uploads to the key backup it started since. The pause goes on over
/// restarts, until it is ended.
pub async fn paused_devices_hold_back_what_is_new(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &room).await;
    register_peer(harness, &bob, &alice, &room).await;
    let before = send_text(&alice, &room, "before the pause").await;
    let old_backup = backed_up(harness, &alice, 1).await;
    let paused = |account: &TestAccount| account.crypto.paused_for_key_rotation().expect("the pause");
    alice
        .crypto
        .resume_after_key_rotation()
        .await
        .expect("nothing to resume");
    assert!(!paused(&alice));

    let new = new_recovery_key(&alice);
    prepare_and_pause(&alice, &old, &new).await;
    assert!(paused(&alice));
    alice
        .crypto
        .set_default_recovery_key(&new)
        .await
        .expect("the new default");
    assert_sends_nothing(&alice, &room, "a message").await;
    let plain = plain_room(&alice, Vec::new()).await;
    set_rule(harness, &alice, &plain, KeyRule::Unencrypted).await;
    send_text(&alice, &plain, "in a room without encryption").await;
    alice.matrix.redact(&room, &before).await.expect("delete a message");

    // A new room key comes in and stays on the device.
    let during = send_text(&bob, &room, "from bob during the pause").await;
    reads(harness, &alice, &during, "from bob during the pause").await;
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    alice.crypto.pause_for_key_rotation().await.expect("pause again");
    assert_eq!(
        harness.key_backup(&alice, None).await.as_ref(),
        Some(&old_backup),
        "nothing goes to the old key backup"
    );
    let value = secret_bytes("a value");
    let refused = [
        ("enable recovery", alice.crypto.enable_recovery(&new).await.map(drop)),
        (
            "change the secret",
            alice
                .crypto
                .change_recovery_secret(&new, &new_recovery_key(&alice))
                .await,
        ),
        ("reset the key backup", alice.crypto.reset_key_backup(&new).await),
        (
            "store a secret",
            alice.crypto.set_secret(&new, RECORD_KEY, &value).await,
        ),
    ];
    for (what, result) in refused {
        assert_refused(result, ErrorKind::Unavailable, codes::KEY_ROTATION_UNDER_WAY, what);
    }
    assert_eq!(harness.key_backup(&alice, None).await.as_ref(), Some(&old_backup));

    let alice = harness.restart(alice).await;
    assert!(paused(&alice), "after a restart");
    register_peer(harness, &alice, &bob, &room).await;
    assert_sends_nothing(&alice, &room, "a message after a restart").await;
    let made = reset_cross_signing(harness, &alice).await;
    assert_sends_nothing(&alice, &room, "a message after the reset").await;
    for (what, result) in [
        ("enable recovery", alice.crypto.enable_recovery(&new).await.map(drop)),
        (
            "change the secret",
            alice
                .crypto
                .change_recovery_secret(&new, &new_recovery_key(&alice))
                .await,
        ),
    ] {
        assert_refused(result, ErrorKind::Unavailable, codes::KEY_ROTATION_UNDER_WAY, what);
    }
    alice
        .crypto
        .store_cross_signing_keys(&new, &made)
        .await
        .expect("store the new keys");
    alice.crypto.reset_key_backup(&new).await.expect("a new key backup");
    alice
        .crypto
        .set_secret(&new, RECORD_KEY, &value)
        .await
        .expect("store a secret");

    // Another restart: the new key backup still takes the room keys.
    let alice = harness.restart(alice).await;
    assert!(paused(&alice), "after another restart");
    let new_backup = backed_up(harness, &alice, 2).await;
    assert_ne!(new_backup.version, old_backup.version);
    assert_eq!(
        harness.key_backup(&alice, Some(&old_backup.version)).await,
        Some(old_backup)
    );
    alice.crypto.resume_after_key_rotation().await.expect("resume");
    assert!(!paused(&alice));
    register_peer(harness, &alice, &bob, &room).await;
    let after = send_text(&alice, &room, "after the pause").await;
    reads(harness, &bob, &after, "after the pause").await;
    let alice = harness.restart(alice).await;
    assert!(!paused(&alice), "a pause that ended stays so");
}

/// During a pause new secrets wait for the reset of cross-signing that the
/// paused device started since. Neither a reset from before the pause will do
/// nor one of another device, although this device then holds the private
/// keys of another identity than before: a server can bring that about, with
/// the identity of someone else and an old phone that hands over its keys.
pub async fn new_secrets_wait_for_the_reset_of_the_paused_device(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let secret = set_up_secrets(&alice).await;
    let backup = harness.key_backup(&alice, None).await;
    let value = secret_bytes("a value");
    let refuses = async |what: &str| {
        let own = alice.crypto.own_cross_signing().await.expect("own cross-signing");
        assert!(own.has_private_keys, "{what}");
        for result in [
            alice.crypto.reset_key_backup(&secret).await,
            alice.crypto.set_secret(&secret, RECORD_KEY, &value).await,
        ] {
            assert_refused(result, ErrorKind::Unavailable, codes::KEY_ROTATION_UNDER_WAY, what);
        }
        assert_eq!(harness.key_backup(&alice, None).await, backup, "{what}");
    };

    let early = alice.crypto.start_cross_signing_reset().await.expect("make the keys");
    alice.crypto.pause_for_key_rotation().await.expect("pause");
    refuses("before any reset").await;
    finish_started_reset(harness, &alice).await;
    let stored = alice.crypto.store_cross_signing_keys(&secret, &early).await;
    stored.expect("store the early keys");
    refuses("after a reset from before the pause").await;

    let other = harness.new_device(&alice).await;
    let theirs = reset_cross_signing(harness, &other).await;
    let stored = other.crypto.store_cross_signing_keys(&secret, &theirs).await;
    stored.expect("store the other device's keys");
    alice.crypto.recover(&secret).await.expect("recover them");
    refuses("after the reset of another device").await;

    let made = reset_cross_signing(harness, &alice).await;
    let stored = alice.crypto.store_cross_signing_keys(&secret, &made).await;
    stored.expect("store the new keys");
    let started = alice.crypto.reset_key_backup(&secret).await;
    started.expect("a new key backup");
    let stored = alice.crypto.set_secret(&secret, RECORD_KEY, &value).await;
    stored.expect("store a secret");
    assert_ne!(harness.key_backup(&alice, None).await, backup);
}

/// A key rotation that the server refused, or that the user gave up before
/// it was submitted, leaves the account as it was: the pause ends, and the
/// new key goes with the transition secret under it. The default key is never
/// given up, so after step 4 this refuses.
pub async fn key_rotations_can_be_given_up(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let old_id = default_key_id(harness, &alice).await;
    let new = new_recovery_key(&alice);
    prepare_and_pause(&alice, &old, &new).await;
    let new_id = prepared_key_id(harness, &alice).await;
    let paused = || alice.crypto.paused_for_key_rotation().expect("the pause");
    assert_refused(
        alice.crypto.abandon_key_rotation(&old).await,
        ErrorKind::InvalidInput,
        INVALID_INPUT,
        "the current secret",
    );
    assert!(paused(), "a refusal changes nothing");

    alice.crypto.abandon_key_rotation(&new).await.expect("give it up");
    assert!(!paused());
    assert_eq!(
        harness.account_data(&alice, &description_type(&new_id)).await,
        Some(json!({}))
    );
    assert_copies(harness, &alice, &[KEY_ROTATION_SECRET], &[], "given up").await;
    assert_copies(harness, &alice, &IN_USE, &[&old_id], "given up").await;
    assert_eq!(default_key_id(harness, &alice).await, old_id);
    let second = harness.new_device(&alice).await;
    assert_eq!(
        second.crypto.recover(&old).await.expect("recover"),
        RecoveryOutcome::Complete
    );
    alice.crypto.pause_for_key_rotation().await.expect("pause");
    alice
        .crypto
        .abandon_key_rotation(&new)
        .await
        .expect("a secret that opens no key");
    assert!(!paused());

    prepare_and_pause(&alice, &old, &new).await;
    assert_ne!(prepared_key_id(harness, &alice).await, new_id, "another key");
    alice
        .crypto
        .set_default_recovery_key(&new)
        .await
        .expect("the new default");
    assert_refused(
        alice.crypto.abandon_key_rotation(&new).await,
        ErrorKind::InvalidInput,
        INVALID_INPUT,
        "after step 4",
    );
    assert!(paused());
}

/// A rotation that did not get to its end leaves the key of the old key
/// backup in its transition secret. The next rotation takes it along, on
/// another phone as well: at its end the room keys of both key backups are
/// back, and nothing is left under either of the earlier keys.
pub async fn unfinished_rotations_pass_their_key_backups_on(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let first = set_up_secrets(&alice).await;
    let mut key_ids = vec![default_key_id(harness, &alice).await];
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &room).await;
    let in_first = send_text(&alice, &room, "in the first key backup").await;
    let first_backup = backed_up(harness, &alice, 1).await;

    let phone = recovered_device(harness, &alice, &first).await;
    let second = new_recovery_key(&alice);
    prepare_and_pause(&phone, &first, &second).await;
    replace_the_keys(harness, &phone, &second).await;
    key_ids.push(default_key_id(harness, &alice).await);
    register_peer(harness, &phone, &bob, &room).await;
    let in_second = send_text(&phone, &room, "in the second key backup").await;
    let second_backup = backed_up(harness, &phone, 1).await;
    fetches_ciphertext(&phone, &room, &in_first).await;

    let next = recovered_device(harness, &alice, &second).await;
    let third = new_recovery_key(&alice);
    prepare_and_pause(&next, &second, &third).await;
    replace_the_keys(harness, &next, &third).await;
    let third_id = default_key_id(harness, &alice).await;
    let restored = OldKeyBackups::Restored {
        room_keys: 2,
        left: Vec::new(),
    };
    assert_eq!(next.crypto.finish_key_rotation(&third).await.expect("finish"), restored);
    fetches(&next, &room, &in_first, "in the first key backup").await;
    fetches(&next, &room, &in_second, "in the second key backup").await;
    for gone in [first_backup, second_backup] {
        assert_eq!(harness.key_backup(&alice, Some(&gone.version)).await, None);
    }
    assert_copies(harness, &alice, &IN_USE, &[&third_id], "at the end").await;
    assert_copies(harness, &alice, &[KEY_ROTATION_SECRET], &[], "at the end").await;
    for key_id in key_ids {
        let description = harness.account_data(&alice, &description_type(&key_id)).await;
        assert_eq!(description, Some(json!({})));
    }
}

/// The end of a rotation takes nothing away before all that is new is in
/// place, on the device and under the default key: the new cross-signing
/// keys, and the key of a key backup that is not one of the old ones. To
/// restore the old ones it needs a completed sync.
pub async fn rotations_end_only_with_everything_new_in_place(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &room).await;
    let message = send_text(&alice, &room, "in the old key backup").await;
    let old_backup = backed_up(harness, &alice, 1).await;

    let phone = harness.new_device(&alice).await;
    let crypto = &phone.crypto;
    let finish = async |secret: &RecoverySecret, kind: ErrorKind, code: &str, what: &str| {
        assert_refused(crypto.finish_key_rotation(secret).await, kind, code, what);
        assert_eq!(
            harness.key_backup(&alice, Some(&old_backup.version)).await.as_ref(),
            Some(&old_backup),
            "{what}"
        );
    };
    let (conflict, wrong) = (ErrorKind::Conflict, codes::RECOVERY_SECRET_WRONG);
    let keys_missing = codes::CROSS_SIGNING_KEYS_MISSING;
    finish(&old, conflict, keys_missing, "without the private keys").await;
    crypto.recover(&old).await.expect("recover");
    let new = new_recovery_key(&alice);
    prepare_and_pause(&phone, &old, &new).await;
    finish(&new, ErrorKind::InvalidInput, wrong, "before step 4").await;
    crypto.set_default_recovery_key(&new).await.expect("the new default");
    let old_one = "with the old key backup";
    finish(&new, conflict, codes::BACKUP_KEY_MISSING, old_one).await;
    let made = reset_cross_signing(harness, &phone).await;
    finish(&new, conflict, codes::BACKUP_KEY_MISSING, old_one).await;
    crypto.reset_key_backup(&new).await.expect("a new key backup");
    let incomplete = codes::RECOVERY_INCOMPLETE;
    finish(&new, conflict, incomplete, "without the new keys in secret storage").await;
    crypto
        .store_cross_signing_keys(&new, &made)
        .await
        .expect("store the new keys");
    let stored = harness.account_data(&alice, BACKUP_SECRET).await.expect("its key");
    harness
        .put_account_data(&alice, BACKUP_SECRET, json!({ "encrypted": {} }))
        .await;
    finish(&new, conflict, incomplete, "without the new backup key there").await;
    harness.put_account_data(&alice, BACKUP_SECRET, stored).await;
    finish(&new, conflict, codes::NOT_SYNCED, "before the first sync").await;
    phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let restored = OldKeyBackups::Restored {
        room_keys: 1,
        left: Vec::new(),
    };
    assert_eq!(crypto.finish_key_rotation(&new).await.expect("finish"), restored);
    assert_eq!(harness.key_backup(&alice, Some(&old_backup.version)).await, None);
    fetches(&phone, &room, &message, "in the old key backup").await;
}

/// The end of a rotation deletes the key backups that it restored, and no
/// other: one whose key nobody had when the rotation was prepared stays, and
/// so does one that the server shows another key for. One that is gone
/// already is no failure.
pub async fn rotations_delete_only_restored_key_backups(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let new = new_recovery_key(&alice);
    // Three versions, each in the transition secret since it was current.
    let mut versions = Vec::new();
    for round in 0..3 {
        if round > 0 {
            alice.crypto.reset_key_backup(&old).await.expect("another version");
        }
        let current = harness.key_backup(&alice, None).await.expect("the version");
        versions.push(current.version);
        let prepared = alice.crypto.prepare_key_rotation(&old, &new, &chain(1)).await;
        assert_eq!(prepared.expect("prepare"), KeyRotationPrepared::default());
    }
    let lost = harness.add_key_backup(&alice).await;
    let prepared = alice.crypto.prepare_key_rotation(&old, &new, &chain(1)).await;
    let unread = KeyRotationPrepared {
        dropped_backups: Vec::new(),
        unreadable_backup: Some(lost.clone()),
    };
    assert_eq!(prepared.expect("prepare"), unread);
    alice.crypto.pause_for_key_rotation().await.expect("pause");
    replace_the_keys(harness, &alice, &new).await;

    harness.delete_key_backup(&alice, &versions[0]).await;
    harness.swap_backup_key(&alice, &versions[1]).await;
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let restored = OldKeyBackups::Restored {
        room_keys: 0,
        left: vec![versions[1].clone()],
    };
    assert_eq!(alice.crypto.finish_key_rotation(&new).await.expect("finish"), restored);
    for (version, stays) in [(&versions[1], true), (&versions[2], false), (&lost, true)] {
        let found = harness.key_backup(&alice, Some(version)).await;
        assert_eq!(found.is_some(), stays, "version {version}");
    }
    assert_eq!(
        alice.crypto.finish_key_rotation(&new).await.expect("once again"),
        OldKeyBackups::Missing
    );
    assert!(harness.key_backup(&alice, Some(&versions[1])).await.is_some());
}

/// A transition secret of a newer app is neither rewritten nor deleted, and
/// the key backups it lists stay; the rest of the rotation is done all the
/// same. One that cannot be read counts as none, and goes at the end.
pub async fn transition_secrets_of_newer_apps_stay(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let old_id = default_key_id(harness, &alice).await;
    let old_backup = harness.key_backup(&alice, None).await.expect("the old version");
    let new = new_recovery_key(&alice);
    prepare_and_pause(&alice, &old, &new).await;
    let new_id = prepared_key_id(harness, &alice).await;
    let later = r#"{"later":[],"v":2}"#;
    harness
        .write_secret(&alice, &new_id, &new, KEY_ROTATION_SECRET, later)
        .await;
    let kept = harness.account_data(&alice, KEY_ROTATION_SECRET).await;
    assert_eq!(chain_of(&alice, &new).await, KeyRotationChain::Newer);
    assert_refused(
        alice.crypto.prepare_key_rotation(&old, &new, &chain(1)).await,
        ErrorKind::Unsupported,
        codes::KEY_ROTATION_NEWER,
        "a rotation that a newer app started",
    );
    replace_the_keys(harness, &alice, &new).await;
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    for _ in 0..2 {
        assert_eq!(
            alice.crypto.finish_key_rotation(&new).await.expect("finish"),
            OldKeyBackups::Newer
        );
        assert_eq!(harness.account_data(&alice, KEY_ROTATION_SECRET).await, kept);
    }
    assert_eq!(
        harness.key_backup(&alice, Some(&old_backup.version)).await.as_ref(),
        Some(&old_backup)
    );
    assert_copies(harness, &alice, &IN_USE, &[&new_id], "all the same").await;
    assert_eq!(
        harness.account_data(&alice, &description_type(&old_id)).await,
        Some(json!({}))
    );

    harness
        .write_secret(&alice, &new_id, &new, KEY_ROTATION_SECRET, r#"{"v":1}"#)
        .await;
    assert_eq!(chain_of(&alice, &new).await, KeyRotationChain::Malformed);
    assert_eq!(
        alice.crypto.finish_key_rotation(&new).await.expect("finish"),
        OldKeyBackups::Malformed
    );
    assert_copies(harness, &alice, &[KEY_ROTATION_SECRET], &[], "malformed").await;
    assert!(harness.key_backup(&alice, Some(&old_backup.version)).await.is_some());
}

/// When the server shows the old key as the default again after step 4,
/// nothing new goes under it: storing refuses, before it makes a new key
/// backup, and so does the end of the rotation. Step 4 again sets it right.
pub async fn an_old_default_key_put_back_gets_nothing_new(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let old_id = default_key_id(harness, &alice).await;
    let old_backup = harness.key_backup(&alice, None).await.expect("the old version");
    let new = new_recovery_key(&alice);
    prepare_and_pause(&alice, &old, &new).await;
    let crypto = &alice.crypto;
    crypto.set_default_recovery_key(&new).await.expect("the new default");
    let made = reset_cross_signing(harness, &alice).await;
    let mut before = Vec::new();
    for name in IN_USE {
        before.push((name, harness.account_data(&alice, name).await));
    }
    let put_back = async || {
        let content = json!({ "key": old_id });
        harness.put_account_data(&alice, DEFAULT_KEY, content).await;
    };
    put_back().await;
    let value = secret_bytes("new record key");
    for (what, result) in [
        ("the new keys", crypto.store_cross_signing_keys(&new, &made).await),
        ("a new key backup", crypto.reset_key_backup(&new).await),
        ("a new secret", crypto.set_secret(&new, RECORD_KEY, &value).await),
    ] {
        assert_refused(result, ErrorKind::InvalidInput, codes::RECOVERY_SECRET_WRONG, what);
    }
    for (name, content) in before {
        assert_eq!(harness.account_data(&alice, name).await, content, "{name}");
    }
    assert_eq!(harness.key_backup(&alice, None).await.as_ref(), Some(&old_backup));

    crypto.set_default_recovery_key(&new).await.expect("step 4 again");
    crypto
        .store_cross_signing_keys(&new, &made)
        .await
        .expect("store the new keys");
    crypto.reset_key_backup(&new).await.expect("a new key backup");
    crypto.set_secret(&new, RECORD_KEY, &value).await.expect("a new secret");
    crypto.resume_after_key_rotation().await.expect("resume");
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    put_back().await;
    assert_refused(
        crypto.finish_key_rotation(&new).await,
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "the end with the old default",
    );
    assert_eq!(
        harness.key_backup(&alice, Some(&old_backup.version)).await,
        Some(old_backup)
    );
    crypto.set_default_recovery_key(&new).await.expect("step 4 again");
    let restored = OldKeyBackups::Restored {
        room_keys: 0,
        left: Vec::new(),
    };
    assert_eq!(crypto.finish_key_rotation(&new).await.expect("finish"), restored);
    // With nothing left under it, the old default is no more than a name.
    put_back().await;
    let second = harness.new_device(&alice).await;
    assert_eq!(
        second.crypto.recover(&new).await.expect("recover"),
        RecoveryOutcome::Complete
    );
}

/// A phone that logs in with the current mnemonic and finds no key that it
/// opens makes one the default (C7 `identity.md`, "恢复"). Nothing is under
/// it at first, so a recovery is incomplete; with new cross-signing keys and
/// a new key backup under it the account is whole again. A key that is still
/// there becomes the default again instead.
pub async fn a_default_key_can_be_made_anew(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let crypto = &alice.crypto;
    assert_eq!(crypto.default_recovery_key_id().await.expect("read it"), None);
    let secret = new_recovery_key(&alice);
    assert!(!crypto.opens_recovery_key(&secret).await.expect("ask"), "there is none");
    crypto.create_default_recovery_key(&secret).await.expect("make a key");
    assert!(
        crypto.opens_recovery_key(&secret).await.expect("ask"),
        "the default key"
    );
    let other = crypto.opens_recovery_key(&new_recovery_key(&alice)).await;
    assert!(!other.expect("ask"), "another secret");
    let key_id = default_key_id(harness, &alice).await;
    assert_eq!(
        crypto.default_recovery_key_id().await.expect("read it"),
        Some(key_id.clone())
    );
    crypto.create_default_recovery_key(&secret).await.expect("once again");
    assert_eq!(default_key_id(harness, &alice).await, key_id, "one key");
    assert_refused(
        crypto.recover(&secret).await,
        ErrorKind::Conflict,
        codes::RECOVERY_INCOMPLETE,
        "with nothing under the key",
    );

    crypto.pause_for_key_rotation().await.expect("pause");
    let made = reset_cross_signing(harness, &alice).await;
    crypto
        .store_cross_signing_keys(&secret, &made)
        .await
        .expect("store the new keys");
    crypto.reset_key_backup(&secret).await.expect("a key backup");
    crypto.resume_after_key_rotation().await.expect("resume");
    assert_eq!(recovery_state(&alice).await, RecoveryState::Enabled);

    // The server forgets which key is the default.
    harness.put_account_data(&alice, DEFAULT_KEY, json!({})).await;
    assert_eq!(crypto.default_recovery_key_id().await.expect("read it"), None);
    let opens = crypto.opens_recovery_key(&secret).await.expect("ask");
    assert!(opens, "the key that the secrets are under");
    let second = harness.new_device(&alice).await;
    second
        .crypto
        .create_default_recovery_key(&secret)
        .await
        .expect("the key that is there");
    assert_eq!(default_key_id(harness, &alice).await, key_id, "the same key");
    assert_eq!(
        second.crypto.recover(&secret).await.expect("recover"),
        RecoveryOutcome::Complete
    );

    // One from a passphrase: what is stored with the key itself, the
    // passphrase opens too.
    let typed = passphrase("correct horse battery staple");
    let made_into = crypto.create_default_recovery_key(&typed).await;
    let made_into = RecoverySecret::Key(made_into.expect("a key from a passphrase"));
    assert_ne!(default_key_id(harness, &alice).await, key_id, "another key");
    crypto
        .store_cross_signing_keys(&made_into, &made)
        .await
        .expect("store the keys once more");
    let third = harness.new_device(&alice).await;
    assert_eq!(
        third.crypto.recover(&typed).await.expect("recover with the passphrase"),
        RecoveryOutcome::WithoutKeyBackup
    );
}

/// The end of a rotation waits until all room keys of this device are in the
/// current version of the key backup. A device that had uploaded them to an
/// earlier version, and takes the key of the current one, uploads them all
/// again, instead of counting them as backed up there: a third device reads
/// its message from the current version.
pub async fn rotations_end_only_once_this_devices_room_keys_are_backed_up(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let key = new_recovery_key(&alice);
    alice.crypto.enable_recovery(&key).await.expect("enable recovery");
    alice.crypto.reset_key_backup(&key).await.expect("a key backup");
    let first = harness.key_backup(&alice, None).await.expect("the first version");
    let second = recovered_device(harness, &alice, &key).await;
    register_peer(harness, &second, &bob, &room).await;
    let from_second = send_text(&second, &room, "from the second device").await;
    // Its own session goes to the first version; the first device does not
    // sync, so it never has it.
    backed_up(harness, &second, 1).await;
    alice
        .crypto
        .reset_key_backup(&key)
        .await
        .expect("a new version on the first device");
    let current = harness.key_backup(&alice, None).await.expect("the new version");
    assert_ne!(current.version, first.version);

    assert_eq!(
        second.crypto.recover(&key).await.expect("recover the new key"),
        RecoveryOutcome::Complete
    );
    assert_eq!(
        second.crypto.finish_key_rotation(&key).await.expect("finish"),
        OldKeyBackups::Missing,
        "no transition secret, so nothing is deleted"
    );
    assert!(harness.key_backup(&alice, Some(&first.version)).await.is_some());

    let third = recovered_device(harness, &alice, &key).await;
    fetches_ciphertext(&third, &room, &from_second).await;
    assert!(third.crypto.restore_room_keys_from_backup().await.expect("restore") >= 1);
    fetches(&third, &room, &from_second, "from the second device").await;
}

/// A room key that the end of a rotation moved to the new key backup stays
/// there from its first message on, also once another device of the account
/// uploads the copy it has, which starts at a later message: the next device
/// reads the first message.
pub async fn later_copies_replace_no_restored_room_keys(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let old = set_up_secrets(&alice).await;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &room).await;
    let first = send_text(&alice, &room, "before the tablet").await;
    backed_up(harness, &alice, 1).await;

    let tablet = harness.new_device(&alice).await;
    tablet.crypto.recover(&old).await.expect("recover on the tablet");
    sees_signed(harness, &alice, &tablet).await;
    let second = send_text(&alice, &room, "to the tablet too").await;
    let sessions = session_count(harness, &alice, &room, &[&first, &second]).await;
    assert_eq!(sessions, 1, "one session");
    // The first device syncs no more (see the module's notes).
    sees(harness, &tablet, &second).await;
    fetches(&tablet, &room, &second, "to the tablet too").await;
    fetches_ciphertext(&tablet, &room, &first).await;

    // The phone comes after both messages: it gets the room key from the
    // backup alone.
    let phone = recovered_device(harness, &alice, &old).await;
    let new = new_recovery_key(&alice);
    prepare_and_pause(&phone, &old, &new).await;
    replace_the_keys(harness, &phone, &new).await;
    let ended = phone.crypto.finish_key_rotation(&new).await.expect("finish");
    let restored = OldKeyBackups::Restored {
        room_keys: 1,
        left: Vec::new(),
    };
    assert_eq!(ended, restored);
    fetches(&phone, &room, &first, "before the tablet").await;

    assert_eq!(
        tablet.crypto.recover(&new).await.expect("recover on the tablet"),
        RecoveryOutcome::Complete
    );
    register_peer(harness, &tablet, &bob, &room).await;
    // Its own session shows when its upload is there.
    send_text(&tablet, &room, "from the tablet").await;
    backed_up(harness, &tablet, 2).await;
    let next = recovered_device(harness, &alice, &new).await;
    next.crypto.restore_room_keys_from_backup().await.expect("restore");
    fetches(&next, &room, &first, "before the tablet").await;
}

/// New cross-signing keys wait on the device until the server takes them
/// after a second verification: until then nothing changes, and a refused
/// credential or one of an earlier UIA session leaves them waiting. The
/// account then has the new master key, which a peer sees; its other device
/// no longer holds the account's private keys and is no longer signed.
/// Secret storage has the old keys until the new ones are stored next.
pub async fn cross_signing_resets_after_a_second_verification(harness: &dyn MatrixHarness) {
    let alice = resettable_account(harness).await;
    let crypto = &alice.crypto;
    let key = new_recovery_key(&alice);
    crypto.enable_recovery(&key).await.expect("enable recovery");
    let key_id = default_key_id(harness, &alice).await;
    let old_secret = crypto.cross_signing_master_secret(&key).await.expect("read");
    let other = harness.new_device(&alice).await;
    other.crypto.recover(&key).await.expect("recover on another device");
    let bob = harness.new_account().await;
    let old = bob
        .crypto
        .fetch_peer_cross_signing(&alice.user_id)
        .await
        .expect("alice's identity")
        .master_key
        .expect("a master key");

    let made_up = ReauthCredential::new("not a credential".to_owned());
    let not_started = codes::CROSS_SIGNING_RESET_NOT_STARTED;
    let nothing_waits = async |what: &str| {
        let submitted = crypto.submit_cross_signing_reset().await;
        assert_refused(submitted, ErrorKind::Conflict, not_started, what);
        let finished = crypto.finish_cross_signing_reset(&made_up).await;
        assert_refused(finished, ErrorKind::Conflict, not_started, what);
    };
    nothing_waits("before a start").await;
    let made = crypto.start_cross_signing_reset().await.expect("make the keys");
    assert_ne!(made, old);
    assert_refused(
        crypto.finish_cross_signing_reset(&made_up).await,
        ErrorKind::Conflict,
        not_started,
        "a finish before the keys were submitted",
    );
    let submit = async || match crypto.submit_cross_signing_reset().await.expect("submit") {
        CrossSigningReset::NeedsReauth { uia_session } => uia_session,
        CrossSigningReset::Done => panic!("resetting existing cross-signing needs a second verification"),
    };
    let earlier = submit().await;
    let later = submit().await;
    assert_ne!(earlier, later);
    let stale = harness.reauth_credential(&alice, &earlier).await;
    for (credential, what) in [(&made_up, "a made-up one"), (&stale, "one of the earlier session")] {
        assert_refused(
            crypto.finish_cross_signing_reset(credential).await,
            ErrorKind::Forbidden,
            codes::REAUTH_REFUSED,
            what,
        );
    }
    let own = crypto.own_cross_signing().await.expect("own cross-signing");
    assert_eq!(own.master_key.as_ref(), Some(&old), "nothing changed yet");
    assert!(own.has_private_keys && own.device_signed, "{own:?}");
    assert_eq!(held_master_key(&alice).await.as_ref(), Some(&old));
    let credential = harness.reauth_credential(&alice, &later).await;
    crypto
        .finish_cross_signing_reset(&credential)
        .await
        .expect("finish the reset");
    nothing_waits("after the reset").await;

    let own = crypto.own_cross_signing().await.expect("own cross-signing");
    assert_eq!(own.master_key.as_ref(), Some(&made));
    assert!(own.has_private_keys && own.device_signed, "{own:?}");
    assert_eq!(held_master_key(&alice).await.as_ref(), Some(&made));
    let seen = bob
        .crypto
        .fetch_peer_cross_signing(&alice.user_id)
        .await
        .expect("alice's identity");
    assert_eq!(seen.master_key.as_ref(), Some(&made));
    let devices = bob.matrix.devices(&alice.user_id).await.expect("alice's devices");
    for (device, signed_by) in [(alice.device_id(), Some(&made)), (other.device_id(), None)] {
        let listed = devices.iter().find(|d| d.device_id == device).expect("both are listed");
        assert_eq!(listed.signed_by.as_ref(), signed_by);
    }
    let theirs = other.crypto.own_cross_signing().await.expect("the other device");
    assert_eq!(theirs.master_key.as_ref(), Some(&made));
    assert!(!theirs.has_private_keys, "the other device holds the old keys");
    assert!(!theirs.device_signed, "the old keys signed the other device");
    assert_eq!(held_master_key(&other).await, None);

    // Secret storage still holds the old keys, and takes only the new ones,
    // from the device that has them.
    for (what, result) in [
        (
            "the old master key",
            crypto.cross_signing_master_secret(&key).await.map(drop),
        ),
        ("the old keys", other.crypto.recover(&key).await.map(drop)),
        (
            "not the account's key",
            crypto.store_cross_signing_keys(&key, &old).await,
        ),
    ] {
        assert_refused(result, ErrorKind::Conflict, codes::CROSS_SIGNING_MISMATCH, what);
    }
    assert_refused(
        other.crypto.store_cross_signing_keys(&key, &made).await,
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_KEYS_MISSING,
        "a device that does not hold the new keys",
    );
    crypto
        .store_cross_signing_keys(&key, &made)
        .await
        .expect("store the new keys");
    assert_eq!(default_key_id(harness, &alice).await, key_id, "the same default key");
    let new_secret = crypto.cross_signing_master_secret(&key).await.expect("read");
    let new_secret = new_secret.expect("the new master key");
    assert_master_key_secret(&new_secret);
    assert_ne!(new_secret.expose(), old_secret.expect("the old master key").expose());
    other.crypto.recover(&key).await.expect("recover the new keys");
    let theirs = other.crypto.own_cross_signing().await.expect("the other device");
    assert!(theirs.has_private_keys && theirs.device_signed, "{theirs:?}");
    assert_eq!(held_master_key(&other).await.as_ref(), Some(&made));
}

/// An account without cross-signing gets its first keys from a reset with
/// no second verification. Another start replaces the keys that wait, and
/// those are gone after a restart, also when the server has asked for a
/// second verification of them.
pub async fn first_cross_signing_keys_need_no_verification(harness: &dyn MatrixHarness) {
    let alice = harness.new_reauth_account().await;
    let dropped = alice.crypto.start_cross_signing_reset().await.expect("make the keys");
    let first = alice.crypto.start_cross_signing_reset().await.expect("make others");
    assert_ne!(dropped, first);
    let own = alice.crypto.own_cross_signing().await.expect("own cross-signing");
    assert_eq!(own.master_key, None, "nothing changed yet");
    assert_eq!(
        alice.crypto.submit_cross_signing_reset().await.expect("submit"),
        CrossSigningReset::Done
    );
    let own = alice.crypto.own_cross_signing().await.expect("own cross-signing");
    assert_eq!(own.master_key.as_ref(), Some(&first));
    assert!(own.has_private_keys && own.device_signed, "{own:?}");

    let mut alice = alice;
    for is_submitted in [false, true] {
        let next = alice.crypto.start_cross_signing_reset().await;
        next.expect("make the next keys");
        if is_submitted {
            let submitted = alice.crypto.submit_cross_signing_reset().await.expect("submit them");
            assert!(matches!(submitted, CrossSigningReset::NeedsReauth { .. }));
        }
        alice = harness.restart(alice).await;
        assert_refused(
            alice.crypto.submit_cross_signing_reset().await,
            ErrorKind::Conflict,
            codes::CROSS_SIGNING_RESET_NOT_STARTED,
            "after a restart",
        );
    }
    let own = alice.crypto.own_cross_signing().await.expect("own cross-signing");
    assert_eq!(own.master_key.as_ref(), Some(&first));
    let next = reset_cross_signing(harness, &alice).await;
    let own = alice.crypto.own_cross_signing().await.expect("own cross-signing");
    assert_eq!(own.master_key.as_ref(), Some(&next));
    assert!(own.has_private_keys && own.device_signed, "{own:?}");
}

/// After a key rotation the device drops its outbound Megolm sessions
/// (C7 `identity.md`, step 5.3): the next message starts a new session,
/// which the members still get.
pub async fn outbound_room_keys_can_be_discarded(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let first = send_text(&alice, &room, "first").await;
    let second = send_text(&alice, &room, "second").await;
    alice
        .crypto
        .discard_outbound_room_keys()
        .await
        .expect("discard the room keys");
    let third = send_text(&alice, &room, "third").await;
    reads(harness, &bob, &third, "third").await;
    let before = harness.session_of(&alice, &room, &second).await;
    assert_eq!(
        harness.session_of(&alice, &room, &first).await,
        before,
        "one session before"
    );
    assert_ne!(
        harness.session_of(&alice, &room, &third).await,
        before,
        "a new one after"
    );
}

/// After a key change (C7 `identity.md`), the messages of the phone that made
/// it are the new identity's, also for a device that was offline then: its
/// next sync brings the new room key before the news of the identity. The
/// same goes for the phone's earlier messages, fetched again. Those of a
/// device that the new identity did not sign stay with the old one.
pub async fn messages_go_by_the_new_identity_after_a_key_change(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = resettable_account(harness).await;
    let key = new_recovery_key(&bob);
    bob.crypto.enable_recovery(&key).await.expect("enable recovery");
    let tablet = harness.new_device(&bob).await;
    tablet.crypto.recover(&key).await.expect("recover on the tablet");
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    register_peer(harness, &alice, &bob, &room).await;
    let old = master_key_of(&alice, &bob).await;
    let mut before = Vec::new();
    for device in [&bob, &tablet] {
        register_peer(harness, device, &alice, &room).await;
        before.push(send_text(device, &room, "before").await);
    }
    for (device, event) in [&bob, &tablet]
        .into_iter()
        .zip(sees_all(harness, &alice, &before.iter().collect::<Vec<_>>()).await)
    {
        assert_eq!(sender_of(event), (Some(device.device_id()), Some(old.clone())));
    }

    let new = reset_cross_signing(harness, &bob).await;
    bob.crypto
        .discard_outbound_room_keys()
        .await
        .expect("discard the room keys");
    assert_ne!(new, old);

    let after = send_text(&bob, &room, "after").await;
    let got = sees(harness, &alice, &after).await;
    assert_eq!(sender_of(got), (Some(bob.device_id()), Some(new.clone())));
    for (event, master_key) in [(&after, &new), (&before[0], &new), (&before[1], &old)] {
        let again = alice.matrix.event(&room, event).await.expect("fetch the message");
        assert_eq!(sender_of(again).1.as_ref(), Some(master_key), "of {event}");
    }
}
