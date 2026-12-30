// SPDX-License-Identifier: AGPL-3.0-only

//! The recovery key and the password of a regular account
//! ([`DeviceIdentity::set_recovery`]): whether the one that the user set last
//! brings everything back, and it alone, wherever setting it was interrupted;
//! what a phone remembers of it; and the account's own link.

use futures::{FutureExt, poll};
use usir_types::EventId;
use usir_types::crypto::{RECOVERY_NOTE_EVENT_TYPE, RecoveryOutcome};

use super::setting_up::{DAY, DEFAULT_KEY, MASTER_SECRET, reads_message, registered, write_message};
use super::storage_keys::used;
use super::*;
use crate::backup::codes::PASSWORD_WEAK;
use crate::links::Link;

pub(super) type Real<'a> = Phone<'a, RealIdentityHarness>;
pub(super) type Message = (RoomId, EventId);

/// A password as one keyboard types it, and as the phone reads it.
pub(super) const TYPED: &str = " Ｒecovery password of Alice ";
pub(super) const PASSWORD: &str = "Recovery password of Alice";
pub(super) const OTHER_PASSWORD: &str = "another password of Alice";

/// The phone of a new regular account, which has set up what it can.
pub(super) async fn alices_phone<'a>(setup: &Setup<'a, RealIdentityHarness>, seed: u64) -> Real<'a> {
    let client = setup.server.logged_in_client(&regular("alice")).await;
    let phone = setup.phone_of(client, seed);
    phone.client.sync_once(Duration::ZERO).await.unwrap();
    assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
    phone
}

/// Another phone of the account of `phone`, which has nothing but the login.
pub(super) async fn new_phone<'a>(setup: &Setup<'a, RealIdentityHarness>, phone: &Real<'_>, seed: u64) -> Real<'a> {
    let user = phone.user_id();
    let client = setup.server.logged_in_client(user.localpart().unwrap()).await;
    let new = setup.phone_of(client, seed);
    new.client.sync_once(Duration::ZERO).await.unwrap();
    assert_eq!(new.identity.set_up().await.unwrap(), SetUp::NotHeld);
    new
}

/// What the user types on a new phone.
pub(super) fn typed(text: &str, phone: &Real<'_>) -> RecoverySecret {
    match phone.client.read_recovery_key(text).unwrap() {
        Some(key) => RecoverySecret::Key(key),
        None => passphrase(text),
    }
}

/// `secret` brings back on a new phone all that `phone` has: the keys of the
/// account ([`brings_back_the_keys`]), and what the user must not take again
/// after a reset.
pub(super) async fn brings_back(
    setup: &Setup<'_, RealIdentityHarness>,
    phone: &Real<'_>,
    secret: &str,
    earlier: &[&Message],
    what: &str,
) {
    let new = brings_back_the_keys(setup, phone, secret, earlier, what).await;
    assert_eq!(used(&new.identity).await, used(&phone.identity).await, "{what}");
}

/// `secret` brings back on a new phone, which this gives, the identity that
/// contacts of `phone` know, the records of chats, a message that it writes
/// now, and `earlier` ones.
pub(super) async fn brings_back_the_keys<'a>(
    setup: &Setup<'a, RealIdentityHarness>,
    phone: &Real<'_>,
    secret: &str,
    earlier: &[&Message],
    what: &str,
) -> Real<'a> {
    let (room, record) = dm();
    let sealed = phone.identity.seal(CTX, &room, &record).await.expect(what);
    let message = write_message(phone).await;

    let new = new_phone(setup, phone, 1999).await;
    let restored = new.identity.restore_keys(Some(secret)).await.expect(what);
    assert_eq!(restored, RecoveryOutcome::Complete, "{what}");
    let room_keys = new.identity.restore_room_keys().await.expect(what);
    assert!(room_keys > Some(earlier.len() as u64), "{what}: {room_keys:?}");
    assert_eq!(new.master_key().await, phone.master_key().await, "{what}");
    let opened = new.identity.unseal(CTX, &room, &sealed).await.unwrap();
    assert_eq!(opened, Unsealed::Record(record), "{what}");
    for message in [&[&message], earlier].concat() {
        assert!(reads_message(&new, message).await, "{what}");
    }
    assert_eq!(new.identity.set_up().await.expect(what), SetUp::Ready, "{what}");
    new
}

