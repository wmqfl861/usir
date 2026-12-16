// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix conformance suite: [`FakeMatrix`](super::FakeMatrix) and the
//! real client in `usir-matrix` must behave the same. The real side runs it
//! against a local Synapse (`cargo test --workspace --features usir-matrix/devserver --test devserver`).
//!
//! Run it with [`matrix_conformance_tests!`](crate::matrix_conformance_tests)
//! and a [`MatrixHarness`]. Every case creates its own accounts, so cases
//! can run in parallel against one server. A new case is an `async fn` here
//! plus its name in the macro.
//!
//! The cases only look for the items they expect and never assume the exact
//! sequence of a sync: a real server sends more state events than the fake.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::{FutureExt, StreamExt};
use serde_json::json;
use usir_types::matrix::{CreateRoom, DeviceTarget, EventEncryption, RoomEvent, StateEvent, SyncItem, ToDeviceEvent};
use usir_types::{CryptoGateway, DeviceId, EventId, MatrixGateway, RoomId, UserId};

/// One logged-in device of a test account.
pub struct TestAccount {
    /// The account.
    pub user_id: UserId,
    /// Its device as a [`MatrixGateway`].
    pub matrix: Arc<dyn MatrixGateway>,
    /// The same device as a [`CryptoGateway`].
    pub crypto: Arc<dyn CryptoGateway>,
}

impl TestAccount {
    /// Wraps a logged-in client.
    pub fn new<C: MatrixGateway + CryptoGateway + 'static>(client: Arc<C>) -> Self {
        let user_id = client.session().expect("the test account is logged in").user_id;
        Self {
            user_id,
            matrix: client.clone(),
            crypto: client,
        }
    }

    /// The device ID of the session.
    pub fn device_id(&self) -> DeviceId {
        self.matrix.session().expect("the test account is logged in").device_id
    }
}

/// What a conformance run needs from the implementation under test.
#[async_trait]
pub trait MatrixHarness: Send + Sync {
    /// A new account with a fresh random name, logged in on a new device,
    /// without cross-signing.
    async fn new_account(&self) -> TestAccount;

    /// How long one sync may wait for news.
    fn sync_timeout(&self) -> Duration {
        Duration::ZERO
    }

    /// How many syncs to try before a case gives up waiting for an item.
    fn max_syncs(&self) -> usize {
        10
    }

    /// Optional check that the server stores `event` only as ciphertext:
    /// `plaintext` appears nowhere in it. The real side fetches it from the
    /// server as `reader`.
    async fn check_room_event_encrypted(
        &self,
        _reader: &TestAccount,
        _room: &RoomId,
        _event: &EventId,
        _plaintext: &str,
    ) {
    }

    /// Optional check that the to-device messages waiting for `receiver` are
    /// only ciphertext: neither `event_type` nor `plaintext` appears in them.
    /// Called before the receiver syncs.
    async fn check_to_device_encrypted(&self, _receiver: &TestAccount, _event_type: &str, _plaintext: &str) {}
}

/// Turns every case of the Matrix conformance suite into a `#[test]`.
/// The argument is an expression that creates a [`MatrixHarness`].
#[macro_export]
macro_rules! matrix_conformance_tests {
    ($harness:expr) => {
        $crate::matrix_conformance_tests!(@cases $harness;
            login_gives_a_session,
            cross_signing_is_set_up_once,
            peers_see_the_master_key,
            encrypted_room_messages_both_ways,
            encrypted_to_device_messages_both_ways,
            to_device_to_unknown_devices_fails,
            state_events_and_room_account_data,
            leaving_is_seen_by_members,
        );
    };
    (@cases $harness:expr; $($case:ident),* $(,)?) => {
        $(
            #[test]
            fn $case() {
                $crate::block_on(async {
                    let harness = $harness;
                    $crate::matrix::conformance::$case(&harness).await;
                });
            }
        )*
    };
}

/// Syncs `account` until `find` picks an item, and returns it.
pub async fn sync_until<T>(
    harness: &dyn MatrixHarness,
    account: &TestAccount,
    what: &str,
    mut find: impl FnMut(&SyncItem) -> Option<T>,
) -> T {
    for _ in 0..harness.max_syncs() {
        let items = account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        if let Some(found) = items.iter().find_map(&mut find) {
            return found;
        }
    }
    panic!(
        "{} did not see {what} in {} syncs",
        account.user_id,
        harness.max_syncs()
    );
}

fn timeline_event(item: &SyncItem, event: &EventId) -> Option<RoomEvent> {
    match item {
        SyncItem::Timeline(found) if found.event_id == *event => Some(found.clone()),
        _ => None,
    }
}

