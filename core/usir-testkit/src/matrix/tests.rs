// SPDX-License-Identifier: AGPL-3.0-only

//! The conformance suite against `FakeMatrix`, and tests of its controls.

use futures::FutureExt;
use futures::executor::block_on;
use serde_json::json;
use usir_types::ErrorKind;
use usir_types::key_rotation::KEY_ROTATION_SECRET;

use super::conformance::{MatrixHarness, TestAccount, sync_until};
use super::*;

mod cuts;

crate::matrix_conformance_tests!(FakeMatrixHarness::new());

/// `alice` and `bob` with cross-signing in an encrypted room, both joined,
/// each registered as the other's peer of a direct chat.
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
        for (me, peer) in [(&alice, &bob), (&bob, &alice)] {
            let master_key = me
                .crypto
                .peer_cross_signing(&peer.user_id)
                .await
                .unwrap()
                .master_key
                .unwrap();
            let rule = KeyRule::Direct {
                peer: peer.user_id.clone(),
                master_key,
            };
            me.matrix.set_key_rule(&room, rule).await.unwrap();
        }
        (harness, alice, bob, room)
    })
}

fn sync(account: &TestAccount) -> Vec<SyncItem> {
    block_on(account.matrix.sync_once(Duration::ZERO)).unwrap()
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
    let (harness, alice, bob, room) = room_with_two();
    let carol = block_on(harness.new_account());
    block_on(carol.crypto.bootstrap_cross_signing()).unwrap();
    timeline(&alice);

    harness.server().force_join(&room, &carol.user_id).unwrap();
    let members = block_on(alice.matrix.members(&room)).unwrap();
    assert!(members.contains(&Member {
        user_id: carol.user_id.clone(),
        membership: Membership::Join,
        display_name: None,
    }));
    // The direct chat hides the intruder's join and reports it once.
    let items = sync(&alice);
    assert!(
        !items
            .iter()
            .any(|item| matches!(item, SyncItem::Timeline(e) if e.sender == carol.user_id)),
        "{items:?}"
    );
    let extra = SyncItem::KeyRuleAlert(KeyRuleAlert::ExtraMember {
        room_id: room.clone(),
        user_id: carol.user_id.clone(),
        membership: Membership::Join,
    });
    assert_eq!(items.last(), Some(&extra));
    assert!(!sync(&alice).contains(&extra), "reported once");

    // The intruder reads nothing new; bob does.
    let event = send(&alice, &room, "secret");
    let seen = find(&timeline(&carol), &event);
    assert_eq!(seen.encryption, EventEncryption::UnableToDecrypt);
    assert_eq!(find(&timeline(&bob), &event).content["body"], "secret");

    // Setting the rule again reports the intruder again.
    let rule = block_on(async { alice.matrix.key_rule(&room) }).unwrap();
    block_on(alice.matrix.set_key_rule(&room, rule)).unwrap();
    assert!(sync(&alice).contains(&extra));
}

