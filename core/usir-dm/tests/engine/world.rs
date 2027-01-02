// SPDX-License-Identifier: AGPL-3.0-only

//! Phones with the engine on one fake server. Nothing happens on its own: a
//! test syncs, lets time pass, and breaks what it wants broken. The apps run
//! in the background until a test brings them to the front, so that they set
//! up no channels.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use futures::channel::mpsc;
use futures::executor::LocalPool;
use futures::future::{BoxFuture, RemoteHandle};
use futures::stream::BoxStream;
use futures::task::LocalSpawnExt;
use futures::{FutureExt, StreamExt};
use serde_json::{Map, Value, json};
use usir_dm::delivery::{Delivery, DeliveryConfig, OutgoingState, OutgoingStatus, Path};
use usir_dm::engine::{
    BackupImport, Block, ChatAlert, ChatState, Deps, FileState, LinkConfig, MessageProgress, OpenChat, Progress,
    Registered, StartChat,
};
use usir_dm::events::{self, Note, Request};
use usir_dm::view::{self, ChatRow, ChatView};
use usir_dm::{Engine, Runner};
use usir_media::{Expected, Media, Parts};
use usir_p2p::MatrixSignaling;
use usir_testkit::clock::{ManualClock, PhoneClock};
use usir_testkit::identity::{FakeIdentity, FakeIdentityNetwork};
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient, LARGEST_FILE};
use usir_testkit::platform::{ManualConnectivity, ManualLifecycle, SeededRng};
use usir_testkit::server_api::FakeServer;
use usir_testkit::transport::{FAKE_SDP, FakeP2p, LinkConditions, LoopbackLink};
use usir_types::archive::{
    ArchiveRow, ConversationKind, ConversationRecord, ImportSource, MessageRecord, ModuleImport, ModuleImported,
    Mutation, RecalledBy, Window,
};
use usir_types::crypto::{CrossSigningReset, RecoverySecret};
use usir_types::identity::{IdentityProvider, ScannedIdentity, Unsealed};
use usir_types::lifecycle::LifecycleState;
use usir_types::matrix::{DeviceTarget, KeyRule, MatrixGateway, Session, SyncItem, SyncPosition};
use usir_types::signaling::{HandshakeNonce, SessionDescription, SessionId, SignalBody, SignalingConfig};
use usir_types::{
    Archive, Clock, Connectivity, ConversationId, CryptoGateway, DeviceKey, ErrorKind, EventId, MasterKey, MessageId,
    NetworkState, Result, RoomId, ServerApi, ServerTime, Signaling, Timestamp, UserId,
};

use crate::network::{Disk, LoggedOut, Network, Replaced};

/// How long a phone takes to notice that the other end of a channel is gone
/// without a word: as ICE does.
pub const NOTICED: Duration = Duration::from_secs(15);

/// How many rows of a backup the app takes in at once: so few that the parts
/// of a chat come one after the other.
const ROWS_AT_ONCE: usize = 5;
/// The account data of whom the server keeps away from an account.
const IGNORE_LIST: &str = "m.ignored_user_list";

/// The server and everything outside the phones.
pub struct World {
    pool: LocalPool,
    pub clock: ManualClock,
    pub server: FakeMatrix,
    /// What stands beside it.
    pub modules: FakeServer,
    /// The network between the phones.
    pub p2p: FakeP2p,
    pub identities: FakeIdentityNetwork,
    /// What opens the secret storage of each account.
    recovery: BTreeMap<UserId, RecoverySecret>,
    /// How large a file the relay of the server of each account takes, in
    /// bytes.
    relay_limits: BTreeMap<UserId, Arc<AtomicU64>>,
    /// The same for the server itself, as it says it.
    file_limit: Arc<AtomicU64>,
    logged_out: LoggedOut,
    replaced: Replaced,
    phones: u64,
    /// By how many minutes the clocks of new phones are ahead.
    new_clocks: i64,
}

/// One phone. Its engine is gone while the app is closed.
pub struct Phone {
    pub user: UserId,
    session: Session,
    client: Arc<FakeMatrixClient>,
    pub identity: Arc<FakeIdentity>,
    pub network: Arc<Network>,
    pub disk: Arc<Disk>,
    connectivity: Arc<ManualConnectivity>,
    lifecycle: Arc<ManualLifecycle>,
    rng: Arc<SeededRng>,
    /// Whether the account's server has a relay.
    relay: Arc<AtomicBool>,
    clock: PhoneClock,
    /// What the app tells the engine when it opens: whether the account is
    /// suspended.
    pub suspended: bool,
    /// How often the engine said that the server refuses something for that.
    refusals: Arc<AtomicUsize>,
    app: Option<App>,
}

/// What a new phone has of the account's record key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RecordKey {
    Here,
    /// The app says that it is to come.
    ToCome,
    /// It says that there is none.
    Missing,
}

struct App {
    engine: Engine,
    /// Dropped, it takes the engine with it wherever it is. `None` until it
    /// runs.
    runner: Option<RemoteHandle<Result<()>>>,
    /// Takes the files of messages to the server, and brings them from there.
    media: Media,
    /// The same for that.
    carrier: Option<RemoteHandle<()>>,
    list: RefCell<List>,
    /// The syncs that the engine has not stored yet, the oldest first.
    unstored: RefCell<VecDeque<(SyncPosition, BoxFuture<'static, bool>)>>,
}

/// The list of chats as the app shows it.
struct List {
    lists: BoxStream<'static, Vec<ChatRow>>,
    now: Option<Vec<ChatRow>>,
}

/// What of a chat may go through the server, by what the archive has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lets {
    #[default]
    Nothing,
    /// Only this side keeps its messages off the server, and the user can
    /// make exceptions.
    Exceptions,
    Everything,
}

impl Lets {
    pub fn of(chat: &ConversationRecord) -> Self {
        let never_server = |side: &str| chat.data[side]["never_server"].as_bool();
        match (never_server("policy"), never_server("peer_policy")) {
            (_, None | Some(true)) => Self::Nothing,
            (Some(false), Some(false)) => Self::Everything,
            (_, Some(false)) => Self::Exceptions,
        }
    }
}

/// Something of a chat as the app follows it.
pub struct Following<T> {
    changes: BoxStream<'static, T>,
    last: Option<T>,
    over: bool,
}

/// How far the messages are ([`Engine::progress`]).
pub type FollowingMessages = Following<Vec<MessageProgress>>;
/// Which files are to come ([`Engine::files`]).
pub type FollowingFiles = Following<BTreeMap<MessageId, FileState>>;

impl<T: PartialEq> Following<T> {
    fn new(changes: BoxStream<'static, T>) -> Self {
        Self {
            changes,
            last: None,
            over: false,
        }
    }

    /// What it says by now.
    fn latest(&mut self) -> Option<&T> {
        while !self.over
            && let Some(change) = self.changes.next().now_or_never()
        {
            assert!(change != self.last || change.is_none(), "a change that changes nothing");
            match change {
                Some(_) => self.last = change,
                None => self.over = true,
            }
        }
        self.last.as_ref()
    }

    pub fn is_over(&mut self) -> bool {
        self.latest();
        self.over
    }
}

impl FollowingMessages {
    pub fn messages(&mut self) -> &[MessageProgress] {
        self.latest().map(Vec::as_slice).unwrap_or_default()
    }

    /// The same without the names of the messages.
    pub fn now(&mut self) -> Vec<Progress> {
        self.messages().iter().map(|message| message.progress.clone()).collect()
    }
}

