// SPDX-License-Identifier: AGPL-3.0-only

//! What the notices of the phone's system need of the account.

use std::future::ready;

use usir_store::SqlArchive;
use usir_types::archive::Mutation;
use usir_types::{Archive, ConversationId, RoomId};

use super::modules::{in_time, is_on_the_server, start_chat};
use super::*;
use crate::test_phone::BOB;

/// A notification tells of `event`, which this phone does not have yet.
async fn tell_of(archive: &SqlArchive, event: &str) {
    let message = Announcement::new(&[0; 32], &"!room".into(), &event.into(), false, None);
    Announced::beside(archive.dir()).add(&message).await.unwrap();
}

impl App {
    pub(super) async fn archive(&self) -> Arc<SqlArchive> {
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

    /// Of which rooms the phone goes on telling, of that in `chat` and another.
    async fn tells_of(&self, chat: &ConversationId) -> [bool; 2] {
        let rooms = [chat.as_str().strip_prefix("dm/").unwrap(), "!room"].map(RoomId::new);
        let unread = self.online.unread_among(rooms.to_vec()).await;
        rooms.map(|room| unread.contains(&room))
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
        // It can be in any of them.
        assert_eq!(bob.tells_of(&chat).await, [true, true]);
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
    assert_eq!(bob.tells_of(&chat).await, [true, false]);

    // The server tells of it as well when the app got it, and a notification
    // may have put that on the icon.
    let badges = bob.badges();
    eventually(|| *badges.lock().unwrap() == [1]).await;
    tell_of(&archive, "$one").await;
    bob.host.set_lifecycle(LifecycleState::Background);
    eventually(|| matches!(badges.lock().unwrap()[..], [1, .., 1])).await;
    assert_eq!(bob.badge().await, 1);

    // The user reads it.
    let read = Mutation::SetUnread {
        conversation: chat.clone(),
        count: 0,
    };
    archive.commit(vec![read]).await.unwrap();
    eventually(|| badges.lock().unwrap().last() == Some(&0)).await;
    assert_eq!(bob.tells_of(&chat).await, [false, false]);
    alice.send(&chat, "two").await;
    bob.host.set_lifecycle(LifecycleState::Foreground);
    in_time(&world, || ready(badges.lock().unwrap().last() == Some(&1))).await;
    assert_eq!(bob.tells_of(&chat).await, [true, false]);
    bob.host.set_lifecycle(LifecycleState::Background);
    bob.shows(Connection::Connecting).await;

    // Nobody gets the message for a login that is over.
    let badges = bob.badges();
    eventually(|| *badges.lock().unwrap() == [1]).await;
    tell_of(&archive, "$two").await;
    assert_eq!(bob.badge().await, 2);
    bob.account.log_out(true).await.unwrap();
    eventually(|| matches!(badges.lock().unwrap()[..], [1, .., 1])).await;
    assert_eq!(bob.badge().await, 1);
}

/// While the app closes nobody knows any more what the user has read.
#[tokio::test]
async fn no_notice_goes_because_the_app_closes() {
    let world = World::new();
    let app = App::set_up(&world, ALICE).await;
    let rooms = vec![RoomId::new("!room")];
    assert_eq!(app.online.unread_among(rooms.clone()).await, []);
    app.online.open.send_replace(false);
    eventually(|| app.online.modules.has_changed().is_err()).await;
    assert_eq!(app.online.unread_among(rooms.clone()).await, rooms);
}