#[test]
fn key_rules_need_a_known_room_and_another_peer() {
    let (harness, alice, bob, room) = room_with_two();
    let stranger = block_on(harness.new_account());
    let rule = KeyRule::Direct {
        peer: alice.user_id.clone(),
        master_key: MasterKey::new("key"),
    };
    assert_eq!(
        block_on(stranger.matrix.set_key_rule(&room, rule.clone()))
            .unwrap_err()
            .kind,
        ErrorKind::NotFound
    );
    assert_eq!(
        block_on(alice.matrix.set_key_rule(&room, rule)).unwrap_err().kind,
        ErrorKind::InvalidInput
    );
    assert!(matches!(bob.matrix.key_rule(&room), Some(KeyRule::Direct { .. })));
    assert_eq!(stranger.matrix.key_rule(&room), None);
    assert_eq!(
        block_on(stranger.matrix.members(&room)).unwrap_err().kind,
        ErrorKind::NotFound
    );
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

/// Room keys can come after the messages that need them
/// (`FakeMatrix::delay_room_keys`).
#[test]
fn room_keys_come_late() {
    let (harness, alice, bob, room) = room_with_two();
    timeline(&bob);
    let mut keys = bob.matrix.room_keys();
    harness.server().delay_room_keys(&room, &bob.user_id).unwrap();
    let sent = send(&alice, &room, "ahead of its key");
    let sealed = find(&timeline(&bob), &sent);
    assert_eq!(sealed.encryption, EventEncryption::UnableToDecrypt);
    assert_eq!(block_on(bob.matrix.look_again(&sealed)), Ok(sealed.clone()));
    assert!(keys.next().now_or_never().is_none());

    harness.server().deliver_room_keys(&room, &bob.user_id).unwrap();
    let key = RoomKeyId::new(sealed.content["session_id"].as_str().unwrap());
    assert_eq!(keys.next().now_or_never(), Some(Some(vec![(room.clone(), key)])));
    let opened = block_on(bob.matrix.look_again(&sealed)).unwrap();
    assert_eq!(opened.content["body"], "ahead of its key");
    assert_eq!(block_on(bob.matrix.event(&room, &sent)), Ok(opened));

    let next = send(&alice, &room, "with the same key");
    assert_eq!(find(&timeline(&bob), &next).content["body"], "with the same key");
}

/// Whose key it is shows once the server says who the sender is
/// (`FakeMatrix::withhold_identity`).
#[test]
fn senders_are_named_late() {
    let harness = FakeMatrixHarness::new();
    let (alice, bob) = block_on(async { (harness.new_account().await, harness.new_account().await) });
    for account in [&alice, &bob] {
        block_on(account.crypto.bootstrap_cross_signing()).unwrap();
    }
    let room = block_on(alice.matrix.create_room(CreateRoom {
        invite: vec![bob.user_id.clone()],
        ..Default::default()
    }))
    .unwrap();
    block_on(bob.matrix.join(&room)).unwrap();
    sync(&alice);
    let rule = KeyRule::Community { space: room.clone() };
    block_on(alice.matrix.set_key_rule(&room, rule)).unwrap();
    harness.server().withhold_identity(&alice.user_id, true);
    let sent = send(&alice, &room, "from whom?");
    let read = find(&timeline(&bob), &sent);
    let EventEncryption::Decrypted {
        sender_device: Some(_),
        sender_master_key: None,
        room_key,
    } = &read.encryption
    else {
        panic!("{read:?}")
    };

    let mut keys = bob.matrix.room_keys();
    harness.server().withhold_identity(&alice.user_id, false);
    assert_eq!(block_on(bob.matrix.look_again(&read)), Ok(read.clone()));
    sync(&bob);
    let named = vec![(room.clone(), room_key.clone())];
    assert_eq!(keys.next().now_or_never(), Some(Some(named)));
    let now = block_on(bob.matrix.look_again(&read)).unwrap();
    assert_eq!(now.content, read.content);
    let alices = block_on(alice.crypto.own_cross_signing()).unwrap().master_key;
    assert!(alices.is_some());
    assert!(
        matches!(&now.encryption, EventEncryption::Decrypted { sender_master_key, .. } if *sender_master_key == alices),
        "{now:?}"
    );
    assert_eq!(block_on(bob.matrix.event(&room, &sent)), Ok(now));
}

/// The server of an account does not answer the one here, which has the keys
/// all the same of whoever is in a room with one of its own accounts
/// (`FakeMatrix::set_server_answers`).
#[test]
fn a_server_that_does_not_answer_can_be_played() {
    block_on(async {
        let harness = FakeMatrixHarness::new();
        let [alice, bob] = [harness.new_account().await, harness.new_account().await];
        for account in [&alice, &bob] {
            account.crypto.bootstrap_cross_signing().await.unwrap();
        }
        let theirs = bob.crypto.own_cross_signing().await.unwrap().master_key;
        assert!(theirs.is_some());
        let looks = async || {
            let fetched = alice.crypto.fetch_peer_cross_signing(&bob.user_id).await;
            let devices = alice.matrix.devices(&bob.user_id).await.map(|devices| devices.len());
            (fetched.map(|identity| identity.master_key), devices)
        };
        let server = harness.server();
        server.set_server_answers(&bob.user_id, false);
        let (fetched, devices) = looks().await;
        for refused in [fetched.map(drop), devices.map(drop)] {
            assert_eq!(refused.unwrap_err().code, matrix_codes::OTHER_SERVER_UNREACHABLE);
        }

        let room = alice.matrix.create_room(CreateRoom::default()).await.unwrap();
        server.force_join(&room, &bob.user_id).unwrap();
        assert_eq!(looks().await, (Ok(theirs.clone()), Ok(1)));
        bob.matrix.leave(&room).await.unwrap();
        assert!(looks().await.0.is_err());
        server.set_server_answers(&bob.user_id, true);
        assert_eq!(looks().await, (Ok(theirs), Ok(1)));
    });
}

/// Nobody hears that the hidden member is there until a device asks for the
/// whole list, as it does before a message or for whoever wants to know who
/// has left, and then they read along. The device has them from then on, also
/// when a later list leaves them out.
#[test]
fn hidden_members_come_with_the_whole_list() {
    let harness = FakeMatrixHarness::new();
    let [alice, bob, carol, dave, mallory] = [(); 5].map(|()| block_on(harness.new_account()));
    block_on(mallory.crypto.bootstrap_cross_signing()).unwrap();
    let room = block_on(alice.matrix.create_room(CreateRoom::default())).unwrap();
    let rule = KeyRule::Community { space: room.clone() };
    sync(&alice);
    block_on(alice.matrix.set_key_rule(&room, rule)).unwrap();
    let server = harness.server();
    server.hide_member(&room, &mallory.user_id).unwrap();
    server.force_join(&room, &mallory.user_id).unwrap();
    server.force_join(&room, &bob.user_id).unwrap();
    sync(&mallory);
    sync(&bob);

    let named = |events: Vec<RoomEvent>| events.into_iter().filter_map(|event| event.state_key);
    let has = |account: &TestAccount| {
        let listed = block_on(account.matrix.members(&room)).unwrap();
        listed.iter().any(|member| member.user_id == mallory.user_id)
    };
    let shown = sync(&alice).into_iter().filter_map(|item| match item {
        SyncItem::State(event) | SyncItem::Timeline(event) => event.state_key,
        _ => None,
    });
    assert_eq!(shown.collect::<Vec<_>>(), [bob.user_id.to_string()]);
    let state = block_on(alice.matrix.room_state(&room)).unwrap();
    assert!(!named(state).any(|user| user == mallory.user_id.as_str()));
    let own = |account: &TestAccount| {
        let user = mallory.user_id.as_str();
        block_on(account.matrix.state(&room, "m.room.member", user)).unwrap()
    };
    assert_eq!(own(&alice), None);
    assert!(own(&mallory).is_some() && has(&mallory) && !has(&alice));

    let event = send(&alice, &room, "for bob");
    let read = |event: &EventId| find(&timeline(&mallory), event).content["body"].clone();
    assert_eq!(read(&event), "for bob");
    assert!(has(&alice) && !has(&bob));
    assert_eq!((own(&alice), own(&bob)), (own(&mallory), None));
    let told = SyncItem::Members { room_id: room.clone() };
    assert_eq!(sync(&alice).last(), Some(&told));
    assert!(!sync(&alice).contains(&told), "once");

    server.leave_out_member(&room, &mallory.user_id).unwrap();
    for (account, invited) in [(&alice, &carol), (&bob, &dave)] {
        block_on(account.matrix.invite(&room, &invited.user_id)).unwrap();
        block_on(account.matrix.complete_members(&room)).unwrap();
        assert!(sync(account).contains(&told));
    }
    sync(&alice);
    assert!(has(&alice) && !has(&bob));
    assert_eq!(read(&send(&alice, &room, "for bob again")), "for bob again");
    let events = block_on(alice.matrix.state_events(&room, "m.room.member")).unwrap();
    let everybody = [&alice, &bob, &carol, &dave, &mallory].map(|account| account.user_id.to_string());
    assert_eq!(named(events).collect::<BTreeSet<_>>(), everybody.into());
}

/// A device that does not hear that a member went still has them until it asks
/// for the whole list.
#[test]
fn members_who_went_unseen_are_out_in_the_whole_list() {
    let harness = FakeMatrixHarness::new();
    let [alice, bob] = [(); 2].map(|()| block_on(harness.new_account()));
    let room = block_on(alice.matrix.create_room(CreateRoom::default())).unwrap();
    let (server, his) = (harness.server(), bob.user_id.as_str());
    server.force_join(&room, &bob.user_id).unwrap();
    sync(&alice);
    server.hide_member(&room, &bob.user_id).unwrap();
    block_on(bob.matrix.leave(&room)).unwrap();
    assert_eq!(sync(&alice), []);

    let known = || {
        let members = block_on(alice.matrix.members(&room)).unwrap();
        let listed = members.iter().find(|member| member.user_id == bob.user_id);
        let content = block_on(alice.matrix.state(&room, "m.room.member", his)).unwrap();
        let membership = Membership::parse(content.unwrap()["membership"].as_str().unwrap());
        assert_eq!(listed.map(|member| member.membership), membership);
        membership
    };
    assert_eq!(known(), Some(Membership::Join));
    let given = block_on(alice.matrix.room_state(&room)).unwrap();
    let given = given.iter().find(|event| event.state_key.as_deref() == Some(his));
    assert_eq!(given.map(|event| &event.content["membership"]), Some(&json!("join")));
    block_on(alice.matrix.complete_members(&room)).unwrap();
    assert_eq!(known(), Some(Membership::Leave));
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
    sync(&alice);
    let rule = KeyRule::Community { space: room.clone() };
    block_on(alice.matrix.set_key_rule(&room, rule)).unwrap();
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
    let key = MasterKey::new("fakemasterkey-of-nobody");
    let report = block_on(alice.matrix.send_to_device(
        "org.usir.test.ping",
        std::slice::from_ref(&target),
        &key,
        json!({}),
    ))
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
    assert_eq!(devices[0].signed_by, peer.master_key);

    // The registered master key keeps the impostor out: nothing is sent,
    // and alice's next sync says why.
    timeline(&bob);
    timeline(&impostor);
    let refused = block_on(
        alice
            .matrix
            .send_message(&room, "m.room.message", json!({ "body": "who reads this" })),
    )
    .unwrap_err();
    assert_eq!(refused.code, usir_types::matrix::codes::PEER_KEY_CHANGED);
    assert!(timeline(&impostor).is_empty() && timeline(&bob).is_empty());
    let changed = SyncItem::KeyRuleAlert(KeyRuleAlert::PeerKeyChanged {
        room_id: room.clone(),
        peer: bob.user_id.clone(),
        registered: old_key.clone().unwrap(),
        current: peer.master_key.clone().unwrap(),
    });
    assert!(sync(&alice).contains(&changed));

    // Once the new key is registered (the user accepted it), the impostor
    // reads new messages and bob's real device does not.
    let rule = KeyRule::Direct {
        peer: bob.user_id.clone(),
        master_key: peer.master_key.unwrap(),
    };
    block_on(alice.matrix.set_key_rule(&room, rule)).unwrap();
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
    // Only a request shows that it does not count.
    let mut forged = session;
    forged.access_token = "forged".into();
    let forger = server.client();
    block_on(forger.restore_session(forged)).unwrap();
    assert!(block_on(forger.sync_once(Duration::ZERO)).unwrap_err().is_login_over());

    let room = block_on(client.create_room(CreateRoom::default())).unwrap();
    let stranger = block_on(server.logged_in_client("erin"));
    assert_eq!(block_on(stranger.join(&room)).unwrap_err().kind, ErrorKind::Forbidden);
    assert_eq!(
        block_on(stranger.state(&room, "m.room.create", "")).unwrap_err().kind,
        ErrorKind::NotFound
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

#[test]
fn power_levels_decide_kicks_and_bans() {
    let harness = FakeMatrixHarness::new();
    block_on(async {
        let alice = harness.new_account().await;
        let bob = harness.new_account().await;
        let carol = harness.new_account().await;
        let levels = StateEvent::new(
            "m.room.power_levels",
            json!({
                "users": { bob.user_id.as_str(): 50 },
                "kick": 50,
                "ban": 100,
            }),
        );
        let room = alice
            .matrix
            .create_room(CreateRoom {
                encrypted: false,
                invite: vec![bob.user_id.clone(), carol.user_id.clone()],
                initial_state: vec![levels],
                ..Default::default()
            })
            .await
            .unwrap();
        bob.matrix.join(&room).await.unwrap();
        carol.matrix.join(&room).await.unwrap();

        let err = bob.matrix.kick(&room, &alice.user_id, None).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden, "nobody is above the creator");
        let err = bob.matrix.ban(&room, &carol.user_id, None).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden, "the room asks 100 for bans");
        bob.matrix.kick(&room, &carol.user_id, None).await.unwrap();
        let err = carol.matrix.join_via(&room, &[]).await.unwrap_err();
        assert_eq!(err.code, codes::M_FORBIDDEN, "the room needs an invite");

        let err = alice.matrix.unban(&room, &carol.user_id, None).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden, "carol is not banned");
        alice.matrix.ban(&room, &bob.user_id, None).await.unwrap();
        let err = bob.matrix.join_via(&room, &[]).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden, "banned");
    });
}