/// `secret` opens nothing of the account of `phone`.
pub(super) async fn opens_nothing(phone: &Real<'_>, secret: &str, what: &str) {
    let secret = typed(secret, phone);
    let wrong = matrix_codes::RECOVERY_SECRET_WRONG;
    assert_eq!(
        phone.client.recover(&secret).await.expect_err(what).code,
        wrong,
        "{what}"
    );
    for name in [RECORD_KEY_SECRET, "org.usir.anything"] {
        let read = phone.client.secret(&secret, name).await;
        assert_eq!(read.expect_err(what).code, wrong, "{what}: {name}");
    }
}

pub(super) async fn known(phone: &Real<'_>) -> Option<KnownRecovery> {
    phone.identity.known_recovery().await.unwrap()
}

pub(super) fn has(has: Recovery) -> Option<KnownRecovery> {
    let remind_from = None;
    Some(KnownRecovery { has, remind_from })
}

/// Whichever the user sets, a key or a password however it is typed, brings
/// everything back, and the one before opens nothing any more. The messages
/// from before are still there: replacing it does not start a new key backup.
#[test]
fn what_was_set_last_brings_everything_back() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1400).await;
        let earliest = write_message(&alice).await;
        let key = alice.client.generate_recovery_key().unwrap().expose().to_owned();
        let compact = key.replace(' ', "");
        let version = || {
            setup
                .server
                .key_backup(&alice.user_id(), None)
                .map(|backup| backup.version)
        };
        assert_eq!(version(), None);

        let mut before: Option<&str> = None;
        let mut first_version = None;
        for (set, typed_later, is) in [
            (key.as_str(), compact.as_str(), Recovery::Key),
            (TYPED, PASSWORD, Recovery::Password),
            (OTHER_PASSWORD, OTHER_PASSWORD, Recovery::Password),
            (compact.as_str(), key.as_str(), Recovery::Key),
            // The same once more.
            (key.as_str(), compact.as_str(), Recovery::Key),
        ] {
            alice.identity.set_recovery(set).await.expect(set);
            assert_eq!(known(&alice).await, has(is), "{set}");
            assert!(version().is_some(), "{set}");
            assert_eq!(version(), *first_version.get_or_insert_with(version), "{set}");
            brings_back(&setup, &alice, typed_later, &[&earliest], set).await;
            if let Some(before) = before.filter(|before| before.replace(' ', "") != typed_later.replace(' ', "")) {
                opens_nothing(&alice, before, set).await;
            }
            before = Some(typed_later);
        }
    });
}

/// Making a key from a password is slow by design, and the user waits for
/// it: it happens once to look whether the password opens an identity from
/// before a reset, where there is one, and once for a new password. It is not
/// tried on the earlier ones of this identity.
#[test]
fn a_password_is_seldom_made_into_a_key() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1405).await;
        // The first starts the key backup too. The last is there already.
        for (password, times) in [(OTHER_PASSWORD, 1), (PASSWORD, 2), (PASSWORD, 1)] {
            let before = setup.server.derivations();
            alice.identity.set_recovery(password).await.unwrap();
            assert_eq!(setup.server.derivations() - before, times);
        }
        brings_back(&setup, &alice, PASSWORD, &[], "with the key").await;
    });
}

