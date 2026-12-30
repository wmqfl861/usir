// SPDX-License-Identifier: AGPL-3.0-only

//! The cases of what a sync does not bring: the events it leaves out of a
//! room's timeline, and that the server deleted a room.

use super::*;

/// The gap in `room` among the items of one sync, which must come ahead of
/// everything else there.
pub(super) fn gap_in(items: &[SyncItem], room: &RoomId) -> Option<TimelineGap> {
    let mut of_room = items.iter().filter(|item| match item {
        SyncItem::Gap { room_id, .. } => room_id == room,
        SyncItem::State(event) | SyncItem::Timeline(event) => event.room_id == *room,
        _ => false,
    });
    let gap = match of_room.next() {
        Some(SyncItem::Gap { gap, .. }) => Some(gap.clone()),
        _ => None,
    };
    let later = of_room.find(|item| matches!(item, SyncItem::Gap { .. }));
    assert_eq!(later, None, "a gap comes first, and there is only one: {items:?}");
    gap
}

/// What the first sync of `account` with something of `room` brings, up to
/// `last`, the latest event there. A busy server takes an event and leaves it
/// out of the syncs for as long as it is still storing an earlier one,
/// whatever room that is of: so `sender`, who has sent it, gets it first.
async fn first_items_up_to(
    harness: &dyn MatrixHarness,
    account: &TestAccount,
    room: &RoomId,
    (sender, last): (&TestAccount, &EventId),
) -> Vec<SyncItem> {
    sees(harness, sender, last).await;
    first_items_of(harness, account, room).await
}

/// The timeline of `room` among `items`.
pub(super) fn timeline_of(items: &[SyncItem], room: &RoomId) -> Vec<RoomEvent> {
    let events = items.iter().filter_map(|item| match item {
        SyncItem::Timeline(event) if event.room_id == *room => Some(event.clone()),
        _ => None,
    });
    events.collect()
}

/// Everything that `account` gets for `gap`, asking for `limit` events at a
/// time.
pub(super) async fn filled(account: &TestAccount, room: &RoomId, gap: TimelineGap, limit: usize) -> Vec<RoomEvent> {
    filled_and_deleted(account, room, gap, limit).await.0
}

/// The same, and which messages there are deleted.
pub(super) async fn filled_and_deleted(
    account: &TestAccount,
    room: &RoomId,
    gap: TimelineGap,
    limit: usize,
) -> (Vec<RoomEvent>, Vec<EventId>) {
    let (mut events, mut deleted) = (Vec::new(), Vec::new());
    let mut next = Some(gap);
    for _ in 0..50 {
        let Some(gap) = next else {
            return (events, deleted);
        };
        let page = account.matrix.fill_gap(room, &gap, limit).await.expect("fill the gap");
        assert!(page.events.len() <= limit, "more than asked for: {:?}", page.events);
        events.splice(0..0, page.events);
        deleted.splice(0..0, page.deleted);
        next = page.left;
    }
    panic!("the gap has no end: {events:?}");
}

fn ids(events: &[RoomEvent]) -> Vec<&EventId> {
    events.iter().map(|event| &event.event_id).collect()
}

/// `alice` sets the topic of `room` `count` times; returns the events. They
/// begin with the same one each time, which makes no new event when that is
/// the topic already.
async fn topics(alice: &TestAccount, room: &RoomId, count: usize) -> Vec<EventId> {
    let mut sent = Vec::new();
    for n in 0..count {
        let topic = StateEvent::new("m.room.topic", json!({ "topic": format!("topic {n}") }));
        sent.push(alice.matrix.send_state(room, topic).await.expect("set the topic"));
    }
    sent
}

/// The topics among `events`.
fn topics_in(events: &[RoomEvent]) -> Vec<&EventId> {
    let topics = events.iter().filter(|event| event.event_type == "m.room.topic");
    topics.map(|event| &event.event_id).collect()
}

