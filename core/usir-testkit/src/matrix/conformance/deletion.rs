// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of deleted messages: what the members of a room still get of
//! one, and who may delete which.

use usir_types::matrix::codes::MESSAGE_DELETED;

use super::*;

/// Of a deletion among the events of a room: who deleted which message.
/// It comes in the clear, also in an encrypted room.
fn deletion(event: &RoomEvent) -> Option<(UserId, EventId)> {
    if event.event_type != "m.room.redaction" {
        return None;
    }
    assert_eq!(event.encryption, EventEncryption::Plain);
    let message = event.content["redacts"].as_str().expect("the message it is about");
    Some((event.sender.clone(), EventId::new(message)))
}

/// Of a deleted message nobody in the room gets anything any more, the one
/// who sent and deleted it included: not by its ID, in a sync, from a gap or
/// for a report. What comes is that it was deleted, and with what was missing
/// also which one was there. Deleting it once more changes nothing.
pub async fn deleted_messages_are_gone(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let seen = send_text(&alice, &room, "deleted after bob saw it").await;
    sees(harness, &bob, &seen).await;

    // The next sync has room for the latest events only. The first of these
    // is in the gap before them, the last among them.
    let mut sent = Vec::new();
    for n in 0..12 {
        sent.push(send_text(&alice, &room, &format!("message {n}")).await);
    }
    let deleted = [seen, sent.remove(0), sent.pop().expect("a message")];
    for message in &deleted {
        for time in ["once", "once more"] {
            let done = alice.matrix.redact(&room, message).await;
            done.unwrap_or_else(|err| panic!("delete a message {time}: {err:?}"));
        }
    }

    for device in [&bob, &alice] {
        let who = &device.user_id;
        let is_last = |item: &SyncItem| match item {
            SyncItem::Timeline(event) => deletion(event).is_some_and(|(_, message)| message == deleted[2]),
            _ => false,
        };
        let items = items_until(harness, device, "the last deletion", is_last).await;
        let gap = gap_in(&items, &room).expect("the first messages are missing");
        let (mut events, gone) = filled_and_deleted(device, &room, gap, 4).await;
        assert!(
            gone.contains(&deleted[1]) && !gone.contains(&deleted[2]),
            "{who}: {gone:?}"
        );
        events.extend(timeline_of(&items, &room));
        let deletions: Vec<_> = events.iter().filter_map(deletion).collect();
        let expected = deleted.clone().map(|message| (alice.user_id.clone(), message));
        assert_eq!(deletions, expected, "{who}");
        let messages = events.iter().filter(|event| sent.contains(&event.event_id));
        let readable = messages.filter(|event| event.content["body"].is_string()).count();
        assert_eq!(readable, sent.len(), "{who} has the others: {events:?}");
        let left = events.iter().find(|event| deleted.contains(&event.event_id));
        assert_eq!(left, None, "{who} got a deleted message");

        for message in &deleted {
            let found = device.matrix.event(&room, message).await;
            assert_refused(found, ErrorKind::NotFound, MESSAGE_DELETED, "a deleted message");
            let events = std::slice::from_ref(message);
            let keys = device.crypto.message_keys(&room, events, &|_| true).await;
            let refused = keys.expect_err("the keys of a deleted message");
            assert_eq!(refused.kind, ErrorKind::InvalidInput, "{refused:?}");
        }
    }
}

/// An account deletes its own messages, and those of others with the power
/// level that the room sets for it, which its creator has.
pub async fn who_may_delete_a_message(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    for account in [&alice, &bob] {
        set_rule(harness, account, &room, KeyRule::Unencrypted).await;
    }
    let hers = send_text(&alice, &room, "of alice").await;
    let his = send_text(&bob, &room, "of bob").await;
    let last = send_text(&bob, &room, "of bob as well").await;

    let refused = bob.matrix.redact(&room, &hers).await;
    assert_refused(refused, ErrorKind::Forbidden, M_FORBIDDEN, "a message of alice");
    let stays = alice.matrix.event(&room, &hers).await.expect("the message");
    assert_eq!(stays.content["body"], "of alice");
    alice.matrix.redact(&room, &his).await.expect("delete as the creator");
    let told = sync_until(harness, &bob, "the deletion", |item| match item {
        SyncItem::Timeline(event) if event.room_id == room => deletion(event),
        _ => None,
    });
    assert_eq!(told.await, (alice.user_id.clone(), his.clone()));
    let gone = bob.matrix.event(&room, &his).await;
    assert_refused(gone, ErrorKind::NotFound, MESSAGE_DELETED, "a deleted message");

    // The server looks an event up only for an account that may not delete
    // every message.
    let unknown = EventId::new("$not-an-event-of-this-room");
    let refused = bob.matrix.redact(&room, &unknown).await;
    assert_refused(refused, ErrorKind::NotFound, M_NOT_FOUND, "an unknown event");
    let refused = bob.matrix.event(&room, &unknown).await;
    assert_refused(refused, ErrorKind::NotFound, M_NOT_FOUND, "an unknown event");
    alice.matrix.redact(&room, &unknown).await.expect("nothing to delete");

    let power = json!({ "users": { bob.user_id.as_str(): 50 } });
    let moderator = StateEvent::new("m.room.power_levels", power);
    alice.matrix.send_state(&room, moderator).await.expect("empower bob");
    bob.matrix.redact(&room, &hers).await.expect("delete as a moderator");
    let gone = alice.matrix.event(&room, &hers).await;
    assert_refused(gone, ErrorKind::NotFound, MESSAGE_DELETED, "a deleted message");

    bob.matrix.leave(&room).await.expect("leave");
    let refused = bob.matrix.redact(&room, &last).await;
    assert_refused(refused, ErrorKind::Forbidden, M_FORBIDDEN, "a room that bob left");
    // A device that logs in later does not know that there is one.
    let later = harness.new_device(&bob).await;
    later.matrix.sync_once(Duration::ZERO).await.expect("sync");
    let unknown = "a room that this device does not know";
    let refused = later.matrix.redact(&room, &last).await;
    assert_refused(refused, ErrorKind::NotFound, M_NOT_FOUND, unknown);
    let refused = later.matrix.event(&room, &last).await;
    assert_refused(refused, ErrorKind::NotFound, M_NOT_FOUND, unknown);
    let elsewhere = RoomId::new(format!("!nowhere:{}", server_of(&bob.user_id)));
    let refused = bob.matrix.redact(&elsewhere, &last).await;
    assert_eq!(refused.expect_err("an unknown room").kind, ErrorKind::NotFound);
}
