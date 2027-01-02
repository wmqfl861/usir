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

/// `phone` asks `writer` for room keys.
async fn asks(phone: &TestAccount, writer: &TestAccount, request: &Value) {
    let targets = [DeviceTarget {
        user_id: writer.user_id.clone(),
        device_id: writer.device_id(),
    }];
    let key = master_key_of(phone, writer).await;
    let asked = phone.matrix.send_to_device(REQUEST, &targets, &key, request.clone());
    assert!(asked.await.expect("ask for it").failed.is_empty());
}

/// Syncs `phones` in turns until `outcome` is there.
async fn sync_all_until<T>(
    harness: &dyn MatrixHarness,
    phones: &[&TestAccount],
    what: &str,
    mut outcome: impl AsyncFnMut() -> Option<T>,
) -> T {
    for _ in 0..harness.max_syncs() {
        for phone in phones {
            phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        }
        if let Some(outcome) = outcome().await {
            return outcome;
        }
    }
    panic!("nobody saw {what} in {} syncs", harness.max_syncs());
}

/// The phone of an account is gone, and the next one is logged in but without
/// the encryption identity yet. What others write in a channel then goes to no
/// phone of this account. Once the next one has the identity, it asks the
/// others for the room keys: it reads all of that, also what went to the first
/// phone, and knows who wrote it. This outlives the end of an app on both
/// sides. Nobody writes more with a room key that they gave like that.
pub async fn a_new_phone_asks_for_the_room_keys_it_missed(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let room = encrypted_room(harness, &alice, &[&bob, &carol]).await;
    let mut written = Vec::new();
    for writer in [&alice, &carol] {
        set_rule(harness, writer, &room, its_own_space(&room)).await;
        let event = send_text(writer, &room, "to the first phone").await;
        reads(harness, &bob, &event, "to the first phone").await;
        written.push((event, "to the first phone"));
    }

    let keys = private_keys(&bob).await;
    let next = harness.new_device(&bob).await;
    next.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    bob.matrix.log_out().await.expect("log out");
    for writer in [&alice, &carol] {
        sync_all_until(harness, &[writer], "that bob has another phone", async || {
            let devices = writer.matrix.devices(&bob.user_id).await.expect("the devices");
            let devices = devices.into_iter().map(|device| device.device_id);
            devices.eq([next.device_id()]).then_some(())
        })
        .await;
        written.push((send_text(writer, &room, "to no phone").await, "to no phone"));
    }

    let taken = next.crypto.import_private_keys(&keys).await;
    taken.expect("take the private keys");
    next.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let latest = next.matrix.fill_gap(&room, &TimelineGap::whole_timeline(), 10).await;
    let mut events = latest.expect("what was written").events;
    events.retain(|event| written.iter().any(|(message, _)| *message == event.event_id));
    let ids: Vec<_> = events.iter().map(|event| &event.event_id).collect();
    assert_eq!(ids, written.iter().map(|(message, _)| message).collect::<Vec<_>>());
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
    for phone in [&next, &alice, &carol, &next] {
        phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    }
    assert_eq!(look_again().await, None);

    harness.pass(A_WHILE);
    let phones = [&next, &alice, &carol];
    let open = sync_all_until(harness, &phones, "the room keys", look_again).await;
    let writers = [&alice, &carol, &alice, &carol];
    for ((event, (_, text)), writer) in open.into_iter().zip(&written).zip(writers) {
        assert_eq!(event.content["body"], *text);
        let wrote = (Some(writer.device_id()), Some(master_key_of(&next, writer).await));
        assert_eq!(sender_of(event), wrote);
    }

    for (writer, (last, _)) in [&alice, &carol].into_iter().zip(&written[2..]) {
        let after = send_text(writer, &room, "after").await;
        reads(harness, &next, &after, "after").await;
        let given = harness.session_of(&next, &room, last).await;
        assert_ne!(harness.session_of(&next, &room, &after).await, given);
    }
}

/// A phone gives a room key only to an account that it was for when it was in
/// use, while that is in the channel and has the encryption identity from then.
/// A device that the server makes up gets none. One that has the key already
/// can ask as often as it likes: the channel goes on with it.
pub async fn room_keys_go_only_to_those_they_were_for(harness: &dyn MatrixHarness) {
    let alice = cross_signed_account(harness).await;
    let bob = cross_signed_account(harness).await;
    let carol = cross_signed_account(harness).await;
    let dora = harness.new_reauth_account().await;
    dora.crypto.bootstrap_cross_signing().await.expect("an identity");
    let room = encrypted_room(harness, &alice, &[&bob, &carol, &dora]).await;
    set_rule(harness, &alice, &room, its_own_space(&room)).await;
    // That ends the use of a room key too, once.
    sync_until(
        harness,
        &alice,
        "that the room's creator has a device",
        |item| match item {
            SyncItem::KeyRuleAlert(KeyRuleAlert::CreatorDevice { .. }) => Some(()),
            _ => None,
        },
    )
    .await;
    let message = send_text(&alice, &room, "for three").await;
    for phone in [&bob, &carol, &dora] {
        reads(harness, phone, &message, "for three").await;
    }
    let session = harness.session_of(&alice, &room, &message).await;
    let asks_for = json!({ "v": 1, "room_id": room, "session_ids": [session] });
    asks(&bob, &alice, &asks_for).await;
    for _ in 0..3 {
        alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    }
    let next = send_text(&alice, &room, "the next one").await;
    assert_eq!(harness.session_of(&alice, &room, &next).await, session);

    let late = cross_signed_account(harness).await;
    invite_and_join(harness, &alice, &late, &room).await;
    let gone = next_phone(harness, &carol).await;
    carol.matrix.leave(&room).await.expect("leave");
    let replaced = harness.new_device(&dora).await;
    reset_cross_signing(harness, &replaced).await;
    let made_up = harness.new_device(&bob).await;
    let same = next_phone(harness, &bob).await;

    harness
        .forge_to_device(&made_up, &alice, REQUEST, asks_for.clone())
        .await;
    let phones = [&late, &gone, &replaced, &made_up, &same];
    let mut heard = phones.map(|phone| phone.matrix.room_keys());
    for phone in [&late, &gone, &replaced, &same] {
        phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        asks(phone, &alice, &asks_for).await;
    }
    let mut is_given = |phone: usize| {
        let keys = iter::from_fn(|| heard[phone].next().now_or_never().flatten());
        let keys: Vec<(RoomId, RoomKeyId)> = keys.flatten().collect();
        keys.contains(&(room.clone(), RoomKeyId::new(session.clone())))
    };
    sync_all_until(harness, &[&same, &alice], "the room key", async || {
        is_given(4).then_some(())
    })
    .await;
    // It was the last one to ask. What failed is tried again.
    for phone in [&alice, &alice, &alice, &late, &gone, &replaced, &made_up] {
        phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    }
    assert_eq!([0, 1, 2, 3].map(is_given), [false; 4], "late, gone, replaced, made up");
}
