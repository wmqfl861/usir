// SPDX-License-Identifier: AGPL-3.0-only

//! The cases about logging out another device of the account.

use std::collections::BTreeSet;

use usir_types::ErrorKind;
use usir_types::crypto::ReauthCredential;
use usir_types::matrix::{DeviceRemoval, codes};

use super::MatrixHarness;

/// Another device is logged out once the user has passed a second
/// verification for the session that the server gave for just that. Until
/// then nothing happens, and nothing tells whether there is such a device.
/// When the answer got lost, the same request does it once more.
pub async fn another_device_is_logged_out_after_a_second_verification(harness: &dyn MatrixHarness) {
    let alice = harness.new_reauth_account().await;
    let lost = harness.new_device(&alice).await;
    let listed = async || {
        let devices = alice.matrix.logged_in_devices().await.expect("the devices");
        BTreeSet::from_iter(devices.into_iter().map(|device| device.device_id))
    };
    let ask = async || match alice.matrix.remove_device(&lost.device_id()).await.expect("ask") {
        DeviceRemoval::NeedsReauth { uia_session } => uia_session,
        DeviceRemoval::Done => panic!("logging out another device needs a second verification"),
    };
    let finish = async |uia_session: &str, credential: &ReauthCredential| {
        let device = lost.device_id();
        alice
            .matrix
            .finish_device_removal(&device, uia_session, credential)
            .await
    };

    let (earlier, later) = (ask().await, ask().await);
    assert_ne!(earlier, later);
    let made_up = ReauthCredential::new("not a credential".to_owned());
    let of_earlier = harness.reauth_credential(&alice, &earlier).await;
    for (credential, what) in [(&made_up, "a made-up one"), (&of_earlier, "one of the earlier session")] {
        let refused = finish(&later, credential).await.expect_err(what);
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::Forbidden, codes::REAUTH_REFUSED)
        );
    }
    assert_eq!(listed().await, BTreeSet::from([alice.device_id(), lost.device_id()]));

    let credential = harness.reauth_credential(&alice, &later).await;
    for time in ["the first time", "after a lost answer"] {
        finish(&later, &credential).await.expect(time);
        assert_eq!(listed().await, BTreeSet::from([alice.device_id()]), "{time}");
    }
    let over = lost.matrix.sync_once(harness.sync_timeout()).await;
    assert!(over.expect_err("logged out").is_login_over());
    ask().await;
}