/// A connection that breaks at any request, whether or not the server still
/// heard of it, leaves the user with something that brings everything back:
/// once it is set, again with the same or with another one.
#[test]
fn it_can_be_set_again_wherever_the_connection_broke() {
    block_on(async {
        for (is_replaced, same_again, heard) in [false, true].into_iter().flat_map(|first| {
            [(false, false), (false, true), (true, false), (true, true)].map(|(again, heard)| (first, again, heard))
        }) {
            for answered in 0.. {
                let what = format!("replaced: {is_replaced}, same: {same_again}, {answered} answered, heard: {heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let mut alice = alices_phone(&setup, 1410).await;
                if is_replaced {
                    alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
                }
                let message = write_message(&alice).await;
                harness.network.requests();
                harness.network.break_after(answered, heard);
                let set = alice.identity.set_recovery(PASSWORD).await;
                if harness.network.is_whole() {
                    set.unwrap();
                    assert!(answered >= 5, "{what}");
                    break;
                }
                match set {
                    // Other phones find the record key by themselves.
                    Ok(()) => assert_eq!(harness.network.requests()[answered], "devices", "{what}"),
                    Err(error) => assert!(error.is_retryable(), "{what}: {error:?}"),
                }
                if answered % 2 == 0 {
                    alice.identity = restarted(&alice.identity);
                }
                let key = alice.client.generate_recovery_key().unwrap().expose().to_owned();
                let last = if same_again { PASSWORD } else { &key };
                alice.identity.set_recovery(last).await.expect(&what);
                brings_back(&setup, &alice, last, &[&message], &what).await;
                if !same_again {
                    opens_nothing(&alice, PASSWORD, &what).await;
                }
                if is_replaced {
                    opens_nothing(&alice, OTHER_PASSWORD, &what).await;
                }
            }
        }
    });
}

/// The same when the app is closed at any moment.
#[test]
fn it_can_be_set_again_wherever_the_app_was_closed() {
    block_on(async {
        for turns in 1.. {
            let what = format!("closed after {turns} turns");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let mut alice = alices_phone(&setup, 1420).await;
            alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
            let message = write_message(&alice).await;
            let is_done = {
                let mut set = Box::pin(alice.identity.set_recovery(PASSWORD));
                let mut is_done = false;
                for _ in 0..turns {
                    is_done = poll!(&mut set).is_ready();
                }
                is_done
            };
            if is_done {
                assert!(turns > 10, "{what}");
                break;
            }
            alice.identity = restarted(&alice.identity);
            alice.identity.set_recovery(PASSWORD).await.expect(&what);
            brings_back(&setup, &alice, PASSWORD, &[&message], &what).await;
            opens_nothing(&alice, OTHER_PASSWORD, &what).await;
        }
    });
}

/// The phone says that something brings the account back only when it does:
/// what was set by half counts as missing, wherever it broke off, and also
/// after the next start.
#[test]
fn what_is_only_half_set_counts_as_missing() {
    block_on(async {
        let mut missing = 0;
        for (is_replaced, heard) in [(false, false), (false, true), (true, false), (true, true)] {
            for answered in 0.. {
                let what = format!("replaced: {is_replaced}, {answered} answered, heard: {heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let mut alice = alices_phone(&setup, 1415).await;
                if is_replaced {
                    alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
                }
                let message = write_message(&alice).await;
                harness.network.break_after(answered, heard);
                let mut is_set = alice.identity.set_recovery(PASSWORD).await.is_ok();
                if harness.network.is_whole() {
                    break;
                }
                // Also when it breaks off once more.
                for _ in 0..answered % 3 {
                    harness.network.break_after(answered, heard);
                    is_set |= alice.identity.set_recovery(PASSWORD).await.is_ok();
                    alice.identity = restarted(&alice.identity);
                }
                harness.network.break_after(usize::MAX, false);
                alice.identity.look_at_recovery().await.expect(&what);
                if known(&alice).await.expect(&what).has == Recovery::Missing {
                    missing += 1;
                    continue;
                }
                // This phone alone remembers one that it could not set.
                let works = if is_set { PASSWORD } else { OTHER_PASSWORD };
                brings_back_the_keys(&setup, &alice, works, &[&message], &what).await;
            }
        }
        assert!(missing > 10, "{missing}");
        for turns in 1.. {
            let what = format!("closed after {turns} turns");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            let mut alice = alices_phone(&setup, 1416).await;
            alice.identity.set_recovery(OTHER_PASSWORD).await.unwrap();
            let message = write_message(&alice).await;
            let is_done = {
                let mut set = Box::pin(alice.identity.set_recovery(PASSWORD));
                (0..turns).any(|_| set.as_mut().now_or_never().is_some())
            };
            alice.identity = restarted(&alice.identity);
            alice.identity.look_at_recovery().await.expect(&what);
            if known(&alice).await.expect(&what).has != Recovery::Missing {
                let works = if is_done { PASSWORD } else { OTHER_PASSWORD };
                brings_back_the_keys(&setup, &alice, works, &[&message], &what).await;
            }
            if is_done {
                break;
            }
        }
    });
}

/// Two at a time are one after the other, and the last one counts.
#[test]
fn two_at_a_time_do_not_mix() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1430).await;
        let message = write_message(&alice).await;
        let both = join(
            alice.identity.set_recovery(OTHER_PASSWORD),
            alice.identity.set_recovery(PASSWORD),
        );
        let (one, other) = both.await;
        one.and(other).unwrap();
        brings_back(&setup, &alice, PASSWORD, &[&message], "the last").await;
        opens_nothing(&alice, OTHER_PASSWORD, "the first").await;
    });
}