impl FollowingFiles {
    pub fn files(&mut self) -> BTreeMap<MessageId, FileState> {
        self.latest().cloned().unwrap_or_default()
    }
}

/// A call that is under way.
pub struct Begun<T>(Rc<RefCell<Option<T>>>);

impl<T> Begun<T> {
    /// What the call gave, once.
    pub fn answer(&self) -> Option<T> {
        self.0.borrow_mut().take()
    }
}

impl World {
    pub fn new() -> Self {
        let clock = ManualClock::default();
        let pool = LocalPool::new();
        // The connectors run where the engines do.
        let (tasks, given) = mpsc::unbounded::<BoxFuture<'static, ()>>();
        let run = given.for_each_concurrent(None, |task| task);
        pool.spawner().spawn_local(run).unwrap();
        let spawn = move |task| tasks.unbounded_send(task).expect("the pool runs");
        let server = FakeMatrix::with_clock("hs1.usir.test", Arc::new(clock.clone()));
        server.have_stores_take_turns();
        Self {
            pool,
            p2p: FakeP2p::with_spawner(Arc::new(clock.clone()), Arc::new(SeededRng::new(0)), spawn),
            modules: FakeServer::new(&server),
            server,
            clock,
            identities: FakeIdentityNetwork::new(),
            recovery: BTreeMap::new(),
            relay_limits: BTreeMap::new(),
            file_limit: Arc::new(AtomicU64::new(LARGEST_FILE)),
            logged_out: LoggedOut::default(),
            replaced: Replaced::default(),
            phones: 0,
            new_clocks: 0,
        }
    }

    // --- Accounts ----------------------------------------------------------

    /// A device of the account `name`, without the app: a test does with it
    /// what it wants. The first one sets up the account's identity and its
    /// recovery. An account of another server is called like
    /// `bob:hs2.usir.test`.
    pub fn device(&mut self, name: &str) -> Arc<FakeMatrixClient> {
        let server = self.server.clone();
        let name = name.to_owned();
        let client = self.call(async move {
            let client = server.logged_in_client(&name).await;
            client.bootstrap_cross_signing().await.unwrap();
            Arc::new(client)
        });
        let user = client.session().unwrap().user_id;
        if self.recovery.contains_key(&user) {
            return client;
        }
        let secret = RecoverySecret::Key(client.generate_recovery_key().unwrap());
        let (first, opens) = (client.clone(), secret.clone());
        self.call(async move { first.enable_recovery(&opens).await.unwrap() });
        self.recovery.insert(user, secret);
        client
    }

    /// Another device of the account of `first`, which its identity vouches
    /// for as after a recovery.
    pub fn second_device(&mut self, first: &Arc<FakeMatrixClient>) -> Arc<FakeMatrixClient> {
        let (server, first) = (self.server.clone(), first.clone());
        let user = first.session().unwrap().user_id;
        let secret = self.recovery[&user].clone();
        self.call(async move {
            // The identity may be another one since.
            first.enable_recovery(&secret).await.unwrap();
            let name = user.as_str().strip_prefix('@').unwrap();
            let second = server.logged_in_client(name).await;
            second.recover(&secret).await.unwrap();
            Arc::new(second)
        })
    }

    /// From now on the server has a key backup of the account of `phone`, to
    /// which every sync adds.
    pub fn back_up_keys(&mut self, phone: &Phone) {
        let (client, secret) = (phone.client.clone(), self.recovery[&phone.user].clone());
        self.call(async move { client.reset_key_backup(&secret).await.unwrap() });
    }

    /// `phone` gets the room keys from that backup, as after the user typed
    /// the recovery key on a new phone. It has to have synced.
    pub fn restore_keys(&mut self, phone: &Phone) {
        let client = phone.client.clone();
        let restored = self.call(async move { client.restore_room_keys_from_backup().await.unwrap() });
        assert!(restored > 0);
    }

    /// The account of `device` gets a new identity, which vouches for this
    /// device alone.
    pub fn reset_identity(&mut self, device: &Arc<FakeMatrixClient>) {
        let (server, device) = (self.server.clone(), device.clone());
        self.call(async move {
            device.start_cross_signing_reset().await.unwrap();
            let submitted = device.submit_cross_signing_reset().await.unwrap();
            let CrossSigningReset::NeedsReauth { uia_session } = submitted else {
                panic!("the account had no identity");
            };
            let user = device.session().unwrap().user_id;
            let credential = server.reauth_credential(&user, &uia_session).unwrap();
            device.finish_cross_signing_reset(&credential).await.unwrap();
        });
    }

    /// The user of `phone` starts over with a new identity and a new recovery
    /// key, as after losing what opened the old ones. The account has another
    /// record key from then on.
    pub fn start_over(&mut self, phone: &Phone) {
        self.reset_identity(&phone.client);
        let secret = RecoverySecret::Key(phone.client.generate_recovery_key().unwrap());
        self.recovery.insert(phone.user.clone(), secret.clone());
        phone.network.set_waits_for_record_key(false);
        let (client, identity) = (phone.client.clone(), phone.identity.clone());
        self.call(async move {
            client.enable_recovery(&secret).await.unwrap();
            identity.set_up_record_key(Some(&secret)).await.unwrap();
        });
    }

    /// The phone of the account `name`, with the app open.
    pub fn phone(&mut self, name: &str) -> Phone {
        let client = self.device(name);
        self.phone_on(client)
    }

    /// The phone that `client` is the Matrix client of, with the key identity
    /// of `words` on it.
    pub fn key_phone_on(&mut self, client: Arc<FakeMatrixClient>, words: &str) -> Phone {
        let phone = self.phone_on(client);
        let (identity, words) = (phone.identity.clone(), words.to_owned());
        self.call(async move { identity.restore_key_identity(&words, "hs1.usir.test").await.unwrap() });
        phone
    }

    /// The phone that `client` is the Matrix client of, with a new archive.
    pub fn phone_on(&mut self, client: Arc<FakeMatrixClient>) -> Phone {
        self.phone_with(client, RecordKey::Here, Arc::default())
    }

    /// The same, where the account's identity came without its record key.
    pub fn phone_without_record_key(&mut self, client: Arc<FakeMatrixClient>) -> Phone {
        self.phone_with(client, RecordKey::Missing, Arc::default())
    }

    /// The account's record key comes to a phone that lacks it.
    pub fn give_record_key(&mut self, phone: &Phone) {
        phone.network.set_waits_for_record_key(false);
        let (provider, secret) = (phone.identity.clone(), self.recovery[&phone.user].clone());
        self.call(async move { provider.receive_record_key(&secret).await.unwrap() });
    }

    /// The account of `phone` gets its first record key there.
    pub fn set_up_record_key(&mut self, phone: &Phone) {
        phone.network.set_waits_for_record_key(false);
        let (provider, secret) = (phone.identity.clone(), self.recovery[&phone.user].clone());
        self.call(async move { provider.set_up_record_key(Some(&secret)).await.unwrap() });
    }

    /// The user of `old` moves to the phone that `client` is the Matrix
    /// client of, and takes the archive along.
    pub fn move_to(&mut self, client: Arc<FakeMatrixClient>, mut old: Phone) -> Phone {
        self.close(&mut old);
        self.phone_with(client, RecordKey::Here, old.disk)
    }

    /// The user of `old` gets a new phone and `backup` on it, and the server
    /// logs the old one out. The phones of `others` hear of it in their next
    /// sync.
    pub fn replace_phone(&mut self, mut old: Phone, backup: Disk, others: &[&Phone]) -> Phone {
        let client = self.second_device(&old.client);
        self.close(&mut old);
        let new = self.phone_with(client, RecordKey::Here, Arc::new(backup));
        self.retire(&old, others);
        new
    }