#[test]
fn public_rooms_take_anyone_and_knocks_need_their_rule() {
    let harness = FakeMatrixHarness::new();
    block_on(async {
        let alice = harness.new_account().await;
        let bob = harness.new_account().await;
        let public = StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }));
        let room = alice
            .matrix
            .create_room(CreateRoom {
                encrypted: false,
                initial_state: vec![public],
                ..Default::default()
            })
            .await
            .unwrap();
        let err = bob.matrix.knock(&room, &[], None).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Forbidden, "a public room takes no knocks");
        bob.matrix.join_via(&room, &[]).await.unwrap();
        bob.matrix.join_via(&room, &[]).await.unwrap();
        let members = alice.matrix.members(&room).await.unwrap();
        assert!(
            members
                .iter()
                .any(|m| m.user_id == bob.user_id && m.membership == Membership::Join)
        );
    });
}

/// After the server replaced the identity, the private keys of the old one
/// count no more, and secret storage that holds them restores nothing.
#[test]
fn replaced_identities_leave_the_old_keys_behind() {
    let harness = FakeMatrixHarness::new();
    block_on(async {
        let alice = harness.new_account().await;
        alice.crypto.bootstrap_cross_signing().await.unwrap();
        let key = RecoverySecret::Key(alice.crypto.generate_recovery_key().unwrap());
        alice.crypto.enable_recovery(&key).await.unwrap();
        let impostor = harness.server().replace_identity(&alice.user_id).unwrap();

        let own = alice.crypto.own_cross_signing().await.unwrap();
        assert!(own.master_key.is_some());
        assert!(!own.has_private_keys, "the keys of the old identity");
        assert!(!own.device_signed);
        let error = alice.crypto.enable_recovery(&key).await.unwrap_err();
        assert_eq!(error.code, matrix_codes::CROSS_SIGNING_KEYS_MISSING);

        let second = harness.new_device(&alice).await;
        let error = second.crypto.recover(&key).await.unwrap_err();
        assert_eq!(error.code, matrix_codes::CROSS_SIGNING_MISMATCH);
        assert!(!second.crypto.own_cross_signing().await.unwrap().has_private_keys);

        assert!(impostor.own_cross_signing().await.unwrap().has_private_keys);
    });
}

