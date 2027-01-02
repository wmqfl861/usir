// SPDX-License-Identifier: AGPL-3.0-only

//! What a new phone gets back from the server.

use futures::poll;
use usir_security::provider::{Recovery, SetUp};
use usir_types::clock::timeout;
use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule, codes};
use usir_types::{ErrorKind, EventId, RoomId, UsirError, error};

use super::modules::{PASSWORD, SECOND, in_time, takes};
use super::security::Heard;
use super::*;
use crate::SystemClock;
use crate::account::LoginIdentity;
use crate::test_phone::{KEY, keys_phone};

impl App {
    /// Writes a message that only a phone with its key can read, and waits
    /// until the server has that in the key backup.
    pub(super) async fn write_message(&self, world: &World) -> (RoomId, EventId) {
        let matrix = self.login().device.matrix;
        let room = matrix.create_room(CreateRoom::default()).await.unwrap();
        let rule = KeyRule::Community { space: room.clone() };
        in_time(world, || async {
            matrix.set_key_rule(&room, rule.clone()).await.is_ok()
        })
        .await;
        let text = json!({ "msgtype": "m.text", "body": "from the old phone" });
        let sent = matrix.send_message(&room, "m.room.message", text).await.unwrap();
        let (server, user) = (world.server.matrix(), matrix.session().unwrap().user_id);
        eventually(move || server.key_backup(&user, None).is_some_and(|backup| backup.count == 1)).await;
        (room, sent)
    }

    pub(super) async fn reads(&self, (room, event): &(RoomId, EventId)) -> bool {
        let event = self.login().device.matrix.event(room, event).await.unwrap();
        matches!(event.encryption, EventEncryption::Decrypted { .. })
    }

    /// The user types `secret`: what this fails with.
    async fn opens_nothing_with(&self, secret: Option<&str>) -> UsirError {
        match self.online.restore_from_server(secret).await {
            Ok(_) => panic!("{secret:?} brings the keys back"),
            Err(error) => error,
        }
    }
}

/// The user of a new phone types what they had set on the old one, which has
/// the account until the new one is done with that.
#[tokio::test]
async fn what_the_user_typed_brings_everything_back() {
    let world = World::new();
    let old = App::set_up_with_password(&world, ALICE).await;
    let message = old.write_message(&world).await;

    let new = App::open(&world, Phone::new(&world)).await;
    assert_eq!(
        new.opens_nothing_with(Some(PASSWORD)).await.code,
        error::codes::NO_SESSION
    );
    world.log_in(&new.account, ALICE).await.unwrap();
    let heard = Heard::by(&new);
    heard.is(|now| now.encryption == Encryption::NotHeld).await;
    let another = new.opens_nothing_with(Some("another password")).await;
    assert_eq!(another.code, codes::RECOVERY_SECRET_WRONG);
    all_rest().await;
    assert_eq!(heard.last().encryption, Encryption::NotHeld);

    let room_keys = new.online.restore_from_server(Some(PASSWORD)).await.unwrap();
    // The app has heard of the one by now, and waits for the other.
    let now = new.online.security().next().await.unwrap();
    assert_eq!(now.encryption, Encryption::Ready);
    assert!(!new.reads(&message).await);
    assert_eq!(room_keys.await.unwrap(), Some(1));
    assert!(new.reads(&message).await);
    all_rest().await;
    assert_eq!(*new.modules().await.set_up.borrow(), None);
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::Ready).await;
}

/// The server may have the keys of the account, and no longer those of the
/// messages. The user can type what brings the former back.
#[tokio::test]
async fn an_account_without_a_key_backup_says_so() {
    let world = World::new();
    let old = App::set_up_with_password(&world, ALICE).await;
    let message = old.write_message(&world).await;
    let (server, user) = (world.server.matrix(), old.modules().await.user_id);
    let backup = server.key_backup(&user, None).unwrap();
    server.delete_key_backup(&user, &backup.version).unwrap();

    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    let heard = Heard::by(&new);
    heard.is(|now| now.recovery == Some(Recovery::Password)).await;
    assert_eq!(heard.last().encryption, Encryption::NotHeld);
    let room_keys = new.online.restore_from_server(Some(PASSWORD)).await.unwrap();
    assert_eq!(room_keys.await.unwrap(), None);
    assert!(!new.reads(&message).await);
}

