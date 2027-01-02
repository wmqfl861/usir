// SPDX-License-Identifier: AGPL-3.0-only

//! What a phone on which the user had to log in again takes over from the
//! login before ([`DeviceIdentity::take_private_keys_of`] and
//! [`DeviceIdentity::take_room_keys_of`]), whatever gets in between.

use futures::StreamExt;
use futures::stream::{self, BoxStream};
use usir_types::archive::codes as archive_codes;
use usir_types::crypto::{OwnCrossSigning, PeerCrossSigning, PrivateKeys};
use usir_types::matrix::Device;

use super::super::login_before::ROOM_KEYS;
use super::moving::room_keys;
use super::recovering::{Message, Real, alices_phone, known};
use super::resetting::{
    Before, NEXT, asks_again, backup, breaks_after, given, has_started_over, logged_in_again, verified, with_everything,
};
use super::setting_up::{
    BACKUP_SECRET, DEFAULT_KEY, MASTER_SECRET, comes_back, default_key, reads_message, registered, write_message,
};
use super::*;

/// The kinds of accounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Nothing but this phone has the keys.
    Regular,
    WithPassword,
    Key,
}

const KINDS: [Kind; 3] = [Kind::Regular, Kind::WithPassword, Kind::Key];

/// A phone whose login has run out, and what has to be as it was after the next
/// one on it.
struct Expired<'a> {
    phone: Real<'a>,
    messages: Vec<Message>,
    master_key: MasterKey,
    recovery: Option<KnownRecovery>,
    /// A record of a chat. An account that nothing recovers has none.
    sealed: Option<Json>,
}

impl<'a> Expired<'a> {
    /// The phone of an account of that `kind`. The key of its last message has
    /// not got to the key backup.
    async fn of(setup: &Setup<'a, RealIdentityHarness>, kind: Kind) -> Self {
        let phone = match kind {
            Kind::Regular => alices_phone(setup, 2300).await,
            Kind::WithPassword => with_everything(setup, false, 2300).await.phone,
            Kind::Key => registered(setup, 2300).await,
        };
        phone.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(phone.identity.set_up().await.unwrap(), SetUp::Ready);
        phone.identity.look_at_recovery().await.unwrap();
        let first = write_message(&phone).await;
        let last = write_last(&phone, &first.0).await;
        if kind != Kind::Regular {
            let (user, version) = (phone.user_id(), backup(setup, &phone));
            for ((room, message), expected) in [(&first, true), (&last, false)] {
                let is_there = setup.server.is_backed_up(&user, &version, room, message).unwrap();
                assert_eq!(is_there, expected, "{kind:?}");
            }
        }
        let (room, record) = dm();
        let before = Self {
            messages: vec![first, last],
            master_key: phone.master_key().await,
            recovery: known(&phone).await,
            sealed: phone.identity.seal(CTX, &room, &record).await.ok(),
            phone,
        };
        assert_eq!(before.sealed.is_some(), kind != Kind::Regular);
        setup.server.expire_logins(&before.phone.user_id());
        before
    }

    /// Everything is there on the phone as it is now.
    async fn is_all_on(&self, again: &Real<'_>, what: &str) {
        assert_eq!(again.master_key().await, self.master_key, "{what}");
        let own = again.client.own_cross_signing().await.unwrap();
        assert!(own.has_private_keys && own.device_signed, "{what}: {own:?}");
        again.identity.look_at_recovery().await.expect(what);
        assert_eq!(known(again).await, self.recovery, "{what}");
        for message in &self.messages {
            assert!(reads_message(again, message).await, "{what}");
        }
        if let Some(sealed) = &self.sealed {
            let (room, record) = dm();
            let opened = again.identity.unseal(CTX, &room, sealed).await.unwrap();
            assert_eq!(opened, Unsealed::Record(record), "{what}");
        }
    }
}

/// `phone` writes into `room` with a new room key, and does not get to sending
/// that to the key backup.
async fn write_last(phone: &Real<'_>, room: &RoomId) -> Message {
    phone.client.discard_outbound_room_keys().await.unwrap();
    let text = json!({ "msgtype": "m.text", "body": "the last one" });
    let sent = phone.client.send_message(room, "m.room.message", text).await.unwrap();
    (room.clone(), sent)
}

/// What the next login on `phone` finds in the stores of this one.
fn left_by(phone: &Real<'_>) -> Device {
    Device {
        matrix: phone.identity.matrix.clone(),
        crypto: phone.identity.crypto.clone(),
        ..Device::new(Arc::new(phone.client.clone()))
    }
}

