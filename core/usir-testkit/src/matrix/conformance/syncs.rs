// SPDX-License-Identifier: AGPL-3.0-only

//! What a sync waits for, what ends it early, and what comes again after a
//! restart because nobody has stored it.

use futures::future::join;

use super::*;

/// A sync that waits for news can be given up. The next one brings what has
/// come since the last one that was not.
pub async fn waiting_syncs_can_be_given_up(harness: &dyn MatrixHarness) {
    let (alice, bob) = (harness.new_account().await, harness.new_account().await);
    let room = plain_room(&alice, Vec::new()).await;
    invite_and_join(harness, &alice, &bob, &room).await;
    // Nobody waits yet.
    alice.matrix.interrupt_sync();
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    for bob_leaves in [false, true] {
        let give_up = async { alice.matrix.interrupt_sync() };
        let (given_up, ()) = join(alice.matrix.sync_once(Duration::from_secs(60)), give_up).await;
        assert_eq!(given_up.unwrap_err().kind, ErrorKind::Cancelled);
        if bob_leaves {
            bob.matrix.leave(&room).await.expect("leave");
        }
    }
    sync_until(harness, &alice, "bob leaving", |item| {
        membership_event(item, &room, &bob.user_id, "leave")
    })
    .await;
}

/// A device hears when another one of its account has come, and when that has
/// gone.
pub async fn other_devices_of_the_account_are_noticed(harness: &dyn MatrixHarness) {
    let noticed = |item: &SyncItem| (*item == SyncItem::OwnDevices).then_some(());
    let phone = harness.new_account().await;
    let items = phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert!(!items.contains(&SyncItem::OwnDevices), "it is the only one");
    let other = harness.new_device(&phone).await;
    sync_until(harness, &other, "the first device", noticed).await;
    sync_until(harness, &phone, "the second device", noticed).await;
    other.matrix.log_out().await.expect("log out");
    sync_until(harness, &phone, "that the second device is gone", noticed).await;
}

/// A device hears when the peer of a direct chat has another phone, when the
/// peer's identity vouches for that one, and when it is gone. Nobody hears of
/// the phones of the people in their communities.
pub async fn new_phones_of_the_peer_are_noticed(harness: &dyn MatrixHarness) {
    let (alice, bob, _) = shared_encrypted_room(harness).await;
    let key = new_recovery_key(&bob);
    bob.crypto.enable_recovery(&key).await.expect("enable recovery");
    let news = SyncItem::PeerDevices {
        user_id: bob.user_id.clone(),
    };
    let noticed = |item: &SyncItem| (*item == news).then_some(());
    let phones = async || {
        let devices = alice.matrix.devices(&bob.user_id).await.expect("the devices");
        let vouched_for = devices.iter().filter(|device| device.signed_by.is_some());
        (devices.len(), vouched_for.count())
    };

    let second = harness.new_device(&bob).await;
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    sync_until(harness, &alice, "the second phone", noticed).await;
    assert_eq!(phones().await, (2, 1));
    second.crypto.recover(&key).await.expect("recover");
    sync_until(harness, &alice, "that it is the peer's", noticed).await;
    assert_eq!(phones().await, (2, 2));
    second.matrix.log_out().await.expect("log out");
    sync_until(harness, &alice, "that the second phone is gone", noticed).await;
    assert_eq!(phones().await, (1, 1));

    let carol = cross_signed_account(harness).await;
    let community = encrypted_room(harness, &carol, &[&alice]).await;
    for member in [&alice, &carol] {
        set_rule(harness, member, &community, its_own_space(&community)).await;
    }
    let second = harness.new_device(&carol).await;
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let last = send_text(&carol, &community, "from the first phone").await;
    let items = items_until(harness, &alice, "the message", |item| {
        timeline_event(item, &last).is_some()
    })
    .await;
    let of_phones: Vec<_> = items
        .iter()
        .filter(|item| matches!(item, SyncItem::PeerDevices { .. }))
        .collect();
    assert_eq!(of_phones, Vec::<&SyncItem>::new());
}