/// Another app of the user has started a key backup and stored its key nowhere.
/// What the user types still opens the one from before, and this phone reads
/// that before it starts another one, however quick the user is.
#[tokio::test]
async fn a_key_backup_that_nobody_opens_costs_no_message() {
    let world = World::new();
    let old = App::set_up_with_password(&world, ALICE).await;
    let message = old.write_message(&world).await;
    let (server, user) = (world.server.matrix(), old.modules().await.user_id);
    let theirs = server.add_key_backup(&user).unwrap();

    let new = App::open(&world, Phone::new(&world)).await;
    // Nothing syncs here.
    new.host.set_lifecycle(LifecycleState::Background);
    world.log_in(&new.account, ALICE).await.unwrap();
    let mut restoring = Box::pin(new.online.restore_from_server(Some(PASSWORD)));
    let waits = timeout(&SystemClock, SECOND, &mut restoring).await;
    assert!(waits.is_err());
    assert_eq!(server.key_backup(&user, None).unwrap().version, theirs);
    new.host.set_lifecycle(LifecycleState::Foreground);
    let room_keys = restoring.await.unwrap();
    assert!(new.reads(&message).await);
    // Those of the new key backup, which has none but these.
    assert_eq!(room_keys.await.unwrap(), Some(0));
    assert_ne!(server.key_backup(&user, None).unwrap().version, theirs);
}

/// This phone has the account by now, and does by itself what follows from its
/// keys. It leaves the room keys to the user's task, which says how many have
/// come.
#[tokio::test]
async fn nobody_else_fetches_the_room_keys_meanwhile() {
    let world = World::new();
    let old = App::set_up_with_password(&world, ALICE).await;
    let message = old.write_message(&world).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::NotHeld).await;

    let room_keys = new.online.restore_from_server(Some(PASSWORD)).await.unwrap();
    // Not even when something else happens to the keys.
    drop(new.modules().await.keys_may_change());
    all_rest().await;
    assert!(!new.reads(&message).await);
    assert_eq!(*new.modules().await.set_up.borrow(), Some(SetUp::NotHeld));
    assert_eq!(room_keys.await.unwrap(), Some(1));
    new.has_set_up(SetUp::Ready).await;

    // Nor does it wait for a task that the user has stopped.
    let room_keys = new.online.restore_from_server(None).await.unwrap();
    let mut set_up = new.modules().await.set_up;
    set_up.mark_unchanged();
    all_rest().await;
    assert!(!set_up.has_changed().unwrap());
    drop(room_keys);
    eventually(move || set_up.has_changed().unwrap()).await;
}

/// The connection breaks when this phone, which has the account by now, has
/// its keys. It fetches the rest by itself, and not only the next day.
#[tokio::test]
async fn what_did_not_come_is_fetched_later() {
    let world = World::new();
    let old = App::set_up_with_password(&world, ALICE).await;
    let message = old.write_message(&world).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    new.account.complete_takeover().await.unwrap();
    new.has_set_up(SetUp::NotHeld).await;

    let room_keys = new.online.restore_from_server(Some(PASSWORD)).await.unwrap();
    world.server.set_reachable(false);
    assert_eq!(room_keys.await.unwrap_err().kind, ErrorKind::Network);
    world.server.set_reachable(true);
    let ((), wait) = takes(&world, SECOND, new.has_set_up(SetUp::Ready)).await;
    assert!(wait < Duration::from_secs(600), "{wait:?}");
    assert!(new.reads(&message).await);
}

/// The user of a key identity has nothing to type, and may be quicker than
/// the first sync, which says in which rooms the account is.
#[tokio::test]
async fn the_room_keys_wait_for_the_first_sync() {
    let world = World::new();
    let (phone, account, _) = keys_phone(&world).await;
    phone.close(account).await;
    let old = App::open(&world, phone).await;
    old.has_set_up(SetUp::Ready).await;
    let message = old.write_message(&world).await;

    let phone = Phone::new(&world);
    phone.put_key(KEY).await;
    let new = App::open(&world, phone).await;
    // Nothing syncs here.
    new.host.set_lifecycle(LifecycleState::Background);
    let (server, granted) = (world.address(), world.grant_key());
    new.account.enter(&server, &granted, &LoginIdentity::Key).await.unwrap();
    let mut room_keys = new.online.restore_from_server(None).await.unwrap();
    all_rest().await;
    assert!(poll!(&mut room_keys).is_pending());
    new.host.set_network(NetworkState::Offline);
    assert_eq!(room_keys.await.unwrap_err().kind, ErrorKind::Network);

    new.host.set_network(NetworkState::Wifi);
    let mut room_keys = new.online.restore_from_server(None).await.unwrap();
    new.shows(Connection::Connecting).await;
    assert!(poll!(&mut room_keys).is_pending());
    new.host.set_lifecycle(LifecycleState::Foreground);
    assert_eq!(room_keys.await.unwrap(), Some(1));
    assert!(new.reads(&message).await);
}
