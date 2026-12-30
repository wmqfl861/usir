// SPDX-License-Identifier: AGPL-3.0-only

//! What a phone does on its own after the login ([`DeviceIdentity::set_up`]):
//! whether the 12 words alone bring everything back afterwards, wherever it
//! was interrupted, and what it leaves to the user.

use futures::poll;
use usir_types::EventId;
use usir_types::crypto::RecoveryState;
use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule};
use usir_types::secret_store::codes as store_codes;

use super::*;

type Real<'a> = Phone<'a, RealIdentityHarness>;

pub(super) const DEFAULT_KEY: &str = "m.secret_storage.default_key";
pub(super) const MASTER_SECRET: &str = "m.cross_signing.master";
pub(super) const BACKUP_SECRET: &str = "m.megolm_backup.v1";
pub(super) const DAY: Duration = Duration::from_millis(DAY_MS as u64);

/// What a phone asks for that has nothing left to do.
const LOOKS: [&str; 3] = ["own_cross_signing", "own_cross_signing", "profile_field"];
/// And to publish the declaration that it signed before.
const PUBLISHES: [&str; 4] = [
    "own_cross_signing",
    "profile_field",
    "set_profile_field",
    "profile_field",
];
/// And once a day.
const DAILY_LOOKS: [&str; 6] = [LOOKS[0], LOOKS[1], LOOKS[2], "recover", "recovery_state", "secret"];

/// The phone that has just registered a new key identity.
pub(super) async fn registered<'a>(setup: &Setup<'a, RealIdentityHarness>, seed: u64) -> Real<'a> {
    let mut phone = setup.phone(seed);
    let new = phone.identity.create_key_identity(SERVER, MnemonicLanguage::English);
    let new = new.await.unwrap();
    phone.mnemonic = Some(new.mnemonic.expose().to_owned());
    phone.log_in(&setup.server, &new.identity.user_id).await;
    phone
}

/// Another phone, where the 12 words of the key identity on `phone` were
/// typed.
pub(super) async fn with_the_words_of<'a>(
    setup: &Setup<'a, RealIdentityHarness>,
    phone: &Real<'_>,
    seed: u64,
) -> Real<'a> {
    let mut next = setup.phone(seed);
    let words = phone.mnemonic.clone().expect("a key identity made on this phone");
    next.identity.restore_key_identity(&words, SERVER).await.unwrap();
    next.log_in(&setup.server, &phone.user_id()).await;
    next.mnemonic = Some(words);
    next
}

/// The account data that describes the default key of the secret storage of
/// `user`.
pub(super) fn default_key(setup: &Setup<'_, RealIdentityHarness>, user: &UserId) -> String {
    let default = setup.server.account_data(user, DEFAULT_KEY).expect("a default key");
    format!("m.secret_storage.key.{}", default["key"].as_str().unwrap())
}

