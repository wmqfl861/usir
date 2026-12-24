// SPDX-License-Identifier: AGPL-3.0-only

//! What works for the account while this phone is logged in to it: who the
//! account and the others are, the direct chats and the communities. Here
//! they are put together, get what the syncs bring, and end with the login.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::FutureExt;
use futures::future::BoxFuture;
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};
use usir_community::{DirectContacts, Registered as Known};
use usir_dm::delivery::DeliveryConfig;
use usir_dm::engine::{Deps, Engine, LinkConfig, Registered, Runner};
use usir_dm::view;
use usir_p2p::MatrixSignaling;
use usir_p2p::webrtc::{OwnRelay, WebRtcConnector};
use usir_security::provider::DeviceIdentity;
use usir_store::SqlArchive;
use usir_types::clock::timeout;
use usir_types::matrix::{DeviceTarget, SyncItem};
use usir_types::server_api::ServerInfo;
use usir_types::signaling::SignalingConfig;
use usir_types::{Clock, DeviceId, Result, Timestamp, UserId};

use super::communities::{self, Communities};
use super::signals::Session;
use super::{Work, own_server};
use crate::account::{Login, Phase, State};

/// How long the direct chats have to say goodbye to the phones that they are
/// connected to.
const GOODBYE: Duration = Duration::from_secs(2);

/// How long until the direct chats are read again, when that did not work.
const READ_AGAIN: Duration = Duration::from_secs(60);

/// What works for one login of this phone. A clone is the same.
///
/// Once the login is over, or while everything rests
/// ([`Online::rest`](super::Online::rest)), the calls fail and the streams
/// end. Nobody should keep it for longer than that: it holds the archive
/// open. So there is [`Online::with`](super::Online::with) for a call, and
/// [`Online::follow`](super::Online::follow) for whatever goes on.
#[derive(Clone)]
pub struct Modules {
    /// The account.
    pub user_id: UserId,
    /// This phone, and the server's modules for it.
    pub login: Login,
    /// The archive of the account.
    pub archive: Arc<SqlArchive>,
    /// What the server says about itself, as far as this phone has ever
    /// heard. Asked for again every few minutes.
    pub server_info: watch::Receiver<Option<ServerInfo>>,
    /// Who the account is, and who the others are.
    pub identity: Arc<DeviceIdentity>,
    /// The direct chats. Their calls do not answer while another phone has
    /// the account ([`Phase::TakeoverPending`]).
    pub chats: Engine,
    /// The communities. They wait for that as well.
    pub communities: Communities,
}

/// The modules of a login at work.
pub(super) struct AtWork {
    modules: Modules,
    began: Timestamp,
    /// What the direct chats go by.
    delivery: DeliveryConfig,
    chats: JoinHandle<()>,
    /// Tells the direct chats not to begin any more.
    not_now: Arc<Notify>,
    turn: Turn,
    others: JoinSet<()>,
    /// Ends once the direct chats have saved what the last sync brought, or
    /// have ended.
    chats_saved: Option<BoxFuture<'static, ()>>,
    identity: Outbox,
    communities: Outbox,
    connected: Arc<Notify>,
    clock: Arc<dyn Clock>,
}