/// The peer gets another phone while the app is closed. That is told even when
/// the app says only after its first sync whom it has a chat with.
pub async fn new_phones_from_before_a_rule_are_noticed(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let news = SyncItem::PeerDevices {
        user_id: bob.user_id.clone(),
    };
    let hears_of_the_next = async |alice: &TestAccount| {
        let next = send_text(&bob, &room, "from the first phone").await;
        let is_next = |item: &SyncItem| timeline_event(item, &next).is_some();
        items_until(harness, alice, "the message", is_next).await
    };

    let alice = harness.restart(alice).await;
    let second = harness.new_device(&bob).await;
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let items = hears_of_the_next(&alice).await;
    assert!(!items.contains(&news), "nobody has said yet that he is a peer");
    register_peer(harness, &alice, &bob, &room).await;
    let noticed = |item: &SyncItem| (*item == news).then_some(());
    sync_until(harness, &alice, "the second phone", noticed).await;

    // That was it: the next time there is nothing to tell.
    let alice = harness.restart(alice).await;
    let items = hears_of_the_next(&alice).await;
    register_peer(harness, &alice, &bob, &room).await;
    let items = [items, hears_of_the_next(&alice).await].concat();
    assert!(!items.contains(&news), "nothing has changed");
}

/// The type of the to-device messages in these cases.
const NOTE: &str = "org.usir.test.note";

/// `from` sends the note `n` to the device `to`.
async fn send_note(from: &TestAccount, to: &TestAccount, n: u64) {
    let key = master_key_of(from, to).await;
    let target = DeviceTarget {
        user_id: to.user_id.clone(),
        device_id: to.device_id(),
    };
    let sent = from
        .matrix
        .send_to_device(NOTE, &[target], &key, json!({ "n": n }))
        .await;
    assert!(sent.expect("send a note").failed.is_empty());
}

/// Syncs `account` until the message `last` and the note `n` have come, and
/// returns the messages of the room, whose text must be readable, and the
/// notes, both in the order in which they came.
async fn brought(
    harness: &dyn MatrixHarness,
    account: &TestAccount,
    last: &EventId,
    n: u64,
) -> (Vec<EventId>, Vec<u64>) {
    let (mut messages, mut notes) = (Vec::new(), Vec::new());
    for _ in 0..harness.max_syncs() {
        for item in account.matrix.sync_once(harness.sync_timeout()).await.expect("sync") {
            match item {
                SyncItem::Timeline(event) if event.state_key.is_none() => {
                    assert!(event.content["body"].is_string(), "{event:?}");
                    messages.push(event.event_id);
                }
                SyncItem::ToDevice(event) if event.event_type == NOTE => {
                    notes.push(event.content["n"].as_u64().expect("a number"));
                }
                _ => {}
            }
        }
        if messages.contains(last) && notes.contains(&n) {
            return (messages, notes);
        }
    }
    panic!("{} got only {messages:?} and {notes:?}", account.user_id);
}

/// What an app has not stored comes again when it is opened the next time,
/// in the same order and before anything newer: the messages of a room, and
/// the to-device messages, which the server gives only once. What it has
/// stored does not.
pub async fn what_was_not_stored_comes_again(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let mut bob = harness.restart(bob).await;
    let mut sent = Vec::new();
    let mut one_more = async |bob: &TestAccount| {
        let n = sent.len();
        sent.push(send_text(&alice, &room, &format!("message {n}")).await);
        send_note(&alice, bob, n as u64).await;
        sent.clone()
    };

    let events = one_more(&bob).await;
    assert_eq!(brought(harness, &bob, &events[0], 0).await, (events.clone(), vec![0]));
    let events = one_more(&bob).await;
    assert_eq!(
        brought(harness, &bob, &events[1], 1).await,
        (events[1..].to_vec(), vec![1])
    );
    // Nobody has stored anything.
    bob = harness.reopen(bob).await;
    assert_eq!(brought(harness, &bob, &events[1], 1).await, (events, vec![0, 1]));

    let stored = bob.matrix.position();
    let events = one_more(&bob).await;
    assert_eq!(
        brought(harness, &bob, &events[2], 2).await,
        (events[2..].to_vec(), vec![2])
    );
    assert!(bob.matrix.position() > stored);
    bob.matrix.taken(stored).await.expect("the first two are stored");
    // The app ends twice in a row, and more has come in the meantime.
    bob = harness.reopen(bob).await;
    assert_eq!(
        brought(harness, &bob, &events[2], 2).await,
        (events[2..].to_vec(), vec![2])
    );
    let events = one_more(&bob).await;
    bob = harness.reopen(bob).await;
    assert_eq!(
        brought(harness, &bob, &events[3], 3).await,
        (events[2..].to_vec(), vec![2, 3])
    );

    // All of it is stored.
    bob = harness.restart(bob).await;
    let events = one_more(&bob).await;
    assert_eq!(
        brought(harness, &bob, &events[4], 4).await,
        (events[4..].to_vec(), vec![4])
    );
}

