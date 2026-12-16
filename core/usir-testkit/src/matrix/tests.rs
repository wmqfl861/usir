// SPDX-License-Identifier: AGPL-3.0-only

//! The conformance suite against `FakeMatrix`, and tests of its controls.

use futures::executor::block_on;
use serde_json::json;
use usir_types::ErrorKind;

use super::conformance::{MatrixHarness, TestAccount, sync_until};
use super::*;

crate::matrix_conformance_tests!(FakeMatrixHarness::new());

/// `alice` and `bob` with cross-signing in an encrypted room, both joined.
fn room_with_two() -> (FakeMatrixHarness, TestAccount, TestAccount, RoomId) {
    let harness = FakeMatrixHarness::new();
    block_on(async {
        let alice = harness.new_account().await;
        let bob = harness.new_account().await;
        alice.crypto.bootstrap_cross_signing().await.unwrap();
        bob.crypto.bootstrap_cross_signing().await.unwrap();
        let room = alice
            .matrix
            .create_room(CreateRoom {
                invite: vec![bob.user_id.clone()],
                ..Default::default()
            })
            .await
            .unwrap();
        bob.matrix.join(&room).await.unwrap();
        (harness, alice, bob, room)
    })
}

fn timeline(account: &TestAccount) -> Vec<RoomEvent> {
    block_on(account.matrix.sync_once(Duration::ZERO))
        .unwrap()
        .into_iter()
        .filter_map(|item| match item {
            SyncItem::Timeline(event) => Some(event),
            _ => None,
        })
        .collect()
}

fn find(events: &[RoomEvent], event_id: &EventId) -> RoomEvent {
    events
        .iter()
        .find(|e| e.event_id == *event_id)
        .cloned()
        .expect("the event arrived")
}

fn send(account: &TestAccount, room: &RoomId, body: &str) -> EventId {
    block_on(
        account
            .matrix
            .send_message(room, "m.room.message", json!({ "msgtype": "m.text", "body": body })),
    )
    .unwrap()
}

#[test]
fn force_join_adds_a_member_without_invite() {
    let (harness, alice, _bob, room) = room_with_two();
    let carol = block_on(harness.new_account());
    block_on(carol.crypto.bootstrap_cross_signing()).unwrap();
    timeline(&alice);

    harness.server().force_join(&room, &carol.user_id).unwrap();
    let events = timeline(&alice);
    assert!(
        events
            .iter()
            .any(|e| e.state_key.as_deref() == Some(carol.user_id.as_str())
                && e.sender == carol.user_id
                && e.content["membership"] == "join")
    );

    // Without key recipient rules (WP3), the intruder can read new messages.
    let event = send(&alice, &room, "secret");
    let seen = find(&timeline(&carol), &event);
    assert!(matches!(seen.encryption, EventEncryption::Decrypted { .. }));
}

#[test]
fn withheld_member_cannot_decrypt() {
    let (harness, alice, bob, room) = room_with_two();
    harness.server().withhold_room_keys(&room, &bob.user_id).unwrap();
    timeline(&bob);
    let event = send(&alice, &room, "not for bob");
    let seen = find(&timeline(&bob), &event);
    assert_eq!(seen.encryption, EventEncryption::UnableToDecrypt);
    assert_eq!(seen.event_type, "m.room.encrypted");
    assert!(seen.content.get("body").is_none());

    // Alice's own device still reads it.
    let own = find(&timeline(&alice), &event);
    assert_eq!(own.content["body"], "not for bob");
}

#[test]
fn unsigned_devices_get_no_keys() {
    let harness = FakeMatrixHarness::new();
    let (alice, bob) = block_on(async { (harness.new_account().await, harness.new_account().await) });
    block_on(alice.crypto.bootstrap_cross_signing()).unwrap();
    let room = block_on(alice.matrix.create_room(CreateRoom {
        invite: vec![bob.user_id.clone()],
        ..Default::default()
    }))
    .unwrap();
    block_on(bob.matrix.join(&room)).unwrap();
    timeline(&bob);
    let event = send(&alice, &room, "bob never set up cross-signing");
    assert_eq!(
        find(&timeline(&bob), &event).encryption,
        EventEncryption::UnableToDecrypt
    );

    let target = DeviceTarget {
        user_id: bob.user_id.clone(),
        device_id: bob.device_id(),
    };
    let report = block_on(
        alice
            .matrix
            .send_to_device("org.usir.test.ping", std::slice::from_ref(&target), json!({})),
    )
    .unwrap();
    assert_eq!(report.failed, [target]);
}

#[test]
fn second_device_needs_verification() {
    let harness = FakeMatrixHarness::new();
    let alice = block_on(harness.new_account());
    block_on(alice.crypto.bootstrap_cross_signing()).unwrap();
    let localpart = alice.user_id.localpart().unwrap().to_owned();
    let second = TestAccount::new(Arc::new(block_on(harness.server().logged_in_client(&localpart))));

    block_on(second.crypto.bootstrap_cross_signing()).unwrap();
    let status = block_on(second.crypto.own_cross_signing()).unwrap();
    assert_eq!(
        status.master_key,
        block_on(alice.crypto.own_cross_signing()).unwrap().master_key
    );
    assert!(!status.has_private_keys);
    assert!(!status.device_signed);
}