/// A device that was offline for more messages than a sync gives (Synapse:
/// 10 a room) learns that some are missing, and gets them in pages: all of
/// them, in order, decrypted and with the sender's identity as in a sync,
/// and none that it had before. Once it keeps up, nothing is missing.
pub async fn messages_left_out_of_a_sync_can_be_fetched(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let seen = send_text(&alice, &room, "seen").await;
    sees(harness, &bob, &seen).await;

    // Bob is offline from here on.
    let mut sent = Vec::new();
    for n in 0..25 {
        sent.push(send_text(&alice, &room, &format!("message {n}")).await);
    }
    let items = first_items_up_to(harness, &bob, &room, (&alice, &sent[24])).await;
    let gap = gap_in(&items, &room).expect("messages are missing");
    let timeline = timeline_of(&items, &room);
    assert!(timeline.len() < sent.len(), "the sync left messages out: {timeline:?}");

    let page = bob.matrix.fill_gap(&room, &gap, 4).await.expect("fill the gap");
    let missed = sent.len() - timeline.len();
    assert_eq!(ids(&page.events), sent[missed - 4..missed].iter().collect::<Vec<_>>());
    let mut events = filled(&bob, &room, gap, 4).await;
    events.extend(timeline);
    assert_eq!(ids(&events), sent.iter().collect::<Vec<_>>());
    let identity = master_key_of(&bob, &alice).await;
    for (n, event) in events.into_iter().enumerate() {
        assert_eq!((&event.room_id, &event.sender), (&room, &alice.user_id));
        assert_eq!(event.content["body"], format!("message {n}"));
        let (device, master_key) = sender_of(event);
        assert_eq!((device, master_key), (Some(alice.device_id()), Some(identity.clone())));
    }

    let next = send_text(&alice, &room, "right away").await;
    let items = items_until(harness, &bob, "the next message", |item| {
        timeline_event(item, &next).is_some()
    });
    assert_eq!(gap_in(&items.await, &room), None, "bob kept up");
}

/// A device that starts late to keep the messages of a room gets all that the
/// server has, also what its syncs brought long ago: from the latest event
/// back to the creation of the room.
pub async fn the_whole_timeline_can_be_fetched(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let mut sent = Vec::new();
    for n in 0..8 {
        sent.push(send_text(&alice, &room, &format!("message {n}")).await);
    }
    sees(harness, &bob, &sent[7]).await;

    let whole = TimelineGap::whole_timeline();
    let page = bob.matrix.fill_gap(&room, &whole, 5).await.expect("the latest events");
    assert_eq!(ids(&page.events), sent[3..].iter().collect::<Vec<_>>());
    let events = filled(&bob, &room, whole, 5).await;
    assert_eq!(events[0].event_type, "m.room.create", "{events:?}");
    let messages = events.iter().filter(|event| event.state_key.is_none());
    let bodies: Vec<_> = messages
        .map(|event| (&event.event_id, event.content["body"].clone()))
        .collect();
    let expected = sent
        .iter()
        .enumerate()
        .map(|(n, id)| (id, json!(format!("message {n}"))));
    assert_eq!(bodies, expected.collect::<Vec<_>>());
}

/// To a device that is new to a room, after joining it or after logging in,
/// everything before what its first sync gives is missing, back to the
/// creation of the room. A room that came whole has no gap.
pub async fn new_rooms_have_a_gap_back_to_their_beginning(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    let items = first_items_of(harness, &alice, &room).await;
    assert_eq!(gap_in(&items, &room), None, "alice has everything: {items:?}");
    let before = topics(&alice, &room, 15).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    let after = topics(&alice, &room, 3).await;
    let second = harness.new_device(&alice).await;
    // As in `first_items_up_to`.
    sees(harness, &alice, &after[2]).await;

    let all: Vec<&EventId> = before.iter().chain(&after).collect();
    for (device, limit) in [(&bob, 7), (&second, 1000)] {
        let items = first_items_of(harness, device, &room).await;
        let gap = gap_in(&items, &room).expect("the earlier events are missing");
        let mut events = filled(device, &room, gap, limit).await;
        assert_eq!(events[0].event_type, "m.room.create", "{events:?}");
        assert_eq!(events[0].state_key.as_deref(), Some(""));
        events.extend(timeline_of(&items, &room));
        assert_eq!(topics_in(&events), all, "{}", device.user_id);
        let once: BTreeSet<&EventId> = ids(&events).into_iter().collect();
        assert_eq!(once.len(), events.len(), "an event came twice: {events:?}");
    }
}

/// What the history visibility hides from the account does not come, and the
/// gap ends all the same.
pub async fn gaps_keep_to_the_history_visibility(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let joined = json!({ "history_visibility": "joined" });
    let room = plain_room(&alice, vec![StateEvent::new("m.room.history_visibility", joined)]).await;
    topics(&alice, &room, 12).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    let after = topics(&alice, &room, 12).await;

    let items = first_items_up_to(harness, &bob, &room, (&alice, &after[11])).await;
    let gap = gap_in(&items, &room).expect("events are missing");
    let mut events = filled(&bob, &room, gap, 5).await;
    events.extend(timeline_of(&items, &room));
    assert_eq!(topics_in(&events), after.iter().collect::<Vec<_>>());
}