/// Global account data as the controls change it.
#[test]
fn account_data_controls() {
    let server = FakeMatrix::new("fake.usir.test");
    let alice = block_on(server.logged_in_client("alice")).session().unwrap().user_id;
    assert_eq!(server.account_data(&alice, "org.usir.test"), None);
    server
        .set_account_data(&alice, "org.usir.test", Some(json!({ "a": 1 })))
        .unwrap();
    assert_eq!(server.account_data(&alice, "org.usir.test"), Some(json!({ "a": 1 })));
    server.set_account_data(&alice, "org.usir.test", None).unwrap();
    assert_eq!(server.account_data(&alice, "org.usir.test"), None);
    let nobody = UserId::new("@nobody:fake.usir.test");
    assert!(server.set_account_data(&nobody, "org.usir.test", None).is_err());
}

fn new_recovery_key(account: &TestAccount) -> RecoverySecret {
    RecoverySecret::Key(account.crypto.generate_recovery_key().unwrap())
}

/// Secret storage under a new recovery key, with a key backup.
fn enable_backup(account: &TestAccount) -> RecoverySecret {
    let key = new_recovery_key(account);
    block_on(account.crypto.enable_recovery(&key)).unwrap();
    block_on(account.crypto.reset_key_backup(&key)).unwrap();
    key
}

/// A rotation chain; nothing here looks at its statements.
fn chain() -> canonical_json::Value {
    canonical_json::Value::Array(vec![canonical_json::Value::from("a statement")])
}

/// An upload that fails leaves the end of a key rotation undone, with
/// `Network`, and run again it uploads and deletes the old key backup: the
/// fake's control for what the real client answers when an upload fails
/// (`FakeMatrix::fail_next_key_upload`).
#[test]
fn failed_key_backup_uploads_delete_nothing() {
    let (harness, alice, _bob, room) = room_with_two();
    let server = harness.server();
    let (crypto, user) = (&alice.crypto, &alice.user_id);
    let old = enable_backup(&alice);
    send(&alice, &room, "in the old key backup");
    sync(&alice);
    let old_backup = server.key_backup(user, None).unwrap();
    assert_eq!(old_backup.count, 1);
    let new = new_recovery_key(&alice);
    block_on(async {
        crypto.prepare_key_rotation(&old, &new, &chain()).await.unwrap();
        crypto.set_default_recovery_key(&new).await.unwrap();
        let own = crypto.own_cross_signing().await.unwrap().master_key.unwrap();
        crypto.store_cross_signing_keys(&new, &own).await.unwrap();
        crypto.reset_key_backup(&new).await.unwrap();
        crypto.discard_outbound_room_keys().await.unwrap();
    });
    send(&alice, &room, "in none yet");
    let current = server.key_backup(user, None).unwrap();
    assert_ne!(current.version, old_backup.version);

    server.fail_next_key_upload(user, &alice.device_id()).unwrap();
    let failed = block_on(crypto.finish_key_rotation(&new)).unwrap_err();
    assert_eq!(failed.kind, ErrorKind::Network);
    assert_eq!(
        server.key_backup(user, Some(&old_backup.version)),
        Some(old_backup.clone())
    );
    assert_eq!(server.key_backup(user, None), Some(current));
    let restored = OldKeyBackups::Restored {
        room_keys: 0,
        left: Vec::new(),
    };
    assert_eq!(block_on(crypto.finish_key_rotation(&new)).unwrap(), restored);
    assert_eq!(server.key_backup(user, Some(&old_backup.version)), None);
    assert_eq!(server.key_backup(user, None).unwrap().count, 2);
}

/// A device whose upload the server refused while another version was the
/// current one uploads nothing any more, and the end of a key rotation says
/// so with `USIR_MATRIX_BACKUP_UPLOAD_STOPPED`; it goes ahead once the device
/// takes the keys again.
#[test]
fn stopped_key_backup_uploads_go_on_after_a_recovery() {
    let (harness, alice, _bob, room) = room_with_two();
    let (server, user) = (harness.server(), &alice.user_id);
    let key = enable_backup(&alice);
    let passing = server.add_key_backup(user).unwrap();
    send(&alice, &room, "while another version is current");
    sync(&alice);
    server.delete_key_backup(user, &passing).unwrap();
    let finish = || block_on(alice.crypto.finish_key_rotation(&key));
    let stopped = finish().unwrap_err();
    assert_eq!(
        (stopped.kind, stopped.code.as_str()),
        (ErrorKind::Conflict, matrix_codes::BACKUP_UPLOAD_STOPPED)
    );
    block_on(alice.crypto.recover(&key)).unwrap();
    assert_eq!(finish().unwrap(), OldKeyBackups::Missing);
    assert_eq!(server.key_backup(user, None).unwrap().count, 1);
}

