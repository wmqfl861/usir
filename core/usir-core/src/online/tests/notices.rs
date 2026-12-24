// SPDX-License-Identifier: AGPL-3.0-only

//! What the notices of the phone's system need of the account.

use std::future::ready;

use usir_store::SqlArchive;
use usir_types::Archive;

use super::modules::{in_time, is_on_the_server, start_chat};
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

    /// Those that somebody gets who follows it from now on.
    fn badges(&self) -> Arc<Mutex<Vec<u32>>> {
        let badges = Arc::new(Mutex::new(Vec::new()));
        let (mut unread, seen) = (self.online.unread(), Arc::clone(&badges));
        tokio::spawn(async move {
            while let Some(count) = unread.next().await {
                seen.lock().unwrap().push(count);
            }
        });
        badges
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
    let badges = bob.badges();
    eventually(|| *badges.lock().unwrap() == [0]).await;

    bob.host.set_lifecycle(LifecycleState::Background);
    bob.shows(Connection::Connecting).await;
    alice.send(&chat, "one").await;
    in_time(&world, || is_on_the_server(&alice, &chat)).await;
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

    // The app gets it, and still has to store it.
    let paused = archive.pause().await.unwrap();
    bob.host.set_network(NetworkState::Wifi);
    bob.host.set_lifecycle(LifecycleState::Foreground);
    bob.shows(Connection::Connected).await;
    all_rest().await;
    assert_eq!((archive.total_unread().await.unwrap(), bob.badge().await), (0, 1));
    drop(paused);
    in_time(&world, || ready(*bob.online.forgotten.borrow() == 1)).await;
    assert_eq!((archive.total_unread().await.unwrap(), bob.badge().await), (1, 1));
    eventually(|| badges.lock().unwrap().last() == Some(&1)).await;

    // The server tells of it as well when the app got it, and a notification
    // may have put that on the icon.
    let badges = bob.badges();
    eventually(|| *badges.lock().unwrap() == [1]).await;
    tell_of(&archive, "$one").await;
    bob.host.set_lifecycle(LifecycleState::Background);
    eventually(|| matches!(badges.lock().unwrap()[..], [1, .., 1])).await;
    assert_eq!(bob.badge().await, 1);

    // Nobody gets the message for a login that is over.
    let badges = bob.badges();
    eventually(|| *badges.lock().unwrap() == [1]).await;
    tell_of(&archive, "$two").await;
    assert_eq!(bob.badge().await, 2);
    bob.account.log_out(true).await.unwrap();
    eventually(|| matches!(badges.lock().unwrap()[..], [1, .., 1])).await;
    assert_eq!(bob.badge().await, 1);
}