/// Spoils the copy of `secret` that the server has: the right key opens
/// nothing there any more.
pub(super) fn damage(setup: &Setup<'_, RealIdentityHarness>, user: &UserId, secret: &str) {
    let mut content = setup.server.account_data(user, secret).expect("a copy");
    for copy in content["encrypted"].as_object_mut().unwrap().values_mut() {
        copy["mac"] = json!("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    }
    setup.server.set_account_data(user, secret, Some(content)).unwrap();
}

/// `phone` writes an encrypted message, and has uploaded its room key when
/// there is a key backup.
pub(super) async fn write_message(phone: &Real<'_>) -> (RoomId, EventId) {
    let room = phone.client.create_room(CreateRoom::default()).await.unwrap();
    phone.client.sync_once(Duration::ZERO).await.unwrap();
    write_another(phone, &room).await
}

/// The same in a `room` that [`write_message`] made. The phone goes on with
/// the session that it has there, if any.
pub(super) async fn write_another(phone: &Real<'_>, room: &RoomId) -> (RoomId, EventId) {
    try_to_write(phone, room).await.unwrap()
}

/// The same on a phone that may hold back what it would send.
pub(super) async fn try_to_write(phone: &Real<'_>, room: &RoomId) -> Result<(RoomId, EventId)> {
    if phone.client.key_rule(room).is_none() {
        let rule = KeyRule::Community { space: room.clone() };
        phone.client.set_key_rule(room, rule).await.unwrap();
    }
    let text = json!({ "msgtype": "m.text", "body": "from the first phone" });
    let sent = phone.client.send_message(room, "m.room.message", text).await?;
    phone.client.sync_once(Duration::ZERO).await.unwrap();
    Ok((room.clone(), sent))
}

pub(super) async fn reads_message(phone: &Real<'_>, (room, event): &(RoomId, EventId)) -> bool {
    let event = phone.client.event(room, event).await.unwrap();
    matches!(event.encryption, EventEncryption::Decrypted { .. })
}

/// Everything on `phone` comes back on another one with the 12 words alone:
/// the messages, the identity that contacts know, and the records of chats.
pub(super) async fn comes_back(setup: &Setup<'_, RealIdentityHarness>, phone: &Real<'_>, seed: u64, what: &str) {
    let (room, record) = dm();
    let sealed = phone.identity.seal(CTX, &room, &record).await.expect(what);
    let message = write_message(phone).await;
    let declared = setup.harness.network.profile(&phone.user_id());
    assert!(declared.is_some(), "{what}");

    let next = with_the_words_of(setup, phone, seed).await;
    next.client.sync_once(Duration::ZERO).await.unwrap();
    assert!(!reads_message(&next, &message).await, "{what}");
    assert_eq!(next.identity.set_up().await.expect(what), SetUp::Ready, "{what}");
    assert!(reads_message(&next, &message).await, "{what}");
    assert_eq!(next.master_key().await, phone.master_key().await, "{what}");
    let own = next.client.own_cross_signing().await.unwrap();
    assert!(own.has_private_keys && own.device_signed, "{what}: {own:?}");
    let opened = next.identity.unseal(CTX, &room, &sealed).await.unwrap();
    assert_eq!(opened, Unsealed::Record(record), "{what}");
    let checked = next.identity.check_own_declaration().await.unwrap();
    assert_eq!(checked, OwnDeclaration::Published, "{what}");
    assert_eq!(setup.harness.network.profile(&phone.user_id()), declared, "{what}");
}

/// Making a key from the seed's passphrase takes a phone a second or so, and
/// the user waits for it after the login: a run does it once at most, however
/// often it opens secret storage.
#[test]
fn a_run_makes_the_key_once() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let derived = async |phone: &Real<'_>| {
            phone.client.sync_once(Duration::ZERO).await.unwrap();
            let before = setup.server.derivations();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
            setup.server.derivations() - before
        };
        let phone = registered(&setup, 1009).await;
        assert_eq!(derived(&phone).await, 1, "a new account");
        assert_eq!(derived(&phone).await, 0, "with nothing to do");
        harness.clock.advance(DAY);
        assert_eq!(derived(&phone).await, 1, "a day later");
        let next = with_the_words_of(&setup, &phone, 1010).await;
        assert_eq!(derived(&next).await, 1, "another phone");
        // The profile is empty there, so the phone signs a declaration of its
        // own.
        harness.set_declaration(&phone.user_id(), None);
        let third = with_the_words_of(&setup, &phone, 1011).await;
        assert_eq!(derived(&third).await, 1, "another phone that signs");
    });
}

/// The 12 words bring everything back from the moment on when the phone that
/// made them says that it is ready.
#[test]
fn a_new_key_identity_comes_back_with_its_words_alone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1200).await;
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        let mut events = alice.identity.subscribe();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(drain(&mut events), [IdentityEvent::RecordKeyChanged]);
        comes_back(&setup, &alice, 1201, "the first phone").await;
    });
}

/// Nothing is done twice, on any start; secret storage, which takes a phone a
/// second to open, is looked at once a day.
#[test]
fn what_is_done_stays_done() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1210).await;
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        // Two at a time do it once as well.
        let (one, other) = join(alice.identity.set_up(), alice.identity.set_up()).await;
        assert_eq!((one.unwrap(), other.unwrap()), (SetUp::Ready, SetUp::Ready));
        let asked = harness.network.requests();
        for once in ["enable_recovery", "reset_key_backup", "restore_room_keys_from_backup"] {
            assert_eq!(asked.iter().filter(|asked| **asked == once).count(), 1, "{asked:?}");
        }
        let next = with_the_words_of(&setup, &alice, 1211).await;
        next.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(next.identity.set_up().await.unwrap(), SetUp::Ready);
        for phone in [&alice, &next] {
            harness.network.requests();
            for identity in [&phone.identity, &restarted(&phone.identity)] {
                assert_eq!(identity.set_up().await.unwrap(), SetUp::Ready);
                assert_eq!(harness.network.requests(), LOOKS);
            }
        }
        // A clock that was set back does not put it off.
        for (forward, asks) in [
            (DAY - Duration::from_millis(1), &LOOKS[..]),
            (Duration::from_millis(1), &DAILY_LOOKS),
            (Duration::from_millis(1), &LOOKS),
        ] {
            harness.clock.advance(forward);
            assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
            assert_eq!(harness.network.requests(), asks, "{forward:?}");
        }
        harness.clock.set(Timestamp::from_millis(START));
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(harness.network.requests(), DAILY_LOOKS);
    });
}

