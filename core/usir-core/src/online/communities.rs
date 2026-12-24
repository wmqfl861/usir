// SPDX-License-Identifier: AGPL-3.0-only

//! The communities of a login at work: their engine (`usir-community`) reads
//! what it knows from the archive, gets what the syncs bring, does by itself
//! what is due, and everybody who listens hears what changes.

use std::ops::Deref;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc;
use futures::stream::BoxStream;
use tokio::sync::{Notify, watch};
use usir_community::{Engine, Update};
use usir_types::matrix::SyncItem;
use usir_types::{AppLifecycle, Clock, Connectivity, LifecycleState, Result, Timestamp, UsirError};

use super::Work;
use super::unstored::{Inbox, insist};
use crate::account::{Account, Login};
use crate::host::Host;

/// How long until the archive is read again, when that did not work.
const READ_AGAIN: Duration = Duration::from_secs(10);

/// The least time from one turn of what is due to the next.
const PAUSE: Duration = Duration::from_secs(1);

/// The same after one that failed: what was due then still is.
const LONG_PAUSE: Duration = Duration::from_secs(60);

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
    listeners: Mutex<Vec<mpsc::UnboundedSender<Update>>>,
}

impl Communities {
    pub(super) fn new(engine: Engine) -> Self {
        let inner = Inner {
            engine,
            ready: watch::Sender::new(false),
            touched: Notify::new(),
            listeners: Mutex::default(),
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
    pub fn updates(&self) -> BoxStream<'static, Update> {
        let (listener, updates) = mpsc::unbounded();
        self.listeners().push(listener);
        updates.boxed()
    }

    /// Tells everybody who listens what a call of the engine gave.
    pub fn tell(&self, updates: Vec<Update>) {
        let hears = |listener: &mpsc::UnboundedSender<Update>| {
            let mut updates = updates.iter().cloned();
            updates.all(|update| listener.unbounded_send(update).is_ok())
        };
        self.listeners().retain(hears);
    }

    fn listeners(&self) -> MutexGuard<'_, Vec<mpsc::UnboundedSender<Update>>> {
        self.inner.listeners.lock().unwrap_or_else(PoisonError::into_inner)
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
    login: Login,
    account: Account,
    host: Host,
    clock: Arc<dyn Clock>,
}

impl Driver {
    pub(super) fn new(communities: Communities, login: &Login, work: &Work) -> Self {
        Self {
            communities,
            login: login.clone(),
            account: work.account.clone(),
            host: work.host.clone(),
            clock: work.clock.clone(),
        }
    }

    pub(super) async fn run(self, items: Inbox<Arc<[SyncItem]>>) {
        while let Err(e) = self.begin().await {
            self.refused(&e).await;
            self.clock.sleep(READ_AGAIN).await;
        }
        // The engine can do both at a time. A turn of what is due may take
        // minutes.
        tokio::join!(self.hear(items), self.keep_up());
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

    /// Gives it what the syncs bring.
    async fn hear(&self, mut items: Inbox<Arc<[SyncItem]>>) {
        while let Some(items) = items.next().await {
            for item in &*items {
                match insist(&*self.clock, || self.engine().handle(item)).await {
                    Ok(updates) => self.communities.tell(updates),
                    // It asks again for some of it when it is due.
                    Err(e) => self.refused(&e).await,
                }
            }
            self.communities.inner.touched.notify_one();
        }
    }

    /// Has it do what is due, while the app is in front and has a network.
    async fn keep_up(&self) {
        let (mut lifecycle, mut network) = (self.host.lifecycle(), self.host.network());
        let mut not_before = self.clock.now();
        loop {
            lifecycle.mark_unchanged();
            network.mark_unchanged();
            let is_ready = AppLifecycle::current(&self.host) == LifecycleState::Foreground
                && Connectivity::current(&self.host).is_online();
            let due = self.engine().next_deadline().filter(|_| is_ready);
            tokio::select! {
                () = self.wait_until(due.map(|due| due.max(not_before))) => {}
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
            not_before = self.clock.now().saturating_add(pause);
        }
    }

    /// For ever without a time.
    async fn wait_until(&self, time: Option<Timestamp>) {
        match time.map(|time| time.saturating_duration_since(self.clock.now())) {
            Some(Duration::ZERO) => {}
            Some(left) => self.clock.sleep(left).await,
            None => std::future::pending().await,
        }
    }

    async fn refused(&self, refusal: &UsirError) {
        self.account.refused(&self.login.device_id, refusal).await;
    }
}
