// SPDX-License-Identifier: AGPL-3.0-only

//! What the notices of the phone's system need of the account: where one
//! leads, and the number on the app's icon.

use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::stream::{BoxStream, once, pending, select, unfold};
use tokio::sync::watch;
use usir_store::SqlArchive;
use usir_types::archive::ArchiveChange;
use usir_types::clock::timeout;
use usir_types::{Archive, CommunityRef, ConversationId, Result, RoomId};

use super::present::{Present, changes_only};
use super::quiet::QuietRooms;
use super::{Announced, Connection, Online};

/// How long to look for the conversation of a room that is not there yet.
const LOOK_FOR: Duration = Duration::from_secs(10);

/// How long what the first sync brings may take to show.
const SHOWS_WITHIN: Duration = Duration::from_secs(3);

/// How many changes are looked at together at most.
const AT_ONCE: usize = 256;

/// A conversation of the account, where the app shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A private chat, or the request for one.
    Chat(ConversationId),
    /// A channel of a community.
    Channel {
        /// The community.
        community: CommunityRef,
        /// The key of the channel in it.
        key: String,
    },
}

impl Online {
    /// Which conversation is in `room`; `None` when the account has none
    /// there. One that this phone does not know yet, because the app was just
    /// opened, may come with the first sync: this waits for that for a few
    /// seconds, unless the server cannot be reached.
    pub async fn place_of(&self, room: &RoomId) -> Option<Place> {
        let found = timeout(&*self.clock, LOOK_FOR, self.look_for(room)).await;
        found.unwrap_or_default()
    }

    async fn look_for(&self, room: &RoomId) -> Option<Place> {
        let room = room.clone();
        let mut looks = self.follow(move |present| {
            let changes = match &present {
                Present::AtWork(modules) => {
                    let chats = modules.archive.changes().map(drop);
                    let communities = modules.communities.updates().map(drop);
                    select(chats, communities).ready_chunks(AT_ONCE).map(drop).boxed()
                }
                Present::Nothing | Present::Kept(_) => pending().boxed(),
            };
            let (now, room) = (once(ready(())), room.clone());
            now.chain(changes)
                .then(move |()| place_in(present.clone(), room.clone()))
        });
        let place = looks.next().await?;
        if place.is_some() {
            return place;
        }
        let nothing_more = self.shows_the_first_sync();
        tokio::pin!(nothing_more);
        loop {
            tokio::select! {
                biased;
                Some(place) = looks.next() => {
                    if place.is_some() {
                        return place;
                    }
                }
                () = &mut nothing_more => return None,
            }
        }
    }

    /// Waits until what the first sync brought shows, or until it is known
    /// that there is none soon.
    async fn shows_the_first_sync(&self) {
        let mut connection = self.connection();
        let decided = connection.wait_for(|now| *now != Connection::Connecting).await;
        let connected = decided.is_ok_and(|now| *now == Connection::Connected);
        if connected {
            self.clock.sleep(SHOWS_WITHIN).await;
        }
    }

    /// How many messages are unread in all conversations together that the user
    /// has not muted, with those that notifications told of and that are not
    /// here yet ([`Announced`]): now, and whenever that is something else. Also
    /// when it is the same again, and a notification may have put another
    /// number on the app's icon since.
    pub fn unread(&self) -> BoxStream<'static, u32> {
        let forgotten = self.forgotten.clone();
        let counts = self.follow(move |present| match present.archive() {
            Some(archive) => unread_in(archive.clone(), forgotten.clone()),
            None => once(ready((0, 0))).boxed(),
        });
        changes_only(counts).map(|(_, count)| count).boxed()
    }

    /// Which of `rooms` have messages that the user has not read. All of them
    /// may, for as long as notifications told of some that are not here yet
    /// ([`Announced`]).
    pub async fn unread_among(&self, rooms: Vec<RoomId>) -> Vec<RoomId> {
        let unread = match self.present().await {
            Ok(present) => match present.archive() {
                Some(archive) => still_unread(archive, &rooms).await,
                None => Ok(Vec::new()),
            },
            Err(e) => Err(e),
        };
        // Without an answer the user is better told once too often.
        unread.unwrap_or(rooms)
    }
}

async fn still_unread(archive: &SqlArchive, rooms: &[RoomId]) -> Result<Vec<RoomId>> {
    let mut unread = Vec::new();
    let is_all_here = Announced::beside(archive.dir()).is_empty().await?;
    for room in rooms {
        let (chat, channel) = (ConversationId::of_direct_chat(room), ConversationId::of_channel(room));
        if !is_all_here || archive.unread(&chat).await? + archive.unread(&channel).await? > 0 {
            unread.push(room.clone());
        }
    }
    Ok(unread)
}

async fn place_in(present: Present, room: RoomId) -> Option<Place> {
    let chat = ConversationId::of_direct_chat(&room);
    if let Ok(Some(_)) = present.archive()?.conversation(&chat).await {
        return Some(Place::Chat(chat));
    }
    let Present::AtWork(modules) = present else {
        return None;
    };
    let communities = modules.communities.engine().await.communities();
    communities.into_iter().find_map(|view| {
        let mut channels = view.channels.into_iter();
        let channel = channels.find(|channel| channel.room.as_ref() == Some(&room))?;
        Some(Place::Channel {
            community: view.community,
            key: channel.key,
        })
    })
}

/// The unread messages of `archive` and those announced beside it: now, after
/// each change, and whenever the latter were forgotten, with how many times that
/// was.
fn unread_in(archive: Arc<SqlArchive>, forgotten: watch::Receiver<u64>) -> BoxStream<'static, (u64, u32)> {
    let counts = |changes: Vec<Vec<ArchiveChange>>| {
        let mut changes = changes.iter().flatten();
        let is_count = |change: &ArchiveChange| {
            QuietRooms::are_in(change)
                || matches!(
                    change,
                    ArchiveChange::UnreadChanged { .. } | ArchiveChange::ConversationDeleted { .. }
                )
        };
        ready(changes.any(is_count).then_some(()))
    };
    let changes = archive.changes().ready_chunks(AT_ONCE).filter_map(counts);
    let forgets = unfold(forgotten.clone(), async |mut forgotten| {
        forgotten.changed().await.ok()?;
        Some(((), forgotten))
    });
    let count = move |()| {
        let archive = archive.clone();
        let times = *forgotten.borrow();
        // After an error the next change may do.
        async move {
            let badge = Announced::beside(archive.dir()).badge(&*archive).await;
            Some((times, badge.ok()?))
        }
    };
    let changes = select(changes, forgets);
    once(ready(())).chain(changes).filter_map(count).boxed()
}