/// A connection that breaks at any request, whether or not the server still
/// heard of it, leaves nothing out and nothing half done: the same call
/// again goes on, on the first phone as on the next.
#[test]
fn it_goes_on_wherever_the_connection_broke() {
    block_on(async {
        for is_next in [false, true] {
            for heard in [false, true] {
                for answered in 0.. {
                    let what = format!("next phone: {is_next}, answered: {answered}, heard: {heard}");
                    let harness = RealIdentityHarness::new();
                    let setup = Setup::new(&harness);
                    let mut alice = registered(&setup, 1220).await;
                    alice.client.sync_once(Duration::ZERO).await.unwrap();
                    if is_next {
                        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
                        alice = with_the_words_of(&setup, &alice, 1221).await;
                        alice.client.sync_once(Duration::ZERO).await.unwrap();
                    }
                    harness.network.requests();
                    harness.network.break_after(answered, heard);
                    let set_up = alice.identity.set_up().await;
                    if harness.network.is_whole() {
                        assert_eq!(set_up.unwrap(), SetUp::Ready);
                        assert!(answered >= 6, "{what}");
                        break;
                    }
                    match set_up {
                        // Other phones find the record key by themselves.
                        Ok(set_up) => {
                            assert_eq!(set_up, SetUp::Ready, "{what}");
                            assert_eq!(harness.network.requests()[answered], "devices", "{what}");
                        }
                        Err(error) => assert!(error.is_retryable(), "{what}: {error:?}"),
                    }
                    if answered % 2 == 0 {
                        alice.identity = restarted(&alice.identity);
                    }
                    assert_eq!(alice.identity.set_up().await.expect(&what), SetUp::Ready, "{what}");
                    comes_back(&setup, &alice, 1222, &what).await;
                }
            }
        }
    });
}

/// The same when the app is closed at any moment.
#[test]
fn it_goes_on_wherever_the_app_was_closed() {
    block_on(async {
        for turns in 1.. {
            let what = format!("closed after {turns} turns");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let mut alice = registered(&setup, 1230).await;
            alice.client.sync_once(Duration::ZERO).await.unwrap();
            let is_done = {
                let mut set_up = Box::pin(alice.identity.set_up());
                let mut is_done = false;
                for _ in 0..turns {
                    is_done = poll!(&mut set_up).is_ready();
                }
                is_done
            };
            if is_done {
                assert!(turns > 30, "{what}");
                break;
            }
            alice.identity = restarted(&alice.identity);
            assert_eq!(alice.identity.set_up().await.expect(&what), SetUp::Ready, "{what}");
            comes_back(&setup, &alice, 1231, &what).await;
        }
    });
}

/// The answer to the upload of a new identity is lost: the phone has the keys
/// and has not signed itself. It goes on with them, and makes no others.
#[test]
fn a_new_identity_that_the_server_has_is_not_made_again() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1235).await;
        let user = alice.user_id();
        setup.server.lose_next_identity_answer(&user).unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap_err().kind, ErrorKind::Network);
        let made = setup.server.shown_identity(&user).expect("the server has it");
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(setup.server.shown_identity(&user), Some(made));
        comes_back(&setup, &alice, 1236, "after the answer was lost").await;
    });
}

/// What the server lost of the backup is there again a day later at the
/// latest, as long as the phone still has it.
#[test]
fn what_the_server_lost_comes_back() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1240).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let forget = |secret: &str| setup.server.set_account_data(&user, secret, None).unwrap();
        let version = || setup.server.key_backup(&user, None).map(|backup| backup.version);
        for (seed, lost) in (1241..).zip([
            &[DEFAULT_KEY][..],
            &[MASTER_SECRET],
            &[BACKUP_SECRET],
            &[RECORD_KEY_SECRET],
            &[DEFAULT_KEY, MASTER_SECRET, BACKUP_SECRET, RECORD_KEY_SECRET],
            &["the key backup"],
            &["the key of a later one"],
        ]) {
            let what = format!("without {lost:?}");
            for lost in lost {
                match *lost {
                    "the key backup" => {
                        let version = version().expect("there is one");
                        setup.server.delete_key_backup(&user, &version).unwrap();
                    }
                    "the key of a later one" => drop(setup.server.add_key_backup(&user).unwrap()),
                    secret => forget(secret),
                }
            }
            harness.clock.advance(DAY);
            assert_eq!(alice.identity.set_up().await.expect(&what), SetUp::Ready, "{what}");
            comes_back(&setup, &alice, seed, &what).await;
        }
        for (seed, damaged) in (1247..).zip([MASTER_SECRET, BACKUP_SECRET, RECORD_KEY_SECRET]) {
            let what = format!("with a damaged {damaged}");
            damage(&setup, &user, damaged);
            harness.clock.advance(DAY);
            assert_eq!(alice.identity.set_up().await.expect(&what), SetUp::Ready, "{what}");
            comes_back(&setup, &alice, seed, &what).await;
        }
        // One that does not keep it either is an error, until it does.
        setup.server.lose_account_data_writes(&user, MASTER_SECRET, 1).unwrap();
        forget(MASTER_SECRET);
        harness.clock.advance(DAY);
        let error = alice.identity.set_up().await.unwrap_err();
        assert_eq!(error.code, matrix_codes::RECOVERY_INCOMPLETE);
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(alice.client.recovery_state().await.unwrap(), RecoveryState::Enabled);
    });
}