/// The room keys a restore imports count as backed up in the version they
/// came from: the end of a key rotation that follows has none of them to
/// upload, so an upload that would fail is not even tried.
#[test]
fn restored_room_keys_count_as_backed_up() {
    let (harness, alice, bob, room) = room_with_two();
    let server = harness.server();
    let key = enable_backup(&alice);
    send(&alice, &room, "from alice");
    send(&bob, &room, "from bob");
    sync(&alice);
    assert_eq!(server.key_backup(&alice.user_id, None).unwrap().count, 2);

    let second = block_on(harness.new_device(&alice));
    sync(&second);
    assert_eq!(
        block_on(second.crypto.recover(&key)).unwrap(),
        RecoveryOutcome::Complete
    );
    assert_eq!(block_on(second.crypto.restore_room_keys_from_backup()).unwrap(), 2);
    server
        .fail_next_key_upload(&alice.user_id, &second.device_id())
        .unwrap();
    assert_eq!(
        block_on(second.crypto.finish_key_rotation(&key)).unwrap(),
        OldKeyBackups::Missing
    );
}

/// The transition secret is read back once it is written: the server that
/// loses one write gets it again, and one that loses both is not taken for
/// having it (`FakeMatrix::lose_account_data_writes`).
#[test]
fn transition_secrets_are_written_once_more() {
    let (harness, alice, _bob, _room) = room_with_two();
    let server = harness.server();
    let old = enable_backup(&alice);
    let new = new_recovery_key(&alice);
    let prepare = || block_on(alice.crypto.prepare_key_rotation(&old, &new, &chain()));
    let lose = |writes| {
        server
            .lose_account_data_writes(&alice.user_id, KEY_ROTATION_SECRET, writes)
            .unwrap();
    };
    lose(2);
    let refused = prepare().unwrap_err();
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::Unavailable, matrix_codes::SECRET_NOT_KEPT)
    );
    assert_eq!(server.account_data(&alice.user_id, KEY_ROTATION_SECRET), None);
    // The description of its key is there, but nothing is under it that
    // would lead to it: another key takes its place.
    lose(1);
    prepare().unwrap();
    let stored = block_on(alice.crypto.key_rotation_chain(&new)).unwrap();
    assert_eq!(stored, KeyRotationChain::Chain(chain()));
}

/// When the answer to the upload of new cross-signing keys is lost, the
/// account has them and the device does not; the same keys again need no
/// second verification, also when the app was closed meanwhile
/// (`FakeMatrix::lose_next_identity_answer`). They wait for nothing else.
#[test]
fn resets_without_an_answer_are_submitted_again() {
    for is_closed in [false, true] {
        let (harness, mut alice, _bob, _room) = room_with_two();
        let server = harness.server();
        block_on(async {
            let made = alice.crypto.start_cross_signing_reset().await.unwrap();
            let submitted = alice.crypto.submit_cross_signing_reset().await.unwrap();
            let CrossSigningReset::NeedsReauth { uia_session } = submitted else {
                panic!("the account has cross-signing");
            };
            let credential = server.reauth_credential(&alice.user_id, &uia_session).unwrap();
            server.lose_next_identity_answer(&alice.user_id).unwrap();
            let lost = alice.crypto.finish_cross_signing_reset(&credential).await.unwrap_err();
            assert_eq!(lost.kind, ErrorKind::Network);
            if is_closed {
                alice = harness.restart(alice).await;
            }
            let own = alice.crypto.own_cross_signing().await.unwrap();
            assert_eq!(own.master_key.as_ref(), Some(&made));
            assert!(!own.has_private_keys && !own.device_signed, "{own:?}");

            assert_eq!(
                alice.crypto.submit_cross_signing_reset().await.unwrap(),
                CrossSigningReset::Done
            );
            let own = alice.crypto.own_cross_signing().await.unwrap();
            assert_eq!(own.master_key.as_ref(), Some(&made));
            assert!(own.has_private_keys && own.device_signed, "{own:?}");
            let alice = harness.restart(alice).await;
            let nothing = alice.crypto.submit_cross_signing_reset().await.unwrap_err();
            assert_eq!(nothing.code, matrix_codes::CROSS_SIGNING_RESET_NOT_STARTED);
        });
    }
}

/// When the answer to the first set-up of cross-signing is lost, the device
/// has the keys and has not signed itself; the same call goes on from there
/// (`FakeMatrix::lose_next_identity_answer`).
#[test]
fn a_set_up_without_an_answer_goes_on() {
    let harness = FakeMatrixHarness::new();
    block_on(async {
        let alice = harness.new_account().await;
        let crypto = &alice.crypto;
        harness.server().lose_next_identity_answer(&alice.user_id).unwrap();
        let lost = crypto.bootstrap_cross_signing().await.unwrap_err();
        assert_eq!(lost.kind, ErrorKind::Network);
        let stopped = crypto.own_cross_signing().await.unwrap();
        assert!(stopped.has_private_keys && !stopped.device_signed, "{stopped:?}");

        crypto.bootstrap_cross_signing().await.unwrap();
        let own = crypto.own_cross_signing().await.unwrap();
        assert_eq!(own.master_key, stopped.master_key);
        assert!(own.has_private_keys && own.device_signed, "{own:?}");
        assert_eq!(crypto.last_held_master_key().await.unwrap(), own.master_key);
    });
}

