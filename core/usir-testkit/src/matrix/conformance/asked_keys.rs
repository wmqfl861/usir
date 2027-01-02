// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of the room keys that phones ask each other for in the channels
//! of communities (`docs/adr/0041-room-keys-that-a-phone-asks-for.md`).

use std::iter;

use super::backup_file::private_keys;
use super::rotation::reset_cross_signing;
use super::*;

/// The message that asks for some (C4).
const REQUEST: &str = "org.usir.community.key_request";

/// Longer than a phone waits before it asks.
const A_WHILE: Duration = Duration::from_secs(3 * 60);

/// The next phone of an account, with the encryption identity of `first` and
/// without its room keys.
async fn next_phone(harness: &dyn MatrixHarness, first: &TestAccount) -> TestAccount {
    let next = harness.new_device(first).await;
    let taken = next.crypto.import_private_keys(&private_keys(first).await).await;
    taken.expect("take the private keys");
    next
}

/// Syncs the phone that asks and the one that answers in turns until `outcome`
/// is there.
async fn exchange<T>(
    harness: &dyn MatrixHarness,
    (asks, answers): (&TestAccount, &TestAccount),
    mut outcome: impl AsyncFnMut() -> Option<T>,
) -> T {
    for _ in 0..harness.max_syncs() {
        for phone in [asks, answers] {
            phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        }
        if let Some(outcome) = outcome().await {
            return outcome;
        }
    }
    panic!("{} got no room key in {} syncs", asks.user_id, harness.max_syncs());
}

/// A phone takes the place of one that got lost. It cannot read what others
/// wrote in a channel meanwhile, and asks them for the room keys: then it reads
/// what the other one would have, and knows who wrote it. All that outlives the
/// end of an app. What is written from then on has another key.
pub async fn a_new_phone_asks_for_the_room_keys_it_missed(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob]).await;
    set_rule(harness, &alice, &room, its_own_space(&room)).await;
    let read = send_text(&alice, &room, "read").await;
    reads(harness, &bob, &read, "read").await;
    let missed = send_text(&alice, &room, "missed").await;

    let next = next_phone(harness, &bob).await;
    next.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let latest = next.matrix.fill_gap(&room, &TimelineGap::whole_timeline(), 10).await;
    let mut events = latest.expect("what was written").events;
    events.retain(|event| [&read, &missed].contains(&&event.event_id));
    assert_eq!(events.len(), 2);
    let alice = harness.restart(alice).await;
    let next = harness.restart(next).await;
    for phone in [&alice, &next] {
        set_rule(harness, phone, &room, its_own_space(&room)).await;
    }
    let look_again = async || {
        let mut open = Vec::new();
        for event in &events {
            open.push(next.matrix.look_again(event).await.expect("look again"));
        }
        let is_sealed = |event: &RoomEvent| event.encryption == EventEncryption::UnableToDecrypt;
        (!open.iter().any(is_sealed)).then_some(open)
    };
    // One that is only late comes by itself.
    for phone in [&next, &alice, &next] {
        phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    }
    assert_eq!(look_again().await, None);

    harness.pass(A_WHILE);
    let open = exchange(harness, (&next, &alice), look_again).await;
    for (event, text) in open.into_iter().zip(["read", "missed"]) {
        assert_eq!(event.content["body"], text);
        let writer = (Some(alice.device_id()), Some(master_key_of(&next, &alice).await));
        assert_eq!(sender_of(event), writer);
    }

    let after = send_text(&alice, &room, "after").await;
    reads(harness, &next, &after, "after").await;
    let given = harness.session_of(&next, &room, &missed).await;
    assert_ne!(harness.session_of(&next, &room, &after).await, given);
}

/// A phone gives a room key only to an account that got it when it was in use,
/// while that is in the channel and has the encryption identity from then. A
/// device that the server makes up gets none.
pub async fn room_keys_go_to_nobody_who_had_none(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let dora = harness.new_reauth_account().await;
    dora.crypto.bootstrap_cross_signing().await.expect("an identity");
    let room = encrypted_room(harness, &alice, &[&bob, &carol, &dora]).await;
    set_rule(harness, &alice, &room, its_own_space(&room)).await;
    let message = send_text(&alice, &room, "for three").await;
    for phone in [&bob, &carol, &dora] {
        reads(harness, phone, &message, "for three").await;
    }
    let session = harness.session_of(&alice, &room, &message).await;

    let late = cross_signed_account(harness).await;
    invite_and_join(harness, &alice, &late, &room).await;
    let gone = next_phone(harness, &carol).await;
    carol.matrix.leave(&room).await.expect("leave");
    let replaced = harness.new_device(&dora).await;
    reset_cross_signing(harness, &replaced).await;
    let made_up = harness.new_device(&bob).await;
    let same = next_phone(harness, &bob).await;

    let asks_for = json!({ "v": 1, "room_id": room, "session_ids": [session] });
    harness
        .forge_to_device(&made_up, &alice, REQUEST, asks_for.clone())
        .await;
    let phones = [&late, &gone, &replaced, &made_up, &same];
    let mut heard = phones.map(|phone| phone.matrix.room_keys());
    for phone in [&late, &gone, &replaced, &same] {
        phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        let targets = [DeviceTarget {
            user_id: alice.user_id.clone(),
            device_id: alice.device_id(),
        }];
        let key = master_key_of(phone, &alice).await;
        let asked = phone.matrix.send_to_device(REQUEST, &targets, &key, asks_for.clone());
        assert!(asked.await.expect("ask for it").failed.is_empty());
    }
    let mut is_given = |phone: usize| {
        let keys = iter::from_fn(|| heard[phone].next().now_or_never().flatten());
        let keys: Vec<(RoomId, RoomKeyId)> = keys.flatten().collect();
        keys.contains(&(room.clone(), RoomKeyId::new(session.clone())))
    };
    exchange(harness, (&same, &alice), async || is_given(4).then_some(())).await;
    // It was the last one to ask. What failed is tried again.
    for phone in [&alice, &alice, &alice, &late, &gone, &replaced, &made_up] {
        phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    }
    assert_eq!([0, 1, 2, 3].map(is_given), [false; 4], "late, gone, replaced, made up");
}