/// The present key backup may be one that nobody has the key of: a phone has
/// started it and stopped before it had put the key there. The words still
/// open the one before, so the next phone reads what is in there, and brings
/// it along to the one after that.
#[test]
fn a_key_backup_without_its_key_costs_no_message() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1252).await;
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let message = write_message(&alice).await;
        for seed in [1253, 1254] {
            setup.server.add_key_backup(&alice.user_id()).unwrap();
            let next = with_the_words_of(&setup, &alice, seed).await;
            next.client.sync_once(Duration::ZERO).await.unwrap();
            assert_eq!(next.identity.set_up().await.unwrap(), SetUp::Ready);
            assert!(reads_message(&next, &message).await, "{seed}");
            comes_back(&setup, &next, seed + 10, "from there").await;
        }
    });
}

/// The declaration goes out again when the profile does not have it, and
/// what a server does not keep does not hold up the rest.
#[test]
fn a_declaration_that_is_missing_is_published() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1250).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        harness.network.keep_declarations(&user, false);
        let error = alice.identity.set_up().await.unwrap_err();
        assert_eq!(
            code(error),
            (ErrorKind::Unavailable, codes::DECLARATION_NOT_KEPT.into())
        );
        // Everything else is there.
        harness.network.requests();
        alice.identity.set_up().await.unwrap_err();
        let asked = harness.network.requests();
        assert_eq!(asked[..3], LOOKS);
        assert_eq!(asked[3..], PUBLISHES);
        harness.network.keep_declarations(&user, true);
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let declared = harness.network.profile(&user);
        harness.network.set_declaration(&user, None);
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(harness.network.profile(&user), declared);
        comes_back(&setup, &alice, 1251, "after the declaration was gone").await;
    });
}

/// What fails does not hold up what comes after it, whichever it is: the
/// first phone publishes its declaration in the same call, and the next one
/// fetches the room keys.
#[test]
fn a_failure_does_not_hold_up_the_rest() {
    block_on(async {
        for (is_next, answered, breaks) in [
            (false, 7, "recover"),
            (false, 8, "enable_recovery"),
            (false, 10, "restore_room_keys_with"),
            (false, 11, "reset_key_backup"),
            (false, 13, "set_secret"),
            (false, 16, "set_recovery_note"),
            (true, 4, "profile_field"),
            (true, 5, "recovery_state"),
            (true, 6, "secret"),
        ] {
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let alice = registered(&setup, 1255).await;
            alice.client.sync_once(Duration::ZERO).await.unwrap();
            if !is_next {
                harness.network.break_after(answered, false);
                assert_eq!(alice.identity.set_up().await.unwrap_err().kind, ErrorKind::Network);
                assert_eq!(harness.network.requests()[answered], breaks);
                assert!(harness.network.profile(&alice.user_id()).is_some(), "without {breaks}");
                continue;
            }
            assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
            let message = write_message(&alice).await;
            let next = with_the_words_of(&setup, &alice, 1256).await;
            next.client.sync_once(Duration::ZERO).await.unwrap();
            harness.network.requests();
            harness.network.break_after(answered, false);
            assert_eq!(next.identity.set_up().await.unwrap_err().kind, ErrorKind::Network);
            assert_eq!(harness.network.requests()[answered], breaks);
            assert!(reads_message(&next, &message).await, "without {breaks}");
        }
    });
}

/// Only what the user has opens the secret storage of a regular account: a
/// new phone waits for it, and then fetches the room keys.
#[test]
fn a_regular_account_waits_for_the_user() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let client = setup.server.logged_in_client(&regular("alice")).await;
        let alice = setup.phone_of(client, 1260);
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        for asks in [
            &[
                "own_cross_signing",
                "recovery_state",
                "bootstrap_cross_signing",
                "own_cross_signing",
                "recovery_note",
                "restore_room_keys_from_backup",
            ][..],
            &["own_cross_signing"],
        ] {
            assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
            assert_eq!(harness.network.requests(), asks);
        }
        assert_eq!(harness.network.profile(&alice.user_id()), None);
        assert_eq!(alice.client.recovery_state().await.unwrap(), RecoveryState::Disabled);
        let password = passphrase("the recovery password of Alice");
        alice.client.enable_recovery(&password).await.unwrap();
        alice.client.reset_key_backup(&password).await.unwrap();
        let message = write_message(&alice).await;

        let next = setup.phone_of(setup.server.logged_in_client(&regular("alice")).await, 1261);
        next.client.sync_once(Duration::ZERO).await.unwrap();
        harness.network.requests();
        for _ in 0..2 {
            assert_eq!(next.identity.set_up().await.unwrap(), SetUp::NotHeld);
            assert_eq!(harness.network.requests(), ["own_cross_signing"]);
        }
        next.client.recover(&password).await.unwrap();
        assert!(!reads_message(&next, &message).await);
        assert_eq!(next.identity.set_up().await.unwrap(), SetUp::Ready);
        assert!(reads_message(&next, &message).await);

        // Without the key of the backup it asks again each time: the user may
        // have brought it by then.
        setup.server.add_key_backup(&alice.user_id()).unwrap();
        let third = setup.phone_of(setup.server.logged_in_client(&regular("alice")).await, 1262);
        third.client.sync_once(Duration::ZERO).await.unwrap();
        let mut keys = alice.client.export_private_keys().await.unwrap();
        keys.key_backup = None;
        third.client.import_private_keys(&keys).await.unwrap();
        harness.network.requests();
        for _ in 0..2 {
            assert_eq!(third.identity.set_up().await.unwrap(), SetUp::Ready);
            let asked = ["own_cross_signing", "recovery_note", "restore_room_keys_from_backup"];
            assert_eq!(harness.network.requests(), asked);
        }
    });
}