fn membership_event(item: &SyncItem, room: &RoomId, user: &UserId, membership: &str) -> Option<()> {
    match item {
        SyncItem::Timeline(event)
            if event.room_id == *room
                && event.event_type == "m.room.member"
                && event.state_key.as_deref() == Some(user.as_str())
                && event.content["membership"] == membership =>
        {
            Some(())
        }
        _ => None,
    }
}

fn to_device(item: &SyncItem, event_type: &str) -> Option<ToDeviceEvent> {
    match item {
        SyncItem::ToDevice(event) if event.event_type == event_type => Some(event.clone()),
        _ => None,
    }
}

/// Two accounts with cross-signing, `bob` invited by `alice` into a new
/// encrypted room and joined; `alice` has seen the join.
async fn shared_encrypted_room(harness: &dyn MatrixHarness) -> (TestAccount, TestAccount, RoomId) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    alice
        .crypto
        .bootstrap_cross_signing()
        .await
        .expect("alice sets up cross-signing");
    bob.crypto
        .bootstrap_cross_signing()
        .await
        .expect("bob sets up cross-signing");

    let request = CreateRoom {
        invite: vec![bob.user_id.clone()],
        ..CreateRoom::default()
    };
    let room = alice.matrix.create_room(request).await.expect("create room");
    sync_until(harness, &bob, "the invite", |item| match item {
        SyncItem::Invited { room_id, .. } if *room_id == room => Some(()),
        _ => None,
    })
    .await;
    bob.matrix.join(&room).await.expect("bob joins");
    sync_until(harness, &alice, "bob's join", |item| {
        membership_event(item, &room, &bob.user_id, "join")
    })
    .await;
    (alice, bob, room)
}

/// Logging in gives a session for the account, and syncing works.
pub async fn login_gives_a_session(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let session = alice.matrix.session().expect("session");
    assert_eq!(session.user_id, alice.user_id);
    assert!(!session.device_id.as_str().is_empty());
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
}

/// Setting up cross-signing signs this device; doing it again changes
/// nothing.
pub async fn cross_signing_is_set_up_once(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let before = alice.crypto.own_cross_signing().await.expect("status before");
    assert_eq!(before.master_key, None);
    assert!(!before.device_signed);

    alice.crypto.bootstrap_cross_signing().await.expect("set up");
    let after = alice.crypto.own_cross_signing().await.expect("status after");
    assert!(after.master_key.is_some());
    assert!(after.has_private_keys);
    assert!(after.device_signed);

    alice.crypto.bootstrap_cross_signing().await.expect("set up again");
    let again = alice.crypto.own_cross_signing().await.expect("status again");
    assert_eq!(again.master_key, after.master_key);
}

/// Another account sees the current master key, unverified.
pub async fn peers_see_the_master_key(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let none = bob
        .crypto
        .peer_cross_signing(&alice.user_id)
        .await
        .expect("alice before");
    assert_eq!(none.master_key, None);

    alice.crypto.bootstrap_cross_signing().await.expect("set up");
    let own = alice.crypto.own_cross_signing().await.expect("own status");
    let seen = bob
        .crypto
        .peer_cross_signing(&alice.user_id)
        .await
        .expect("alice after");
    assert_eq!(seen.master_key, own.master_key);
    assert!(!seen.verified);
}

/// G0 item 4, room part: an encrypted message each way, decrypted on the
/// other side and stored on the server only as ciphertext.
pub async fn encrypted_room_messages_both_ways(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let encryption = alice
        .matrix
        .state(&room, "m.room.encryption", "")
        .await
        .expect("state")
        .expect("encrypted");
    assert_eq!(encryption["algorithm"], "m.megolm.v1.aes-sha2");

    let mut bob_items = bob.matrix.subscribe();
    let body = json!({ "msgtype": "m.text", "body": "hello from alice" });
    let event = alice
        .matrix
        .send_message(&room, "m.room.message", body.clone())
        .await
        .expect("alice sends");
    harness
        .check_room_event_encrypted(&alice, &room, &event, "hello from alice")
        .await;
    let got = sync_until(harness, &bob, "alice's message", |item| timeline_event(item, &event)).await;
    assert_eq!(got.sender, alice.user_id);
    assert_eq!(got.event_type, "m.room.message");
    assert_eq!(got.content["body"], "hello from alice");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );

    // The sync also went to the subscription.
    let mut seen = false;
    while let Some(Some(item)) = bob_items.next().now_or_never() {
        seen |= timeline_event(&item, &event).is_some();
    }
    assert!(seen, "bob's subscription did not get alice's message");

    let reply = bob
        .matrix
        .send_message(
            &room,
            "m.room.message",
            json!({ "msgtype": "m.text", "body": "hello from bob" }),
        )
        .await
        .expect("bob sends");
    harness
        .check_room_event_encrypted(&bob, &room, &reply, "hello from bob")
        .await;
    let got = sync_until(harness, &alice, "bob's message", |item| timeline_event(item, &reply)).await;
    assert_eq!(got.content["body"], "hello from bob");
    assert!(
        matches!(got.encryption, EventEncryption::Decrypted { .. }),
        "{:?}",
        got.encryption
    );
}

