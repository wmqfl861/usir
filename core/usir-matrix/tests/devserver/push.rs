// SPDX-License-Identifier: AGPL-3.0-only

//! `MatrixPushers` on a real server: a phone whose app is closed sees and
//! changes the same registrations as the app. What those do is in the shared
//! tests, which go by way of the app's client.

use usir_matrix::MatrixPushers;
use usir_types::Pushers;
use usir_types::push::Pusher;

use super::*;

/// A registration of the device of `account` as the app makes it.
fn pusher(account: &TestAccount) -> Pusher {
    let data = json!({
        "url": "https://push.usir.test/_matrix/push/v1/notify",
        "format": "event_id_only",
        "org.matrix.msc4076.disable_badge_count": true,
        "endpoint": "https://service.usir.test/phone",
        "auth": "c2VjcmV0",
        "events_only": true,
    });
    Pusher {
        app_id: "org.usir.app.android".to_owned(),
        pushkey: format!("{} \"phone\"", account.user_id),
        app_display_name: "U社".to_owned(),
        device_display_name: "Android".to_owned(),
        profile_tag: Some(account.device_id().to_string()),
        lang: "en".to_owned(),
        data: data.as_object().expect("an object").clone(),
    }
}

#[test]
fn a_phone_registers_while_its_app_is_closed() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let account = harness.new_account().await;
        let homeserver = harness.homeserver_of(&account.user_id);
        let session = account.matrix.session().expect("a session");
        let app = &account.pushers;
        let closed = MatrixPushers::new(&homeserver, &session).expect("the closed app");
        assert_eq!(closed.pushers().await.expect("the list"), []);

        // The app registers, and its phone moves while it is closed.
        let mut phone = pusher(&account);
        app.set_pusher(&phone).await.expect("register");
        assert_eq!(closed.pushers().await.expect("the list"), [phone.clone()]);
        let moved = json!("https://service.usir.test/moved");
        phone.data.insert("endpoint".to_owned(), moved);
        closed.set_pusher(&phone).await.expect("register again");
        assert_eq!(app.pushers().await.expect("the list"), [phone.clone()]);

        for _ in 0..2 {
            let ended = closed.remove_pusher(&phone.app_id, &phone.pushkey).await;
            ended.expect("a second time, too");
            assert_eq!(app.pushers().await.expect("the list"), []);
        }

        let nowhere = Pusher {
            data: serde_json::Map::new(),
            ..phone.clone()
        };
        let refused = closed.set_pusher(&nowhere).await.expect_err("no push gateway");
        assert_eq!(refused.kind, ErrorKind::InvalidInput);

        account.matrix.log_out().await.expect("log out");
        for refused in [closed.pushers().await.map(drop), closed.set_pusher(&phone).await] {
            assert_eq!(refused.expect_err("logged out").kind, ErrorKind::Unauthorized);
        }
    });
}
