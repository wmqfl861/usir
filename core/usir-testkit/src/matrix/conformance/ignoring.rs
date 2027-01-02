// SPDX-License-Identifier: AGPL-3.0-only

//! The accounts that a user ignores.

use std::collections::BTreeSet;

use super::gaps::{filled, gap_in};
use super::*;

async fn ignore(account: &TestAccount, users: &[&TestAccount]) {
    let users = users.iter().map(|user| user.user_id.clone()).collect();
    let written = account.matrix.set_ignore_list(&users).await;
    written.expect("write the ignore list");
}

async fn listed(account: &TestAccount) -> Option<BTreeSet<UserId>> {
    let list = account.matrix.ignore_list().await;
    list.expect("the list that the last sync brought")
}

/// Syncs `account` until its list has `users` and nobody else.
async fn syncs_list(harness: &dyn MatrixHarness, account: &TestAccount, users: &[&TestAccount]) {
    let users = Some(users.iter().map(|user| user.user_id.clone()).collect());
    for _ in 0..harness.max_syncs() {
        account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
        if listed(account).await == users {
            return;
        }
    }
    panic!("another ignore list: {:?}", listed(account).await);
}

/// The ignore list is the account's: each of its devices knows it from the
/// syncs, a new one from its first, and writes the whole of it.
pub async fn ignore_lists_come_with_the_syncs(harness: &dyn MatrixHarness) {
    let phone = harness.new_account().await;
    let (anna, boris) = (harness.new_account().await, harness.new_account().await);
    phone.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    assert_eq!(listed(&phone).await, None);
    ignore(&phone, &[&anna, &boris]).await;
    syncs_list(harness, &phone, &[&anna, &boris]).await;

    let tablet = harness.new_device(&phone).await;
    assert_eq!(listed(&tablet).await, None, "it has not synced yet");
    syncs_list(harness, &tablet, &[&anna, &boris]).await;
    ignore(&tablet, &[&boris]).await;
    syncs_list(harness, &phone, &[&boris]).await;
    ignore(&phone, &[]).await;
    syncs_list(harness, &tablet, &[]).await;
}

/// What an ignored account writes does not come, nor does the server give it
/// to who asks for it, and nothing says so. State events and messages to
/// devices come as always. Once the account is off the list, the server has
/// all of it for who asks, and says no word by itself.
pub async fn ignored_accounts_are_not_heard(harness: &dyn MatrixHarness) {
    let (alice, bob, room) = shared_encrypted_room(harness).await;
    let before = send_text(&alice, &room, "before").await;
    sees(harness, &bob, &before).await;
    let is_silent = |items: &[SyncItem], unheard: &EventId| {
        let came = items.iter().any(|item| timeline_event(item, unheard).is_some());
        !came && gap_in(items, &room).is_none()
    };

    ignore(&bob, &[&alice]).await;
    let unheard = send_text(&alice, &room, "to nobody").await;
    let topic = StateEvent::new("m.room.topic", json!({ "topic": "for everybody" }));
    let topic = alice.matrix.send_state(&room, topic).await.expect("set the topic");
    let is_topic = |item: &SyncItem| timeline_event(item, &topic).is_some();
    let items = items_until(harness, &bob, "the topic", is_topic).await;
    assert!(is_silent(&items, &unheard), "{items:?}");
    for event in [&before, &unheard] {
        let refused = bob.matrix.event(&room, event).await.expect_err("she is ignored");
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::NotFound, M_NOT_FOUND)
        );
    }
    let all = filled(&bob, &room, TimelineGap::whole_timeline(), 100).await;
    let has = |events: &[RoomEvent], id: &EventId| events.iter().any(|event| event.event_id == *id);
    assert!(
        has(&all, &topic) && !has(&all, &before) && !has(&all, &unheard),
        "{all:?}"
    );
    let phones = [DeviceTarget {
        user_id: bob.user_id.clone(),
        device_id: bob.device_id(),
    }];
    let (signed_by, content) = (master_key_of(&alice, &bob).await, json!({ "n": 1 }));
    let sent = alice
        .matrix
        .send_to_device("org.usir.test", &phones, &signed_by, content);
    sent.await.expect("send to a device");
    sync_until(harness, &bob, "the message to his device", |item| {
        to_device(item, "org.usir.test")
    })
    .await;

    ignore(&bob, &[]).await;
    let after = send_text(&alice, &room, "after").await;
    let is_after = |item: &SyncItem| timeline_event(item, &after).is_some();
    let items = items_until(harness, &bob, "what she writes now", is_after).await;
    assert!(is_silent(&items, &unheard), "{items:?}");
    let all = filled(&bob, &room, TimelineGap::whole_timeline(), 100).await;
    let texts: Vec<_> = all.iter().filter_map(|event| event.content["body"].as_str()).collect();
    assert_eq!(texts, ["before", "to nobody", "after"]);
}

/// An invitation of an ignored account does not show, and comes by itself no
/// more once the account is off the list: only a new device hears of it.
pub async fn invitations_of_ignored_accounts_do_not_show(harness: &dyn MatrixHarness) {
    let (alice, bob, carol) = (
        harness.new_account().await,
        harness.new_account().await,
        harness.new_account().await,
    );
    let invite = async |from: &TestAccount| {
        let room = plain_room(from, Vec::new()).await;
        let invited = from.matrix.invite(&room, &bob.user_id).await;
        invited.expect("invite");
        room
    };
    ignore(&bob, &[&alice]).await;
    let unheard = invite(&alice).await;
    for _ in 0..2 {
        // What comes after it shows that it was left out.
        let room = invite(&carol).await;
        let is_hers = |item: &SyncItem| invited(item, &room).is_some();
        let items = items_until(harness, &bob, "the invitation of somebody else", is_hers).await;
        assert!(!items.iter().any(|item| invited(item, &unheard).is_some()), "{items:?}");
        ignore(&bob, &[]).await;
    }
    let new = harness.new_device(&bob).await;
    sync_until(harness, &new, "the first invitation", |item| invited(item, &unheard)).await;
}