/// What the app does on `again` with what the login `before` has left.
async fn takes_over(again: &Real<'_>, before: &Device) -> Result<(bool, SetUp)> {
    let has_no_more = again.identity.take_private_keys_of(before).await?;
    let set_up = again.identity.set_up().await?;
    again.identity.take_room_keys_of(before).await?;
    Ok((has_no_more, set_up))
}

/// The user need not do anything, and nobody else notices.
#[test]
fn a_phone_that_logs_in_again_has_what_it_had() {
    for kind in KINDS {
        let harness = RealIdentityHarness::new();
        let setup = Setup::new(&harness);
        block_on(async {
            let before = Expired::of(&setup, kind).await;
            let shown = setup.server.shown_identity(&before.phone.user_id());
            let again = logged_in_again(&setup, &before.phone).await;
            let left = left_by(&before.phone);
            for _ in 0..2 {
                let done = takes_over(&again, &left).await.unwrap();
                assert_eq!(done, (true, SetUp::Ready), "{kind:?}");
                before.is_all_on(&again, &format!("{kind:?}")).await;
            }
            assert_eq!(setup.server.shown_identity(&before.phone.user_id()), shown);
            // The one after that as well.
            let message = write_message(&again).await;
            setup.server.expire_logins(&again.user_id());
            let third = logged_in_again(&setup, &again).await;
            let done = takes_over(&third, &left_by(&again)).await.unwrap();
            assert_eq!(done, (true, SetUp::Ready), "{kind:?}");
            before.is_all_on(&third, &format!("{kind:?}")).await;
            assert!(reads_message(&third, &message).await, "{kind:?}");
        });
    }
}

/// What a phone that has to start with the login alone shows, for comparison.
#[test]
fn without_that_a_regular_account_has_to_bring_its_keys() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = Expired::of(&setup, Kind::Regular).await;
        let again = logged_in_again(&setup, &before.phone).await;
        assert_eq!(again.identity.set_up().await.unwrap(), SetUp::NotHeld);
        assert!(!reads_message(&again, &before.messages[0]).await);
    });
}

/// The seed of a key identity is on the phone, and brings back what has got to
/// the server.
#[test]
fn a_seed_brings_all_but_the_last_room_key() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = Expired::of(&setup, Kind::Key).await;
        let again = logged_in_again(&setup, &before.phone).await;
        assert_eq!(again.identity.set_up().await.unwrap(), SetUp::Ready);
        let read = async |message| reads_message(&again, message).await;
        assert_eq!(
            [read(&before.messages[0]).await, read(&before.messages[1]).await],
            [true, false]
        );
        // It needs no private keys any more, and asks nobody about them.
        let left = left_by(&before.phone);
        harness.network.requests();
        assert!(again.identity.take_private_keys_of(&left).await.unwrap());
        assert_eq!(harness.network.requests(), [""; 0]);
        again.identity.take_room_keys_of(&left).await.unwrap();
        before.is_all_on(&again, "the room keys as well").await;
    });
}

/// What the server has lost since, or the login before had not got to storing
/// there, no seed brings back.
#[test]
fn what_the_server_does_not_have_comes_from_the_phone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = Expired::of(&setup, Kind::Key).await;
        let user = before.phone.user_id();
        let key = default_key(&setup, &user);
        for lost in [&key, DEFAULT_KEY, MASTER_SECRET, BACKUP_SECRET, RECORD_KEY_SECRET] {
            setup.server.set_account_data(&user, lost, None).unwrap();
        }
        let again = logged_in_again(&setup, &before.phone).await;
        assert_eq!(again.identity.set_up().await.unwrap(), SetUp::NotHeld);
        let done = takes_over(&again, &left_by(&before.phone)).await.unwrap();
        assert_eq!(done, (true, SetUp::Ready));
        before.is_all_on(&again, "from the phone").await;
        comes_back(&setup, &again, 2302, "on another phone").await;
    });
}

/// The login before had stopped its encryption to replace the key of the
/// account, and gives no private keys away. Nobody is going to go on there.
#[test]
fn a_login_that_was_replacing_the_key_is_not_waited_for() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, true, 2303).await;
        before.phone.client.pause_for_key_rotation().await.unwrap();
        setup.server.expire_logins(&before.phone.user_id());
        let again = logged_in_again(&setup, &before.phone).await;
        let done = takes_over(&again, &left_by(&before.phone)).await.unwrap();
        assert_eq!(done, (true, SetUp::Ready));
        assert_eq!(again.master_key().await, before.master_key);
        assert!(reads_message(&again, &before.messages[0]).await);
    });
}

