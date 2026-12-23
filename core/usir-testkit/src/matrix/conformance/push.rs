// SPDX-License-Identifier: AGPL-3.0-only

//! The account's registrations for push.

use serde_json::json;
use usir_types::push::Pusher;

use super::{MatrixHarness, TestAccount};

/// The registration of the device of `account` for one push service. Its push
/// key is new, as on every phone.
fn pusher(account: &TestAccount, app_id: &str) -> Pusher {
    let data = json!({
        "url": "https://push.usir.test/_matrix/push/v1/notify",
        "format": "event_id_only",
        "org.matrix.msc4076.disable_badge_count": true,
        "endpoint": "https://service.usir.test/phone",
        "events_only": true,
    });
    let device = account.device_id();
    Pusher {
        app_id: app_id.to_owned(),
        pushkey: format!("{} {device}", account.user_id),
        app_display_name: "U社".to_owned(),
        device_display_name: "Pixel".to_owned(),
        profile_tag: Some(device.to_string()),
        lang: "zh-Hans".to_owned(),
        data: data.as_object().expect("an object").clone(),
    }
}

async fn registered(account: &TestAccount) -> Vec<Pusher> {
    let mut pushers = account.pushers.pushers().await.expect("list the registrations");
    pushers.sort_by(|a, b| (&a.app_id, &a.pushkey).cmp(&(&b.app_id, &b.pushkey)));
    pushers
}

async fn register(account: &TestAccount, pusher: &Pusher) {
    account.pushers.set_pusher(pusher).await.expect("register for push");
}

/// Every device of the account sees every registration as it was made, a
/// second one with the same key replaces the first, and ending one leaves the
/// others.
pub async fn push_registrations_belong_to_the_account(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    let tablet = harness.new_device(&phone).await;
    assert_eq!(registered(&phone).await, []);

    let mut of_phone = pusher(&phone, "org.usir.app.android");
    let of_tablet = pusher(&tablet, "org.usir.app.unifiedpush");
    register(&phone, &of_phone).await;
    register(&tablet, &of_tablet).await;
    assert_eq!(registered(&tablet).await, [of_phone.clone(), of_tablet.clone()]);

    let moved = json!("https://service.usir.test/moved");
    of_phone.data.insert("endpoint".to_owned(), moved);
    of_phone.lang = "en".to_owned();
    register(&phone, &of_phone).await;
    assert_eq!(registered(&phone).await, [of_phone.clone(), of_tablet.clone()]);

    for _ in 0..2 {
        let ended = phone.pushers.remove_pusher(&of_phone.app_id, &of_phone.pushkey).await;
        ended.expect("a second time, too");
        assert_eq!(registered(&phone).await, std::slice::from_ref(&of_tablet));
    }
}

/// A phone that another account of the server registers gets no more signals
/// for the first one.
pub async fn phones_that_change_hands_are_registered_once(harness: &dyn MatrixHarness) {
    let before = harness.new_account().await;
    let after = harness.new_account().await;
    let phone = pusher(&before, "org.usir.app.android");
    register(&before, &phone).await;
    register(&after, &phone).await;
    assert_eq!(registered(&before).await, []);
    assert_eq!(registered(&after).await, [phone]);
}

/// What a device registered ends with its login, and what other devices of the
/// account did stays.
pub async fn push_ends_when_a_device_logs_out(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    let tablet = harness.new_device(&phone).await;
    register(&phone, &pusher(&phone, "org.usir.app.android")).await;
    let of_tablet = pusher(&tablet, "org.usir.app.android");
    register(&tablet, &of_tablet).await;
    phone.matrix.log_out().await.expect("log out");
    assert_eq!(registered(&tablet).await, [of_tablet]);
}