/// The room keys of a phone that has not synced yet are fetched later: it
/// knows no rooms so far.
#[test]
fn the_room_keys_need_a_sync() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1265).await;
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let message = write_message(&alice).await;
        let next = with_the_words_of(&setup, &alice, 1266).await;
        let error = next.identity.set_up().await.unwrap_err();
        assert_eq!(code(error), (ErrorKind::Conflict, matrix_codes::NOT_SYNCED.into()));
        next.client.sync_once(Duration::ZERO).await.unwrap();
        harness.network.requests();
        assert_eq!(next.identity.set_up().await.unwrap(), SetUp::Ready);
        // It has not come to its end with this identity so far.
        let asked = [
            &[LOOKS[0], "recovery_note", LOOKS[1], LOOKS[2]][..],
            &["restore_room_keys_from_backup"],
        ];
        assert_eq!(harness.network.requests(), asked.concat());
        assert!(reads_message(&next, &message).await);
    });
}

/// A login on the same phone after a logout is a new device: it has the
/// archive of the one before, and none of its room keys.
#[test]
fn a_new_login_on_the_same_phone_fetches_the_room_keys() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1267).await;
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let message = write_message(&alice).await;
        let new = with_the_words_of(&setup, &alice, 1268).await;
        new.client.sync_once(Duration::ZERO).await.unwrap();
        let (phone, device) = (&alice.identity, &new.identity);
        let again = DeviceIdentity::new(
            device.matrix.clone(),
            device.crypto.clone(),
            phone.secrets.clone(),
            phone.archive.clone(),
            phone.clock.clone(),
            phone.rng.clone(),
        );
        assert_eq!(again.set_up().await.unwrap(), SetUp::Ready);
        assert!(reads_message(&new, &message).await);
    });
}

/// The account data that the server shows for `user` from now on is what it
/// was when this was called.
fn rollback<'a>(setup: &'a Setup<'_, RealIdentityHarness>, user: &UserId) -> impl Fn() + use<'a> {
    let (server, user) = (&setup.server, user.clone());
    let identity = server.shown_identity(&user).expect("an identity");
    let names = [
        DEFAULT_KEY,
        MASTER_SECRET,
        "m.cross_signing.self_signing",
        "m.cross_signing.user_signing",
        BACKUP_SECRET,
        RECORD_KEY_SECRET,
    ];
    let names = names.into_iter().map(str::to_owned).chain([default_key(setup, &user)]);
    let data: Vec<_> = names.map(|name| (server.account_data(&user, &name), name)).collect();
    move || {
        server.show_identity(&user, &identity).unwrap();
        for (content, name) in &data {
            server.set_account_data(&user, name, content.clone()).unwrap();
        }
    }
}

/// A server brings back the identity from before a reset together with its
/// secret storage, which the same seed opens. A phone that held the later
/// one leaves that to the user: whoever the reset was against may have the
/// earlier keys.
#[test]
fn an_identity_from_before_a_reset_is_not_taken() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let old = registered(&setup, 1270).await;
        old.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(old.identity.set_up().await.unwrap(), SetUp::Ready);
        let roll_back = rollback(&setup, &old.user_id());
        setup.reset_cross_signing(&old).await;
        assert_eq!(old.identity.set_up().await.unwrap(), SetUp::Ready);
        let made = old.master_key().await;

        let new = with_the_words_of(&setup, &old, 1271).await;
        new.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(new.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(new.master_key().await, made);
        roll_back();
        for phone in [&old, &new] {
            harness.network.requests();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::NotHeld);
            assert_eq!(harness.network.requests(), [&LOOKS[..1], &PUBLISHES[..2]].concat());
            let own = phone.client.own_cross_signing().await.unwrap();
            assert!(!own.has_private_keys, "{own:?}");
            // Nor when the user asks for it.
            let error = phone.identity.restore_keys(None).await.unwrap_err();
            assert_eq!(error.code, matrix_codes::CROSS_SIGNING_MISMATCH);
        }
    });
}

