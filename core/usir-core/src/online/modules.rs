// SPDX-License-Identifier: AGPL-3.0-only

//! What works for the account while this phone is logged in to it: who the
//! account and the others are, the direct chats, the communities and the
//! messages of their channels, and the files of all these messages. Here they
//! are put together, get what the syncs bring, and end with the login.

use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::FutureExt;
use futures::future::BoxFuture;
use tokio::sync::{Notify, OwnedRwLockWriteGuard, watch};
use tokio::task::{JoinHandle, JoinSet};
use usir_community::{DirectContacts, Registered as Known};
use usir_dm::delivery::DeliveryConfig;
use usir_dm::engine::{Deps, Engine, LinkConfig, Registered, Runner};
use usir_dm::view;
use usir_media::Media;
use usir_p2p::MatrixSignaling;
use usir_p2p::webrtc::{OwnRelay, WebRtcConnector};
use usir_security::provider::{DeviceIdentity, SetUp};
use usir_store::SqlArchive;
use usir_types::archive::Mutation;
use usir_types::clock::timeout;
use usir_types::matrix::{DeviceTarget, SyncItem};
use usir_types::server_api::ServerInfo;
use usir_types::signaling::{Signaling, SignalingConfig};
use usir_types::transport::Connector;
use usir_types::{Clock, DeviceId, Result, RoomId, Timestamp, UserId};

use super::channels;
use super::communities::{self, Communities};
use super::profile::ProfileKeeper;
use super::quiet::QuietKeeper;
use super::security::SecurityKeeper;
use super::set_up::{AtKeys, Contact, keep_set_up};
use super::signals::Session;
use super::syncing::Course;
use super::unstored::{Batch, Inbox, Keeper, Outbox, Unstored, insist, queue};
use super::{Work, own_server, standing};
use crate::account::{Login, Phase, State};
use crate::channels::{Channels, Parts};

/// How long the direct chats have to say goodbye to the phones that they are
/// connected to, and before that the server to answer for the messages of the
/// channels that are under way, and to hear which files they show.
const GOODBYE: Duration = Duration::from_secs(2);

/// How long until the direct chats are read again, when that did not work.
/// After each further time it is twice as long.
const READ_AGAIN: Duration = Duration::from_secs(60);

/// The longest of these waits. Everything is made anew for that.
const LONGEST_READ_AGAIN: Duration = Duration::from_secs(60 * 60);

/// How large the files are that a relay takes, as long as its server does not
/// say: what the plan gives, 200 MiB.
const RELAY_FILE_LIMIT: u64 = 200 << 20;

/// What works for one login of this phone. A clone is the same.
///
/// Once the login is over, or while everything rests, as while a backup comes
/// in, the calls fail and the streams end. Nobody should keep it for longer
/// than that: it holds the archive open. So there is
/// [`Online::with`](super::Online::with) for a call, and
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
    /// When the operator of the server last decided about a report of the
    /// user's, as far as the server has said since these work. Asked for
    /// again every few minutes.
    pub report_decided: watch::Receiver<Option<Timestamp>>,
    /// The operator of the server has suspended the account: nothing is sent
    /// for the user, also not what waits. The server refuses what reaches it,
    /// and the modules leave alone what would go past it. Stays as it is for
    /// as long as these work: when a suspension begins or ends others take
    /// their place.
    pub suspended: bool,
    /// How the account shows to others.
    pub(super) profile: Arc<ProfileKeeper>,
    /// What the user does not want to hear of.
    pub(super) quiet: Arc<QuietKeeper>,
    /// Who the account is, and who the others are.
    pub identity: Arc<DeviceIdentity>,
    /// How far this phone is with the encryption of the account, which it
    /// sets up on its own. `None` until it is done with that once.
    pub set_up: watch::Receiver<Option<SetUp>>,
    /// How safe the account is.
    pub(super) security: Arc<SecurityKeeper>,
    /// The direct chats. Their calls do not answer while another phone has
    /// the account ([`Phase::TakeoverPending`]).
    pub chats: Engine,
    /// The communities. They wait for that as well.
    pub communities: Communities,
    /// The messages of their channels. Nothing new comes there either before
    /// that.
    pub channels: Channels,
    /// Brings the files of messages, and takes those of the user to the
    /// server, once this phone has the account.
    pub media: Media,
    /// Brings the direct chats what other phones say to get a channel.
    pub signaling: Arc<dyn Signaling>,
    /// Makes the channels of the direct chats.
    pub connector: Arc<dyn Connector>,
    contact: watch::Sender<Contact>,
}