/// What will not do is refused before anything is asked or changed.
#[test]
fn what_will_not_do_changes_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1440).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let new = new_phone(&setup, &alice, 1441).await;
        let key_identity = registered(&setup, 1442).await;
        let nobody = setup.phone(1443);
        let conflict = |code: &str| (ErrorKind::Conflict, code.to_owned());
        let weak = || (ErrorKind::InvalidInput, PASSWORD_WEAK.to_owned());
        harness.network.requests();
        for (phone, secret, refused) in [
            (&alice, "", weak()),
            (&alice, "eleven char", weak()),
            (&alice, "  eleven char  ", weak()),
            (&alice, "123456789012345", weak()),
            (&alice, "abababababababab", weak()),
            (&new, OTHER_PASSWORD, conflict(codes::CROSS_SIGNING_NOT_HELD)),
            (
                &key_identity,
                OTHER_PASSWORD,
                (ErrorKind::Unsupported, client_codes::UNSUPPORTED.to_owned()),
            ),
            (
                &nobody,
                OTHER_PASSWORD,
                (ErrorKind::Unauthorized, client_codes::NO_SESSION.to_owned()),
            ),
        ] {
            let error = phone.identity.set_recovery(secret).await.expect_err(secret);
            assert_eq!(code(error), refused, "{secret:?}");
            assert_eq!(harness.network.requests(), [""; 0], "{secret:?}");
        }
        assert_eq!(known(&alice).await, has(Recovery::Password));
        brings_back(&setup, &alice, PASSWORD, &[], "the one that did").await;
    });
}

/// Once the server shows another identity this phone cannot set anything: it
/// has not the keys that belong to it. It may hear of that only here.
#[test]
fn it_takes_the_identity_that_the_account_has() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1450).await;
        let keys = harness.keys(&alice.identity);
        let not_held = || (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.to_owned());
        for heard in [
            matrix_codes::CROSS_SIGNING_KEYS_MISSING,
            matrix_codes::CROSS_SIGNING_MISMATCH,
        ] {
            harness.network.slow_down("set_secret");
            let hears = async {
                harness.network.slow_request().await;
                keys.fail(Some(heard));
            };
            let (set, ()) = join(alice.identity.set_recovery(PASSWORD), hears).await;
            assert_eq!(code(set.unwrap_err()), not_held(), "{heard}");
            keys.fail(None);
        }
        assert_eq!(known(&alice).await, None);
        assert!(alice.identity.own_link().await.unwrap().is_some());

        let another = MasterKey::new("another");
        setup.server.show_identity(&alice.user_id(), &another).unwrap();
        harness.network.requests();
        let error = alice.identity.set_recovery(PASSWORD).await.unwrap_err();
        assert_eq!(code(error), not_held());
        assert_eq!(harness.network.requests(), [""; 0]);
        assert_eq!(alice.identity.own_link().await.unwrap(), None);
    });
}

/// A record key that a newer version of the app has put there stays: setting
/// the same key or password again does not touch it.
#[test]
fn a_newer_record_key_stays() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1460).await;
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let newer = || SecretBytes::new(br#"{"v":2}"#.to_vec());
        let secret = typed(PASSWORD, &alice);
        alice
            .client
            .set_secret(&secret, RECORD_KEY_SECRET, &newer())
            .await
            .unwrap();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let new = new_phone(&setup, &alice, 1461).await;
        let restored = new.identity.restore_keys(Some(PASSWORD)).await.unwrap();
        assert_eq!(restored, RecoveryOutcome::Complete);
        let there = alice.client.secret(&secret, RECORD_KEY_SECRET).await.unwrap();
        assert_eq!(there.unwrap().expose(), newer().expose());
    });
}

