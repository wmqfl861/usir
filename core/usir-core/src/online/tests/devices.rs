// SPDX-License-Identifier: AGPL-3.0-only

//! The devices that are logged in to the account.

use usir_security::provider::SetUp;
use usir_types::matrix::MatrixGateway;
use usir_types::{ErrorKind, Timestamp, UserId};

use super::*;

impl App {
    async fn devices(&self) -> Vec<AccountDevice> {
        self.online.devices().await.unwrap()
    }
}

/// Another device of the account, which shows no identity.
async fn another(world: &World, user: &UserId) -> DeviceId {
    let device = world.server.matrix().logged_in_client(user.localpart().unwrap()).await;
    device.session().unwrap().device_id
}

/// This phone comes first, then the one that was there last.
#[tokio::test]
async fn the_devices_are_listed() {
    let world = World::new();
    let app = App::open(&world, Phone::new(&world)).await;
    let nobody = app.online.devices().await.unwrap_err();
    assert_eq!(nobody.code, usir_types::error::codes::NO_SESSION);
    world.log_in(&app.account, ALICE).await.unwrap();
    app.has_set_up(SetUp::Ready).await;
    let mut expected = vec![AccountDevice {
        device_id: app.login().device_id,
        name: None,
        is_this_phone: true,
        is_taking_over: false,
        is_verified: true,
        last_seen: None,
    }];
    assert_eq!(app.devices().await, expected);

    let user = app.modules().await.user_id;
    let now = world.clock.now();
    let an_hour_ago = Timestamp::from_millis(now.as_millis() - 60 * 60 * 1000);
    // As they come in the list.
    for (name, last_seen) in [
        (Some("Pixel 9"), Some(now)),
        (None, Some(an_hour_ago)),
        (Some(" "), None),
    ] {
        let device_id = another(&world, &user).await;
        world
            .server
            .matrix()
            .describe_device(&user, &device_id, name, last_seen)
            .unwrap();
        expected.push(AccountDevice {
            device_id,
            name: name.filter(|name| *name != " ").map(ToOwned::to_owned),
            is_this_phone: false,
            is_taking_over: false,
            is_verified: false,
            last_seen,
        });
    }
    assert_eq!(app.devices().await, expected);

    world.server.set_reachable(false);
    let refused = app.online.devices().await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Network);
}

/// Each of the two phones sees which one takes the account over, and that
/// only the other one holds the account's identity.
#[tokio::test]
async fn a_new_phone_is_one_of_them() {
    let world = World::new();
    let old = App::set_up(&world, ALICE).await;
    let new = App::open(&world, Phone::new(&world)).await;
    world.log_in(&new.account, ALICE).await.unwrap();
    assert_eq!(stands(&new.account).0, Phase::TakeoverPending);
    let ids = [&old, &new].map(|app| app.login().device_id);
    for (app, this) in [(&old, 0), (&new, 1)] {
        let devices = app.devices().await;
        assert_eq!(devices.len(), 2);
        for device in devices {
            let is_new = device.device_id == ids[1];
            assert_eq!(device.is_this_phone, device.device_id == ids[this]);
            assert_eq!(device.is_taking_over, is_new);
            assert_eq!(device.is_verified, !is_new);
        }
    }

    new.account.complete_takeover().await.unwrap();
    let [alone] = new.devices().await.try_into().unwrap();
    assert!(alone.is_this_phone && !alone.is_taking_over);
}

/// The server shows an identity of its own, and a device that this one has
/// signed. A phone that has held the account's does not go by it.
#[tokio::test]
async fn the_identity_that_the_phone_knows_counts() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let user = app.modules().await.user_id;
    let impostor = world.server.matrix().replace_identity(&user).unwrap();
    let impostor = impostor.session().unwrap().device_id;
    let devices = app.devices().await;
    assert!(devices.iter().any(|device| device.device_id == impostor));
    assert!(devices.iter().all(|device| !device.is_verified), "{devices:?}");
}