impl Modules {
    /// The user has changed something about the keys of the account, or has
    /// brought them to this phone: it sets up at once what follows from that,
    /// and [`Modules::set_up`] tells how far it is.
    pub fn keys_have_changed(&self) {
        self.contact.send_modify(|contact| contact.changes += 1);
    }

    /// The same, and how safe the account is says so at once. Also for when
    /// changing them failed: some of it may have worked all the same.
    pub(super) async fn keys_may_have_changed(&self) {
        self.keys_have_changed();
        self.security.look().await;
    }

    /// The user begins to do something with the keys of the account, and waits
    /// for it.
    pub(super) fn user_is_at_keys(&self) -> AtKeys {
        AtKeys::new(&self.contact)
    }

    /// Deletes a community that the account is out of from this phone, with
    /// the messages of its channels and the pictures that the phone has got
    /// there: all of it at once or, when that fails, nothing. It fails as
    /// [`Engine::forget_community`](usir_community::Engine::forget_community)
    /// does.
    pub async fn forget_community(&self, space: &RoomId) -> Result<()> {
        let engine = self.communities.engine().await;
        let community = engine.forget_community(space).await?;
        let forget = |mut changes: Vec<Mutation>| {
            // Nobody can tell which of the copies are of pictures from there.
            // The others come again when they are shown.
            changes.push(Mutation::TrimCopies { bytes: 0 });
            community.with(changes)
        };
        let updates = self.channels.forget(space, forget).await?;
        self.communities.show(updates).await;
        Ok(())
    }
}

/// The modules of a login at work.
pub(super) struct AtWork {
    modules: Modules,
    /// When to read the direct chats again, if that did not work.
    read_again: Timestamp,
    /// What the direct chats go by.
    delivery: DeliveryConfig,
    chats: JoinHandle<()>,
    /// Tells the direct chats not to begin any more.
    not_now: Arc<Notify>,
    turn: Turn,
    others: JoinSet<()>,
    unstored: Arc<Unstored>,
    to_identity: Outbox<Arc<[SyncItem]>>,
    to_chats: Outbox<Saved>,
    to_communities: Outbox<Arc<[SyncItem]>>,
    to_channels: Outbox<Arc<[SyncItem]>>,
    /// No sync has ended yet.
    is_first: bool,
    /// Whether devices of the account have come or gone since the last
    /// [`Contact`], and whether the user has come back.
    has_devices: bool,
    has_returned: bool,
    clock: Arc<dyn Clock>,
}

/// The direct chats get from the device itself what the syncs bring. This
/// says whether they have stored it, and `false` when they ended before that.
type Saved = BoxFuture<'static, bool>;