/// How many events of that type `items` have of the state of `room`. A small
/// room has all of it in its timeline.
fn state_events(items: &[SyncItem], room: &RoomId, event_type: &str) -> usize {
    let events = items.iter().filter_map(|item| match item {
        SyncItem::State(event) | SyncItem::Timeline(event) => Some(event),
        _ => None,
    });
    let events = events.filter(|event| event.room_id == *room && event.state_key.is_some());
    events.filter(|event| event.event_type == event_type).count()
}

/// How the account came into rooms and out of them, that it was invited, and
/// that another device of it has come, comes again as well as long as nobody
/// has stored it. What the device knows of an invitation it does not forget
/// until then.
pub async fn unstored_changes_of_the_rooms_come_again(harness: &dyn MatrixHarness) {
    let (alice, bob) = (harness.new_account().await, harness.new_account().await);
    let mut rooms = Vec::new();
    for _ in 0..3 {
        let room = plain_room(&alice, Vec::new()).await;
        invite_and_join(harness, &alice, &bob, &room).await;
        first_items_of(harness, &bob, &room).await;
        rooms.push(room);
    }
    let [deleted, removed, left] = &rooms[..] else {
        panic!("three rooms");
    };
    let mut bob = harness.restart(bob).await;
    harness.delete_room(&alice, deleted).await;
    alice.matrix.kick(removed, &bob.user_id, None).await.expect("kick bob");
    bob.matrix.leave(left).await.expect("leave");
    let joined = plain_room(&alice, Vec::new()).await;
    alice.matrix.invite(&joined, &bob.user_id).await.expect("invite");
    bob.matrix.join(&joined).await.expect("join");
    let waiting = plain_room(&alice, Vec::new()).await;
    alice.matrix.invite(&waiting, &bob.user_id).await.expect("invite");
    // It shows its keys with its first sync.
    let other = harness.new_device(&bob).await;
    other.matrix.sync_once(harness.sync_timeout()).await.expect("sync");

    // The first two times nobody stores what comes, the third time somebody
    // has.
    for time in ["first", "second", "third"] {
        let mut items = Vec::new();
        for _ in 0..3 {
            items.extend(bob.matrix.sync_once(harness.sync_timeout()).await.expect("sync"));
        }
        let gone = items.iter().filter_map(|item| match item {
            SyncItem::Gone { room_id } => Some(room_id),
            _ => None,
        });
        let gone: Vec<&RoomId> = gone.collect();
        let kicked = |item: &&SyncItem| membership_event(item, removed, &bob.user_id, "leave").is_some();
        let kicked = items.iter().filter(kicked).count();
        let created = state_events(&items, &joined, "m.room.create");
        let invited = items.iter().filter(|item| invited(item, &waiting).is_some()).count();
        let devices = items.iter().filter(|item| **item == SyncItem::OwnDevices).count();
        let expected = if time == "third" {
            (vec![], 0, 0, 0, 0)
        } else {
            (vec![deleted], 1, 1, 1, 1)
        };
        let brought = (gone, kicked, created, invited, devices);
        assert_eq!(brought, expected, "the {time} time: {items:?}");
        bob = if time == "first" {
            harness.reopen(bob).await
        } else {
            harness.restart(bob).await
        };
        let creator = bob.matrix.room_creator(&waiting).await;
        assert_eq!(creator, Ok(Some(alice.user_id.clone())), "after the {time} time");
    }
}

/// So does the first sync of a new device, with the whole state of a room.
pub async fn an_unstored_first_sync_comes_again(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let topic = StateEvent::new("m.room.topic", json!({ "topic": "here for long" }));
    let room = plain_room(&alice, vec![topic]).await;
    // Her first device shows its keys.
    alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    let mut phone = harness.new_device(&alice).await;
    for time in ["first", "second"] {
        let items = first_items_of(harness, &phone, &room).await;
        for event_type in ["m.room.create", "m.room.topic"] {
            let found = state_events(&items, &room, event_type);
            assert_eq!(found, 1, "{event_type}, the {time} time: {items:?}");
        }
        assert!(items.contains(&SyncItem::OwnDevices), "the {time} time: {items:?}");
        phone = harness.reopen(phone).await;
    }
}

