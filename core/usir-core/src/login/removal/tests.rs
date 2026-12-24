// SPDX-License-Identifier: AGPL-3.0-only

//! Devices that are logged out from a phone with a fake server.

use usir_types::error::codes as error_codes;
use usir_types::matrix::codes as matrix_codes;
use usir_types::{ErrorKind, MatrixGateway as _};

use super::*;
use crate::account::Account;
use crate::test_phone::{
    ALICE, Phone, World, alices_phone, code_for, devices_of, in_time, keys_phone, no_credential, stands,
};

/// Another device of the account that is logged in here.
async fn another(world: &World, account: &Account) -> DeviceId {
    let user = account.state().account.unwrap().user_id;
    let device = world.server.matrix().logged_in_client(user.localpart().unwrap()).await;
    device.session().unwrap().device_id
}

fn login(account: &Account) -> Login {
    account.state().login.unwrap()
}

async fn refusal(logins: &Logins, device: &DeviceId) -> UsirError {
    logins.remove_device(device).await.err().unwrap()
}

#[tokio::test]
async fn another_device_is_logged_out_once_the_user_is_verified() {
    let world = World::new();
    let (_phone, account, logins) = alices_phone(&world).await;
    let (lost, other) = (another(&world, &account).await, another(&world, &account).await);
    let here = login(&account);
    let reauth = logins.remove_device(&lost).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    assert_eq!(devices_of(&here).await.len(), 3);
    reauth.verify_code(&code, None).await.unwrap();
    let left = devices_of(&here).await;
    assert!(left.len() == 2 && left.contains(&here.device_id) && left.contains(&other));
    assert_eq!(stands(&account).0, Phase::SignedIn);
}

#[tokio::test]
async fn the_key_of_a_key_identity_signs_for_it() {
    let world = World::new();
    let (_phone, account, logins) = keys_phone(&world).await;
    let lost = another(&world, &account).await;
    assert!(logins.remove_device(&lost).await.unwrap().is_none());
    let here = login(&account);
    assert_eq!(devices_of(&here).await, [here.device_id]);
}

#[tokio::test]
async fn only_another_device_that_is_logged_in_goes() {
    let world = World::new();
    let (_phone, account, logins) = alices_phone(&world).await;
    let here = login(&account).device_id;
    assert_eq!(refusal(&logins, &here).await.code, error_codes::INVALID_INPUT);
    let lost = another(&world, &account).await;
    let reauth = logins.remove_device(&lost).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    reauth.verify_code(&code, None).await.unwrap();
    for gone in [lost, DeviceId::new("NEVERTHERE")] {
        assert_eq!(refusal(&logins, &gone).await.code, error_codes::NOT_FOUND);
    }

    let lost = another(&world, &account).await;
    account.log_out(true).await.unwrap();
    assert_eq!(refusal(&logins, &lost).await.code, error_codes::NO_SESSION);
}

/// Somebody else has logged in to the account, and takes it over: the user
/// ends that. Their own new phone does not log the old one out like this, it
/// completes the takeover.
#[tokio::test]
async fn the_phone_that_takes_the_account_over_can_be_stopped() {
    let world = World::new();
    let (_old, account, logins) = alices_phone(&world).await;
    let phone = Phone::new(&world);
    let new = phone.open().await;
    world.log_in(&new, ALICE).await.unwrap();
    assert_eq!(stands(&new).0, Phase::TakeoverPending);
    let (here, there) = (login(&account), login(&new));
    let refused = refusal(&phone.logins(&new), &here.device_id).await;
    assert_eq!(refused.code, error_codes::NO_SESSION);

    assert!(here.server.takeover().await.unwrap().is_some());
    let reauth = logins.remove_device(&there.device_id).await.unwrap().unwrap();
    let code = code_for(&world, &reauth).await;
    reauth.verify_code(&code, None).await.unwrap();
    assert_eq!(here.server.takeover().await.unwrap(), None);
    assert!(new.complete_takeover().await.is_err());
    assert_eq!(stands(&account).0, Phase::SignedIn);
}

#[tokio::test]
async fn an_answer_that_gets_lost_makes_no_difference() {
    let world = World::new();
    let (_phone, account, logins) = alices_phone(&world).await;
    let lost = another(&world, &account).await;
    let reauth = logins.remove_device(&lost).await.unwrap().unwrap();
    // The one to the code arrives.
    let code = code_for(&world, &reauth).await;
    world.server.lose_answer_after(1);
    in_time(&world, reauth.verify_code(&code, None)).await.unwrap();
    assert_eq!(devices_of(&login(&account)).await.len(), 1);

    // The key identity asks for the devices, for the session and for what to
    // sign, and signs.
    let (_phone, account, logins) = keys_phone(&world).await;
    let lost = another(&world, &account).await;
    world.server.lose_answer_after(4);
    assert!(in_time(&world, logins.remove_device(&lost)).await.unwrap().is_none());
    assert_eq!(devices_of(&login(&account)).await.len(), 1);
}

#[tokio::test]
async fn it_fails_as_long_as_the_device_is_there() {
    let world = World::new();
    let (_phone, account, _) = alices_phone(&world).await;
    let user = account.state().account.unwrap().user_id;
    let lost = world.server.matrix().logged_in_client(user.localpart().unwrap()).await;
    let removal = Removal {
        login: login(&account),
        device: lost.session().unwrap().device_id,
        uia_session: "none".to_owned(),
    };
    world.server.set_reachable(false);
    let failed = in_time(&world, removal.run(&no_credential())).await.unwrap_err();
    assert_eq!(failed.kind, ErrorKind::Network);
    world.server.set_reachable(true);
    let refused = removal.run(&no_credential()).await.unwrap_err();
    assert_eq!(refused.code, matrix_codes::REAUTH_REFUSED);
    // Whoever has it logs it out meanwhile.
    lost.log_out().await.unwrap();
    removal.run(&no_credential()).await.unwrap();
}
