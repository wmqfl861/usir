// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of messages under an ID of their device, by which it sends one
//! again when it does not know whether the server has it, and of rooms that
//! take none any more.

use usir_types::MessageId;
use usir_types::error::codes::M_UNKNOWN;
use usir_types::room_creation::creation_event;

use super::gaps::timeline_of;
use super::*;

/// Sends `content` from `from` under `id`, which must succeed.
async fn sent_as(from: &TestAccount, room: &RoomId, id: &MessageId, content: &Value) -> SentMessage {
    let sent = from.matrix.send_message_as(room, id, "m.room.message", content.clone());
    sent.await.expect("send a message")
}

/// The same, for whoever only wants the event.
async fn send_as(from: &TestAccount, room: &RoomId, id: &MessageId, content: &Value) -> EventId {
    sent_as(from, room, id, content).await.event_id
}

fn text(body: &str) -> Value {
    json!({ "msgtype": "m.text", "body": body })
}

/// What a device sends again under the same ID is the message that the server
/// has, whatever it says the second time, and whatever came in between:
/// nobody gets another one. Another device of the account has IDs of its own,
/// and so has another account.
pub async fn a_message_sent_again_is_the_same(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let tablet = harness.new_device(&alice).await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    for account in [&alice, &tablet, &bob] {
        set_rule(harness, account, &room, KeyRule::Unencrypted).await;
    }

    let id = MessageId::new("01941f29-7c00-7000-8000-000000000001");
    let first = send_as(&alice, &room, &id, &text("of alice")).await;
    assert_eq!(send_as(&alice, &room, &id, &text("at once")).await, first);
    let of_tablet = send_as(&tablet, &room, &id, &text("of her tablet")).await;
    let of_bob = send_as(&bob, &room, &id, &text("of bob")).await;
    assert_eq!(send_as(&alice, &room, &id, &text("later")).await, first);
    let other = MessageId::new("01941f29-7c00-7000-8000-000000000002");
    let last = send_as(&alice, &room, &other, &text("of alice")).await;

    let sent = [
        (&first, "of alice"),
        (&of_tablet, "of her tablet"),
        (&of_bob, "of bob"),
        (&last, "of alice"),
    ];
    for device in [&alice, &tablet, &bob] {
        let items = items_until(harness, device, "the last message", |item| {
            timeline_event(item, &last).is_some()
        });
        let events = timeline_of(&items.await, &room);
        let messages = events.iter().filter(|event| event.event_type == "m.room.message");
        let messages: Vec<_> = messages
            .map(|event| (&event.event_id, event.content["body"].as_str().expect("a text")))
            .collect();
        assert_eq!(messages, sent, "{}", device.device_id());
    }
}

/// With each of its messages a device gets the ID back that it sent it under,
/// however the message comes, also after the app was closed before it had
/// stored that. Nobody else gets it, not even another device of the account.
/// The message says what it said, encrypted or not, and has the room key of
/// which the device heard when it sent it.
pub async fn a_device_knows_its_messages_again(harness: &dyn MatrixHarness) {
    let (alice, bob, encrypted) = shared_encrypted_room(harness).await;
    let tablet = harness.new_device(&alice).await;
    let plain = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &plain).await;
    let earlier = send_text(&alice, &encrypted, "earlier").await;
    let mut content = text("in return");
    content["m.relates_to"] = json!({ "m.in_reply_to": { "event_id": earlier } });

    let mut alice = alice;
    for (n, room) in [encrypted, plain].iter().enumerate() {
        if alice.matrix.key_rule(room).is_none() {
            set_rule(harness, &alice, room, KeyRule::Unencrypted).await;
        }
        let id = MessageId::new(format!("01941f29-7c00-7000-8000-00000000000{n}"));
        let SentMessage {
            event_id: event,
            room_key,
        } = sent_as(&alice, room, &id, &content).await;
        let in_sync = sees(harness, &alice, &event).await;
        // The app ends before it has stored what the sync brought.
        alice = harness.reopen(alice).await;
        let in_next = sees(harness, &alice, &event).await;
        let by_id = alice.matrix.event(room, &event).await.expect("the message");
        let whole = TimelineGap::whole_timeline();
        let page = alice
            .matrix
            .fill_gap(room, &whole, 10)
            .await
            .expect("the latest events");
        let in_gap = page.events.into_iter().find(|found| found.event_id == event);
        let in_gap = in_gap.expect("the message");
        for found in [&in_sync, &in_next, &by_id, &in_gap] {
            assert_eq!(found.sent_as, Some(id.clone()), "{found:?}");
            assert_eq!(found.content, content);
            let encrypted_with = match &found.encryption {
                EventEncryption::Decrypted { room_key, .. } => Some(room_key),
                _ => None,
            };
            assert_eq!(encrypted_with, room_key.as_ref(), "{found:?}");
        }
        for other in [&bob, &tablet] {
            let found = sees(harness, other, &event).await;
            assert_eq!(found.sent_as, None, "{}", other.device_id());
        }
    }
}