    fn retire(&mut self, old: &Phone, others: &[&Phone]) {
        self.log_out(&old.client);
        for other in others {
            other.identity.devices_changed(&old.user);
        }
        self.run();
    }

    /// The rows that a backup of `phone` has.
    pub fn backup(&mut self, phone: &Phone) -> Vec<ArchiveRow> {
        self.rows_after(phone, None, usize::MAX)
    }

    /// The first `limit` of them behind `after`, as they are now: the app
    /// goes on while it writes a backup.
    pub fn rows_after(&mut self, phone: &Phone, after: Option<&ArchiveRow>, limit: usize) -> Vec<ArchiveRow> {
        let (disk, after) = (phone.disk.clone(), after.cloned());
        self.call(async move { disk.export(after.as_ref(), limit).await.unwrap() })
    }

    /// The app of `phone` takes in the rows of a backup. The engine does not
    /// run meanwhile.
    pub fn import(&mut self, phone: &mut Phone, rows: &[ArchiveRow], from: ImportSource) -> ModuleImported {
        self.close(phone);
        let imported = self.take_in(&phone.disk, &phone.clock, rows, from);
        self.open(phone);
        imported
    }

    /// The rows of a backup come to `disk`, the one of a phone that is not
    /// there yet.
    pub fn import_to(&mut self, disk: &Arc<Disk>, rows: &[ArchiveRow], from: ImportSource) -> ModuleImported {
        let clock = PhoneClock::new(Arc::new(self.clock.clone()));
        self.take_in(disk, &clock, rows, from)
    }

    /// Does it as usir-security does: a few rows at a time, those of the
    /// direct chats through the engine's own [`BackupImport`], and the
    /// messages last.
    fn take_in(
        &mut self,
        disk: &Arc<Disk>,
        clock: &PhoneClock,
        rows: &[ArchiveRow],
        from: ImportSource,
    ) -> ModuleImported {
        let archive: Arc<dyn Archive> = disk.clone();
        let there = self.clock.clone();
        let server_time: ServerTime = Arc::new(move || Some(there.now()));
        let direct_chats = BackupImport::new(archive.clone(), Arc::new(clock.clone()), server_time);
        let rows = rows.to_vec();
        self.call(async move {
            let mut imported = ModuleImported::default();
            for rows in rows.chunks(ROWS_AT_ONCE) {
                let is_message = |row: &ArchiveRow| matches!(row, ArchiveRow::Message(_));
                let (messages, others): (Vec<_>, Vec<_>) = rows.iter().cloned().partition(is_message);
                let (chats, others): (Vec<_>, Vec<_>) = others.into_iter().partition(is_of_direct_chats);
                let taken = direct_chats.import(chats, from).await.unwrap();
                imported.skipped += taken.skipped;
                imported.unsent += taken.unsent;
                for rows in [others, messages] {
                    archive.import(rows).await.unwrap();
                }
            }
            imported
        })
    }

    /// The user of `old` gets a new phone, which has nothing yet. The server
    /// logs the old one out, and the phones of `others` hear of it in their
    /// next sync.
    pub fn blank_phone(&mut self, old: Phone, others: &[&Phone]) -> Phone {
        self.replace_phone(old, Disk::default(), others)
    }

    /// The same, while the account's record key has not come to the new phone
    /// yet: as long as the user has not entered the recovery key there. Its
    /// identity has not come either then, which makes no difference to the
    /// engine.
    pub fn locked_phone(&mut self, mut old: Phone, others: &[&Phone]) -> Phone {
        let client = self.second_device(&old.client);
        self.close(&mut old);
        let new = self.phone_with(client, RecordKey::ToCome, Arc::default());
        self.retire(&old, others);
        new
    }

    /// Another phone of the user of `first`, with what that one has in the
    /// archive. The account has both.
    pub fn second_phone(&mut self, first: &Phone) -> Phone {
        let client = self.second_device(&first.client);
        self.phone_with(client, RecordKey::Here, Arc::new(first.disk.copy()))
    }

    /// `device` is logged out: from now on the server does not know it.
    pub fn log_out(&mut self, device: &Arc<FakeMatrixClient>) {
        let session = device.session().unwrap();
        self.logged_out.lock().unwrap().insert(DeviceTarget {
            user_id: session.user_id,
            device_id: session.device_id,
        });
    }

    fn phone_with(&mut self, client: Arc<FakeMatrixClient>, record_key: RecordKey, disk: Arc<Disk>) -> Phone {
        self.phones += 1;
        let session = client.session().unwrap();
        let rng = Arc::new(SeededRng::new(self.phones));
        let clock = PhoneClock::new(Arc::new(self.clock.clone()));
        clock.set_ahead(self.new_clocks);
        let identity = FakeIdentity::new(&self.identities, client.clone(), Arc::new(clock.clone()), rng.clone());
        let identity = Arc::new(identity);
        if record_key == RecordKey::Here {
            // As the app does right after it set up the recovery or used it.
            let (provider, secret) = (identity.clone(), self.recovery[&session.user_id].clone());
            self.call(async move { provider.set_up_record_key(Some(&secret)).await.unwrap() });
        }
        let modules = Arc::new(self.modules.api(Some(&session.access_token)));
        // The app asks its server about itself, and hears what time it is.
        let server = modules.clone();
        self.call(async move { server.server_info().await.unwrap() });
        let (logged_out, replaced) = (self.logged_out.clone(), self.replaced.clone());
        let server = self.server.clone();
        let network = Network::new(server, client.clone(), identity.clone(), modules, logged_out, replaced);
        network.set_waits_for_record_key(record_key == RecordKey::ToCome);
        let mut phone = Phone {
            user: session.user_id.clone(),
            session,
            network: Arc::new(network),
            client,
            identity,
            disk,
            connectivity: Arc::new(ManualConnectivity::new(NetworkState::Other)),
            lifecycle: Arc::new(ManualLifecycle::new(LifecycleState::Background)),
            rng,
            relay: Arc::new(AtomicBool::new(true)),
            clock,
            suspended: false,
            refusals: Arc::default(),
            app: None,
        };
        self.open(&mut phone);
        phone
    }

    // --- Running -----------------------------------------------------------

    /// Everything goes on until it waits for time, a sync or a gate.
    pub fn run(&mut self) {
        self.pool.run_until_stalled();
    }