/// While a server shows another identity the phone has no private keys. It
/// takes them back once the account's own is there again.
#[test]
fn the_keys_come_back_with_the_own_identity() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1275).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let own = setup.server.shown_identity(&user).expect("an identity");
        for (shown, set_up) in [(MasterKey::new("another"), SetUp::NotHeld), (own, SetUp::Ready)] {
            setup.server.show_identity(&user, &shown).unwrap();
            assert_eq!(alice.identity.set_up().await.unwrap(), set_up);
            let holds = alice.client.own_cross_signing().await.unwrap().has_private_keys;
            assert_eq!(holds, set_up == SetUp::Ready);
        }
        comes_back(&setup, &alice, 1276, "after another identity").await;
    });
}

/// The identity is reset on another phone just while this one looks at its
/// declaration. What that found no longer counts, and this is not a failure.
#[test]
fn a_reset_that_comes_in_between_ends_it() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1277).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        harness.network.set_declaration(&user, None);
        harness.network.slow_down("profile_field");
        let (set_up, theirs) = futures::join!(alice.identity.set_up(), async {
            harness.network.slow_request().await;
            setup.reset_on_new_device(&alice, 1278).await;
            harness.network.declaration(&user)
        });
        assert_eq!(set_up.unwrap(), SetUp::NotHeld);
        assert!(theirs.is_some());
        assert_eq!(harness.network.declaration(&user), theirs);
    });
}

/// Secret storage is filled only by a device that holds an identity. A server
/// that shows it, but no identity, does not get a new one.
#[test]
fn a_hidden_identity_is_not_replaced() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let full = setup.regular_account("full", 1280).await;
        let password = passphrase("the recovery password of Alice");
        full.client.enable_recovery(&password).await.unwrap();
        let default = setup.server.account_data(&full.user_id(), DEFAULT_KEY);
        let name = default_key(&setup, &full.user_id());
        let key = setup.server.account_data(&full.user_id(), &name);

        let key_identity = registered(&setup, 1281).await;
        let alice = setup.phone_of(setup.server.logged_in_client(&regular("alice")).await, 1282);
        for phone in [key_identity, alice] {
            let user = phone.user_id();
            setup
                .server
                .set_account_data(&user, DEFAULT_KEY, default.clone())
                .unwrap();
            setup.server.set_account_data(&user, &name, key.clone()).unwrap();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::NotHeld);
            assert_eq!(setup.server.shown_identity(&user), None);
        }
    });
}

/// When the server does not give back what the words open, nothing is made
/// in its place: the user decides whether to start over.
#[test]
fn a_backup_that_does_not_open_is_left_to_the_user() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1290).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let made = alice.master_key().await;
        let next = with_the_words_of(&setup, &alice, 1291).await;
        next.client.sync_once(Duration::ZERO).await.unwrap();
        let key = default_key(&setup, &user);
        for (secret, code) in [
            (key.as_str(), matrix_codes::RECOVERY_DISABLED),
            (MASTER_SECRET, matrix_codes::RECOVERY_INCOMPLETE),
        ] {
            let shown = setup.server.account_data(&user, secret);
            setup.server.set_account_data(&user, secret, None).unwrap();
            let recovery = next.identity.recovery_secret().await.unwrap();
            assert_eq!(next.client.recover(&recovery).await.unwrap_err().code, code);
            harness.network.requests();
            assert_eq!(next.identity.set_up().await.unwrap(), SetUp::NotHeld);
            // Read twice, and nothing written.
            let asked = [&[LOOKS[0], "recover", "recover"], &PUBLISHES[..2]].concat();
            assert_eq!(harness.network.requests(), asked);
            setup.server.set_account_data(&user, secret, shown).unwrap();
        }
        assert_eq!(next.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(next.master_key().await, made);
    });
}

/// After a rotation what the new seed opens is filled anew, also on another
/// phone. Halfway through one nothing is written, and it goes on from there.
#[test]
fn a_rotated_key_gets_a_backup_of_its_own() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1300).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let before = sealed_with(&alice.identity).await;
        let version = || setup.server.key_backup(&user, None).expect("a key backup").version;
        let first = version();

        harness.rotate_key(&setup.server, &alice.identity).await;
        let halfway = setup.on_a_new_phone(&alice, 1301).await;
        halfway.client.sync_once(Duration::ZERO).await.unwrap();
        for phone in [&alice, &halfway] {
            harness.network.requests();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::NotReset);
            let asked = harness.network.requests();
            let writes = ["set_secret", "enable_recovery", "reset_key_backup", "set_profile_field"];
            assert!(!asked.iter().any(|asked| writes.contains(asked)), "{asked:?}");
        }

        setup.go_on_with_rotation(&alice).await;
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_ne!(version(), first);
        assert_ne!(sealed_with(&alice.identity).await, before);
        let message = write_message(&alice).await;
        let next = setup.on_a_new_phone(&alice, 1302).await;
        next.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(next.identity.set_up().await.unwrap(), SetUp::Ready);
        assert!(reads_message(&next, &message).await);
        assert_eq!(sealed_with(&next.identity).await, sealed_with(&alice.identity).await);

        // What the server hides now is not written again: this device cannot
        // tell that all it holds was made after the rotation.
        setup
            .server
            .set_account_data(&user, &default_key(&setup, &user), None)
            .unwrap();
        harness.clock.advance(DAY);
        harness.network.requests();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(harness.network.requests(), [&LOOKS[..], &["recover"]].concat());

        // An account that never had an identity gets it with the rotation,
        // whether or not the server shows that secret storage has one.
        let carol = registered(&setup, 1303).await;
        harness.rotate_key(&setup.server, &carol.identity).await;
        for _ in 0..2 {
            assert_eq!(carol.identity.set_up().await.unwrap(), SetUp::NotReset);
            assert_eq!(setup.server.shown_identity(&carol.user_id()), None);
            setup
                .server
                .set_account_data(&carol.user_id(), DEFAULT_KEY, None)
                .unwrap();
        }
    });
}