#[test]
fn replaced_identity_shows_the_impostor() {
    let (harness, alice, bob, room) = room_with_two();
    let old_key = block_on(alice.crypto.peer_cross_signing(&bob.user_id))
        .unwrap()
        .master_key;
    let impostor = TestAccount::new(Arc::new(harness.server().replace_identity(&bob.user_id).unwrap()));

    let peer = block_on(alice.crypto.peer_cross_signing(&bob.user_id)).unwrap();
    assert_ne!(peer.master_key, old_key);
    let devices = block_on(alice.matrix.devices(&bob.user_id)).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].device_id, impostor.device_id());
    assert!(devices[0].cross_signed);

    // Without key recipient rules (WP3), the impostor reads new messages and
    // bob's real device does not.
    timeline(&bob);
    let event = send(&alice, &room, "who reads this");
    assert!(matches!(
        find(&timeline(&impostor), &event).encryption,
        EventEncryption::Decrypted { .. }
    ));
    assert_eq!(
        find(&timeline(&bob), &event).encryption,
        EventEncryption::UnableToDecrypt
    );
    let own = block_on(bob.crypto.own_cross_signing()).unwrap();
    assert!(!own.has_private_keys && !own.device_signed);
}

#[test]
fn server_changes_and_deletes_account_data() {
    let (harness, _alice, bob, room) = room_with_two();
    block_on(
        bob.matrix
            .set_room_account_data(&room, "org.usir.dm.peer", json!({ "v": 1 })),
    )
    .unwrap();
    timeline(&bob);

    harness
        .server()
        .set_room_account_data(&bob.user_id, &room, "org.usir.dm.peer", Some(json!({ "v": 666 })))
        .unwrap();
    let changed = block_on(sync_until(
        harness_ref(&harness),
        &bob,
        "the change",
        |item| match item {
            SyncItem::RoomAccountData { content, .. } => Some(content.clone()),
            _ => None,
        },
    ));
    assert_eq!(changed, json!({ "v": 666 }));
    assert_eq!(
        block_on(bob.matrix.room_account_data(&room, "org.usir.dm.peer")).unwrap(),
        Some(json!({ "v": 666 }))
    );

    harness
        .server()
        .set_room_account_data(&bob.user_id, &room, "org.usir.dm.peer", None)
        .unwrap();
    assert_eq!(
        block_on(bob.matrix.room_account_data(&room, "org.usir.dm.peer")).unwrap(),
        None
    );
}

fn harness_ref(harness: &FakeMatrixHarness) -> &dyn MatrixHarness {
    harness
}

#[test]
fn sessions_and_errors() {
    let server = FakeMatrix::new("fake.usir.test");
    let client = server.client();
    let not_logged_in = block_on(client.sync_once(Duration::ZERO)).unwrap_err();
    assert_eq!(not_logged_in.kind, ErrorKind::Unauthorized);
    let unknown = DeviceId::new("FAKEAAAAAAAAAAAA");
    assert_eq!(
        block_on(client.login_with_token("bogus", &unknown)).unwrap_err().kind,
        ErrorKind::Forbidden
    );

    let login = server.login_token("dave");
    let session = block_on(client.login_with_token(&login.login_token, &login.device_id)).unwrap();
    assert_eq!(session.user_id, login.user_id);
    assert_eq!(session.device_id, login.device_id);
    assert_eq!(
        block_on(server.client().login_with_token(&login.login_token, &login.device_id))
            .unwrap_err()
            .kind,
        ErrorKind::Forbidden
    );

    // Like the login check: only with the device ID the token was issued
    // for, and the token is used up either way.
    let other = server.login_token("dave");
    let refused = block_on(server.client().login_with_token(&other.login_token, &login.device_id)).unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
    assert_eq!(refused.code, usir_types::error_codes::USIR_AUTH_LOGIN_NOT_ALLOWED);
    assert!(block_on(server.client().login_with_token(&other.login_token, &other.device_id)).is_err());
    assert!(
        other
            .device_id
            .as_str()
            .bytes()
            .all(|b| b.is_ascii_uppercase() || (b'2'..=b'7').contains(&b))
            && other.device_id.as_str().len() == 16,
        "device IDs look like the ones the login check hands out"
    );

    let restored = server.client();
    block_on(restored.restore_session(session.clone())).unwrap();
    assert_eq!(restored.session(), Some(session.clone()));
    let mut forged = session;
    forged.access_token = "forged".into();
    assert_eq!(
        block_on(server.client().restore_session(forged)).unwrap_err().kind,
        ErrorKind::Unauthorized
    );

    let room = block_on(client.create_room(CreateRoom::default())).unwrap();
    let stranger = block_on(server.logged_in_client("erin"));
    assert_eq!(block_on(stranger.join(&room)).unwrap_err().kind, ErrorKind::Forbidden);
    assert_eq!(
        block_on(stranger.state(&room, "m.room.create", "")).unwrap_err().kind,
        ErrorKind::Forbidden
    );
    let missing = RoomId::new("!missing:fake.usir.test");
    assert_eq!(
        block_on(client.send_message(&missing, "m.room.message", json!({})))
            .unwrap_err()
            .kind,
        ErrorKind::NotFound
    );
}

#[test]
fn new_devices_start_with_pending_invites() {
    let server = FakeMatrix::new("fake.usir.test");
    let alice = block_on(server.logged_in_client("alice"));
    let bob_id = server.login_token("bob").user_id;
    let room = block_on(alice.create_room(CreateRoom {
        invite: vec![bob_id],
        is_direct: true,
        ..Default::default()
    }))
    .unwrap();
    let bob = block_on(server.logged_in_client("bob"));
    let items = block_on(bob.sync_once(Duration::ZERO)).unwrap();
    let alice_id = alice.session().unwrap().user_id;
    assert_eq!(
        items,
        [SyncItem::Invited {
            room_id: room.clone(),
            inviter: Some(alice_id)
        }]
    );

    let invite = block_on(alice.sync_once(Duration::ZERO))
        .unwrap()
        .into_iter()
        .find_map(|item| match item {
            SyncItem::Timeline(e) if e.content["membership"] == "invite" => Some(e),
            _ => None,
        })
        .unwrap();
    assert_eq!(invite.content["is_direct"], true);
}