impl AtWork {
    /// Puts them together for `session`, before a sync brings something for
    /// them. Fails when the device is not logged in any more.
    pub(super) async fn begin(session: &Session, work: &Work) -> Result<Self> {
        let Session {
            user_id,
            login,
            archive,
        } = session.clone();
        let (clock, rng) = (&work.clock, &work.rng);
        let matrix = login.device.matrix.clone();
        let identity = Arc::new(DeviceIdentity::new(
            matrix.clone(),
            login.device.crypto.clone(),
            work.account.secrets(),
            archive.clone(),
            clock.clone(),
            rng.clone(),
        ));

        let host = Arc::new(work.host.clone());
        let signaling = MatrixSignaling::new(matrix.clone(), clock.clone(), SignalingConfig::default());
        let signaling = Arc::new(signaling);
        let relay = OwnRelay::new(login.server.clone(), &*host, clock.clone(), rng.clone());
        let this_phone = DeviceTarget {
            user_id: user_id.clone(),
            device_id: login.device_id.clone(),
        };
        let connector = WebRtcConnector::new(
            this_phone,
            signaling.clone(),
            Arc::new(relay),
            clock.clone(),
            rng.clone(),
        );

        let (server_says, server_info) = watch::channel(own_server::last_known(&archive).await);
        let delivery = delivery(server_info.borrow().as_ref());
        // As long as nobody knows, the server is asked for one.
        let info = server_info.clone();
        let has_relay = move || info.borrow().as_ref().is_none_or(|info| info.relay_available);
        let (chats, runner) = Engine::new(Deps {
            matrix: matrix.clone(),
            push_rules: login.device.push_rules.clone(),
            identity: identity.clone(),
            archive: archive.clone(),
            clock: clock.clone(),
            rng: rng.clone(),
            connectivity: host.clone(),
            lifecycle: host,
            signaling,
            connector: Arc::new(connector),
            has_relay: Arc::new(has_relay),
            delivery,
            link: LinkConfig::default(),
        })?;

        let parts = usir_community::Parts {
            matrix,
            server: login.server.clone(),
            identity: identity.clone(),
            contacts: Arc::new(Contacts {
                chats: chats.clone(),
                archive: archive.clone(),
            }),
            archive: archive.clone(),
            clock: clock.clone(),
            rng: rng.clone(),
        };
        let engine = usir_community::Engine::new(parts, user_id.clone());
        let communities = Communities::new(engine, work.host.clone(), clock.clone());

        let turn = Turn {
            account: work.account.states(),
            device: login.device_id.clone(),
        };
        let (to_identity, for_identity) = queue();
        let (to_communities, for_communities) = queue();
        let (connected, not_now) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let mut others = JoinSet::new();
        others.spawn(keep_identity(identity.clone(), for_identity));
        others.spawn({
            let driver = communities::Driver::new(communities.clone(), &login, work);
            let turn = turn.clone();
            async move {
                if turn.comes().await {
                    driver.run(for_communities).await;
                }
            }
        });
        others.spawn(own_server::keep_up(
            login.clone(),
            archive.clone(),
            server_says,
            connected.clone(),
            work.account.clone(),
            clock.clone(),
        ));
        Ok(Self {
            began: clock.now(),
            delivery,
            chats: tokio::spawn(run_chats(runner, turn.clone(), not_now.clone())),
            not_now,
            turn,
            others,
            chats_saved: None,
            identity: to_identity,
            communities: to_communities,
            connected,
            clock: clock.clone(),
            modules: Modules {
                user_id,
                login,
                archive,
                server_info,
                identity,
                chats,
                communities,
            },
        })
    }

    pub(super) fn modules(&self) -> &Modules {
        &self.modules
    }

    /// A sync is over and has brought `items`.
    pub(super) fn take(&mut self, items: Vec<SyncItem>) {
        // They have got theirs from the device itself.
        self.chats_saved = Some(self.modules.chats.synced().map(drop).boxed());
        let items: Arc<[SyncItem]> = items.into();
        self.identity.send(items.clone());
        self.communities.send(items);
    }

    /// The server is there: what waits for that can go on.
    pub(super) fn connected(&self) {
        self.connected.notify_one();
    }

    /// Whether they have to be made anew: the direct chats could not be read,
    /// or go by what the server has changed since.
    pub(super) fn is_over(&self) -> bool {
        let read_again = self.began.saturating_add(READ_AGAIN);
        let is_unread = self.chats.is_finished() && self.clock.now() >= read_again;
        is_unread || delivery(self.modules.server_info.borrow().as_ref()) != self.delivery
    }

    /// Waits until they are done with all that the syncs have brought.
    pub(super) async fn settled(&mut self) {
        self.identity.settled().await;
        if self.turn.has_come() {
            self.communities.settled().await;
            if let Some(saved) = &mut self.chats_saved {
                saved.await;
                self.chats_saved = None;
            }
        }
    }

    /// Ends all of them. What they are in the middle of goes on with the next
    /// ones.
    pub(super) async fn end(self) {
        let Self {
            modules,
            mut chats,
            not_now,
            mut others,
            clock,
            ..
        } = self;
        drop(modules);
        others.shutdown().await;
        // They end when nobody has them any more.
        not_now.notify_one();
        if timeout(&*clock, GOODBYE, &mut chats).await.is_err() {
            chats.abort();
            let _ = chats.await;
        }
    }
}