    /// Begins `call` and runs.
    pub fn begin<T: 'static>(&mut self, call: impl Future<Output = T> + 'static) -> Begun<T> {
        let answer = Rc::new(RefCell::new(None));
        let begun = Begun(answer.clone());
        self.pool
            .spawner()
            .spawn_local(async move {
                let given = call.await;
                *answer.borrow_mut() = Some(given);
            })
            .unwrap();
        self.run();
        begun
    }

    /// Does `call`, which must end without time passing.
    pub fn call<T: 'static>(&mut self, call: impl Future<Output = T> + 'static) -> T {
        self.begin(call).answer().expect("the call ended")
    }

    /// Opens the app.
    pub fn open(&mut self, phone: &mut Phone) {
        self.begin_app(phone);
        self.run();
    }

    /// The app is about to begin.
    pub fn begin_app(&mut self, phone: &mut Phone) {
        let runner = self.prepare_app(phone);
        self.run_app(phone, runner);
    }

    /// The app has its engine, which does not run before
    /// [`Self::run_app`].
    pub fn prepare_app(&mut self, phone: &mut Phone) -> Runner {
        let clock = Arc::new(phone.clock.clone());
        let server = phone.network.clone();
        let server_time: ServerTime = Arc::new(move || server.server_time());
        let signaling = MatrixSignaling::new(phone.network.clone(), clock.clone(), SignalingConfig::default());
        let signaling = Arc::new(signaling.with_server_time(server_time.clone()));
        let parts = Parts {
            matrix: phone.network.clone(),
            server: phone.network.clone(),
            archive: phone.disk.clone(),
            clock: clock.clone(),
            rng: phone.rng.clone(),
            connectivity: phone.connectivity.clone(),
        };
        let media = Media::new(parts, Expected::default());
        let (engine, runner) = Engine::new(Deps {
            matrix: phone.network.clone(),
            push_rules: phone.network.clone(),
            identity: phone.network.clone(),
            archive: phone.disk.clone(),
            uploads: Arc::new(media.clone()),
            downloads: Arc::new(media.clone()),
            clock: clock.clone(),
            server_time,
            rng: phone.rng.clone(),
            connectivity: phone.connectivity.clone(),
            lifecycle: phone.lifecycle.clone(),
            connector: Arc::new(self.p2p.connector(phone.target(), signaling.clone())),
            relay_file_limit: {
                let (relay, limit) = (phone.relay.clone(), self.relay_limit(&phone.user));
                Arc::new(move || {
                    let has = relay.load(Ordering::SeqCst);
                    has.then(|| limit.load(Ordering::SeqCst))
                })
            },
            server_file_limit: {
                let limit = self.file_limit.clone();
                Arc::new(move || Some(limit.load(Ordering::SeqCst)))
            },
            signaling,
            delivery: DeliveryConfig::default(),
            link: LinkConfig::default(),
            suspended: phone.suspended,
            on_suspended: {
                let refusals = phone.refusals.clone();
                Arc::new(move || {
                    refusals.fetch_add(1, Ordering::SeqCst);
                })
            },
        })
        .unwrap();
        let list = RefCell::new(List {
            lists: view::chats(phone.disk.clone(), clock),
            now: None,
        });
        phone.app = Some(App {
            engine,
            runner: None,
            media,
            carrier: None,
            list,
            unstored: RefCell::default(),
        });
        runner
    }

    pub fn run_app(&mut self, phone: &mut Phone, runner: Runner) {
        let app = phone.app.as_mut().expect("the app is there");
        let (spawner, media) = (self.pool.spawner(), app.media.clone());
        app.carrier = Some(spawner.spawn_local_with_handle(media.run()).unwrap());
        app.runner = Some(spawner.spawn_local_with_handle(runner.run()).unwrap());
    }

    /// The app ends right now, in the middle of whatever it does, and opens
    /// again. The Matrix client forgets what it keeps only in memory, such
    /// as the key rules.
    pub fn restart(&mut self, phone: &mut Phone) {
        self.close(phone);
        self.open(phone);
    }

    /// The operator of the server suspends the account of `phone`, or lifts
    /// that, and the app hears of it: another engine takes the place of the
    /// one that runs.
    pub fn suspend(&mut self, phone: &mut Phone, suspended: bool) {
        self.server.set_suspended(&phone.user, suspended);
        phone.suspended = suspended;
        self.restart(phone);
    }

    /// A sync gives the Matrix client of `phone` what is there, and none of
    /// it ever gets to the engine.
    pub fn lose_sync(&mut self, phone: &mut Phone) {
        self.close(phone);
        let client = phone.client.clone();
        let items = self.call(async move {
            let items = client.sync_once(Duration::ZERO).await.unwrap();
            client.taken(client.position()).await.unwrap();
            items
        });
        phone.network.synced(&items);
        self.open(phone);
    }

    /// The app quits: its engine ends as it wants to.
    pub fn quit(&mut self, phone: &mut Phone) {
        let App { engine, runner, .. } = phone.app.take().expect("the app is open");
        drop(engine);
        self.pass(Duration::from_secs(2));
        let ended = runner.expect("the engine runs").now_or_never();
        assert!(ended.is_some(), "the engine is over");
        self.close(phone);
    }

    /// The app ends right now. The other ends of its channels notice only
    /// after a while.
    pub fn close(&mut self, phone: &mut Phone) {
        phone.app = None;
        self.cut_off(phone);
        let client = self.server.client();
        let session = phone.session.clone();
        phone.client = self.call(async move {
            client.restore_session(session).await.unwrap();
            Arc::new(client)
        });
        // The identity provider keeps what it remembers on the disk.
        let network = Network::after(&phone.network, phone.client.clone(), phone.identity.clone());
        phone.network = Arc::new(network);
    }

    /// The channels that `phone` has now.
    pub fn channels(&self, phone: &Phone) -> Vec<LoopbackLink> {
        let links = self.p2p.links_of(&phone.target());
        links.into_iter().filter(works).collect()
    }

    /// Those between two phones.
    pub fn channels_between(&self, a: &Phone, b: &Phone) -> Vec<LoopbackLink> {
        let links = self.p2p.links_between(&a.target(), &b.target());
        links.into_iter().filter(works).collect()
    }

    /// Nothing arrives any more of what `phone` sends on the channels that it
    /// has now, and nobody tells the apps. Both ends close them after a while,
    /// unless [`World::resume`] comes first: then all of it arrives.
    pub fn stall(&mut self, phone: &Phone) {
        self.p2p.stall(&phone.target(), true);
        for link in self.p2p.links_of(&phone.target()) {
            let clock = self.clock.clone();
            let close = async move {
                clock.sleep(NOTICED).await;
                if link.is_stalled() {
                    link.disconnect();
                }
            };
            self.pool.spawner().spawn_local(close).unwrap();
        }
        self.run();
    }

    pub fn resume(&mut self, phone: &Phone) {
        self.p2p.stall(&phone.target(), false);
        self.run();
    }

    /// Nothing arrives on the channels of `phone` any more.
    fn cut_off(&mut self, phone: &Phone) {
        for link in self.p2p.links_of(&phone.target()) {
            let loss = 1.0;
            let clock = self.clock.clone();
            link.set_conditions(LinkConditions {
                loss,
                ..LinkConditions::default()
            });
            let close = async move {
                clock.sleep(NOTICED).await;
                link.disconnect();
            };
            self.pool.spawner().spawn_local(close).unwrap();
        }
    }

    /// The user brings the app to the front, or puts it away.
    pub fn show_app(&mut self, phone: &Phone, shown: bool) {
        phone.lifecycle.set(if shown {
            LifecycleState::Foreground
        } else {
            LifecycleState::Background
        });
        self.run();
    }

    /// One sync of `phone`, unless it is offline or the app is closed.
    /// Whether it brought news, or had the phone ask the server for more.
    pub fn sync(&mut self, phone: &Phone) -> bool {
        if phone.app.is_none() || !phone.network.is_online() {
            return false;
        }
        let (client, network, identity) = (phone.client.clone(), phone.network.clone(), phone.identity.clone());
        // The device takes in what a sync says before the app hears of it.
        let items = self.call(async move {
            let items = client.sync_once(Duration::ZERO).await.unwrap();
            network.synced(&items);
            for item in &items {
                if let SyncItem::ToDevice(event) = item {
                    identity.hear(event).await.unwrap();
                }
            }
            items
        });
        let calls = phone.network.calls();
        let app = phone.app.as_ref().expect("the app is open");
        let synced = (phone.client.position(), app.engine.synced().boxed());
        app.unstored.borrow_mut().push_back(synced);
        self.run();
        self.note_stored(phone);
        !items.is_empty() || phone.network.calls() != calls
    }

    /// The device hears which of its syncs the engine has stored by now. The
    /// others come again when the app does.
    fn note_stored(&mut self, phone: &Phone) {
        let app = phone.app.as_ref().expect("the app is open");
        let mut stored = None;
        let mut unstored = app.unstored.borrow_mut();
        while let Some((position, synced)) = unstored.front_mut()
            && let Some(is_stored) = synced.now_or_never()
        {
            // An engine that has ended stores no more.
            stored = is_stored.then_some(*position).or(stored);
            unstored.pop_front();
        }
        drop(unstored);
        if let Some(position) = stored {
            let client = phone.client.clone();
            self.call(async move { client.taken(position).await.unwrap() });
        }
    }

    /// The phones sync until none has news.
    pub fn sync_all(&mut self, phones: &[&Phone]) {
        while phones.iter().filter(|phone| self.sync(phone)).count() > 0 {}
    }

    /// Time passes, and what is due in between happens when it is due.
    pub fn pass(&mut self, duration: Duration) {
        let end = self.clock.now().saturating_add(duration);
        while self.clock.next_deadline().is_some_and(|next| next <= end) {
            self.clock.advance_to_next();
            self.run();
        }
        self.clock.set(end);
        self.run();
    }

    /// The user sets the clock of the phone to so many minutes ahead of the
    /// right time, or behind it.
    pub fn set_clock(&mut self, phone: &Phone, minutes_ahead: i64) {
        phone.clock.set_ahead(minutes_ahead);
        self.run();
    }

    /// The same for the clocks of the phones that come after this.
    pub fn set_new_clocks(&mut self, minutes_ahead: i64) {
        self.new_clocks = minutes_ahead;
    }

    /// The phone loses the network, or has it again.
    pub fn set_online(&mut self, phone: &Phone, online: bool) {
        phone.network.set_online(online);
        if !online {
            self.cut_off(phone);
        }
        let state = if online {
            NetworkState::Other
        } else {
            NetworkState::Offline
        };
        phone.connectivity.set(state);
        self.run();
    }

    /// The phone goes over to another network, unless it has none.
    pub fn change_network(&mut self, phone: &Phone) {
        let other = match phone.connectivity.current() {
            NetworkState::Offline => return,
            NetworkState::Wifi => NetworkState::Cellular,
            _ => NetworkState::Wifi,
        };
        phone.connectivity.set(other);
        self.run();
    }

    // --- Calls of the app --------------------------------------------------

    pub fn start(&mut self, phone: &Phone, start: StartChat) -> Result<ConversationId> {
        let call = phone.starting(start);
        self.call(call)
    }

    pub fn accept(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let call = phone.accepting(chat);
        self.call(call)
    }

    pub fn decline(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.decline(&chat).await })
    }

    pub fn delete(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.delete(&chat).await })
    }

    /// The user opens the chat, which stays on the screen until the test
    /// drops it.
    pub fn show(&mut self, phone: &Phone, chat: &ConversationId) -> OpenChat {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.open(&chat).await }).unwrap()
    }

    /// The user opens the chat and closes it again.
    pub fn check_peer(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.open(&chat).await.map(drop) })
    }

    pub fn send(&mut self, phone: &Phone, chat: &ConversationId, body: &str) -> Result<MessageId> {
        let call = phone.sending(chat, body);
        self.call(call)
    }

    /// The app follows how far the messages of a chat are.
    pub fn follow(&mut self, phone: &Phone, chat: &ConversationId) -> FollowingMessages {
        let changes = phone.engine().progress(chat);
        self.run();
        Following::new(changes)
    }

    /// The app follows which files of a chat are to come.
    pub fn follow_files(&mut self, phone: &Phone, chat: &ConversationId) -> FollowingFiles {
        let changes = phone.engine().files(chat);
        self.run();
        Following::new(changes)
    }

    /// How far the messages of `phone` are that the peer has not confirmed.
    pub fn progress(&mut self, phone: &Phone, chat: &ConversationId) -> Vec<Progress> {
        self.follow(phone, chat).now()
    }

    /// The user says whether a message may go through the server.
    pub fn allow(&mut self, phone: &Phone, chat: &ConversationId, message: &MessageId, allow: bool) -> Result<()> {
        let (engine, chat, message) = (phone.engine(), chat.clone(), message.clone());
        self.call(async move { engine.answer_server_question(&chat, &message, allow).await })
    }

    pub fn send_now(&mut self, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Result<()> {
        let (engine, chat, message) = (phone.engine(), chat.clone(), message.clone());
        self.call(async move { engine.send_now(&chat, &message).await })
    }

    /// The user takes a message back.
    pub fn recall(&mut self, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Result<()> {
        let (engine, chat, message) = (phone.engine(), chat.clone(), message.clone());
        self.call(async move { engine.recall(&chat, &message).await })
    }

    /// The user reads a chat to its end.
    pub fn mark_read(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        match self.archived(phone, chat).pop() {
            Some(last) => self.mark_read_to(phone, chat, &last.id),
            None => Ok(()),
        }
    }

    /// The user reads a chat up to `last`.
    pub fn mark_read_to(&mut self, phone: &Phone, chat: &ConversationId, last: &MessageId) -> Result<()> {
        let (engine, chat, last) = (phone.engine(), chat.clone(), last.clone());
        self.call(async move { engine.mark_read(&chat, &last).await })
    }

    /// The user asks the peer to come online.
    pub fn nudge(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.nudge(&chat).await })
    }

    pub fn set_never_server(&mut self, phone: &Phone, chat: &ConversationId, choice: Option<bool>) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.set_never_server(&chat, choice).await })
    }

    pub fn set_hide_ip(&mut self, phone: &Phone, chat: &ConversationId, choice: Option<bool>) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.set_hide_ip(&chat, choice).await })
    }

    /// The user accepts and hides the address of `phone` from the peer.
    pub fn accept_hidden(&mut self, phone: &Phone, chat: &ConversationId) -> Result<()> {
        let (engine, chat) = (phone.engine(), chat.clone());
        self.call(async move { engine.accept(&chat, true).await })
    }

    /// How many bytes the server keeps in files of the account of `phone`.
    pub fn space_of(&mut self, phone: &Phone) -> u64 {
        let modules = self.modules.api(Some(&phone.session.access_token));
        self.call(async move { modules.media_usage(None).await.unwrap().account.used })
    }

    /// How large the files can be that go through the relay of the server of
    /// `phone`, in bytes: 200 MiB at first.
    pub fn set_relay_limit(&mut self, phone: &Phone, limit: u64) {
        self.relay_limit(&phone.user).store(limit, Ordering::SeqCst);
    }

    /// The server takes only files that are not larger.
    pub fn set_file_limit(&mut self, limit: u64) {
        self.modules.set_info(|info| info.limits.file_bytes = Some(limit));
        self.file_limit.store(limit, Ordering::SeqCst);
    }

    fn relay_limit(&mut self, user: &UserId) -> Arc<AtomicU64> {
        let limit = self.relay_limits.entry(user.clone());
        limit.or_insert_with(|| Arc::new(AtomicU64::new(200 << 20))).clone()
    }

    /// Whether the server of `phone` has a relay. It has at first.
    pub fn set_relay(&mut self, phone: &Phone, has: bool) {
        phone.relay.store(has, Ordering::SeqCst);
        self.p2p.set_relay(&phone.target(), has);
    }

    pub fn block(&mut self, phone: &Phone, user: &UserId) -> Result<()> {
        let (engine, user) = (phone.engine(), user.clone());
        self.call(async move { engine.block(user, None, true).await })
    }

    pub fn unblock(&mut self, phone: &Phone, user: &UserId) -> Result<()> {
        let (engine, user) = (phone.engine(), user.clone());
        self.call(async move { engine.unblock(user).await })
    }

    /// The list of chats that the app follows is the one that it would get
    /// now, in order.
    pub fn check_list(&self, phone: &Phone) {
        let (list, clock) = (phone.list(), Arc::new(self.clock.clone()));
        let anew = view::chats(phone.disk.clone(), clock).next().now_or_never();
        assert_eq!(Some(Some(&list)), anew.as_ref().map(Option::as_ref), "{}", phone.user);
        let place = |row: &ChatRow| (Reverse(row.chat.last_activity), row.chat.id.clone());
        assert!(list.is_sorted_by_key(place), "{}", phone.user);
    }

    pub fn blocks(&mut self, phone: &Phone) -> Vec<Block> {
        let disk = phone.disk.clone();
        self.call(async move { view::read_blocks(&*disk).await.unwrap() })
    }

    /// Whom it blocks.
    pub fn blocked(&mut self, phone: &Phone) -> BTreeSet<UserId> {
        self.blocks(phone).into_iter().map(|block| block.user).collect()
    }

    /// Whom the server keeps away from the user of `phone`; `None` when
    /// nobody ever told it.
    pub fn ignore_list(&self, phone: &Phone) -> Option<BTreeSet<UserId>> {
        let content = self.server.account_data(&phone.user, IGNORE_LIST)?;
        let users = content["ignored_users"].as_object().unwrap().keys();
        Some(users.map(|user| UserId::new(user.as_str())).collect())
    }

    /// Another app of the user of `phone` writes that list.
    pub fn write_ignore_list(&self, phone: &Phone, users: &[&UserId]) {
        let users = users.iter().map(|user| (user.to_string(), json!({})));
        let content = json!({ "ignored_users": users.collect::<Map<_, _>>() });
        let written = self.server.set_account_data(&phone.user, IGNORE_LIST, Some(content));
        written.unwrap();
    }

    /// The user confirms the identity that the last check of `user` found.
    pub fn confirm(&mut self, phone: &Phone, user: &UserId) {
        let (identity, user) = (phone.identity.clone(), user.clone());
        self.call(async move {
            let check = identity.last_check(&user).await.unwrap().expect("checked before");
            identity.confirm_contact(&user, &check.shown().unwrap()).await.unwrap();
        });
    }

    /// The user says that `peer` is whom `chat` is with.
    pub fn choose(&mut self, phone: &Phone, chat: &ConversationId, peer: &UserId) -> Result<()> {
        let (engine, chat, peer) = (phone.engine(), chat.clone(), peer.clone());
        self.call(async move { engine.choose_peer(&chat, &peer).await })
    }

    /// Another module of the app checks `user`.
    pub fn check_elsewhere(&mut self, phone: &Phone, user: &UserId) {
        let (identity, user) = (phone.identity.clone(), user.clone());
        self.call(async move { identity.check_contact(&user).await.unwrap() });
    }

    /// The user scans the identity of `other` on that phone.
    pub fn verify(&mut self, phone: &Phone, other: &Phone) {
        let master_key = self.master_key(&other.user);
        let (identity, shown, user) = (phone.identity.clone(), other.identity.clone(), other.user.clone());
        self.call(async move {
            let current_key = shown.own_key_identity().await.unwrap().map(|own| own.current_key);
            let scanned = ScannedIdentity {
                master_key,
                current_key,
            };
            identity.verify_in_person(&user, &scanned).await.unwrap()
        });
    }

    // --- Shortcuts ---------------------------------------------------------

    /// `from` asks `to` for a chat, and the request arrives.
    pub fn request(&mut self, from: &Phone, to: &Phone) -> ConversationId {
        let chat = self.start(from, start(&to.user)).unwrap();
        self.sync_all(&[from, to]);
        assert_eq!(to.state(&chat), Some(ChatState::Incoming));
        chat
    }

    /// A chat of `a` and `b` that both are in.
    pub fn chat(&mut self, a: &Phone, b: &Phone) -> ConversationId {
        let chat = self.request(a, b);
        self.accept(b, &chat).unwrap();
        self.sync_all(&[a, b]);
        assert_eq!(a.state(&chat), Some(ChatState::Active));
        assert_eq!(b.state(&chat), Some(ChatState::Active));
        chat
    }

    /// `from` creates a room as a chat starts with and invites `to`, without
    /// a request.
    pub fn invite(&mut self, from: &Arc<FakeMatrixClient>, to: &UserId) -> RoomId {
        let (from, room) = (from.clone(), events::chat_room(to));
        self.call(async move { from.create_room(room).await.unwrap() })
    }

    /// `from` sends the request for `room` with `note` to every device of
    /// `to` that takes it.
    pub fn send_request(&mut self, from: &Arc<FakeMatrixClient>, to: &UserId, room: &RoomId, note: &str) {
        let request = Request {
            room_id: room.clone(),
            note: Some(note_at(self.clock.now(), note)),
            source: None,
            policy: None,
        };
        self.send_to_devices(from, to, events::REQUEST, request.to_content());
    }

    pub fn send_to_devices(
        &mut self,
        from: &Arc<FakeMatrixClient>,
        to: &UserId,
        event_type: &'static str,
        content: Value,
    ) {
        let signed_by = self.master_key(to);
        let (from, to) = (from.clone(), to.clone());
        self.call(async move {
            let devices = from.devices(&to).await.unwrap();
            let targets: Vec<_> = devices
                .into_iter()
                .map(|device| DeviceTarget {
                    user_id: to.clone(),
                    device_id: device.device_id,
                })
                .collect();
            let sent = from.send_to_device(event_type, &targets, &signed_by, content);
            sent.await.unwrap();
        });
    }

    /// The device of `from` sends a signal about `chat` to that of `to`,
    /// whatever its engine makes of the chat.
    pub fn signal(&mut self, from: &Phone, to: &Phone, chat: &ConversationId, body: SignalBody) {
        let signed_by = self.master_key(&to.user);
        let clock = Arc::new(self.clock.clone());
        let signaling = MatrixSignaling::new(from.client(), clock, SignalingConfig::default());
        let (to, room) = (to.target(), room_of(chat));
        self.call(async move { signaling.send(&[to], &signed_by, &room, body).await.unwrap() });
    }

    /// `from` writes into the room of `chat`, for `to`.
    pub fn write(
        &mut self,
        from: &Arc<FakeMatrixClient>,
        chat: &ConversationId,
        to: &UserId,
        event_type: &'static str,
        content: Value,
    ) {
        let master_key = self.master_key(to);
        let (from, room, peer) = (from.clone(), room_of(chat), to.clone());
        self.call(async move {
            let rule = KeyRule::Direct { peer, master_key };
            from.set_key_rule(&room, rule).await.unwrap();
            from.send_message(&room, event_type, content).await.unwrap()
        });
    }

    /// The master key of `user` as the server shows it.
    pub fn master_key(&mut self, user: &UserId) -> MasterKey {
        let (server, user) = (self.server.clone(), user.clone());
        self.call(async move {
            let anyone = server.logged_in_client("anyone").await;
            anyone.peer_cross_signing(&user).await.unwrap().master_key.unwrap()
        })
    }

    /// The master key that `phone` registered the peer of `chat` with, once
    /// the archive has the chat; `None` also when the registration is lost.
    pub fn registered(&mut self, phone: &Phone, chat: &ConversationId) -> Option<MasterKey> {
        let (disk, chat) = (phone.disk.clone(), chat.clone());
        let record = self.call(async move { disk.conversation(&chat).await.unwrap() })?;
        serde_json::from_value(record.data["registration"]["master_key"].clone()).ok()
    }

    /// What the chats of `phone` go by for `user`.
    pub fn goes_by(&mut self, phone: &Phone, user: &UserId) -> Registered {
        let (engine, user) = (phone.engine(), user.clone());
        self.call(async move { engine.registered(user).await.unwrap() })
    }

    /// The key of the device that `client` is.
    pub fn device_key(&mut self, client: &Arc<FakeMatrixClient>) -> DeviceKey {
        let client = client.clone();
        self.call(async move {
            let session = client.session().unwrap();
            let listed = client.devices(&session.user_id).await.unwrap();
            let own = listed.into_iter().find(|d| d.device_id == session.device_id);
            own.unwrap().key.unwrap()
        })
    }

    /// The peer record of `chat` that the server keeps for `phone`, as it is
    /// there.
    pub fn server_record(&mut self, phone: &Phone, chat: &ConversationId) -> Option<Value> {
        let (client, room) = (phone.client.clone(), room_of(chat));
        self.call(async move { client.room_account_data(&room, events::PEER_RECORD).await.unwrap() })
    }

    /// The same, opened.
    pub fn peer_record(&mut self, phone: &Phone, chat: &ConversationId) -> Option<Value> {
        let sealed = self.server_record(phone, chat)?;
        let (identity, room) = (phone.identity.clone(), room_of(chat));
        self.call(async move {
            match identity.unseal(events::PEER_RECORD_CTX, &room, &sealed).await.unwrap() {
                Unsealed::Record(record) => Some(record),
                other => panic!("the record does not open: {other:?}"),
            }
        })
    }

    // --- The archive -------------------------------------------------------

    /// The messages of `chat` as `phone` keeps them, in order; none when it
    /// keeps no such chat.
    pub fn archived(&mut self, phone: &Phone, chat: &ConversationId) -> Vec<MessageRecord> {
        let timeline = self.timeline(phone, chat).into_iter();
        timeline.filter(|message| !message.is_note()).collect()
    }

    /// The same with the lines between the messages.
    pub fn timeline(&mut self, phone: &Phone, chat: &ConversationId) -> Vec<MessageRecord> {
        let (disk, chat) = (phone.disk.clone(), chat.clone());
        self.call(async move {
            if disk.conversation(&chat).await.unwrap().is_none() {
                return Vec::new();
            }
            let latest = Window::Latest { limit: usize::MAX };
            disk.messages(&chat, latest).await.unwrap()
        })
    }

    /// Who wrote what in `chat`, in order, as `phone` keeps it.
    pub fn messages(&mut self, phone: &Phone, chat: &ConversationId) -> Vec<(String, String)> {
        let messages = self.archived(phone, chat).into_iter();
        messages
            .map(|message| (message.sender.localpart().unwrap().to_owned(), body_of(&message)))
            .collect()
    }

    /// How far a message of `phone` is. The copies on the server that it knows
    /// of are in [`World::copies`].
    pub fn outgoing(&mut self, phone: &Phone, chat: &ConversationId, message: &MessageId) -> OutgoingStatus {
        let status = self.outgoing_record(phone, chat, message);
        status_of(status.state, status.paths)
    }

    /// The copies on the server of a message of `phone` that it knows of.
    pub fn copies(&mut self, phone: &Phone, chat: &ConversationId, message: &MessageId) -> Vec<EventId> {
        self.outgoing_record(phone, chat, message).events
    }

    /// The messages of `phone` of which the server still has a copy that says
    /// something.
    pub fn on_server(&mut self, phone: &Phone, chat: &ConversationId) -> Vec<MessageId> {
        let (client, room) = (phone.client(), room_of(chat));
        let copies = phone.network.copies_in(&room);
        self.call(async move {
            let mut left = Vec::new();
            for (message, event) in copies {
                match client.event(&room, &event).await {
                    Ok(_) => left.push(message),
                    Err(error) => assert_eq!(error.kind, ErrorKind::NotFound),
                }
            }
            left
        })
    }

    /// Whether `text` is anywhere in what the engine and the messages have in
    /// the archive of `phone`.
    pub fn keeps(&mut self, phone: &Phone, text: &str) -> bool {
        self.everything(phone).contains(text)
    }

    /// All of that.
    pub fn everything(&mut self, phone: &Phone) -> String {
        let disk = phone.disk.clone();
        self.call(async move {
            let latest = Window::Latest { limit: usize::MAX };
            let mut everything = Vec::new();
            for chat in disk.conversations().await.unwrap() {
                everything.push(chat.data.to_string());
                let messages = disk.messages(&chat.id, latest.clone()).await.unwrap();
                everything.extend(messages.iter().map(|message| message.content.to_string()));
            }
            let records = disk.records("dm", "").await.unwrap().into_iter();
            everything.extend(records.map(|(_, record)| String::from_utf8(record).unwrap()));
            everything.join("\n")
        })
    }

    fn outgoing_record(&mut self, phone: &Phone, chat: &ConversationId, message: &MessageId) -> OutgoingStatus {
        let (disk, key) = (phone.disk.clone(), Delivery::outgoing_key(chat, message));
        let record = self.call(async move { disk.record("dm", &key).await.unwrap() });
        serde_json::from_slice(&record.expect("the message was sent")).unwrap()
    }

    pub fn unread(&mut self, phone: &Phone, chat: &ConversationId) -> u32 {
        let (disk, chat) = (phone.disk.clone(), chat.clone());
        self.call(async move { disk.unread(&chat).await.unwrap() })
    }

    /// The user turns a default delivery setting on or off.
    pub fn set_default(&mut self, phone: &Phone, key: &str, value: impl Into<Value>) {
        let (disk, key) = (phone.disk.clone(), key.to_owned());
        let value = Some(value.into());
        self.call(async move { disk.commit(vec![Mutation::SetSetting { key, value }]).await.unwrap() });
    }

    /// The chats that `phone` found on the server, and that it has nothing of
    /// from before.
    pub fn found(&mut self, phone: &Phone) -> BTreeSet<ConversationId> {
        let disk = phone.disk.clone();
        let chats = self.call(async move { disk.conversations().await.unwrap() });
        let found = chats.into_iter().filter(|chat| chat.data["is_found"] == true);
        found.map(|chat| chat.id).collect()
    }

    /// The records of the engine in the archive of `phone` under `prefix`,
    /// but for those about the phone itself.
    pub fn kept(&mut self, phone: &Phone, prefix: &str) -> Vec<String> {
        let (disk, prefix) = (phone.disk.clone(), prefix.to_owned());
        let records = self.call(async move { disk.records("dm", &prefix).await.unwrap() });
        let keys = records.into_iter().map(|(key, _)| key);
        let of_phone = ["device", "record_key", "clock_lead"];
        keys.filter(|key| !of_phone.contains(&&**key)).collect()
    }

    /// The one of them under `key`.
    pub fn record(&mut self, phone: &Phone, key: &str) -> Value {
        let (disk, key) = (phone.disk.clone(), key.to_owned());
        let record = self.call(async move { disk.record("dm", &key).await.unwrap() });
        record.map_or(Value::Null, |record| serde_json::from_slice(&record).unwrap())
    }

    /// Whether the phone has had the first sync of its login.
    pub fn has_synced(&mut self, phone: &Phone) -> bool {
        let record = self.record(phone, "device");
        record["device"] == phone.session.device_id.as_str() && record["has_synced"] == true
    }
}