/// A client that keeps running learns that the server deleted a room
/// (`FakeMatrix::delete_room`) within an hour and a sync, and nothing is left
/// of the room; the gaps it was given before `FakeMatrix::refuse_gaps` are
/// refused, later ones are not.
#[test]
fn deleted_rooms_and_refused_gaps_can_be_played() {
    let clock = Arc::new(ManualClock::default());
    let server = FakeMatrix::with_clock("fake.usir.test", clock.clone());
    block_on(async {
        let alice = server.logged_in_client("alice").await;
        let bob = server.logged_in_client("bob").await;
        let sync = async || bob.sync_once(Duration::ZERO).await.unwrap();
        let mut rooms = Vec::new();
        for _ in 0..2 {
            let request = CreateRoom {
                encrypted: false,
                invite: vec![UserId::new("@bob:fake.usir.test")],
                ..Default::default()
            };
            let room = alice.create_room(request).await.unwrap();
            alice.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
            bob.join(&room).await.unwrap();
            rooms.push(room);
        }
        let [deleted, kept] = &rooms[..] else {
            panic!("two rooms");
        };
        sync().await;
        assert_eq!(sync().await, [], "compared, and all is there");

        let hello = || json!({ "body": "hello" });
        alice.send_message(deleted, "m.room.message", hello()).await.unwrap();
        server.delete_room(deleted).unwrap();
        assert_eq!(server.delete_room(deleted).unwrap_err().kind, ErrorKind::Forbidden);
        assert_eq!(sync().await, [], "compared a moment ago");
        clock.advance(Duration::from_secs(60 * 60));
        assert_eq!(sync().await, [], "the first sync after an hour does not compare");
        let gone = SyncItem::Gone {
            room_id: deleted.clone(),
        };
        assert_eq!(sync().await, [gone]);
        assert_eq!(sync().await, []);
        // The same with one that no sync had brought by then.
        let request = CreateRoom {
            invite: vec![UserId::new("@bob:fake.usir.test")],
            ..Default::default()
        };
        let brief = alice.create_room(request).await.unwrap();
        bob.join(&brief).await.unwrap();
        server.delete_room(&brief).unwrap();
        clock.advance(Duration::from_secs(60 * 60));
        assert_eq!(sync().await, []);
        assert_eq!(sync().await, [SyncItem::Gone { room_id: brief }]);
        assert_eq!(sync().await, []);

        let gap = async || {
            for _ in 0..TIMELINE_LIMIT + 5 {
                alice.send_message(kept, "m.room.message", hello()).await.unwrap();
            }
            sync().await.into_iter().find_map(|item| match item {
                SyncItem::Gap { gap, .. } => Some(gap),
                _ => None,
            })
        };
        let early = gap().await.expect("messages are missing");
        assert_eq!(bob.fill_gap(kept, &early, 100).await.unwrap().events.len(), 5);
        server.refuse_gaps();
        let refused = bob.fill_gap(kept, &early, 100).await.unwrap_err();
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::NotFound, matrix_codes::GAP_REFUSED)
        );
        let later = gap().await.expect("messages are missing");
        assert_eq!(bob.fill_gap(kept, &later, 100).await.unwrap().events.len(), 5);
    });
}

/// The app joined rooms before the first sync of the device, and the account
/// is out of them by then. No sync says a word of them: the comparison does,
/// where another device left. What this one left itself it knows.
#[test]
fn a_room_left_before_the_first_sync_is_gone() {
    let server = FakeMatrix::new("fake.usir.test");
    block_on(async {
        let alice = server.logged_in_client("alice").await;
        let (bob, other) = (
            server.logged_in_client("bob").await,
            server.logged_in_client("bob").await,
        );
        let mut rooms = Vec::new();
        for _ in 0..2 {
            let request = CreateRoom {
                invite: vec![UserId::new("@bob:fake.usir.test")],
                ..Default::default()
            };
            let room = alice.create_room(request).await.unwrap();
            bob.join(&room).await.unwrap();
            rooms.push(room);
        }
        let [here, elsewhere] = &rooms[..] else {
            panic!("two rooms");
        };
        bob.leave(here).await.unwrap();
        other.leave(elsewhere).await.unwrap();
        let session = bob.session().unwrap();
        let bob = server.client();
        bob.restore_session(session).await.unwrap();
        let sync = async || bob.sync_once(Duration::ZERO).await.unwrap();
        let first = sync().await;
        assert_eq!(
            first,
            [SyncItem::OwnDevices],
            "the first after a start does not compare"
        );
        let gone = SyncItem::Gone {
            room_id: elsewhere.clone(),
        };
        assert_eq!(sync().await, [gone]);
        assert_eq!(sync().await, []);
    });
}

