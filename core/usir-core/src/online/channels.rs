// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of the channels of a login at work ([`Channels`]): the
//! archive gets what the syncs bring of them, and those whose key comes later
//! are opened then.

use std::sync::Arc;

use futures::stream::{BoxStream, StreamExt};
use usir_types::matrix::SyncItem;
use usir_types::{Clock, Result, RoomId, RoomKeyId};

use super::Work;
use super::unstored::{Inbox, insist};
use crate::account::{Account, Login};
use crate::channels::{Channels, News};

/// What keeps them going.
pub(super) struct Driver {
    channels: Channels,
    login: Login,
    account: Account,
    clock: Arc<dyn Clock>,
}

impl Driver {
    pub(super) fn new(channels: Channels, login: &Login, work: &Work) -> Self {
        Self {
            channels,
            login: login.clone(),
            account: work.account.clone(),
            clock: work.clock.clone(),
        }
    }

    pub(super) async fn run(self, items: Inbox<Arc<[SyncItem]>>) {
        // From here on none gets lost, also while it looks at what waits.
        let keys = self.login.device.matrix.room_keys();
        tokio::join!(self.hear(items), self.open(keys));
    }

    /// Gives them what the syncs bring.
    async fn hear(&self, mut items: Inbox<Arc<[SyncItem]>>) {
        let mut is_first = self.stored(|| self.channels.is_new()).await.unwrap_or_default();
        while let Some(items) = items.next().await {
            // One room that cannot be stored does not hold up the others.
            for news in News::of(&items) {
                self.stored(|| self.channels.take(&news, is_first)).await;
            }
            if is_first {
                is_first = self.stored(|| self.channels.has_begun()).await.is_none();
            }
        }
    }

    /// Has them look again at the messages that wait for one of `keys`.
    async fn open(&self, mut keys: BoxStream<'static, Vec<(RoomId, RoomKeyId)>>) {
        // What has come while the app was closed.
        let waiting = self.stored(|| self.channels.waiting()).await;
        let mut next = waiting;
        while let Some(keys_now) = next {
            for (room, key) in keys_now {
                self.stored(|| self.channels.open(&room, &key)).await;
            }
            next = keys.next().await;
        }
    }

    /// What `takes_in` gives; `None` when it could not be stored.
    async fn stored<T, F>(&self, takes_in: impl Fn() -> F) -> Option<T>
    where
        F: Future<Output = Result<T>>,
    {
        match insist(&*self.clock, takes_in).await {
            Ok(done) => Some(done),
            Err(e) => {
                self.account.refused(&self.login.device_id, &e).await;
                None
            }
        }
    }
}
