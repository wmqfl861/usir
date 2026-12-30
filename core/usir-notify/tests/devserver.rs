// SPDX-License-Identifier: AGPL-3.0-only

//! Push on the local development server, from the registration to what reaches
//! the push gateway, which is a stand-in there.

use std::time::Duration;

use serde_json::{Value, json};
use tempfile::TempDir;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_notify::push::{Gateway, PushTarget, keep, pusher};
use usir_testkit::block_on;
use usir_testkit::devlogin::{DevClock, DevServer, PUSH_GATEWAY};
use usir_testkit::platform::MemorySecretStore;
use usir_types::matrix::{CreateRoom, KeyRule, SyncItem};
use usir_types::push::Pusher;
use usir_types::{Clock, DeviceId, EventId, MatrixGateway, RoomId, UserId};

/// A phone with a new account.
struct Phone {
    client: MatrixClient,
    user: UserId,
    device: DeviceId,
    _stores: TempDir,
}

async fn phone(server: &DevServer) -> Phone {
    let stores = tempfile::tempdir().expect("a directory");
    let config = MatrixConfig::new(server.homeserver_url(), stores.path());
    let client = MatrixClient::new(config, &[7; 32]).await.expect("open the client");
    let login = server.login().await.expect("a login token");
    let session = client.login_with_token(&login.login_token, &login.device_id);
    let session = session.await.expect("log in");
    Phone {
        client,
        user: session.user_id,
        device: session.device_id,
        _stores: stores,
    }
}

async fn say(phone: &Phone, room: &RoomId, text: &str) -> EventId {
    let content = json!({ "msgtype": "m.text", "body": text });
    let sent = phone.client.send_message(room, "m.room.message", content);
    sent.await.expect("send")
}

/// Syncs until `event` has come. By then the server is through with it, and
/// with everything that it began to write before, in any room.
async fn seen(phone: &Phone, event: &EventId) {
    for _ in 0..10 {
        let items = phone.client.sync_once(Duration::from_secs(5)).await.expect("sync");
        let is_it = |item: &SyncItem| matches!(item, SyncItem::Timeline(it) if it.event_id == *event);
        if items.iter().any(is_it) {
            return;
        }
    }
    panic!("the message has not come");
}

/// The signal about `event`, once it has reached the gateway, and all others
/// before it.
async fn signals_until(server: &DevServer, pushkey: &str, event: &EventId) -> Vec<Value> {
    for _ in 0..100 {
        let signals = server.pushes(pushkey).await.expect("ask the stand-in");
        if signals.iter().any(|signal| signal["event_id"] == event.as_str()) {
            return signals;
        }
        DevClock.sleep(Duration::from_millis(100)).await;
    }
    panic!("no signal for the message");
}

/// The gateway learns the room and the event and where to send, but nothing of
/// the message, who wrote it or how much is unread. Without a registration it
/// learns nothing.
#[test]
fn signals_name_the_event_and_nothing_else() {
    block_on(async {
        let server = DevServer::from_env();
        let alice = phone(&server).await;
        let bob = phone(&server).await;

        let target = PushTarget::WebPush {
            endpoint: "https://ntfy.sh/upExample".to_owned(),
        };
        let gateway = Gateway {
            url: PUSH_GATEWAY.to_owned(),
            ..Gateway::default()
        };
        let wanted = pusher(&gateway, &bob.device, &target, &MemorySecretStore::new()).await;
        let wanted: Pusher = wanted.expect("a registration");
        let register = async |wanted| keep(&bob.client, &bob.device, wanted).await.expect("tell the server");
        register(Some(&wanted)).await;

        let room = CreateRoom {
            encrypted: false,
            invite: vec![bob.user.clone()],
            ..CreateRoom::default()
        };
        let room = alice.client.create_room(room).await.expect("create a room");
        bob.client.join(&room).await.expect("join it");
        let rule = KeyRule::Unencrypted;
        alice.client.set_key_rule(&room, rule).await.expect("set the rule");

        let first = say(&alice, &room, "first").await;
        let signals = signals_until(&server, &wanted.pushkey, &first).await;
        let signal = signals.last().expect("a signal");
        let mut data = wanted.data.clone();
        data.remove("url");
        let device = &signal["devices"][0];
        assert_eq!(
            *signal,
            json!({
                "event_id": first.as_str(),
                "room_id": room.as_str(),
                "prio": "high",
                "devices": [{
                    "app_id": wanted.app_id,
                    "pushkey": wanted.pushkey,
                    "pushkey_ts": device["pushkey_ts"],
                    "data": data,
                }],
            })
        );

        register(None).await;
        let missed = say(&alice, &room, "second").await;
        // A registration begins after everything that the server is through
        // with. While it still writes something older, that is less.
        seen(&bob, &missed).await;
        register(Some(&wanted)).await;
        let third = say(&alice, &room, "third").await;
        let signals = signals_until(&server, &wanted.pushkey, &third).await;
        assert!(signals.iter().all(|signal| signal["event_id"] != missed.as_str()));
    });
}