/// What the direct chats go by, as `server` keeps their messages.
fn delivery(server: Option<&ServerInfo>) -> DeliveryConfig {
    let mut config = DeliveryConfig::default();
    if let Some(days) = server.and_then(|server| server.retention.dm_days) {
        config.server_retention = Duration::from_secs(u64::from(days) * 24 * 60 * 60);
    }
    config
}

/// When the direct chats and the communities of a login may work.
#[derive(Clone)]
struct Turn {
    account: watch::Receiver<State>,
    device: DeviceId,
}

impl Turn {
    fn has_come(&self) -> bool {
        self.account.borrow().phase == Phase::SignedIn
    }

    /// Waits until this phone has the account: until a takeover is completed
    /// another one does, and answers in its name. `false` when the login is
    /// over before that.
    async fn comes(mut self) -> bool {
        let device = &self.device;
        let decided = |state: &State| state.phase == Phase::SignedIn || !state.is_logged_in_as(device);
        let state = self.account.wait_for(decided).await;
        state.is_ok_and(|state| state.is_logged_in_as(device))
    }
}

async fn run_chats(runner: Runner, turn: Turn, not_now: Arc<Notify>) {
    let has_come = tokio::select! {
        biased;
        () = not_now.notified() => false,
        has_come = turn.comes() => has_come,
    };
    if has_come {
        // When it fails they are made anew ([`AtWork::is_over`]).
        let _ = runner.run().await;
    }
}

/// Tells who the account is what the syncs bring.
async fn keep_identity(identity: Arc<DeviceIdentity>, mut items: Inbox) {
    while let Some(items) = items.next().await {
        for item in &*items {
            // What is lost with that comes another way.
            let _ = identity.handle(item).await;
        }
    }
}

/// What the communities ask the direct chats.
struct Contacts {
    chats: Engine,
    archive: Arc<SqlArchive>,
}

#[async_trait]
impl DirectContacts for Contacts {
    async fn registered(&self, user: &UserId) -> Result<Known> {
        Ok(match self.chats.registered(user.clone()).await? {
            Registered::Nothing => Known::Nothing,
            Registered::Asked(key) | Registered::Key(key) => Known::Key(key),
            Registered::Lost => Known::Lost,
        })
    }

    async fn blocked(&self, user: &UserId) -> Result<bool> {
        let blocks = view::read_blocks(&*self.archive).await?;
        Ok(blocks.iter().any(|block| block.user == *user))
    }
}

/// What the syncs bring, each at once, on its way to a module.
fn queue() -> (Outbox, Inbox) {
    let (to, items) = mpsc::unbounded_channel();
    let (done, is_done) = watch::channel(0);
    let outbox = Outbox { to, sent: 0, is_done };
    let inbox = Inbox {
        items,
        has_one: false,
        done,
    };
    (outbox, inbox)
}

struct Outbox {
    to: mpsc::UnboundedSender<Arc<[SyncItem]>>,
    sent: u64,
    is_done: watch::Receiver<u64>,
}

impl Outbox {
    fn send(&mut self, items: Arc<[SyncItem]>) {
        // A module that has ended needs none.
        let _ = self.to.send(items);
        self.sent += 1;
    }

    /// Waits until the module is done with all of them, or has ended.
    async fn settled(&mut self) {
        let sent = self.sent;
        let _ = self.is_done.wait_for(|done| *done == sent).await;
    }
}

pub(super) struct Inbox {
    items: mpsc::UnboundedReceiver<Arc<[SyncItem]>>,
    /// Whether the module is at the items of a sync.
    has_one: bool,
    /// How many syncs it is done with.
    done: watch::Sender<u64>,
}

impl Inbox {
    /// What the next sync brings; `None` when there is none any more. Whoever
    /// asks is done with the one before.
    pub(super) async fn next(&mut self) -> Option<Arc<[SyncItem]>> {
        if std::mem::take(&mut self.has_one) {
            self.done.send_modify(|done| *done += 1);
        }
        let items = self.items.recv().await?;
        self.has_one = true;
        Some(items)
    }
}