/// In a direct chat, the events of a third account do not come out of a gap
/// either.
pub async fn gaps_of_direct_chats_leave_third_accounts_out(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let carol = cross_signed_account(harness).await;
    let seen = send_text(&alice, &room, "seen").await;
    sees(harness, &bob, &seen).await;

    // Bob is offline from here on.
    invite_and_join(harness, &alice, &carol, &room).await;
    register_peer(harness, &carol, &alice, &room).await;
    let from_carol = send_text(&carol, &room, "let me in").await;
    let mut sent = Vec::new();
    for n in 0..12 {
        sent.push(send_text(&alice, &room, &format!("message {n}")).await);
    }

    let items = first_items_up_to(harness, &bob, &room, (&alice, &sent[11])).await;
    let gap = gap_in(&items, &room).expect("events are missing");
    let mut events = filled(&bob, &room, gap, 1000).await;
    events.extend(timeline_of(&items, &room));
    for event in &events {
        assert_eq!(event.sender, alice.user_id, "{event:?}");
        assert_ne!(event.event_id, from_carol);
    }
    let messages = events.iter().filter(|event| event.state_key.is_none());
    let messages: Vec<&EventId> = messages.map(|event| &event.event_id).collect();
    assert_eq!(messages, sent.iter().collect::<Vec<_>>());
}

/// Whoever has nothing to show between two gaps can take them as one, which
/// brings what is missing at both, and what came between them once more.
pub async fn two_gaps_can_be_taken_as_one(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    let mut set = topics(&alice, &room, 2).await;
    sees(harness, &bob, &set[1]).await;

    // Bob is offline, comes back for one sync, and is offline again.
    let (mut gaps, mut latest) = (Vec::new(), Vec::new());
    for _ in 0..2 {
        set.extend(topics(&alice, &room, 13).await);
        let last = set.last().expect("the topics");
        let items = first_items_up_to(harness, &bob, &room, (&alice, last)).await;
        gaps.push(gap_in(&items, &room).expect("events are missing"));
        latest = timeline_of(&items, &room);
    }
    let both = bob.matrix.join_gaps(&gaps[0], &gaps[1]).expect("they are gaps");
    let mut events = filled(&bob, &room, both, 7).await;
    events.extend(latest.clone());
    assert_eq!(topics_in(&events), set[2..].iter().collect::<Vec<_>>());

    // Whoever has nothing from before the second one goes back to the
    // beginning.
    let whole = TimelineGap::whole_timeline();
    let all = bob.matrix.join_gaps(&whole, &gaps[1]).expect("they are gaps");
    let mut events = filled(&bob, &room, all, 40).await;
    events.extend(latest);
    assert_eq!(events[0].event_type, "m.room.create", "{events:?}");
    assert_eq!(topics_in(&events), set.iter().collect::<Vec<_>>());

    let text = TimelineGap::new("gap");
    for (earlier, later) in [(&text, &gaps[1]), (&gaps[0], &text)] {
        assert_eq!(bob.matrix.join_gaps(earlier, later), None);
    }
}

/// Not every gap goes back to where the room begins: between two syncs only
/// that is missing which came in between.
pub async fn gaps_say_whether_they_go_to_the_beginning(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    let first = topics(&alice, &room, 1).await;
    sees(harness, &bob, &first[0]).await;
    let set = topics(&alice, &room, 13).await;
    let items = first_items_up_to(harness, &bob, &room, (&alice, &set[12])).await;
    let between = gap_in(&items, &room).expect("events are missing");
    let phone = harness.new_device(&bob).await;
    let items = first_items_of(harness, &phone, &room).await;
    let before = gap_in(&items, &room).expect("events are missing");

    let goes_back = |gap: &TimelineGap| phone.matrix.goes_to_the_beginning(gap);
    let both = |earlier, later| phone.matrix.join_gaps(earlier, later).expect("they are gaps");
    let whole = TimelineGap::whole_timeline();
    for gap in [&whole, &before, &both(&whole, &between), &both(&before, &between)] {
        assert!(goes_back(gap), "{gap}");
        let page = phone.matrix.fill_gap(&room, gap, 1).await.expect("the gap is filled");
        assert!(goes_back(&page.left.expect("there is more")), "{gap}");
    }
    assert!(!goes_back(&between), "{between}");
    let page = phone
        .matrix
        .fill_gap(&room, &between, 1)
        .await
        .expect("the gap is filled");
    assert!(!goes_back(&page.left.expect("there is more")), "{between}");
    assert!(!goes_back(&TimelineGap::new("gap")));

    // Whoever had it before the first sync of this device goes on from there.
    let since = both(&between, &before);
    assert!(!goes_back(&since), "{since}");
    let mut events = filled(&phone, &room, since, 40).await;
    events.extend(timeline_of(&items, &room));
    assert_eq!(topics_in(&events), set[1..].iter().collect::<Vec<_>>());
}

