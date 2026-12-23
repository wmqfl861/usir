// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of asking the other side of a direct chat to come online: what
//! arrives, where it may go and how often.

use usir_types::error_codes::USIR_DM_NUDGE_LIMIT_EXCEEDED;
use usir_types::matrix::NUDGE;

use super::*;

/// `alice` creates a room that the server takes for a direct chat, and `bob`
/// joins it. Neither has cross-signing, nor a key rule for the room.
async fn direct_chat(harness: &dyn MatrixHarness) -> (TestAccount, TestAccount, RoomId) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let request = CreateRoom {
        invite: vec![bob.user_id.clone()],
        is_direct: true,
        initial_state: vec![StateEvent::new("org.usir.dm", json!({ "v": 1 }))],
        ..CreateRoom::default()
    };
    let room = alice.matrix.create_room(request).await.expect("create room");
    join_after_invite(harness, &bob, &room).await;
    (alice, bob, room)
}

/// A nudge reaches both sides, says nothing and is not encrypted. It needs no
/// key rule, and goes out while a key rotation pauses the device.
pub async fn nudges_go_in_the_clear_into_direct_chats(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = direct_chat(harness).await;
    alice.matrix.nudge(&room).await.expect("nudge");
    let mut seen = Vec::new();
    for device in [&bob, &alice] {
        let nudge = sync_until(harness, device, "the nudge", |item| match item {
            SyncItem::Timeline(event) if event.event_type == NUDGE => Some(event.clone()),
            _ => None,
        });
        let nudge = nudge.await;
        assert_eq!((&nudge.room_id, &nudge.sender), (&room, &alice.user_id));
        assert_eq!(nudge.content, json!({ "v": 1 }));
        assert_eq!(nudge.encryption, EventEncryption::Plain);
        seen.push(nudge.event_id);
    }
    assert_eq!(seen[0], seen[1]);

    let bob_again = cross_signed(bob).await;
    bob_again.crypto.pause_for_key_rotation().await.expect("pause");
    bob_again.matrix.nudge(&room).await.expect("nudge during the pause");
    let answered = sync_until(harness, &alice, "the second nudge", |item| match item {
        SyncItem::Timeline(event) if event.event_type == NUDGE => Some(event.sender.clone()),
        _ => None,
    });
    assert_eq!(answered.await, bob_again.user_id);
}

/// `account` with cross-signing set up.
async fn cross_signed(account: TestAccount) -> TestAccount {
    let set_up = account.crypto.bootstrap_cross_signing().await;
    set_up.expect("set up cross-signing");
    account
}

/// Nobody nudges in a room that is no direct chat, or that they are not in.
pub async fn nudges_go_nowhere_else(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = direct_chat(harness).await;
    let encrypted = CreateRoom {
        invite: vec![bob.user_id.clone()],
        ..CreateRoom::default()
    };
    let unmarked = alice.matrix.create_room(encrypted).await.expect("create room");
    let refused = alice.matrix.nudge(&unmarked).await;
    assert_refused(refused, ErrorKind::Forbidden, M_FORBIDDEN, "no direct chat");
    let marker = vec![StateEvent::new("org.usir.dm", json!({ "v": 1 }))];
    let plain = plain_room(&alice, marker).await;
    let refused = alice.matrix.nudge(&plain).await;
    assert_refused(refused, ErrorKind::Forbidden, M_FORBIDDEN, "a room without encryption");

    bob.matrix.leave(&room).await.expect("leave");
    let refused = bob.matrix.nudge(&room).await;
    assert_refused(refused, ErrorKind::Forbidden, M_FORBIDDEN, "a chat that bob left");
    let elsewhere = RoomId::new(format!("!nowhere:{}", server_of(&bob.user_id)));
    let refused = bob.matrix.nudge(&elsewhere).await;
    assert_eq!(refused.expect_err("an unknown room").kind, ErrorKind::NotFound);
}

/// The server lets an account nudge the same peer only so often, and says
/// when the next time is.
pub async fn nudges_have_a_limit(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = direct_chat(harness).await;
    let mut sent = 0;
    let refused = loop {
        match alice.matrix.nudge(&room).await {
            Ok(()) => sent += 1,
            Err(error) => break error,
        }
        assert!(sent < 50, "there is no limit");
    };
    assert!(sent > 0, "the first one goes out");
    assert_eq!(
        (refused.kind, refused.code.as_str()),
        (ErrorKind::RateLimited, USIR_DM_NUDGE_LIMIT_EXCEEDED)
    );
    let wait = refused.retry_after_ms.expect("when to try again");
    assert!((1..=60 * 60 * 1000).contains(&wait), "{wait} ms");
    bob.matrix.nudge(&room).await.expect("the other side has its own count");
}