/// The server of an account that loses a room refuses what the account does
/// there and says nothing about it, while everybody else goes on as if the
/// account were in there; joining by way of another server brings the room
/// back with what was missed (`FakeMatrix::lose_room`).
#[test]
fn a_server_that_lost_a_room_can_be_played() {
    let clock = Arc::new(ManualClock::default());
    let server = FakeMatrix::with_clock("fake.usir.test", clock.clone());
    block_on(async {
        let alice = server.logged_in_client("alice").await;
        let bob = server.logged_in_client("bob").await;
        let me = UserId::new("@bob:fake.usir.test");
        let sync = async || bob.sync_once(Duration::ZERO).await.unwrap();
        let request = CreateRoom {
            encrypted: false,
            invite: vec![me.clone()],
            ..Default::default()
        };
        let room = alice.create_room(request).await.unwrap();
        for client in [&alice, &bob] {
            client.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
        }
        bob.join(&room).await.unwrap();
        bob.set_room_account_data(&room, "org.usir.test", json!({ "kept": true }))
            .await
            .unwrap();
        sync().await;
        assert_eq!(sync().await, [], "compared, and all is there");
        let write = async |client: &FakeMatrixClient, body: &str| {
            let content = json!({ "body": body });
            client.send_message(&room, "m.room.message", content).await
        };
        let seen = write(&alice, "seen").await.unwrap();
        sync().await;
        let own_join = async || {
            let members = bob.state_events(&room, "m.room.member").await.unwrap();
            let own = members
                .into_iter()
                .find(|event| event.state_key.as_deref() == Some(me.as_str()));
            own.map(|event| event.event_id)
        };
        let joined = own_join().await.expect("a sync brought it");
        // For that the device asked for the whole list of the members.
        let list_came = [SyncItem::Members { room_id: room.clone() }];
        assert_eq!(sync().await, list_came);
        let membership = async |client: &FakeMatrixClient| {
            let content = client.state(&room, "m.room.member", me.as_str()).await.unwrap();
            content.unwrap()["membership"].as_str().unwrap().to_owned()
        };

        server.lose_room(&room, &me).unwrap();
        let missed = write(&alice, "missed").await.unwrap();
        assert_eq!(sync().await, [], "no sync says a word");
        assert_eq!(write(&bob, "refused").await.unwrap_err().kind, ErrorKind::Forbidden);
        for event in [&joined, &seen] {
            assert_eq!(bob.event(&room, event).await.unwrap_err().kind, ErrorKind::NotFound);
        }
        assert_eq!(bob.room_account_data(&room, "org.usir.test").await.unwrap(), None);
        let renamed = bob.set_own_room_profile(&room, &RoomProfile::default()).await;
        assert_eq!(renamed.unwrap_err().kind, ErrorKind::NotFound);
        let kicked = bob.kick(&room, &UserId::new("@alice:fake.usir.test"), None).await;
        assert_eq!(kicked.unwrap_err().kind, ErrorKind::InvalidInput);
        for refused in [bob.join(&room).await, bob.join_via(&room, &[]).await] {
            assert_eq!(refused.unwrap_err().kind, ErrorKind::NotFound, "nobody says who has it");
        }
        assert_eq!(membership(&bob).await, "join", "what the device kept");
        assert_eq!(own_join().await, Some(joined.clone()));

        clock.advance(Duration::from_secs(60 * 60));
        assert_eq!(sync().await, [], "the first sync after an hour does not compare");
        let gone = SyncItem::Gone { room_id: room.clone() };
        assert_eq!(sync().await, [gone]);
        assert_eq!(sync().await, []);
        assert_eq!(write(&bob, "refused").await.unwrap_err().kind, ErrorKind::Forbidden);
        bob.leave(&room).await.unwrap();
        assert_eq!(membership(&alice).await, "join", "the others hear of nothing");

        bob.join_via(&room, &["elsewhere.test".to_owned()]).await.unwrap();
        let back = sync().await;
        let gap = back.iter().find_map(|item| match item {
            SyncItem::Gap { gap, .. } => Some(gap),
            _ => None,
        });
        let before = bob
            .fill_gap(&room, gap.expect("a room that is new"), 100)
            .await
            .unwrap();
        let messages = before
            .events
            .iter()
            .filter(|event| event.event_type == "m.room.message");
        let messages: Vec<&EventId> = messages.map(|event| &event.event_id).collect();
        assert_eq!(messages, [&seen, &missed]);
        assert_ne!(own_join().await, Some(joined), "a join of its own");
        assert_eq!(sync().await, list_came);
        write(&bob, "back").await.unwrap();
    });
}

/// A message does not get to the server, the server refuses it, or takes it and
/// its answer does not come back. For a day the server knows the last one again
/// by its ID.
#[test]
fn messages_can_get_lost_on_their_way() {
    let clock = Arc::new(ManualClock::default());
    let server = FakeMatrix::with_clock("fake.usir.test", clock.clone());
    block_on(async {
        let alice = server.logged_in_client("alice").await;
        let plain = CreateRoom {
            encrypted: false,
            ..CreateRoom::default()
        };
        let room = alice.create_room(plain).await.unwrap();
        alice.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
        let send = async || {
            let id = MessageId::new("m1");
            let content = json!({ "msgtype": "m.text", "body": "hello" });
            let sent = alice.send_message_as(&room, &id, "m.room.message", content).await?;
            assert_eq!(sent.room_key, None);
            Ok(sent.event_id)
        };
        let taken = async || {
            let whole = TimelineGap::whole_timeline();
            let events = alice.fill_gap(&room, &whole, 100).await.unwrap().events;
            let messages = events.into_iter().filter(|event| event.event_type == "m.room.message");
            messages.map(|message| message.event_id).collect::<Vec<_>>()
        };
        let failed = |error: UsirError| (error.kind, error.code);

        server.set_reachable(false);
        let not_sent = (ErrorKind::Network, matrix_codes::NOT_SENT.to_owned());
        assert_eq!(failed(send().await.unwrap_err()), not_sent);
        server.set_reachable(true);
        let busy = UsirError::new(ErrorKind::Unavailable, "M_UNKNOWN", "busy");
        server.refuse_messages(Some(busy.clone()));
        assert_eq!(send().await, Err(busy.clone()));
        server.refuse_messages(None);
        assert_eq!(taken().await, []);

        server.lose_answers_to_messages(true);
        let no_answer = (ErrorKind::Network, codes::NETWORK.to_owned());
        assert_eq!(failed(send().await.unwrap_err()), no_answer);
        let sent = taken().await;
        assert_eq!(sent.len(), 1);
        let deleted = alice.redact(&room, &sent[0]).await;
        assert_eq!(failed(deleted.unwrap_err()), no_answer);
        assert_eq!(taken().await, []);
        server.lose_answers_to_messages(false);
        server.refuse_messages(Some(busy.clone()));
        assert_eq!(alice.redact(&room, &sent[0]).await, Err(busy));
        server.refuse_messages(None);

        clock.advance(MESSAGE_IDS_KEPT - Duration::from_secs(1));
        assert_eq!(send().await.as_ref(), Ok(&sent[0]));
        clock.advance(Duration::from_secs(1));
        assert_ne!(send().await.unwrap(), sent[0]);
    });
}

/// The sync that brings a lost room back names only those who write there. What
/// the device had of the others may be over.
#[test]
fn who_left_a_lost_room_is_not_taken_for_a_member() {
    let server = FakeMatrix::with_clock("fake.usir.test", Arc::new(ManualClock::default()));
    block_on(async {
        let alice = server.logged_in_client("alice").await;
        let bob = server.logged_in_client("bob").await;
        let carol = server.logged_in_client("carol").await;
        let [me, of_carol] = ["bob", "carol"].map(|name| UserId::new(format!("@{name}:fake.usir.test")));
        let room = alice.create_room(CreateRoom::default()).await.unwrap();
        for user in [&me, &of_carol] {
            server.force_join(&room, user).unwrap();
        }
        let sync = async || bob.sync_once(Duration::ZERO).await.unwrap();
        let is_there = async || {
            let mut members = bob.state_events(&room, "m.room.member").await.unwrap().into_iter();
            let carol = members.find(|event| event.state_key.as_deref() == Some(of_carol.as_str()));
            carol.expect("the device has the whole list").content["membership"] == "join"
        };
        sync().await;
        assert!(is_there().await);

        server.lose_room(&room, &me).unwrap();
        carol.leave(&room).await.unwrap();
        bob.join_via(&room, &["elsewhere.test".to_owned()]).await.unwrap();
        sync().await;
        assert!(!is_there().await);
    });
}