/// A gap that the server does not take any more has an error of its own,
/// unlike a room this device does not know and a text that is no gap.
pub async fn refused_gaps_have_their_own_code(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    first_items_of(harness, &alice, &room).await;
    let gap = harness.refused_gap().await;
    let refused = alice.matrix.fill_gap(&room, &gap, 10).await;
    assert_refused(refused, ErrorKind::NotFound, codes::GAP_REFUSED, "an old gap");
    let unknown = alice.matrix.fill_gap(&RoomId::new("!unknown:hs.test"), &gap, 10).await;
    assert_refused(unknown, ErrorKind::NotFound, M_NOT_FOUND, "an unknown room");
    for text in ["", "gap", "{}", "[]"] {
        let malformed = alice.matrix.fill_gap(&room, &TimelineGap::new(text), 10).await;
        assert_refused(malformed, ErrorKind::InvalidInput, INVALID_INPUT, text);
    }
}

/// The server deletes a room with everyone in it, as it does with the
/// channels of a dissolved community, and no sync says so. A device that
/// still has the room learns it from the second sync after a start, once.
/// Being removed from a room is something else: a sync says so. An invite to
/// a deleted room can still be declined.
pub async fn deleted_rooms_are_gone(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let bob = harness.new_account().await;
    let mut rooms = Vec::new();
    for _ in 0..3 {
        let room = plain_room(&alice, Vec::new()).await;
        invite_and_join(harness, &alice, &bob, &room).await;
        sync_until(harness, &bob, "the join", |item| {
            membership_event(item, &room, &bob.user_id, "join")
        })
        .await;
        rooms.push(room);
    }
    let [deleted, removed, kept] = &rooms[..] else {
        panic!("three rooms");
    };
    let carol = harness.new_account().await;
    alice
        .matrix
        .invite(deleted, &carol.user_id)
        .await
        .expect("invite carol");
    sync_until(harness, &carol, "the invite", |item| invited(item, deleted)).await;

    // Bob's phone is off while this happens.
    harness.delete_room(&alice, deleted).await;
    alice.matrix.kick(removed, &bob.user_id, None).await.expect("kick bob");
    let bob = harness.restart(bob).await;
    let creator = async || bob.matrix.room_creator(deleted).await.expect("the creator");
    assert_eq!(creator().await.as_ref(), Some(&alice.user_id), "before the first sync");
    let mut syncs = Vec::new();
    for _ in 0..3 {
        syncs.push(bob.matrix.sync_once(harness.sync_timeout()).await.expect("sync"));
    }
    assert_eq!(creator().await.as_ref(), Some(&alice.user_id), "of a room that is gone");
    let kicked = |item: &SyncItem| membership_event(item, removed, &bob.user_id, "leave").is_some();
    assert!(syncs[0].iter().any(kicked), "{:?}", syncs[0]);
    let gone: Vec<Vec<&RoomId>> = syncs
        .iter()
        .map(|items| {
            let gone = items.iter().filter_map(|item| match item {
                SyncItem::Gone { room_id } => Some(room_id),
                _ => None,
            });
            gone.collect()
        })
        .collect();
    assert_eq!(gone, [vec![], vec![deleted], vec![]]);
    let state = bob.matrix.room_state(deleted).await;
    assert_refused(
        state,
        ErrorKind::Forbidden,
        M_FORBIDDEN,
        "the state of the deleted room",
    );
    let join = carol.matrix.join(deleted).await;
    assert_eq!(join.expect_err("nobody can join").kind, ErrorKind::NotFound);
    carol.matrix.leave(deleted).await.expect("decline the invite");

    // The other room goes on, and the next start has nothing to tell.
    let bob = harness.restart(bob).await;
    let topic = topics(&alice, kept, 1).await;
    let mut items = items_until(harness, &bob, "the topic", |item| {
        timeline_event(item, &topic[0]).is_some()
    })
    .await;
    for _ in 0..2 {
        items.extend(bob.matrix.sync_once(harness.sync_timeout()).await.expect("sync"));
    }
    assert!(
        !items.iter().any(|item| matches!(item, SyncItem::Gone { .. })),
        "{items:?}"
    );
}
