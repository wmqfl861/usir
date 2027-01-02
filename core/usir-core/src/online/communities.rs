// SPDX-License-Identifier: AGPL-3.0-only

//! The communities of a login at work: their engine (`usir-community`) reads
//! what it knows from the archive, and the other members from what the device
//! has synced; it gets what the syncs bring, does by itself what is due, and
//! everybody who listens hears what changes.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use async_trait::async_trait;
use futures::channel::mpsc;
use futures::{Stream, StreamExt};
use tokio::sync::{Notify, watch};
use usir_community::{ByOperator, Engine, Update};
use usir_types::clock::timeout;
use usir_types::matrix::SyncItem;
use usir_types::{AppLifecycle, Clock, Connectivity, LifecycleState, Result, RoomId, Timestamp, UserId, UsirError};

use super::Work;
use super::unstored::{Inbox, Progress, insist};
use crate::account::{Account, Login};
use crate::channels::{Channels, People};
use crate::host::Host;

/// How long until the archive is read again, when that did not work.
const READ_AGAIN: Duration = Duration::from_secs(10);

/// The least time from one turn of what is due to the next.
const PAUSE: Duration = Duration::from_secs(1);

/// The same after one that failed: what was due then still is.
const LONG_PAUSE: Duration = Duration::from_secs(60);

/// How long [`Communities::show`] waits for those who listen.
const SHOWN_WITHIN: Duration = Duration::from_secs(1);

/// How often [`Communities::watch_server`] asks.
const SERVER_ASKED_EVERY: Duration = Duration::from_secs(60);

/// The communities of the account. A clone is the same.
#[derive(Clone)]
pub struct Communities {
    inner: Arc<Inner>,
}

struct Inner {
    engine: Engine,
    /// It has read the archive.
    ready: watch::Sender<bool>,
    /// Something else may be due now.
    touched: Notify,
    listeners: Mutex<Vec<Listener>>,
    host: Host,
    clock: Arc<dyn Clock>,
}

struct Listener {
    news: mpsc::UnboundedSender<News>,
    /// Whether [`Communities::show`] waits for them.
    is_awaited: bool,
}

/// What a call of the engine gave, on the way to one who listens.
#[derive(Clone)]
struct News {
    updates: Arc<[Update]>,
    /// Held for as long as they are not dealt with, for whoever waits for
    /// that ([`Communities::show`]).
    pending: Option<mpsc::Sender<()>>,
}

/// What changes in the communities, from when this was made on: at each time
/// everything that has changed since the last one. Whoever asks for more has
/// dealt with what they were given, and shows it to the user if they do that.
pub struct Updates {
    news: mpsc::UnboundedReceiver<News>,
    pending: Vec<mpsc::Sender<()>>,
}

impl Stream for Updates {
    type Item = Vec<Update>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Vec<Update>>> {
        self.pending.clear();
        let mut next = ready!(self.news.poll_next_unpin(cx));
        let mut updates = Vec::new();
        while let Some(news) = next {
            updates.extend_from_slice(&news.updates);
            self.pending.extend(news.pending);
            next = self.news.try_recv().ok();
        }
        Poll::Ready((!updates.is_empty()).then_some(updates))
    }
}

impl Communities {
    pub(super) fn new(engine: Engine, host: Host, clock: Arc<dyn Clock>) -> Self {
        let inner = Inner {
            engine,
            ready: watch::Sender::new(false),
            touched: Notify::new(),
            listeners: Mutex::default(),
            host,
            clock,
        };
        Self { inner: Arc::new(inner) }
    }

    /// The engine, for one call after another. Waits until it has read the
    /// archive: before that it would take the communities that are there for
    /// new ones.
    pub async fn engine(&self) -> InUse {
        // It does not fail while this is here.
        let _ = self.inner.ready.subscribe().wait_for(|ready| *ready).await;
        InUse(self.clone())
    }