/// By way of another server, a room that is gone everywhere looks like servers
/// that do not answer (`FakeMatrix::delete_room`).
#[test]
fn nobody_finds_a_deleted_room_elsewhere() {
    let server = FakeMatrix::with_clock("fake.usir.test", Arc::new(ManualClock::default()));
    block_on(async {
        let alice = server.logged_in_client("alice").await;
        let bob = server.logged_in_client("bob").await;
        let room = alice.create_room(CreateRoom::default()).await.unwrap();
        server.delete_room(&room).unwrap();
        for (via, kind) in [
            (vec![], ErrorKind::NotFound),
            (vec!["fake.usir.test".to_owned()], ErrorKind::NotFound),
            (vec!["elsewhere.test".to_owned()], ErrorKind::Unavailable),
        ] {
            assert_eq!(bob.join_via(&room, &via).await.unwrap_err().kind, kind, "{via:?}");
            assert_eq!(bob.knock(&room, &via, None).await.unwrap_err().kind, kind, "{via:?}");
        }
    });
}

/// What the server refuses an account that its operator suspended
/// (`FakeMatrix::set_suspended`), and what it still does for it.
#[test]
fn a_suspended_account_reads_and_leaves() {
    let (harness, alice, bob, room) = room_with_two();
    let hello = || json!({ "body": "hello" });
    let send = |from: &TestAccount| block_on(from.matrix.send_message(&room, "m.room.message", hello()));
    let (own, theirs) = (send(&alice).unwrap(), send(&bob).unwrap());
    harness.server().set_suspended(&alice.user_id, true);

    let created = block_on(alice.matrix.create_room(CreateRoom::default())).map(drop);
    let state = StateEvent::new("m.room.name", json!({ "name": "a" }));
    let elsewhere = block_on(bob.matrix.create_room(CreateRoom {
        invite: vec![alice.user_id.clone()],
        ..Default::default()
    }))
    .unwrap();
    let stranger = UserId::new("@stranger:fake.usir.test");
    let refused = [
        created,
        send(&alice).map(drop),
        block_on(alice.matrix.send_state(&room, state)).map(drop),
        block_on(alice.matrix.redact(&room, &theirs)),
        block_on(alice.matrix.join(&elsewhere)),
        block_on(alice.matrix.join_via(&elsewhere, &[])),
        block_on(alice.matrix.knock(&elsewhere, &[], None)),
        block_on(alice.matrix.invite(&room, &stranger)),
        block_on(alice.matrix.kick(&room, &bob.user_id, None)),
        block_on(alice.matrix.ban(&room, &bob.user_id, None)),
        block_on(alice.matrix.unban(&room, &bob.user_id, None)),
        block_on(alice.matrix.set_global_name(Some("a"))),
        block_on(alice.matrix.set_global_avatar(None)),
        block_on(alice.matrix.set_profile_field("org.usir.test", Some(json!("a")))),
        block_on(alice.matrix.nudge(&room)),
    ];
    for (index, refused) in refused.into_iter().enumerate() {
        let refused = refused.expect_err("a refusal");
        assert!(
            refused.is_suspended() && refused.kind == ErrorKind::Forbidden,
            "{index}: {refused}"
        );
    }

    // It reads, takes back what it said, writes to devices, and leaves.
    let said = send(&bob).unwrap();
    assert!(timeline(&alice).iter().any(|event| event.event_id == said));
    block_on(alice.matrix.redact(&room, &own)).unwrap();
    block_on(alice.matrix.leave(&elsewhere)).unwrap();
    // Nobody else is refused anything for it.
    send(&bob).unwrap();

    harness.server().set_suspended(&alice.user_id, false);
    send(&alice).unwrap();
}

/// The server of the first account from there has the state of a room, and the
/// messages from before as far back as somebody has asked for them
/// (`FakeMatrix::forget_messages`).
#[test]
fn a_server_gets_the_messages_from_before_when_somebody_asks() {
    let server = FakeMatrix::with_clock("fake.usir.test", Arc::new(ManualClock::default()));
    block_on(async {
        let alice = server.logged_in_client("alice").await;
        let bob = server.logged_in_client("bob").await;
        let user = UserId::new("@bob:fake.usir.test");
        let request = CreateRoom {
            encrypted: false,
            invite: vec![user.clone()],
            ..Default::default()
        };
        let room = alice.create_room(request).await.unwrap();
        alice.set_key_rule(&room, KeyRule::Unencrypted).await.unwrap();
        let send = async |body: &str| {
            let content = json!({ "body": body });
            alice.send_message(&room, "m.room.message", content).await.unwrap()
        };
        let (one, two) = (send("one").await, send("two").await);
        bob.join(&room).await.unwrap();
        server.forget_messages(&room, &user).unwrap();
        let three = send("three").await;

        let has = async |client: &FakeMatrixClient, event: &EventId| match client.event(&room, event).await {
            Ok(_) => true,
            Err(e) if e.code == codes::M_NOT_FOUND => false,
            Err(e) => panic!("{e:?}"),
        };
        let state = bob.room_state(&room).await.unwrap();
        assert!(has(&bob, &state[0].event_id).await);
        assert_eq!([has(&bob, &one).await, has(&bob, &two).await], [false, false]);
        assert_eq!([has(&bob, &three).await, has(&alice, &one).await], [true, true]);

        // The second message, the join and the third.
        let page = bob.fill_gap(&room, &TimelineGap::whole_timeline(), 3).await.unwrap();
        assert_eq!([has(&bob, &one).await, has(&bob, &two).await], [false, true]);
        bob.fill_gap(&room, &page.left.unwrap(), 100).await.unwrap();
        assert!(has(&bob, &one).await);
    });
}