impl Phone {
    pub fn engine(&self) -> Engine {
        self.app.as_ref().expect("the app is open").engine.clone()
    }

    /// What takes its files to the server, and brings others from there.
    pub fn media(&self) -> Media {
        self.app.as_ref().expect("the app is open").media.clone()
    }

    pub fn client(&self) -> Arc<FakeMatrixClient> {
        self.client.clone()
    }

    /// The device that it is.
    pub fn target(&self) -> DeviceTarget {
        DeviceTarget {
            user_id: self.user.clone(),
            device_id: self.session.device_id.clone(),
        }
    }

    pub fn starting(&self, start: StartChat) -> impl Future<Output = Result<ConversationId>> + 'static {
        let engine = self.engine();
        async move { engine.start_chat(start).await }
    }

    pub fn accepting(&self, chat: &ConversationId) -> impl Future<Output = Result<()>> + 'static {
        let (engine, chat) = (self.engine(), chat.clone());
        async move { engine.accept(&chat, false).await }
    }

    pub fn sending(&self, chat: &ConversationId, body: &str) -> impl Future<Output = Result<MessageId>> + 'static {
        let (engine, chat, content) = (self.engine(), chat.clone(), text(body));
        async move { engine.send(&chat, content, None).await }
    }

    /// The list of chats as the app shows it.
    pub fn list(&self) -> Vec<ChatRow> {
        let mut list = self.app.as_ref().expect("the app is open").list.borrow_mut();
        while let Some(Some(now)) = list.lists.next().now_or_never() {
            assert_ne!(list.now.as_ref(), Some(&now), "a change that changes nothing");
            list.now = Some(now);
        }
        list.now.clone().expect("the archive can be read")
    }

    /// The chats in it, by ID.
    pub fn chats(&self) -> Vec<ChatView> {
        let mut chats: Vec<_> = self.list().into_iter().map(|row| row.chat).collect();
        for chat in &chats {
            let is_changed = chat.alerts.contains(&ChatAlert::IdentityChanged);
            assert_eq!(chat.identity_changed.is_some(), is_changed, "{chat:?}");
        }
        chats.sort_by(|one, other| one.id.cmp(&other.id));
        chats
    }

    /// How often the engine has said that the server refuses something
    /// because the account is suspended.
    pub fn refusals(&self) -> usize {
        self.refusals.load(Ordering::SeqCst)
    }

    /// Whether the account's server has a relay.
    pub fn has_relay(&self) -> bool {
        self.relay.load(Ordering::SeqCst)
    }

    pub fn view(&self, chat: &ConversationId) -> Option<ChatView> {
        self.chats().into_iter().find(|view| view.id == *chat)
    }

    pub fn state(&self, chat: &ConversationId) -> Option<ChatState> {
        self.view(chat).map(|view| view.state)
    }
}

