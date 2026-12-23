// SPDX-License-Identifier: AGPL-3.0-only

//! What a sync waits for, and what ends it early.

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