    /// What changes from now on.
    pub fn updates(&self) -> Updates {
        self.listen(true)
    }

    /// The same for something of which the user sees nothing:
    /// [`Self::show`] does not wait for that.
    pub(super) fn updates_aside(&self) -> Updates {
        self.listen(false)
    }

    fn listen(&self, is_awaited: bool) -> Updates {
        let (to, news) = mpsc::unbounded();
        let listener = Listener { news: to, is_awaited };
        self.listeners().push(listener);
        let pending = Vec::new();
        Updates { news, pending }
    }

    /// Tells everybody who listens what a call of the engine gave.
    pub fn tell(&self, updates: Vec<Update>) {
        self.spread(updates, None);
    }

    /// Tells it to them like [`Self::tell`], and waits until they have dealt
    /// with it: for a call of the user's, which is over when its outcome
    /// shows. One who does not get to it in time is not waited for.
    pub async fn show(&self, updates: Vec<Update>) {
        let (pending, mut all) = mpsc::channel(0);
        self.spread(updates, Some(pending));
        // Nothing comes there. It ends when nobody holds the other side.
        let _ = timeout(&*self.inner.clock, SHOWN_WITHIN, all.next()).await;
    }

    /// Asks about once a minute whether the server of a community answers,
    /// and tells what that changes. For as long as the user looks at the
    /// community: it goes on until it is dropped.
    pub async fn watch_server(&self, space: &RoomId) {
        let Inner { host, clock, .. } = &*self.inner;
        loop {
            in_use(host).await;
            // Without an answer nobody knows.
            if let Ok(updates) = self.engine().await.check_server(space).await {
                self.tell(updates);
            }
            clock.sleep(SERVER_ASKED_EVERY).await;
        }
    }

    fn spread(&self, updates: Vec<Update>, pending: Option<mpsc::Sender<()>>) {
        if updates.is_empty() {
            return;
        }
        let updates: Arc<[Update]> = updates.into();
        self.listeners().retain(|listener| {
            let news = News {
                updates: updates.clone(),
                pending: pending.clone().filter(|_| listener.is_awaited),
            };
            listener.news.unbounded_send(news).is_ok()
        });
    }

    fn listeners(&self) -> MutexGuard<'_, Vec<Listener>> {
        self.inner.listeners.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl People for Communities {
    async fn keep(&self, space: &RoomId, people: &BTreeSet<UserId>) -> Result<()> {
        self.engine().await.keep_people(space, people).await
    }

    async fn come_back(&self, room: &RoomId) -> Result<bool> {
        self.engine().await.come_back(room).await
    }
}

/// Whether the app is in front and has a network.
fn is_in_use(host: &Host) -> bool {
    AppLifecycle::current(host) == LifecycleState::Foreground && Connectivity::current(host).is_online()
}

/// Waits until it is.
async fn in_use(host: &Host) {
    let (mut lifecycle, mut network) = (host.lifecycle(), host.network());
    while !is_in_use(host) {
        tokio::select! {
            Ok(()) = lifecycle.changed() => {}
            Ok(()) = network.changed() => {}
            // The app is closing.
            else => std::future::pending().await,
        }
    }
}

/// The engine of [`Communities`] in use. After that it is looked at again
/// what is due, so let go of it when a call is done.
pub struct InUse(Communities);

impl Deref for InUse {
    type Target = Engine;

    fn deref(&self) -> &Engine {
        &self.0.inner.engine
    }
}

impl Drop for InUse {
    fn drop(&mut self) {
        self.0.inner.touched.notify_one();
    }
}

/// What keeps them going.
pub(super) struct Driver {
    communities: Communities,
    channels: Channels,
    login: Login,
    account: Account,
    host: Host,
    clock: Arc<dyn Clock>,
}

impl Driver {
    pub(super) fn new(communities: Communities, channels: Channels, login: &Login, work: &Work) -> Self {
        Self {
            communities,
            channels,
            login: login.clone(),
            account: work.account.clone(),
            host: work.host.clone(),
            clock: work.clock.clone(),
        }
    }