/// Whether the engine takes this row of a backup in, and not the archive.
fn is_of_direct_chats(row: &ArchiveRow) -> bool {
    match row {
        ArchiveRow::Record { module, .. } => module == "dm",
        ArchiveRow::Conversation(chat) => chat.kind == ConversationKind::Direct,
        _ => false,
    }
}

/// Whether a channel gets something through both ways.
fn works(link: &LoopbackLink) -> bool {
    link.is_open() && link.conditions().loss < 1.0 && !link.is_stalled()
}

/// An offer as any client can send it. Those with other numbers are for other
/// sessions.
pub fn raw_offer(world: &World, number: u64) -> SignalBody {
    let (now, rng) = (world.clock.now(), SeededRng::new(number));
    SignalBody::Offer(SessionDescription {
        session_id: SessionId::generate(now, &rng),
        sdp: FAKE_SDP.to_owned(),
        nonce: HandshakeNonce::generate(&rng),
        relay_only: false,
    })
}

/// The answer of any client to an offer with this content.
pub fn raw_answer(offer: &Value) -> SignalBody {
    SignalBody::Answer(SessionDescription {
        session_id: SessionId::new(offer["session_id"].as_str().unwrap()),
        sdp: FAKE_SDP.to_owned(),
        nonce: HandshakeNonce::generate(&SeededRng::new(1)),
        relay_only: false,
    })
}