/// What the phone knows: nothing until it has asked, then what the server
/// said last, also after a restart. An error changes none of it, and another
/// login on the same phone asks again.
#[test]
fn it_remembers_what_the_server_said() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let mut alice = alices_phone(&setup, 1470).await;
        assert_eq!(known(&alice).await, None);
        let looks = async |phone: &Real<'_>, asks: &[&str]| {
            harness.network.requests();
            phone.identity.look_at_recovery().await.unwrap();
            assert_eq!(harness.network.requests(), asks);
        };
        looks(&alice, &["recovery_state"]).await;
        let missing = known(&alice).await.unwrap();
        assert_eq!(missing.has, Recovery::Missing);

        // Set on this phone, then found by the other one.
        let key = alice.client.generate_recovery_key().unwrap();
        let new = new_phone(&setup, &alice, 1471).await;
        for (secret, is) in [(PASSWORD, Recovery::Password), (key.expose(), Recovery::Key)] {
            alice.identity.set_recovery(secret).await.unwrap();
            assert_eq!(known(&alice).await, has(is));
            let asks = [
                "recovery_state",
                "recovery_note",
                "default_recovery_key_id",
                "own_cross_signing",
                "default_recovery_key",
            ];
            looks(&new, &asks).await;
            assert_eq!(known(&new).await, has(is));
        }

        for answered in 0..2 {
            harness.network.break_after(answered, true);
            let error = alice.identity.look_at_recovery().await.unwrap_err();
            assert_eq!(error.kind, ErrorKind::Network);
            assert!(!harness.network.is_whole());
            alice.identity = restarted(&alice.identity);
            assert_eq!(known(&alice).await, has(Recovery::Key), "{answered}");
        }

        // It does not bring everything back any more.
        let user = alice.user_id();
        setup.server.set_account_data(&user, MASTER_SECRET, None).unwrap();
        looks(&alice, &["recovery_state", "default_recovery_key"]).await;
        assert_eq!(known(&alice).await.unwrap().has, Recovery::Missing);

        let (phone, device) = (&alice.identity, &new.identity);
        let again = DeviceIdentity::new(
            device.matrix.clone(),
            device.crypto.clone(),
            phone.secrets.clone(),
            phone.archive.clone(),
            phone.clock.clone(),
            phone.rng.clone(),
        );
        assert_eq!(again.known_recovery().await.unwrap(), None);

        // The words or the key file of a key identity do that.
        let key_identity = registered(&setup, 1472).await;
        looks(&key_identity, &[]).await;
        assert_eq!(known(&key_identity).await, None);
    });
}

/// What this app would never have noted there is no note, whatever it says:
/// the user is asked for what they set, and no phone goes on with a reset that
/// nobody has begun.
#[test]
fn what_names_no_identity_counts_as_no_note() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = alices_phone(&setup, 1476).await;
        let user = alice.user_id();
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        let message = write_message(&alice).await;
        let note = setup.server.account_data(&user, RECOVERY_NOTE_EVENT_TYPE).unwrap();
        let is_there = || setup.server.key_backup(&user, None).unwrap().version;
        let version = is_there();
        let key = alice.master_key().await;
        for (seed, name) in (1477..).zip(["", "another", &key.as_str()[1..], user.as_str()]) {
            let mut made_up = note.clone();
            made_up["master_key"] = json!(name);
            let made_up = Some(made_up);
            setup
                .server
                .set_account_data(&user, RECOVERY_NOTE_EVENT_TYPE, made_up)
                .unwrap();
            let new = new_phone(&setup, &alice, seed).await;
            new.identity.look_at_recovery().await.unwrap();
            assert_eq!(known(&new).await, has(Recovery::Password), "{name}");
            let keys = alice.client.export_private_keys().await.unwrap();
            new.client.import_private_keys(&keys).await.unwrap();
            assert_eq!(new.identity.set_up().await.unwrap(), SetUp::Ready, "{name}");
            assert_eq!(is_there(), version, "{name}");
            // Typing it there puts a note in its place.
            brings_back(&setup, &alice, PASSWORD, &[&message], name).await;
        }
    });
}

