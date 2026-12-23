// SPDX-License-Identifier: AGPL-3.0-only

//! What the notices of the phone's system need of the account: where one
//! leads, and the number on the app's icon.

use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::stream::{BoxStream, once, pending, select};
use usir_store::SqlArchive;
use usir_types::archive::ArchiveChange;
use usir_types::clock::timeout;
use usir_types::{Archive, CommunityRef, ConversationId, RoomId};

use super::present::{Present, changes_only};
use super::{Connection, Online};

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
        let mut looks = self.follow(|present| {
            let changes = match &present {
                Present::AtWork(modules) => {
                    let chats = modules.archive.changes().map(drop);
                    let communities = modules.communities.updates().map(drop);
                    select(chats, communities).ready_chunks(AT_ONCE).map(drop).boxed()
                }
                Present::Nothing | Present::Kept(_) => pending().boxed(),
            };
            let now = once(ready(()));
            now.chain(changes).map(move |()| present.clone())
        });
        if let Some(place) = place_in(looks.next().await?, room).await {
            return Some(place);
        }
        let nothing_more = self.shows_the_first_sync();
        tokio::pin!(nothing_more);
        loop {
            tokio::select! {
                biased;
                Some(present) = looks.next() => {
                    if let Some(place) = place_in(present, room).await {
                        return Some(place);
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

    /// How many messages are unread in all conversations together: now, and
    /// whenever that is something else.
    pub fn unread(&self) -> BoxStream<'static, u32> {
        changes_only(self.follow(|present| match present.archive() {
            Some(archive) => unread_in(archive.clone()),
            None => once(ready(0)).boxed(),
        }))
    }
}

async fn place_in(present: Present, room: &RoomId) -> Option<Place> {
    let chat = ConversationId::of_direct_chat(room);
    if let Ok(Some(_)) = present.archive()?.conversation(&chat).await {
        return Some(Place::Chat(chat));
    }
    let Present::AtWork(modules) = present else {
        return None;
    };
    let communities = modules.communities.engine().await.communities();
    communities.into_iter().find_map(|view| {
        let mut channels = view.channels.into_iter();
        let channel = channels.find(|channel| channel.room.as_ref() == Some(room))?;
        let community = CommunityRef {
            server_name: view.community.server_name,
            space_id: view.community.space_id,
        };
        let key = channel.key;
        Some(Place::Channel { community, key })
    })
}

/// The sum of the unread counts in `archive`, now and after each change.
fn unread_in(archive: Arc<SqlArchive>) -> BoxStream<'static, u32> {
    let counts = |changes: Vec<Vec<ArchiveChange>>| {
        let mut changes = changes.iter().flatten();
        let is_count = |change: &ArchiveChange| {
            matches!(
                change,
                ArchiveChange::UnreadChanged { .. } | ArchiveChange::ConversationDeleted { .. }
            )
        };
        ready(changes.any(is_count).then_some(()))
    };
    let changes = archive.changes().ready_chunks(AT_ONCE).filter_map(counts);
    let count = move |()| {
        let archive = archive.clone();
        // After an error the next change may do.
        async move {
            let total = archive.total_unread().await.ok()?;
            Some(u32::try_from(total).unwrap_or(u32::MAX))
        }
    };
    once(ready(())).chain(changes).filter_map(count).boxed()
}