/// A request to `peer` with nothing more in it.
pub fn start(peer: &UserId) -> StartChat {
    StartChat {
        peer: peer.clone(),
        name: None,
        source: None,
        note: None,
        note_via_server_confirmed: false,
    }
}

/// The same with a note.
pub fn start_with(peer: &UserId, note: &str) -> StartChat {
    StartChat {
        note: Some(note.to_owned()),
        ..start(peer)
    }
}

/// A note as a phone writes it whose clock says `now`.
pub fn note_at(now: Timestamp, text: &str) -> Note {
    Note {
        id: MessageId::generate(now, &SeededRng::new(1)),
        clock: now,
        text: text.to_owned(),
    }
}

/// The text of the note that a request came with.
pub fn note_of(chat: &ChatView) -> Option<&str> {
    let note = chat.request.as_ref()?.note.as_ref()?;
    Some(&note.text)
}

/// The content of a text message.
pub fn text(body: &str) -> Map<String, Value> {
    let Value::Object(content) = json!({ "msgtype": "m.text", "body": body }) else {
        unreachable!("an object");
    };
    content
}

/// The text of a message, or [`RECALLED`].
pub fn body_of(message: &MessageRecord) -> String {
    if message.recalled_by() == Some(RecalledBy::Sender) {
        let mut left = message.clone();
        left.content = json!({ "org.usir.recalled": "sender" });
        assert!(left.set_marks(&message.marks()));
        assert_eq!(message, &left, "nothing else is left");
        return RECALLED.to_owned();
    }
    message.content["body"].as_str().expect("a text message").to_owned()
}