/// A declaration that somebody else signed with this key identity's own key,
/// or with one it replaced, is noted, and then this phone publishes its own
/// again. Whoever holds the present key gets nothing new where it leads. What
/// is there is fetched.
#[test]
fn someone_elses_declaration_is_noted_and_covered_up() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1310).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let message = write_message(&alice).await;
        let next = with_the_words_of(&setup, &alice, 1311).await;
        next.client.sync_once(Duration::ZERO).await.unwrap();
        let signed = FakeDeclaration::Signed {
            user_id: user.clone(),
            chain: vec![alice.chain().await[0].clone(), setup.stranger_key(1312).await],
            master_key: alice.master_key().await,
            master_signed: true,
            ts: START,
        };
        let is_published =
            async |phone: &Real<'_>| phone.identity.check_own_declaration().await.unwrap() == OwnDeclaration::Published;
        let takes = [
            &[LOOKS[0], "recover", "recovery_note", LOOKS[1], LOOKS[2]],
            &PUBLISHES[..2],
            // It has not signed one before.
            &["cross_signing_master_secret", "profile_field"],
            &PUBLISHES[2..],
            &["restore_room_keys_from_backup"],
        ]
        .concat();
        for (phone, asks) in [(&alice, [&LOOKS[..], &PUBLISHES].concat()), (&next, takes)] {
            harness.network.set_declaration(&user, Some(signed.clone()));
            harness.clock.advance(DAY);
            harness.network.requests();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
            assert_eq!(harness.network.requests(), asks);
            assert!(is_published(phone).await);
            // The key is still somebody else's as well.
            harness.clock.advance(DAY);
            harness.network.requests();
            assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
            assert_eq!(harness.network.requests(), LOOKS);
            assert_eq!(phone.identity.standing().await.unwrap().concerns, [Concern::KeyLeaked]);
        }
        assert!(reads_message(&next, &message).await);

        // With the key replaced it is one that only an old key signed.
        setup.rotate(&alice).await;
        harness.network.set_declaration(&user, Some(signed));
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert!(is_published(&alice).await);
        assert_eq!(alice.identity.standing().await.unwrap().concerns, [Concern::OldKeyUsed]);
        let message = write_message(&alice).await;
        let last = setup.on_a_new_phone(&alice, 1313).await;
        last.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(last.identity.set_up().await.unwrap(), SetUp::Ready);
        assert!(reads_message(&last, &message).await);
    });
}

/// Somebody used a replaced key while the replacement had stopped halfway:
/// this phone cannot cover that up before the replacement goes on.
#[test]
fn a_replacement_that_stopped_goes_on_before_anything_is_covered_up() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1314).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let chain = vec![alice.chain().await[0].clone(), setup.stranger_key(1315).await];
        harness.rotate_key(&setup.server, &alice.identity).await;
        let signed = FakeDeclaration::Signed {
            user_id: user.clone(),
            chain,
            master_key: setup.master_key("other"),
            master_signed: true,
            ts: START,
        };
        harness.network.set_declaration(&user, Some(signed));
        let theirs = harness.network.profile(&user);
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::NotReset);
        assert_eq!(harness.network.profile(&user), theirs);
        let expected = Standing {
            concerns: vec![Concern::OldKeyUsed],
            shows_qr_code: false,
        };
        assert_eq!(alice.identity.standing().await.unwrap(), expected);

        setup.go_on_with_rotation(&alice).await;
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        assert_ne!(harness.network.profile(&user), theirs);
    });
}

/// Whoever got hold of the seed gave the account another identity too, so
/// that this phone does not hold it any more. It says both.
#[test]
fn a_phone_that_lost_the_identity_says_that_the_key_leaked() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = registered(&setup, 1316).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);
        let chain = vec![alice.chain().await[0].clone(), setup.stranger_key(1317).await];
        let signed = FakeDeclaration::Signed {
            user_id: user.clone(),
            chain,
            master_key: setup.server_master_key(&user).await,
            master_signed: true,
            ts: START,
        };
        harness.network.set_declaration(&user, Some(signed));
        let theirs = harness.network.profile(&user);
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::NotHeld);
        assert_eq!(harness.network.profile(&user), theirs);
        let expected = Standing {
            concerns: vec![Concern::KeyLeaked, Concern::IdentityReplaced],
            shows_qr_code: false,
        };
        assert_eq!(alice.identity.standing().await.unwrap(), expected);
    });
}