/// The server shows another identity of the account for now. What this phone
/// has is not that one, and may still be wanted.
#[test]
fn keys_that_the_server_hides_can_be_taken_later() {
    for kind in [Kind::Regular, Kind::WithPassword] {
        let harness = RealIdentityHarness::new();
        let setup = Setup::new(&harness);
        block_on(async {
            let before = Expired::of(&setup, kind).await;
            let user = before.phone.user_id();
            let shown = setup.server.shown_identity(&user).unwrap();
            setup.server.replace_identity(&user).unwrap();
            let again = logged_in_again(&setup, &before.phone).await;
            let left = left_by(&before.phone);
            for _ in 0..2 {
                let done = takes_over(&again, &left).await.unwrap();
                assert_eq!(done, (false, SetUp::NotHeld), "{kind:?}");
                assert_eq!(again.client.held_master_key().await.unwrap(), None);
                // The room keys do not depend on that.
                assert!(reads_message(&again, &before.messages[1]).await, "{kind:?}");
            }
            setup.server.show_identity(&user, &shown).unwrap();
            let done = takes_over(&again, &left).await.unwrap();
            assert_eq!(done, (true, SetUp::Ready), "{kind:?}");
            before.is_all_on(&again, &format!("{kind:?}")).await;
        });
    }
}

/// The user had to log in again twice before the phone got to it: the second
/// login has nothing, and the one before that has everything.
#[test]
fn a_login_that_has_no_keys_is_of_no_use() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = Expired::of(&setup, Kind::WithPassword).await;
        let second = logged_in_again(&setup, &before.phone).await;
        setup.server.expire_logins(&second.user_id());
        let third = logged_in_again(&setup, &second).await;
        let done = takes_over(&third, &left_by(&second)).await.unwrap();
        assert_eq!(done, (true, SetUp::NotHeld));
        let done = takes_over(&third, &left_by(&before.phone)).await.unwrap();
        assert_eq!(done, (true, SetUp::Ready));
        before.is_all_on(&third, "from the first one").await;
        // That this phone holds them already changes nothing.
        let done = takes_over(&third, &left_by(&second)).await.unwrap();
        assert_eq!(done, (true, SetUp::Ready));
        before.is_all_on(&third, "once more").await;
    });
}

/// The login before had seen that the account has another identity, and threw
/// away what it had. There is nothing to wait for, whatever the server shows.
#[test]
fn a_login_that_has_lost_its_identity_is_of_no_use() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phone = with_everything(&setup, false, 2304).await.phone;
        let user = phone.user_id();
        setup.server.replace_identity(&user).unwrap();
        phone.client.sync_once(Duration::ZERO).await.unwrap();
        assert_eq!(phone.client.held_master_key().await.unwrap(), None);
        setup.server.expire_logins(&user);
        let left = left_by(&phone);
        let keys = left.crypto.export_private_keys().await.unwrap();
        assert!(keys.cross_signing.is_none() && keys.key_backup.is_some());
        let again = logged_in_again(&setup, &phone).await;
        let done = takes_over(&again, &left).await.unwrap();
        assert_eq!(done, (true, SetUp::NotHeld));
    });
}

/// The stores of a login that fail each time.
struct Failing {
    error: UsirError,
    /// The room keys that can be read, if any: it fails after them.
    room_keys: Option<Vec<Json>>,
}

#[async_trait]
impl CryptoGateway for Failing {
    async fn export_private_keys(&self) -> Result<PrivateKeys> {
        Err(self.error.clone())
    }

    async fn export_room_keys(&self) -> Result<BoxStream<'static, Result<Json>>> {
        let Some(room_keys) = self.room_keys.clone() else {
            return Err(self.error.clone());
        };
        let fails = stream::repeat(Err(self.error.clone()));
        Ok(stream::iter(room_keys).map(Ok).chain(fails).boxed())
    }

    // Nobody asks the login before for anything else.

    async fn bootstrap_cross_signing(&self) -> Result<()> {
        unreachable!()
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        unreachable!()
    }

    async fn peer_cross_signing(&self, _: &UserId) -> Result<PeerCrossSigning> {
        unreachable!()
    }
}

/// What can be wrong with the stores from before, and whether it may pass.
const WRONG: [(ErrorKind, &str, bool); 4] = [
    (ErrorKind::Internal, matrix_codes::STORES_DAMAGED, false),
    (ErrorKind::Internal, "USIR_ANYTHING", false),
    (ErrorKind::Unavailable, archive_codes::BUSY, true),
    (ErrorKind::Conflict, archive_codes::STORAGE_FULL, true),
];