/// A device whose stores were mended has its keys, and the messages to it that
/// nobody has stored. Its next sync brings the rooms as the first one of a new
/// device does, with the latest messages, seen or not. And it finds out which
/// devices of others have come while it was away, although no sync tells it
/// that.
pub async fn a_mended_device_goes_on(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let key = new_recovery_key(&bob);
    bob.crypto.enable_recovery(&key).await.expect("enable recovery");
    let alice = harness.restart(alice).await;
    let before = send_text(&bob, &room, "before").await;
    send_note(&bob, &alice, 0).await;
    assert_eq!(
        brought(harness, &alice, &before, 0).await,
        (vec![before.clone()], vec![0])
    );

    let session = alice.matrix.session();
    let second = harness.new_device(&bob).await;
    second.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    second.crypto.recover(&key).await.expect("recover");
    let alice = harness.mend(alice).await;
    assert_eq!(alice.matrix.session(), session);
    // For some minutes Synapse gives a first sync the answer that it gave the
    // same request before. Nobody waits this long for one that has news.
    let another = Duration::from_secs(10 * 60);
    let items = alice.matrix.sync_once(another).await.expect("sync");
    assert_eq!(state_events(&items, &room, "m.room.create"), 1, "{items:?}");
    let messages = items.iter().filter_map(|item| timeline_event(item, &before));
    assert_eq!(messages.count(), 1, "{items:?}");
    let notes = items.iter().filter_map(|item| match item {
        SyncItem::ToDevice(event) if event.event_type == NOTE => event.content["n"].as_u64(),
        _ => None,
    });
    assert_eq!(notes.collect::<Vec<_>>(), [0]);
    let read = alice
        .matrix
        .event(&room, &before)
        .await
        .expect("read the message again");
    assert_eq!(read.content["body"], "before");

    register_peer(harness, &alice, &bob, &room).await;
    let devices = alice.matrix.devices(&bob.user_id).await.expect("the devices");
    let vouched_for = devices.iter().filter(|device| device.signed_by.is_some());
    assert_eq!(vouched_for.count(), 2);
    let after = send_text(&alice, &room, "after").await;
    for phone in [&bob, &second] {
        let got = sync_until(harness, phone, "the message", |item| timeline_event(item, &after)).await;
        assert_eq!(got.content["body"], "after");
    }
    // The syncs go on from there.
    let last = send_text(&bob, &room, "last").await;
    send_note(&bob, &alice, 1).await;
    let (messages, notes) = brought(harness, &alice, &last, 1).await;
    assert_eq!((messages.last(), notes), (Some(&last), vec![1]));
    let alice = harness.restart(alice).await;
    let items = alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert_eq!(state_events(&items, &room, "m.room.create"), 0, "{items:?}");
}

/// The state of its rooms a device has as soon as a sync has brought it. An
/// app that ended before it stored anything finds it there when it is opened
/// again, also without a network.
pub async fn the_state_of_rooms_outlives_an_unstored_sync(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let topic = |text: &str| StateEvent::new("m.room.topic", json!({ "topic": text }));
    let room = plain_room(&alice, vec![topic("before")]).await;
    let phone = harness.new_device(&alice).await;
    first_items_of(harness, &phone, &room).await;
    let known = async |phone: &TestAccount| {
        let topics = phone.matrix.state_events(&room, "m.room.topic").await;
        let topics = topics.expect("the state events of the room");
        let texts: Vec<Value> = topics.iter().map(|event| event.content["topic"].clone()).collect();
        let creation = phone.matrix.room_creation(&room).await.expect("proven");
        (texts, creation.map(|creation| creation.creator))
    };
    let brought = (vec![json!("before")], Some(alice.user_id.clone()));
    assert_eq!(known(&phone).await, brought);

    let phone = harness.reopen(phone).await;
    let changed = alice.matrix.send_state(&room, topic("after")).await;
    changed.expect("send state");
    assert_eq!(known(&phone).await, brought, "as of the last sync");
}

/// Whoever subscribes after a sync can be given what it brought.
pub async fn syncs_can_be_given_out_once_more(harness: &dyn MatrixHarness) {
    let alice = harness.new_account().await;
    let room = plain_room(&alice, Vec::new()).await;
    let (before, mut early) = (alice.matrix.position(), alice.matrix.subscribe());
    let items = first_items_of(harness, &alice, &room).await;
    assert!(alice.matrix.position() > before);
    let got: Vec<SyncItem> = early.by_ref().take(items.len()).collect().await;
    assert_eq!(got, items);
    let late = alice.matrix.subscribe();
    let position = alice.matrix.position();
    alice.matrix.repeat(&items);
    for subscriber in [early, late] {
        let got: Vec<SyncItem> = subscriber.take(items.len()).collect().await;
        assert_eq!(got, items);
    }
    assert_eq!(alice.matrix.position(), position, "it is no sync");
}
