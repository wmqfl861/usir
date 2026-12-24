// SPDX-License-Identifier: AGPL-3.0-only

//! What the notices of the phone's system need of the account.

use std::future::ready;

use usir_store::SqlArchive;
use usir_types::Archive;

use super::modules::{in_time, start_chat};
use super::*;
use crate::test_phone::BOB;

/// A notification tells of `event`, which this phone does not have yet.
async fn tell_of(archive: &SqlArchive, event: &str) {
    let message = Announcement::new(&[0; 32], &"!room".into(), &event.into(), false);
    Announced::beside(archive.dir()).add(&message).await.unwrap();
}

impl App {
    async fn archive(&self) -> Arc<SqlArchive> {
        self.online.present().await.unwrap().archive().unwrap().clone()
    }

    /// The number that somebody gets who begins to follow it.
    async fn badge(&self) -> u32 {
        self.online.unread().next().await.unwrap()
    }
}

/// The number on the icon while the app is not open is right, whether or not
/// the app has got what is new by the time that the user leaves it.
#[tokio::test]
async fn what_notifications_told_of_counts_until_it_is_here() {
    let world = World::new();
    let alice = App::set_up(&world, ALICE).await;
    let bob = App::set_up(&world, BOB).await;
    let chat = start_chat(&alice, &bob).await;
    let counts = Arc::new(Mutex::new(Vec::new()));
    let (mut unread, seen) = (bob.online.unread(), Arc::clone(&counts));
    tokio::spawn(async move {
        while let Some(count) = unread.next().await {
            seen.lock().unwrap().push(count);
        }
    });
    let last = || counts.lock().unwrap().last().copied();
    eventually(|| last() == Some(0)).await;

    bob.host.set_lifecycle(LifecycleState::Background);
    bob.shows(Connection::Connecting).await;
    alice.send(&chat, "one").await;
    let archive = bob.archive().await;
    tell_of(&archive, "$one").await;
    assert_eq!(bob.badge().await, 1);
    // Without a network the app does not get it.
    bob.host.set_network(NetworkState::Offline);
    for state in [LifecycleState::Foreground, LifecycleState::Background] {
        bob.host.set_lifecycle(state);
        all_rest().await;
        assert_eq!(bob.badge().await, 1);
    }

    bob.host.set_network(NetworkState::Wifi);
    bob.host.set_lifecycle(LifecycleState::Foreground);
    in_time(&world, || async { archive.total_unread().await.unwrap() == 1 }).await;
    in_time(&world, || ready(last() == Some(1))).await;
    assert_eq!(bob.badge().await, 1);

    // The server tells of it as well when the app got it, and a notification
    // may have put that on the icon.
    counts.lock().unwrap().clear();
    tell_of(&archive, "$one").await;
    bob.host.set_lifecycle(LifecycleState::Background);
    eventually(|| last() == Some(1)).await;
    assert_eq!(bob.badge().await, 1);

    // Nobody gets the message for a login that is over.
    tell_of(&archive, "$two").await;
    assert_eq!(bob.badge().await, 2);
    bob.account.log_out(true).await.unwrap();
    eventually(|| counts.lock().unwrap().len() > 1).await;
    assert_eq!(bob.badge().await, 1);
}