/// The user is reminded three days after this phone first held the account's
/// identity while nothing brought it back, and 30 days after they put it off.
#[test]
fn it_reminds_after_three_days_and_when_put_off_after_thirty() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let clock = &harness.clock;
        let from = |days: u32| Some(Timestamp::from_millis(START).saturating_add(DAY * days));
        let alice = alices_phone(&setup, 1480).await;
        let look = async |phone: &Real<'_>| {
            phone.identity.look_at_recovery().await.unwrap();
            known(phone).await.unwrap().remind_from
        };
        // Nobody can put off what is not there.
        alice.identity.put_off_recovery().await.unwrap();
        assert_eq!(known(&alice).await, None);

        assert_eq!(look(&alice).await, from(3));
        clock.advance(DAY * 2);
        assert_eq!(look(&alice).await, from(3), "day 2");
        // Putting it off early counts as well.
        alice.identity.put_off_recovery().await.unwrap();
        assert_eq!(look(&alice).await, from(32));
        clock.advance(DAY * 31);
        alice.identity.put_off_recovery().await.unwrap();
        assert_eq!(known(&alice).await.unwrap().remind_from, from(63), "day 33");
        assert_eq!(look(&alice).await, from(63), "day 33");

        // Once it is set there is nothing to say; the time starts again when
        // it is lost.
        alice.identity.set_recovery(PASSWORD).await.unwrap();
        alice.identity.put_off_recovery().await.unwrap();
        assert_eq!(known(&alice).await, has(Recovery::Password));
        let user = alice.user_id();
        setup.server.set_account_data(&user, DEFAULT_KEY, None).unwrap();
        assert_eq!(look(&alice).await, from(36), "day 33 again");

        // Another identity starts it again too, and a phone without one has
        // nobody to remind.
        clock.advance(DAY);
        setup.reset_cross_signing(&alice).await;
        assert_eq!(known(&alice).await.unwrap().remind_from, None);
        assert_eq!(look(&alice).await, from(37), "day 34");
        let new = new_phone(&setup, &alice, 1482).await;
        assert_eq!(look(&new).await, None);
        let keys = alice.client.export_private_keys().await.unwrap();
        new.client.import_private_keys(&keys).await.unwrap();
        assert_eq!(known(&new).await.unwrap().remind_from, None);
        clock.advance(DAY);
        assert_eq!(look(&new).await, from(38), "day 35");
    });
}

/// A clock that was wrong does not keep the reminder away for longer than the
/// right one would.
#[test]
fn a_clock_that_was_wrong_does_not_silence_it() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let start = Timestamp::from_millis(START);
        let after = |days: u32| Some(start.saturating_add(DAY * days));
        let alice = alices_phone(&setup, 1490).await;
        harness.clock.set(start.saturating_add(DAY * 1000));
        alice.identity.look_at_recovery().await.unwrap();
        harness.clock.set(start);
        assert_eq!(known(&alice).await.unwrap().remind_from, after(3));
        alice.identity.look_at_recovery().await.unwrap();
        harness.clock.advance(DAY);
        assert_eq!(known(&alice).await.unwrap().remind_from, after(3));

        harness.clock.set(start.saturating_add(DAY * 1000));
        alice.identity.put_off_recovery().await.unwrap();
        harness.clock.set(start);
        assert_eq!(known(&alice).await.unwrap().remind_from, after(30));
        alice.identity.look_at_recovery().await.unwrap();
        harness.clock.advance(DAY);
        assert_eq!(known(&alice).await.unwrap().remind_from, after(30));
    });
}

/// The own link has the keys that this phone holds, whatever the server
/// shows, and reads back.
#[test]
fn the_own_link_names_the_keys_held_here() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let link = async |phone: &Real<'_>| phone.identity.own_link().await.unwrap();
        let alice = alices_phone(&setup, 1495).await;
        let new = new_phone(&setup, &alice, 1496).await;
        assert_eq!(link(&new).await, None);
        let carol = setup.key_account(1497).await;
        setup.rotate(&carol).await;
        for phone in [&alice, &carol] {
            let named = Site::OFFICIAL.parse(&link(phone).await.expect("a link")).unwrap();
            let shown = phone.scan().await;
            let current_key = shown.current_key.map(|key| b64::decode_array(key.as_str()).unwrap());
            let expected = Link::User {
                user_id: phone.user_id().as_str().to_owned(),
                master_key: master_key_bytes(&shown.master_key).unwrap(),
                current_key,
            };
            assert_eq!(named, expected);
        }
        // Nobody asks a server for it.
        harness.network.requests();
        link(&alice).await;
        assert_eq!(harness.network.requests(), [""; 0]);
        for newer in [false, true] {
            harness.make_key_identity_unreadable(&carol.identity, newer).await;
            assert_eq!(link(&carol).await, None);
        }
        let nobody = setup.phone(1498);
        assert_eq!(
            nobody.identity.own_link().await.unwrap_err().code,
            client_codes::NO_SESSION
        );
    });
}
