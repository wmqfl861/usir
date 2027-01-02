// SPDX-License-Identifier: AGPL-3.0-only

//! The messages of the channels of a login at work ([`Channels`]): the
//! archive gets what the syncs bring of them, those whose key comes later are
//! opened then, and those of the user go out.

use std::sync::Arc;
use std::time::Duration;

use futures::stream::{BoxStream, StreamExt};
use tokio::sync::watch;
use usir_types::clock::timeout;
use usir_types::lifecycle::LifecycleState;
use usir_types::matrix::SyncItem;
use usir_types::{AppLifecycle, Clock, ErrorKind, Result, RoomId, RoomKeyId, UsirError};

use super::Work;
use super::set_up::Contact;
use super::syncing::Course;
use super::unstored::{Inbox, insist};
use crate::Host;
use crate::account::{Account, Login};
use crate::channels::{Channels, News};

/// How long a message waits after an attempt that failed: at first, and twice
/// as long after each further one, up to that while the app is in front, and
/// while it is not.
const SEND_AGAIN: Duration = Duration::from_secs(1);
const LONGEST_IN_FRONT: Duration = Duration::from_secs(60);
const LONGEST_BEHIND: Duration = Duration::from_secs(10 * 60);

/// How long what waits to go out waits for the first sync.
const HEARS_WITHIN: Duration = Duration::from_secs(10);

/// What keeps them going.
pub(super) struct Driver {
    channels: Channels,
    login: Login,
    contact: watch::Receiver<Contact>,
    account: Account,
    host: Host,
    /// Whether the phone had heard everything when there was this.
    is_up_to_date: bool,
    clock: Arc<dyn Clock>,
}

impl Driver {
    pub(super) fn new(
        channels: Channels,
        login: &Login,
        contact: watch::Receiver<Contact>,
        work: &Work,
        course: &Course,
    ) -> Self {
        Self {
            channels,
            login: login.clone(),
            contact,
            account: work.account.clone(),
            host: work.host.clone(),
            is_up_to_date: course.is_up_to_date(&work.signals),
            clock: work.clock.clone(),
        }
    }

    pub(super) async fn run(self, items: Inbox<Arc<[SyncItem]>>) {
        // From here on none gets lost, also while it looks at what waits.
        let keys = self.login.device.matrix.room_keys();
        let sending = async {
            self.first_sync().await;
            let pause = |before, error, failures| self.pause(before, error, failures);
            self.channels.keep_sending(|| *self.contact.borrow(), pause).await;
        };
        tokio::join!(self.hear(items), self.open(keys), sending);
    }

    /// Waits until the phone has heard what has happened while nothing worked
    /// for the account. Somebody may have come since, or have a new phone: they
    /// get the key of a message only when it goes after that, and never later.
    async fn first_sync(&self) {
        let mut contact = self.contact.clone();
        let heard = contact.wait_for(|contact| self.is_up_to_date || contact.times > 0);
        let _ = timeout(&*self.clock, HEARS_WITHIN, heard).await;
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
            self.channels.has_heard();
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

    /// After a message could not go because of `error`, which is how many
    /// `failures` in a row: waits until it may. `before` is from when the
    /// attempt began, because the server can be there again by the time that it
    /// has failed.
    async fn pause(&self, before: Contact, error: UsirError, failures: u32) {
        self.account.refused(&self.login.device_id, &error).await;

        let longest = match AppLifecycle::current(&self.host) == LifecycleState::Foreground {
            true => LONGEST_IN_FRONT,
            false => LONGEST_BEHIND,
        };
        let pause = SEND_AGAIN.saturating_mul(1 << failures.saturating_sub(1).min(16));
        let least = SEND_AGAIN.max(Duration::from_millis(error.retry_after_ms.unwrap_or_default()));
        self.clock.sleep(least).await;
        // The server has answered something else since, or the user has come
        // back to see it go.
        let is_unreachable = error.kind == ErrorKind::Network;
        let goes_again = |now: &Contact| {
            let is_there = is_unreachable && now.times > before.times;
            is_there || now.returns > before.returns
        };
        let mut contact = self.contact.clone();
        tokio::select! {
            () = self.clock.sleep(pause.min(longest).saturating_sub(least)) => {}
            Ok(_) = contact.wait_for(goes_again) => {}
        }
        // It is there for as long as this is.
        let _ = self.host.network().wait_for(|network| network.is_online()).await;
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