impl AtWork {
    /// Puts them together for `session`, before a sync brings something for
    /// them, and gives them what the ones before had not stored. Fails when
    /// the device is not logged in any more.
    pub(super) async fn begin(session: &Session, work: &Work, course: &Course) -> Result<Self> {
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
        let signaling: Arc<dyn Signaling> = Arc::new(signaling.with_server_time(login.server_time()));
        let relay = OwnRelay::new(login.server.clone(), &*host, clock.clone(), rng.clone());
        let this_phone = DeviceTarget {
            user_id: user_id.clone(),
            device_id: login.device_id.clone(),
        };
        let suspended = work.account.state().suspension.is_some();
        let connector = WebRtcConnector::new(
            this_phone,
            signaling.clone(),
            Arc::new(relay),
            clock.clone(),
            rng.clone(),
        );
        let connector: Arc<dyn Connector> = Arc::new(connector);

        let (server_says, server_info) = watch::channel(own_server::last_known(&archive).await);
        let (decided_says, report_decided) = watch::channel(None);
        let delivery = delivery(server_info.borrow().as_ref());
        let info = server_info.clone();
        let relay_file_limit = move || relay_file_limit(info.borrow().as_ref());
        let info = server_info.clone();
        let server_file_limit = move || info.borrow().as_ref()?.limits.file_bytes;
        let (account, device) = (work.account.clone(), login.device_id.clone());
        let on_suspended = move || account.is_in_doubt(&device);

        let parts = usir_media::Parts {
            matrix: matrix.clone(),
            server: login.server.clone(),
            archive: archive.clone(),
            clock: clock.clone(),
            rng: rng.clone(),
            connectivity: host.clone(),
        };
        let media = Media::new(parts, course.expected.clone());

        let (chats, runner) = Engine::new(Deps {
            matrix: matrix.clone(),
            push_rules: login.device.push_rules.clone(),
            identity: identity.clone(),
            archive: archive.clone(),
            uploads: Arc::new(media.clone()),
            downloads: Arc::new(media.clone()),
            clock: clock.clone(),
            server_time: login.server_time(),
            rng: rng.clone(),
            connectivity: host.clone(),
            lifecycle: host,
            signaling: signaling.clone(),
            connector: connector.clone(),
            relay_file_limit: Arc::new(relay_file_limit),
            server_file_limit: Arc::new(server_file_limit),
            delivery,
            link: LinkConfig::default(),
            suspended,
            on_suspended: Arc::new(on_suspended),
        })?;

        let parts = usir_community::Parts {
            matrix: matrix.clone(),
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

        let channels = Parts {
            matrix,
            archive: archive.clone(),
            people: Arc::new(communities.clone()),
            media: media.clone(),
            clock: clock.clone(),
            rng: rng.clone(),
            server: server_info.clone(),
            suspended,
        };
        let channels = Channels::new(channels, user_id.clone(), login.device_id.clone());

        let turn = Turn {
            account: work.account.states(),
            device: login.device_id.clone(),
        };
        let unstored = course.unstored.clone();
        let (to_identity, for_identity) = queue(&unstored, Keeper::Identity);
        let (to_chats, for_chats) = queue(&unstored, Keeper::Chats);
        let (to_communities, for_communities) = queue(&unstored, Keeper::Communities);
        let (to_channels, for_channels) = queue(&unstored, Keeper::Channels);
        let (contact, not_now) = (watch::Sender::default(), Arc::new(Notify::new()));
        let (set_up_says, set_up) = watch::channel(None);
        let mut others = JoinSet::new();
        others.spawn(keep_identity(identity.clone(), for_identity, clock.clone()));
        others.spawn(wait_for_chats(for_chats));
        others.spawn({
            let driver = communities::Driver::new(communities.clone(), channels.clone(), &login, work);
            let (turn, channels) = (turn.clone(), to_channels.progress());
            async move {
                if turn.comes().await {
                    driver.run(for_communities, channels).await;
                }
            }
        });
        others.spawn({
            let driver = channels::Driver::new(channels.clone(), &login, contact.subscribe(), work);
            let turn = turn.clone();
            async move {
                if turn.comes().await {
                    driver.run(for_channels).await;
                }
            }
        });
        others.spawn({
            let (media, turn) = (media.clone(), turn.clone());
            async move {
                if turn.comes().await {
                    media.run().await;
                }
            }
        });
        others.spawn(own_server::keep_up(
            login.clone(),
            archive.clone(),
            server_says,
            contact.subscribe(),
            work.account.clone(),
            clock.clone(),
        ));
        others.spawn(standing::keep_up(
            login.clone(),
            work.account.clone(),
            decided_says,
            contact.subscribe(),
            clock.clone(),
        ));
        others.spawn(keep_set_up(
            identity.clone(),
            login.clone(),
            turn.clone(),
            contact.subscribe(),
            set_up_says,
            work.account.clone(),
            clock.clone(),
        ));
        let security = SecurityKeeper::new(
            session,
            identity.clone(),
            set_up.clone(),
            contact.subscribe(),
            turn.clone(),
            work,
        );
        let security = Arc::new(security);
        security.look().await;
        others.spawn(security.clone().keep_looking());
        others.spawn(security.clone().keep_asking());
        let profile = ProfileKeeper::new(user_id.clone(), login.clone(), archive.clone(), clock.clone());
        let profile = Arc::new(profile.await);
        others.spawn(profile.clone().keep_up(contact.subscribe(), work.account.clone()));
        let quiet = QuietKeeper::new(login.clone(), archive.clone(), clock.clone(), contact.subscribe());
        let quiet = Arc::new(quiet.await);
        others.spawn(quiet.clone().follow(turn.clone(), communities.clone()));
        others.spawn(quiet.clone().keep_telling(turn.clone(), work.account.clone()));
        let read_again = READ_AGAIN.saturating_mul(1 << course.unread.min(16));
        let mut at_work = Self {
            read_again: clock.now().saturating_add(read_again.min(LONGEST_READ_AGAIN)),
            delivery,
            chats: tokio::spawn(run_chats(runner, turn.clone(), not_now.clone())),
            not_now,
            turn,
            others,
            unstored,
            to_identity,
            to_chats,
            to_communities,
            to_channels,
            is_first: true,
            has_devices: false,
            has_returned: false,
            clock: clock.clone(),
            modules: Modules {
                user_id,
                login,
                archive,
                server_info,
                report_decided,
                suspended,
                profile,
                quiet,
                identity,
                set_up,
                security,
                chats,
                communities,
                channels,
                media,
                signaling,
                connector,
                contact,
            },
        };
        at_work.catch_up();
        Ok(at_work)
    }

    pub(super) fn modules(&self) -> &Modules {
        &self.modules
    }

    /// Gives them what the ones before had not stored.
    fn catch_up(&mut self) {
        for Batch { position, items } in self.unstored.by(Keeper::Identity) {
            self.to_identity.send(position, items);
        }
        for Batch { position, items } in self.unstored.by(Keeper::Chats) {
            self.modules.login.device.matrix.repeat(&items);
            self.to_chats.send(position, self.modules.chats.synced().boxed());
        }
        for Batch { position, items } in self.unstored.by(Keeper::Communities) {
            self.to_communities.send(position, items);
        }
        for Batch { position, items } in self.unstored.by(Keeper::Channels) {
            self.to_channels.send(position, items);
        }
    }

    /// A sync is over and has brought `items`.
    pub(super) fn take(&mut self, items: Vec<SyncItem>) {
        self.has_devices |= items.contains(&SyncItem::OwnDevices);
        if items.contains(&SyncItem::PushRules) {
            self.modules.quiet.has_other_rules();
        }
        // They want to know of every one.
        let saved = self.modules.chats.synced().boxed();
        let is_first = std::mem::take(&mut self.is_first);
        if let Some(Batch { position, items }) = self.unstored.add(items) {
            self.to_identity.send(position, items.clone());
            self.to_chats.send(position, saved);
            self.to_communities.send(position, items.clone());
            self.to_channels.send(position, items);
        } else if is_first {
            // To a new phone everything that comes later is news.
            let position = self.modules.login.device.matrix.position();
            self.to_channels.send(position, Arc::from([]));
        }
    }

    /// The user has come back to the app, or the phone has another network.
    pub(super) fn phone_is_back(&mut self) {
        self.has_returned = true;
    }

    /// The server is there, and everything up to now is here: what waits for
    /// that can go on.
    pub(super) fn connected(&mut self) {
        let has_devices = std::mem::take(&mut self.has_devices);
        let has_returned = std::mem::take(&mut self.has_returned);
        self.modules.contact.send_modify(|contact| {
            contact.times += 1;
            contact.changes += u64::from(has_devices);
            contact.returns += u64::from(has_returned);
        });
        self.modules.quiet.has_synced();
    }

    /// Whether they have to be made anew: the direct chats could not be read,
    /// or go by what the server has changed since, or its operator.
    pub(super) fn is_over(&self) -> bool {
        let is_unread = self.chats_are_unread() && self.clock.now() >= self.read_again;
        let has_changed = delivery(self.modules.server_info.borrow().as_ref()) != self.delivery;
        is_unread || has_changed || self.turn.is_suspended() != self.modules.suspended
    }

    /// Waits until a suspension of the account has begun or ended since they
    /// were made. The user may be about to send something.
    pub(super) async fn other_standing(&self) {
        let suspended = self.modules.suspended;
        let mut account = self.turn.account.clone();
        let differs = |state: &State| state.suspension.is_some() != suspended;
        if account.wait_for(differs).await.is_err() {
            // The app is closing.
            pending().await
        }
    }

    /// Whether the direct chats could not be read.
    pub(super) fn chats_are_unread(&self) -> bool {
        self.chats.is_finished()
    }

    /// Waits until they have stored all that the syncs have brought.
    pub(super) async fn settled(&mut self) {
        self.to_identity.settled().await;
        if self.turn.has_come() {
            self.to_communities.settled().await;
            self.to_channels.settled().await;
            self.to_chats.settled().await;
        }
    }

    /// Has no message of a channel go out any more, for as long as the caller
    /// keeps what this gives, and waits a moment for the answers to those that
    /// have gone, and for the server to hear which files they show: it deletes
    /// the others in a day, and nobody else may be there to tell it.
    pub(super) async fn stop_sending(&self) -> Option<OwnedRwLockWriteGuard<()>> {
        let stopped = self.modules.channels.stop_sending();
        let stopped = timeout(&*self.clock, GOODBYE, stopped).await.ok();
        let _ = timeout(&*self.clock, GOODBYE, self.modules.media.settle_all()).await;
        stopped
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

/// How large a file can be that goes through the relay of `server`; `None`
/// when that has none. As long as nobody knows, it is asked for one.
fn relay_file_limit(server: Option<&ServerInfo>) -> Option<u64> {
    if server.is_some_and(|server| !server.relay_available) {
        return None;
    }
    let says = server.and_then(|server| server.relay_max_file_bytes);
    Some(says.unwrap_or(RELAY_FILE_LIMIT))
}

/// When a login has the account, for whatever acts in its name.
#[derive(Clone)]
pub(super) struct Turn {
    account: watch::Receiver<State>,
    device: DeviceId,
}

impl Turn {
    pub(super) fn has_come(&self) -> bool {
        self.account.borrow().phase == Phase::SignedIn
    }

    /// Whether another phone is taking the account over.
    pub(super) fn ends(&self) -> bool {
        self.account.borrow().new_phone.is_some()
    }

    /// Whether the operator of the server has suspended the account.
    fn is_suspended(&self) -> bool {
        self.account.borrow().suspension.is_some()
    }

    pub(super) fn device(&self) -> &DeviceId {
        &self.device
    }

    /// Waits until this phone has the account: until a takeover is completed
    /// another one does, and answers in its name. `false` when the login is
    /// over before that.
    pub(super) async fn comes(mut self) -> bool {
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
async fn keep_identity(identity: Arc<DeviceIdentity>, mut items: Inbox<Arc<[SyncItem]>>, clock: Arc<dyn Clock>) {
    while let Some(items) = items.next().await {
        for item in &*items {
            // What is lost with that comes another way.
            let _ = insist(&*clock, || identity.handle(item)).await;
        }
    }
}

async fn wait_for_chats(mut saved: Inbox<Saved>) {
    while let Some(saved) = saved.next().await {
        if !saved.await {
            return;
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