/// What shows in place of a message that was taken back.
pub const RECALLED: &str = "(taken back)";

/// A master key the way the records of the chats have it.
pub fn written(master_key: &MasterKey) -> String {
    master_key.as_str().replace('+', "-").replace('/', "_")
}

/// The room of a direct chat.
pub fn room_of(chat: &ConversationId) -> RoomId {
    RoomId::new(chat.as_str().strip_prefix("dm/").expect("a direct chat"))
}

/// The peer of a chat in which the user has none to choose.
pub fn peer_of(chat: &ChatView) -> &UserId {
    chat.peer.as_ref().expect("a chat with a peer")
}

// --- Messages ---------------------------------------------------------------

/// Alice and Bob in a chat.
pub fn talking() -> (World, Phone, Phone, ConversationId) {
    let mut world = World::new();
    let (alice, bob) = (world.phone("alice"), world.phone("bob"));
    let chat = world.chat(&alice, &bob);
    (world, alice, bob, chat)
}

/// Who wrote what, as [`World::messages`] gives it.
pub fn said(messages: &[(&str, &str)]) -> Vec<(String, String)> {
    let owned = |(who, what): &(&str, &str)| ((*who).to_owned(), (*what).to_owned());
    messages.iter().map(owned).collect()
}

/// How far a message is, without the copies on the server.
pub fn status_of(state: OutgoingState, paths: BTreeSet<Path>) -> OutgoingStatus {
    let events = Vec::new();
    OutgoingStatus { state, paths, events }
}

/// How far a message is that went through the server.
pub fn through_server(state: OutgoingState) -> OutgoingStatus {
    status_of(state, [Path::Server].into())
}

/// How far a message is that went nowhere yet.
pub fn waiting() -> OutgoingStatus {
    status_of(OutgoingState::Pending, [].into())
}