/// Whatever is wrong with the stores from before, the user is logged in. Only
/// what may pass is waited for.
#[test]
fn stores_that_cannot_be_read_are_waited_for_when_that_helps() {
    for kind in KINDS {
        for (error_kind, error_code, passes) in WRONG {
            let what = format!("{kind:?}, {error_code}");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            block_on(async {
                let before = Expired::of(&setup, kind).await;
                let again = logged_in_again(&setup, &before.phone).await;
                let stores = Failing {
                    error: UsirError::new(error_kind, error_code, "the stores"),
                    room_keys: None,
                };
                let left = Device {
                    crypto: Arc::new(stores),
                    ..left_by(&before.phone)
                };
                let private = again.identity.take_private_keys_of(&left).await;
                let rooms = again.identity.take_room_keys_of(&left).await;
                let failed = Err((error_kind, error_code.to_owned()));
                let expected = if passes { failed.clone() } else { Ok(true) };
                assert_eq!(private.map_err(code), expected, "{what}");
                let expected = if passes { failed.map(drop) } else { Ok(()) };
                assert_eq!(rooms.map_err(code), expected, "{what}");
                takes_over(&again, &left_by(&before.phone)).await.unwrap();
                before.is_all_on(&again, &what).await;
            });
        }
    }
}

/// Nobody can read all of them, but nothing of what comes before that is lost.
#[test]
fn room_keys_come_along_as_far_as_they_can_be_read() {
    for (error_kind, error_code, passes) in WRONG {
        let harness = RealIdentityHarness::new();
        let setup = Setup::new(&harness);
        block_on(async {
            let phone = alices_phone(&setup, 2305).await;
            let (room, _) = write_message(&phone).await;
            for _ in 0..3 {
                write_last(&phone, &room).await;
            }
            setup.server.expire_logins(&phone.user_id());
            let all = room_keys(&phone.identity).await;
            assert_eq!(all.len(), 4);
            let again = logged_in_again(&setup, &phone).await;
            let stores = Failing {
                error: UsirError::new(error_kind, error_code, "the stores"),
                room_keys: Some(all[..3].to_vec()),
            };
            let left = Device {
                crypto: Arc::new(stores),
                ..left_by(&phone)
            };
            let done = again.identity.take_room_keys_of(&left).await;
            if passes {
                assert_eq!(done.map_err(code), Err((error_kind, error_code.to_owned())));
                takes_over(&again, &left_by(&phone)).await.unwrap();
                assert_eq!(room_keys(&again.identity).await.len(), 4, "{error_code}");
            } else {
                done.expect(error_code);
                assert_eq!(room_keys(&again.identity).await.len(), 3, "{error_code}");
            }
        });
    }
}

/// The connection breaks at any request, or there is no more space on the
/// phone. It is done again, and then everything is there.
#[test]
fn whatever_stops_it_can_be_done_again() {
    for kind in KINDS {
        for is_heard in [false, true] {
            let mut stopped = 0;
            for answered in 0.. {
                let what = format!("{kind:?}, {answered}, {is_heard}");
                let harness = RealIdentityHarness::new();
                let setup = Setup::new(&harness);
                let was_stopped = block_on(async {
                    let before = Expired::of(&setup, kind).await;
                    let again = logged_in_again(&setup, &before.phone).await;
                    let left = left_by(&before.phone);
                    harness.network.break_after(answered, is_heard);
                    let done = takes_over(&again, &left).await;
                    let was_stopped = harness.network.mend();
                    if let Err(error) = &done {
                        assert_eq!(error.kind, ErrorKind::Network, "{what}");
                    }
                    let done = match done {
                        Ok(done) if !was_stopped => done,
                        _ => takes_over(&again, &left).await.expect(&what),
                    };
                    assert_eq!(done, (true, SetUp::Ready), "{what}");
                    before.is_all_on(&again, &what).await;
                    was_stopped
                });
                if !was_stopped {
                    break;
                }
                stopped += 1;
            }
            assert!(stopped > 1, "{kind:?}: {stopped}");
        }
        for request in ["import_private_keys", "import_room_keys"] {
            let what = format!("{kind:?}, {request}");
            let harness = RealIdentityHarness::new();
            let setup = Setup::new(&harness);
            block_on(async {
                let before = Expired::of(&setup, kind).await;
                let again = logged_in_again(&setup, &before.phone).await;
                let left = left_by(&before.phone);
                harness.network.fill_at(request);
                let done = takes_over(&again, &left).await;
                let full = (ErrorKind::Conflict, archive_codes::STORAGE_FULL.to_owned());
                assert_eq!(done.map_err(code), Err(full), "{what}");
                takes_over(&again, &left).await.expect(&what);
                before.is_all_on(&again, &what).await;
            });
        }
    }
}

