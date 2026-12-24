// SPDX-License-Identifier: AGPL-3.0-only

//! How safe the account is and which devices it has, from what the app calls
//! to what it shows.

use std::pin::pin;

use futures::StreamExt;
use futures::stream::BoxStream;
use usir_types::DeviceId;
use usir_types::error::codes;
use usir_types::identity::codes as identity_codes;

use super::reauth::verify;
use super::settings::shows;
use super::*;
use crate::api::security::{
    AccountDevice, EncryptionState, KeyReplacement, OwnLink, RecoveryState, SecurityAlert, SecurityApi, SecurityState,
};
use crate::security::{own_link, security_state};

const PASSWORD: &str = "a boat on the lake";

impl Phone {
    /// What the app hears of the account's security.
    pub(super) fn security(&self) -> BoxStream<'static, SecurityState> {
        let states = self.core.online.security();
        states.map(|now| security_state(&now)).boxed()
    }
}

/// What the app hears without an account.
pub(super) fn nobody() -> SecurityState {
    SecurityState {
        key_identity: false,
        encryption: EncryptionState::Unknown,
        recovery: RecoveryState::Unknown,
        key_replacement: KeyReplacement::None,
        alerts: Vec::new(),
    }
}

/// [`shows`], while time goes by.
async fn shows_later(world: &World, shown: &mut BoxStream<'static, SecurityState>, expected: SecurityState) {
    let time_goes_by = async {
        loop {
            SystemClock.sleep(Duration::from_millis(10)).await;
            world.clock.advance(Duration::from_secs(6 * 60 * 60));
        }
    };
    tokio::select! {
        () = shows(shown, expected) => {}
        () = time_goes_by => {}
    }
}

#[tokio::test]
async fn the_app_sets_what_recovers_the_account() {
    let world = World::new();
    let phone = world.phone().await;
    let api = SecurityApi::new(phone.core.clone());
    let mut shown = phone.security();
    shows(&mut shown, nobody()).await;
    let no_account = api.set_recovery(PASSWORD.to_owned()).await.unwrap_err();
    assert_eq!(no_account.code, codes::NO_SESSION);

    phone.log_in(&world, "alice@mail.test").await;
    let new = SecurityState {
        encryption: EncryptionState::Ready,
        recovery: RecoveryState::Missing,
        ..nobody()
    };
    shows(&mut shown, new.clone()).await;
    let reminded = SecurityState {
        alerts: vec![SecurityAlert::RecoveryMissing],
        ..new.clone()
    };
    shows_later(&world, &mut shown, reminded).await;
    api.dismiss_alert(SecurityAlert::RecoveryMissing).await.unwrap();
    shows(&mut shown, new.clone()).await;

    let weak = api.set_recovery("123456789012".to_owned()).await.unwrap_err();
    assert_eq!(weak.code, usir_security::backup::codes::PASSWORD_WEAK);
    let recovers = |recovery| SecurityState {
        recovery,
        ..new.clone()
    };
    api.set_recovery(PASSWORD.to_owned()).await.unwrap();
    shows(&mut shown, recovers(RecoveryState::Password)).await;
    let key = api.generate_recovery_key();
    api.set_recovery(key).await.unwrap();
    shows(&mut shown, recovers(RecoveryState::Key)).await;

    phone.auth.log_out(true).await.unwrap();
    shows(&mut shown, nobody()).await;
}

#[tokio::test]
async fn the_app_shows_the_link_of_the_account() {
    let world = World::new();
    let phone = world.phone().await;
    let mut shown = phone.core.online.security().map(own_link).boxed();
    let none = OwnLink {
        link: None,
        show_qr_code: false,
    };
    shows(&mut shown, none).await;
    phone.log_in(&world, "alice@mail.test").await;
    let link = loop {
        let now = shown.next().await.unwrap();
        if now.show_qr_code {
            break now.link.unwrap();
        }
    };
    let user_id = phone.core.user_id().unwrap();
    assert!(link.contains(&user_id) && link.contains('#'), "{link}");

    // A new phone cannot say who the account is before it has its keys.
    let new = world.phone().await;
    new.log_in(&world, "alice@mail.test").await;
    let states = new.security().filter(|now| {
        let is_known = now.encryption != EncryptionState::Unknown;
        std::future::ready(is_known)
    });
    let now = states.boxed().next().await.unwrap();
    assert_eq!(now.encryption, EncryptionState::NotHeld);
    let api = SecurityApi::new(new.core.clone());
    let refused = api.set_recovery(PASSWORD.to_owned()).await.unwrap_err();
    assert_eq!(refused.code, identity_codes::CROSS_SIGNING_NOT_HELD);
}