/// G0 item 4, to-device part: an encrypted to-device message each way,
/// without a shared room.
pub async fn encrypted_to_device_messages_both_ways(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    alice
        .crypto
        .bootstrap_cross_signing()
        .await
        .expect("alice sets up cross-signing");
    bob.crypto
        .bootstrap_cross_signing()
        .await
        .expect("bob sets up cross-signing");

    for (from, to, n) in [(&alice, &bob, 1), (&bob, &alice, 2)] {
        let devices = from.matrix.devices(&to.user_id).await.expect("devices");
        let device = devices
            .iter()
            .find(|d| d.device_id == to.device_id())
            .expect("the peer's device is listed");
        assert!(device.cross_signed, "the peer's device is cross-signed");

        let target = DeviceTarget {
            user_id: to.user_id.clone(),
            device_id: to.device_id(),
        };
        let text = format!("to-device ping number {n}");
        let report = from
            .matrix
            .send_to_device("org.usir.test.ping", &[target], json!({ "n": n, "text": text }))
            .await
            .expect("send to-device");
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        harness.check_to_device_encrypted(to, "org.usir.test.ping", &text).await;

        let got = sync_until(harness, to, "the to-device message", |item| {
            to_device(item, "org.usir.test.ping")
        })
        .await;
        assert_eq!(got.sender, from.user_id);
        assert_eq!(got.content["n"], n);
        assert_eq!(got.content["text"], text.as_str());
        assert_eq!(got.sender_device, Some(from.device_id()));
    }
}

/// A to-device message to a device that does not exist is reported, not
/// sent.
pub async fn to_device_to_unknown_devices_fails(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    alice.crypto.bootstrap_cross_signing().await.expect("set up");
    let target = DeviceTarget {
        user_id: bob.user_id.clone(),
        device_id: DeviceId::new("NOSUCHDEVICE"),
    };
    let report = alice
        .matrix
        .send_to_device("org.usir.test.ping", std::slice::from_ref(&target), json!({}))
        .await
        .expect("send to-device");
    assert_eq!(report.failed, [target]);
}

/// Custom state events and room account data, read back after a sync.
pub async fn state_events_and_room_account_data(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let request = CreateRoom {
        name: Some("conformance".into()),
        ..CreateRoom::default()
    };
    let room = alice.matrix.create_room(request).await.expect("create room");

    let event = alice
        .matrix
        .send_state(
            &room,
            StateEvent::with_key("org.usir.test.state", "k", json!({ "v": 1 })),
        )
        .await
        .expect("send state");
    let got = sync_until(harness, &alice, "the state event", |item| timeline_event(item, &event)).await;
    assert_eq!(got.state_key.as_deref(), Some("k"));
    assert_eq!(got.encryption, EventEncryption::Plain);
    assert_eq!(
        alice
            .matrix
            .state(&room, "org.usir.test.state", "k")
            .await
            .expect("state"),
        Some(json!({ "v": 1 }))
    );
    assert_eq!(
        alice
            .matrix
            .state(&room, "org.usir.test.state", "other")
            .await
            .expect("state"),
        None
    );
    let name = alice
        .matrix
        .state(&room, "m.room.name", "")
        .await
        .expect("name")
        .expect("has a name");
    assert_eq!(name["name"], "conformance");

    alice
        .matrix
        .set_room_account_data(&room, "org.usir.test.data", json!({ "x": 2 }))
        .await
        .expect("set data");
    sync_until(harness, &alice, "the account data", |item| match item {
        SyncItem::RoomAccountData {
            room_id,
            event_type,
            content,
        } if *room_id == room && event_type == "org.usir.test.data" => Some(content.clone()),
        _ => None,
    })
    .await;
    let data = alice
        .matrix
        .room_account_data(&room, "org.usir.test.data")
        .await
        .expect("read data");
    assert_eq!(data, Some(json!({ "x": 2 })));
    assert_eq!(
        alice
            .matrix
            .room_account_data(&room, "org.usir.test.none")
            .await
            .expect("read none"),
        None
    );
}

/// When a member leaves, the others see the leave event.
pub async fn leaving_is_seen_by_members(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    bob.matrix.leave(&room).await.expect("bob leaves");
    sync_until(harness, &alice, "bob's leave", |item| {
        membership_event(item, &room, &bob.user_id, "leave")
    })
    .await;
}