/// While the phone is locked nobody can read the seed, which opens secret
/// storage and signs: that waits, and so does a new identity, which has to get
/// there. Nothing else does. The error says that it is worth trying again.
#[test]
fn a_locked_phone_leaves_only_what_needs_the_seed() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let locked = async |phone: &DeviceIdentity| {
            harness.network.requests();
            let error = phone.set_up().await.unwrap_err();
            assert!(error.is_retryable(), "{error:?}");
            assert_eq!(error.code, store_codes::LOCKED);
            harness.network.requests()
        };
        // Right after the registration.
        let alice = registered(&setup, 1330).await;
        let user = alice.user_id();
        alice.client.sync_once(Duration::ZERO).await.unwrap();
        harness.set_phone_locked(&alice.identity, true);
        locked(&alice.identity).await;
        assert_eq!(setup.server.shown_identity(&user), None);
        harness.set_phone_locked(&alice.identity, false);
        assert_eq!(alice.identity.set_up().await.unwrap(), SetUp::Ready);

        // Once a day, on a phone that was started by a push. It publishes the
        // declaration that it signed before.
        let declared = harness.network.profile(&user);
        harness.network.set_declaration(&user, None);
        harness.clock.advance(DAY);
        harness.set_phone_locked(&alice.identity, true);
        let phone = restarted(&alice.identity);
        let asked = locked(&phone).await;
        assert_eq!(asked[..3], LOOKS);
        assert_eq!(asked[3..], PUBLISHES);
        assert_eq!(harness.network.profile(&user), declared);
        assert_eq!(locked(&phone).await, LOOKS);
        harness.set_phone_locked(&phone, false);
        harness.network.requests();
        assert_eq!(phone.set_up().await.unwrap(), SetUp::Ready);
        assert_eq!(harness.network.requests(), DAILY_LOOKS);

        // The next phone gets the messages.
        let message = write_message(&alice).await;
        let next = with_the_words_of(&setup, &alice, 1331).await;
        next.client.sync_once(Duration::ZERO).await.unwrap();
        harness.set_phone_locked(&next.identity, true);
        locked(&next.identity).await;
        assert!(!reads_message(&next, &message).await);
        harness.set_phone_locked(&next.identity, false);
        assert_eq!(next.identity.set_up().await.unwrap(), SetUp::Ready);
        assert!(reads_message(&next, &message).await);
        comes_back(&setup, &alice, 1332, "after a time while it was locked").await;
    });
}

/// Without a key that it can use the phone of a key identity makes nothing:
/// it could not be brought back. And a key rotation under way makes all of it
/// itself.
#[test]
fn without_a_usable_key_nothing_is_made() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let another = registered(&setup, 1320).await;
        let nothing = async |phone: &Real<'_>, expected: &str| {
            harness.network.requests();
            assert_eq!(phone.identity.set_up().await.unwrap_err().code, expected);
            assert_eq!(harness.network.requests(), [""; 0], "{expected}");
            assert_eq!(setup.server.shown_identity(&phone.user_id()), None, "{expected}");
        };
        let without = setup.phone(1321);
        assert_eq!(
            without.identity.set_up().await.unwrap_err().code,
            client_codes::NO_SESSION
        );
        without.log_in(&setup.server, &another.user_id()).await;
        nothing(&without, codes::NO_KEY_IDENTITY).await;
        let other = setup.phone(1322);
        let made = other.identity.create_key_identity(SERVER, MnemonicLanguage::English);
        made.await.unwrap();
        other.log_in(&setup.server, &another.user_id()).await;
        nothing(&other, codes::OTHER_ACCOUNT).await;
        for (seed, newer, expected) in [
            (1323, false, codes::KEY_IDENTITY_UNREADABLE),
            (1324, true, codes::KEY_IDENTITY_NEWER),
        ] {
            let phone = registered(&setup, seed).await;
            harness.make_key_identity_unreadable(&phone.identity, newer).await;
            nothing(&phone, expected).await;
        }
        // Only the seed is lost, so whose phone it is is known.
        let phone = registered(&setup, 1326).await;
        harness.lose_seed(&phone.identity);
        let error = phone.identity.set_up().await.unwrap_err();
        assert_eq!(error.code, codes::KEY_IDENTITY_UNREADABLE);
        assert_eq!(setup.server.shown_identity(&phone.user_id()), None);

        let rotating = registered(&setup, 1325).await;
        rotating.client.pause_for_key_rotation().await.unwrap();
        nothing(&rotating, matrix_codes::KEY_ROTATION_UNDER_WAY).await;
        rotating.client.resume_after_key_rotation().await.unwrap();
        assert_eq!(
            rotating.identity.set_up().await.unwrap_err().code,
            matrix_codes::NOT_SYNCED
        );
        assert_ne!(setup.server.shown_identity(&rotating.user_id()), None);
    });
}