    /// `channels` is how far the messages of the channels are.
    pub(super) async fn run(self, items: Inbox<Arc<[SyncItem]>>, channels: Progress) {
        while let Err(e) = self.begin().await {
            self.refused(&e).await;
            self.clock.sleep(READ_AGAIN).await;
        }
        // The engine can do all of it at a time. A turn of what is due may
        // take minutes.
        tokio::join!(self.recall(), self.hear(items, channels), self.keep_up());
    }

    async fn begin(&self) -> Result<()> {
        let known = self.engine().start().await?;
        self.communities.inner.ready.send_replace(true);
        self.communities.tell(known);
        Ok(())
    }

    fn engine(&self) -> &Engine {
        &self.communities.inner.engine
    }

    /// Has it read the members of the communities, which needs no network.
    /// The archive gave only some of them.
    async fn recall(&self) {
        while let Some(known) = self.engine().recall().await {
            self.communities.tell(known);
        }
    }

    /// Gives it what the syncs bring. What it says of the operator goes into
    /// the channels, each time after the messages of the same sync.
    async fn hear(&self, mut items: Inbox<Arc<[SyncItem]>>, mut channels: Progress) {
        while let Some(batch) = items.next().await {
            let mut by_operator = BTreeMap::<RoomId, Vec<ByOperator>>::new();
            for item in &*batch {
                match insist(&*self.clock, || self.engine().handle(item)).await {
                    Ok(updates) => {
                        for done in updates.iter().filter_map(by_operator_in) {
                            by_operator.entry(done.channel.clone()).or_default().push(done.clone());
                        }
                        self.communities.tell(updates);
                    }
                    // It asks again for some of it when it is due.
                    Err(e) => self.refused(&e).await,
                }
            }
            self.communities.inner.touched.notify_one();
            if !by_operator.is_empty() {
                items.comes_after(&mut channels).await;
            }
            for (channel, done) in by_operator {
                if let Err(e) = insist(&*self.clock, || self.channels.note(&channel, &done)).await {
                    self.refused(&e).await;
                }
            }
        }
    }

    /// Has it do what is due, while the app is in front and has a network.
    async fn keep_up(&self) {
        let (mut lifecycle, mut network) = (self.host.lifecycle(), self.host.network());
        let mut not_before = self.clock.uptime();
        loop {
            lifecycle.mark_unchanged();
            network.mark_unchanged();
            let due = self.engine().next_deadline().filter(|_| is_in_use(&self.host));
            tokio::select! {
                () = self.wait_until(due, not_before) => {}
                () = self.communities.inner.touched.notified() => continue,
                Ok(()) = lifecycle.changed() => continue,
                Ok(()) = network.changed() => continue,
            }
            let pause = match self.engine().tick().await {
                Ok(updates) => {
                    self.communities.tell(updates);
                    PAUSE
                }
                Err(e) => {
                    self.refused(&e).await;
                    LONG_PAUSE
                }
            };
            not_before = self.clock.uptime().saturating_add(pause);
        }
    }

    /// For ever without a time, and not before the phone has been running for
    /// `not_before`.
    async fn wait_until(&self, time: Option<Timestamp>, not_before: Duration) {
        let Some(time) = time else {
            return std::future::pending().await;
        };
        let left = time.saturating_duration_since(self.clock.now());
        let left = left.max(not_before.saturating_sub(self.clock.uptime()));
        if !left.is_zero() {
            self.clock.sleep(left).await;
        }
    }

    async fn refused(&self, refusal: &UsirError) {
        self.account.refused(&self.login.device_id, refusal).await;
    }
}

fn by_operator_in(update: &Update) -> Option<&ByOperator> {
    match update {
        Update::ByOperator(done) => Some(done),
        _ => None,
    }
}