/// Waits until this phone has other keys than those of `before`, and gives
/// the link of the account that goes with them.
async fn another_link(phone: &Phone, before: &str) -> String {
    let links = phone.core.online.security().map(own_link);
    let links = links.filter_map(async |now| now.link.filter(|link| now.show_qr_code && link != before));
    pin!(links).next().await.unwrap()
}

#[tokio::test]
async fn the_app_starts_over_with_new_keys() {
    let world = World::new();
    let phone = world.phone().await;
    let api = SecurityApi::new(phone.core.clone());
    let start = async |secret: Option<&str>| api.reset_identity(secret.map(str::to_owned)).await;
    let refused = async |secret| start(secret).await.err().unwrap().code;
    assert_eq!(refused(Some(PASSWORD)).await, codes::NO_SESSION);
    phone.log_in(&world, "alice@mail.test").await;
    let before = another_link(&phone, "").await;
    api.set_recovery(PASSWORD.to_owned()).await.unwrap();
    assert_eq!(refused(None).await, codes::INVALID_INPUT);
    let weak = refused(Some("123456789012")).await;
    assert_eq!(weak, usir_security::backup::codes::PASSWORD_WEAK);
    assert_eq!(refused(Some(PASSWORD)).await, identity_codes::RECOVERY_SECRET_REUSED);

    let reauth = start(Some(&api.generate_recovery_key())).await.unwrap().unwrap();
    verify(&world, &reauth).await;
    another_link(&phone, &before).await;
    let safe = SecurityState {
        encryption: EncryptionState::Ready,
        recovery: RecoveryState::Key,
        ..nobody()
    };
    shows(&mut phone.security(), safe).await;

    // The key of a key identity signs, and opens the new keys as well.
    let phone = world.phone().await;
    phone.sign_up().await;
    let before = another_link(&phone, "").await;
    let api = SecurityApi::new(phone.core.clone());
    assert!(api.reset_identity(None).await.unwrap().is_none());
    another_link(&phone, &before).await;
}

#[tokio::test]
async fn the_app_lists_the_devices_and_removes_one() {
    let world = World::new();
    let phone = world.phone().await;
    let api = SecurityApi::new(phone.core.clone());
    assert_eq!(api.devices().await.unwrap_err().code, codes::NO_SESSION);
    phone.log_in(&world, "alice@mail.test").await;
    let ready = |now: &SecurityState| now.encryption == EncryptionState::Ready;
    phone.security().any(|now| std::future::ready(ready(&now))).await;

    let new = world.phone().await;
    new.log_in(&world, "alice@mail.test").await;
    let user = phone.core.account.state().account.unwrap().user_id;
    let [here, there] = [&phone, &new].map(|phone| phone.core.account.state().login.unwrap().device_id);
    let seen = Some(Timestamp::from_millis(7));
    world
        .matrix
        .describe_device(&user, &there, Some("Android"), seen)
        .unwrap();
    let expected = [
        AccountDevice {
            device_id: here.as_str().to_owned(),
            name: None,
            this_phone: true,
            taking_over: false,
            verified: true,
            last_seen_at_ms: None,
        },
        AccountDevice {
            device_id: there.as_str().to_owned(),
            name: Some("Android".to_owned()),
            this_phone: false,
            taking_over: true,
            verified: false,
            last_seen_at_ms: Some(7),
        },
    ];
    assert_eq!(api.devices().await.unwrap(), expected);

    // The user has not logged in on another phone: somebody else has.
    let remove = async |device: &DeviceId| api.remove_device(device.as_str().to_owned()).await;
    assert_eq!(remove(&here).await.err().unwrap().code, codes::INVALID_INPUT);
    let reauth = remove(&there).await.unwrap().unwrap();
    verify(&world, &reauth).await;
    assert_eq!(api.devices().await.unwrap(), expected[..1]);
    assert_eq!(remove(&there).await.err().unwrap().code, codes::NOT_FOUND);
}