/// There are more of them than the phone takes at once.
#[test]
fn every_room_key_comes_along() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phone = alices_phone(&setup, 2301).await;
        let (room, _) = write_message(&phone).await;
        for _ in 0..2 * ROOM_KEYS {
            write_last(&phone, &room).await;
        }
        setup.server.expire_logins(&phone.user_id());
        let again = logged_in_again(&setup, &phone).await;
        takes_over(&again, &left_by(&phone)).await.unwrap();
        assert_eq!(room_keys(&again.identity).await.len(), 2 * ROOM_KEYS + 1);
    });
}

/// The user was starting over when the login ended: the server had taken the
/// new identity, and the rest was still to be done. The next login does it.
#[test]
fn starting_over_goes_on_after_the_next_login() {
    for kind in KINDS {
        let what = &format!("{kind:?}");
        let harness = RealIdentityHarness::new();
        let setup = Setup::new(&harness);
        block_on(async {
            let before = match kind {
                Kind::WithPassword => with_everything(&setup, false, 2310).await,
                Kind::Key => with_everything(&setup, true, 2310).await,
                Kind::Regular => {
                    let phone = alices_phone(&setup, 2310).await;
                    Before {
                        messages: vec![write_message(&phone).await],
                        master_key: phone.master_key().await,
                        backup: "0".to_owned(),
                        record_key: Json::Null,
                        phone,
                    }
                }
            };
            let old = &before.phone;
            let verified = verified(&setup, old, given(kind == Kind::Key)).await.unwrap();
            breaks_after(&harness, old, &verified, "finish_cross_signing_reset").await;
            harness.network.mend();
            assert!(old.identity.is_half_reset().await.unwrap(), "{what}");
            setup.server.expire_logins(&old.user_id());
            let again = logged_in_again(&setup, old).await;
            let done = takes_over(&again, &left_by(old)).await.unwrap();
            assert_eq!(done, (true, SetUp::Ready), "{what}");
            match kind {
                Kind::Key => has_started_over(&setup, &again, &before, what).await,
                // What the user gave for it went with the app.
                Kind::WithPassword => asks_again(&setup, &again, &before, what).await,
                Kind::Regular => {
                    let known = known(&again).await.expect(what);
                    assert_eq!(known.has, Recovery::Missing, "{what}");
                    assert!(known.remind_from.expect(what) <= harness.clock.now(), "{what}");
                    again.identity.set_recovery(NEXT).await.expect(what);
                    has_started_over(&setup, &again, &before, what).await;
                }
            }
        });
    }
}

/// That a login had begun to start over is the business of the next one only
/// when that gets the new identity from it. Here the user has given what brings
/// it back, and it stays what does, however often they log in again after that.
#[test]
fn starting_over_is_over_once_the_user_has_recovered_the_account() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let before = with_everything(&setup, false, 2320).await;
        let verified = verified(&setup, &before.phone, given(false)).await.unwrap();
        breaks_after(&harness, &before.phone, &verified, "store_cross_signing_keys").await;
        harness.network.mend();
        let second = logged_in_again(&setup, &before.phone).await;
        second.identity.restore_keys(Some(NEXT)).await.unwrap();
        assert_eq!(second.identity.set_up().await.unwrap(), SetUp::Ready);
        let (master_key, recovery) = (second.master_key().await, known(&second).await);
        let recovery = recovery.filter(|known| known.has == Recovery::Password).unwrap();
        let backup_of = |phone: &Real<'_>| backup(&setup, phone);
        let key_backup = backup_of(&second);
        setup.server.expire_logins(&second.user_id());
        let third = logged_in_again(&setup, &second).await;
        let done = takes_over(&third, &left_by(&second)).await.unwrap();
        assert_eq!(done, (true, SetUp::Ready));
        assert_eq!(third.master_key().await, master_key);
        assert_ne!(master_key, before.master_key);
        assert_eq!(backup_of(&third), key_backup);
        third.identity.look_at_recovery().await.unwrap();
        assert_eq!(known(&third).await, Some(recovery));
    });
}