/// A message can only relate to an event that the server has, and everybody in
/// a room has the event that created it. What replaces that one comes as what
/// it says, and not as a change of it. A device that cannot read it learns
/// what it replaces.
pub async fn a_message_can_relate_to_the_creation_of_its_room(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let creation = creation_event(&room).expect("the ID of the room is a hash");
    let unknown = EventId::new("$AIhupsPu-3uczvYLKFPYh3SgCCpqWaBP-fh_oNYG_UM");
    let replacing = |event: &EventId| {
        let relation = json!({ "rel_type": "m.replace", "event_id": event });
        json!({ "v": 1, "m.relates_to": relation })
    };
    let event_type = "org.usir.community.recall";
    let refused = alice.matrix.send_message(&room, event_type, replacing(&unknown)).await;
    let what = "a relation to nothing";
    assert_refused(refused, ErrorKind::InvalidInput, M_UNKNOWN, what);

    let sent = alice.matrix.send_message(&room, event_type, replacing(&creation)).await;
    let sent = sent.expect("a relation to the creation of the room");
    for device in [&alice, &bob] {
        let found = sees(harness, device, &sent).await;
        assert_eq!(
            (found.event_type.as_str(), &found.content),
            (event_type, &replacing(&creation))
        );
        assert!(
            matches!(found.encryption, EventEncryption::Decrypted { .. }),
            "{found:?}"
        );
    }
    let created = bob.matrix.room_creation(&room).await.expect("the creation");
    assert!(created.is_some());

    let tablet = harness.new_device(&bob).await;
    first_items_of(harness, &tablet, &room).await;
    let found = tablet.matrix.event(&room, &sent).await.expect("the event");
    assert_eq!(found.encryption, EventEncryption::UnableToDecrypt);
    assert_eq!(
        (found.event_type.as_str(), &found.content["m.relates_to"]),
        ("m.room.encrypted", &replacing(&creation)["m.relates_to"])
    );
}

/// A room that the account has left takes nothing from it: the same whether
/// the server says so or the device knows it by itself. Once a sync has
/// brought it, the device knows that the account is out, also when the app is
/// opened again.
pub async fn nothing_goes_to_a_room_that_was_left(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    let elsewhere = harness.new_device(&bob).await;
    for device in [&bob, &elsewhere] {
        set_rule(harness, device, &room, KeyRule::Unencrypted).await;
    }
    bob.matrix.leave(&room).await.expect("leave");
    // The other device has not heard of it yet.
    for device in [&bob, &elsewhere] {
        let refused = refused_text(device, &room).await;
        assert_refused(Err::<(), _>(refused), ErrorKind::Forbidden, M_FORBIDDEN, "a message");
        let topic = StateEvent::new("m.room.topic", json!({ "topic": "bob was here" }));
        let refused = device.matrix.send_state(&room, topic).await;
        assert_refused(refused, ErrorKind::Forbidden, M_FORBIDDEN, "a state event");
    }
    for device in [bob, elsewhere] {
        let left = |item: &SyncItem| membership_event(item, &room, &device.user_id, "leave");
        sync_until(harness, &device, "the leave", left).await;
        let device = harness.restart(device).await;
        let own = device
            .matrix
            .state(&room, "m.room.member", device.user_id.as_str())
            .await;
        let own = own.expect("the device knows the room").expect("the own membership");
        assert_eq!(own["membership"], "leave", "{}", device.device_id());
    }
}
