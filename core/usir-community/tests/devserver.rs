// SPDX-License-Identifier: AGPL-3.0-only

//! The community engine on the real client (`usir-matrix`) against the
//! local development environment: two Synapse servers with the U社 modules,
//! `hs1.usir.test` and `hs2.usir.test`, which federate. What only real
//! servers show: WP2's reconciler creating the channels and joining or
//! listing the members, federation between the community's server and a
//! member's, knocking across servers and turning a knock down, the
//! restricted joins of a member on another server, and the earlier
//! messages of each channel handed over with the invitations (WP3's key
//! bundles, MSC4268), also by an admin who joined later and by an approver
//! whose phone lost the network halfway and went on after a restart; the
//! check of who an applicant is with a key identity on the other server
//! (WP4's provider); the names that the servers write into the rooms, on
//! joining and when the global one changes, and the nickname over them; the
//! reports from device to device across the servers, also to a phone that an
//! admin only got since; that nobody gets a message sent after they were out;
//! and the sync of a member who was away while much happened.
//!
//! Needs the development environment: `tools/dev/env.sh up`, then in
//! `core/` `cargo test --workspace --features usir-matrix/devserver --test devserver`.
//! `USIR_DEV_HOMESERVER`, `USIR_DEV_SECOND_HOMESERVER` and `USIR_DEV_FAKES`
//! point the tests at other servers. Every test uses new accounts with random
//! names or keys, because the servers keep their data. What the engine asks
//! the modules for goes over WP3's client; key identities are registered over
//! C3 directly.
//!
//! `random` does all this in any order. It takes minutes, so it only runs when
//! asked for: `cargo test -p usir-community --features usir-matrix/devserver
//! --test devserver -- --ignored --nocapture random::`.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::pin::pin;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures::future::{Either, join_all, select};
use futures::stream::{self, BoxStream, StreamExt, TryStreamExt};
use serde_json::{Value, json};
use usir_community::codes::{IDENTITY_UNPROVEN, IDENTITY_WARNING};
use usir_community::events::{CHANNELS, Picture, ROLES, SETTINGS};
use usir_community::view::Hint;
use usir_community::{
    Action, AnnouncementState, Change, ChannelAccess, ChannelKind, CommunityState, CommunityView, DirectContacts,
    Effect, Engine, FileUploaders, HistoryAccess, Parts, ReceivedReport, Registered, ReportDelivery, ReportTarget,
    ReportedMessage, Role, SentReport, SentReportState, Waiting,
};
use usir_core::HttpServers;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_security::provider::DeviceIdentity;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::devlogin::{DEFAULT_FAKES, DevClock, DevLogin, DevServer, FAKES_ENV};
use usir_testkit::platform::{MemorySecretStore, SeededRng};
use usir_types::archive::{Archive, Mutation};
use usir_types::crypto::RecoverySecret;
use usir_types::error::codes;
use usir_types::error_codes::USIR_COMMUNITY_LIMIT_EXCEEDED;
use usir_types::identity::{IdentityProvider, MnemonicLanguage};
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceTarget, EventEncryption, KeyRule, Member, Membership, RoomEvent, RoomProfile,
    Session, StateEvent, SyncItem, SyncPosition, TimelineGap, ToDeviceReport,
};
use usir_types::media::{InCommunity, MediaDeclaration, MediaUse};
use usir_types::server_api::{NewCommunity, ServerAddress};
use usir_types::{
    Clock, CommunityRef, CryptoGateway, DeviceId, ErrorKind, EventId, JoinMode, MasterKey, MatrixGateway, ReportReason,
    Rng, RoomCreation, RoomId, ServerApi, Servers, Timestamp, UserId, UsirError,
};

#[path = "devserver/random.rs"]
mod random;

/// How long one step may take: federation, the reconciler and the
/// restricted joins of #76 all take a few seconds.
const STEP: Duration = Duration::from_secs(90);

/// How long one sync waits for news.
const SYNC_TIMEOUT: Duration = Duration::from_millis(500);

/// The profile field of a key identity's declaration.
const DECLARATION: &str = "org.usir.identity";

/// The two servers, the stores of the devices and an HTTP client for C3.
struct World {
    first: DevServer,
    second: DevServer,
    /// The stand-ins, whose helper solves the proof of work that registering
    /// a key identity needs.
    fakes: DevServer,
    dir: tempfile::TempDir,
    next: AtomicU64,
    clock: Arc<DevClock>,
    servers: HttpServers,
    http: reqwest::Client,
}

impl World {
    fn new() -> Self {
        // DevServer installs the process-wide TLS provider reqwest needs.
        let first = DevServer::from_env();
        let second = DevServer::second_from_env();
        let clock = Arc::new(DevClock);
        Self {
            first,
            second,
            fakes: DevServer::new(std::env::var(FAKES_ENV).unwrap_or_else(|_| DEFAULT_FAKES.to_owned())),
            dir: tempfile::tempdir().expect("temporary directory"),
            next: AtomicU64::new(1),
            servers: HttpServers::new(clock.clone()).expect("a client for the modules"),
            clock,
            http: reqwest::Client::new(),
        }
    }

    /// The stores of a new device.
    fn stores(&self) -> Stores {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        // From the system: the servers keep every key identity registered.
        let mut seed = [0u8; 8];
        getrandom::fill(&mut seed).expect("random bytes");
        let seed = u64::from_le_bytes(seed);
        let mut key = [0u8; 32];
        SeededRng::new(seed).fill_bytes(&mut key);
        Stores {
            dir: self.dir.path().join(format!("device{n}")),
            key,
            archive: Arc::new(MemoryArchive::new()),
            secrets: Arc::new(MemorySecretStore::new()),
            seed,
        }
    }

    /// A new account on `server`, logged in on a new device with its engine.
    async fn device(&self, server: &DevServer) -> Device {
        let login = server
            .login()
            .await
            .expect("development login; is the development environment up (tools/dev/env.sh up)?");
        self.new_device(server, login).await
    }

    /// Another device of the account of `device`, which starts with nothing.
    async fn another_device(&self, device: &Device) -> Device {
        let localpart = device.id.localpart().expect("an account");
        let login = device.server.login_as(localpart).await;
        self.new_device(&device.server, login.expect("log in on another device"))
            .await
    }

    /// Another device of the account of `device` that starts with what a
    /// backup had of its communities ([`Device::backup`]).
    async fn new_phone(&self, device: &Device, backup: Vec<(String, Vec<u8>)>) -> Device {
        let phone = self.another_device(device).await;
        let records = backup.into_iter().map(|(key, value)| Mutation::SetRecord {
            module: "community".to_owned(),
            key,
            value: Some(value),
        });
        let import = phone.stores.archive.commit(records.collect()).await;
        import.expect("import the backup");
        phone.begins().await;
        phone
    }

    async fn new_device(&self, server: &DevServer, login: DevLogin) -> Device {
        let stores = self.stores();
        let matrix = open(server, &stores).await;
        self.log_in(
            server,
            matrix,
            stores,
            &login.login_token,
            &login.device_id,
            &login.user_id,
        )
        .await
    }

    /// A new key identity on `server`, registered and logged in on a new
    /// device with its engine. It has not declared its encryption identity
    /// yet.
    async fn key_identity(&self, server: &DevServer) -> Device {
        let stores = self.stores();
        let matrix = open(server, &stores).await;
        let identity = provider(&matrix, &stores, &self.clock);
        let info = server.get_json("/_usir/client/v1/server_info", "").await;
        let info = info.expect("server_info");
        let name = info["server_name"].as_str().expect("server_name");
        let made = identity.create_key_identity(name, MnemonicLanguage::English).await;
        let made = made.expect("create a key identity").identity;

        // C3 `key/challenge` and `key/verify`, with the proof of work that a
        // registration needs.
        let asked = self.auth(server, "/key/challenge", &json!({ "v": 1 })).await;
        let challenge = URL_SAFE_NO_PAD.decode(asked["challenge"].as_str().expect("challenge"));
        let challenge = challenge.expect("base64url").try_into().expect("32 bytes");
        let signature = identity.sign_key_login(&challenge).await.expect("sign");
        let puzzle = self
            .auth(server, "/challenge", &json!({ "v": 1, "method": "key" }))
            .await;
        let solved = self.fakes.post_json("/_fake/pow", "", &puzzle["params"]).await;
        let registration = json!({
            "v": 1,
            "public_key": made.current_key.as_str(),
            "signature": signature,
            "challenge": {
                "challenge_id": puzzle["challenge_id"],
                "solution": solved.expect("solve the proof of work")["solution"],
            },
        });
        let login = self.auth(server, "/key/verify", &registration).await;
        let field = |name: &str| login[name].as_str().expect("a login result").to_owned();
        let device_id = DeviceId::new(field("device_id"));
        drop(identity);
        self.log_in(server, matrix, stores, &field("login_token"), &device_id, &made.user_id)
            .await
    }

    async fn log_in(
        &self,
        server: &DevServer,
        matrix: Arc<MatrixClient>,
        stores: Stores,
        token: &str,
        device_id: &DeviceId,
        id: &UserId,
    ) -> Device {
        let session = matrix.login_with_token(token, device_id).await.expect("log in");
        assert_eq!(session.user_id, *id);
        let address = ServerAddress {
            name: id.server_name().expect("an account").to_owned(),
            url: server.homeserver_url().to_owned(),
        };
        let modules = self.servers.open(&address, Some(&session.access_token));
        let (clock, http) = (self.clock.clone(), self.http.clone());
        Device::new(server.clone(), modules, matrix, stores, clock, http, id.clone())
    }

    /// Posts to a C3 login endpoint, which takes no access token, and again
    /// after the wait that a refusal names: every test asks from one address,
    /// which the server gives a budget.
    async fn auth(&self, server: &DevServer, path: &str, body: &Value) -> Value {
        let path = format!("/_usir/client/v1/auth{path}");
        let deadline = self.clock.now().saturating_add(STEP);
        loop {
            match server.post_json(&path, "", body).await {
                Err(error) if error.is_retryable() && self.clock.now() < deadline => {
                    let wait = error.retry_after_ms.map_or(SYNC_TIMEOUT, Duration::from_millis);
                    self.clock.sleep(wait).await;
                }
                answer => return answer.unwrap_or_else(|error| panic!("{path}: {error}")),
            }
        }
    }
}

/// What a device keeps: the client's stores, the archive and the platform's
/// secure storage.
struct Stores {
    dir: PathBuf,
    key: [u8; 32],
    archive: Arc<MemoryArchive>,
    secrets: Arc<MemorySecretStore>,
    seed: u64,
}

/// The client on the real clock, like the servers: it notes when it took
/// the sessions of a key bundle, so that its own history invites hand them
/// on.
async fn open(server: &DevServer, stores: &Stores) -> Arc<MatrixClient> {
    let config = MatrixConfig::new(server.homeserver_url(), &stores.dir).with_clock(Arc::new(DevClock));
    Arc::new(MatrixClient::new(config, &stores.key).await.expect("open the client"))
}

/// WP4's provider on `matrix`, which tells the engine who somebody is.
fn provider(matrix: &Arc<MatrixClient>, stores: &Stores, clock: &Arc<DevClock>) -> Arc<DeviceIdentity> {
    Arc::new(DeviceIdentity::new(
        matrix.clone(),
        matrix.clone(),
        stores.secrets.clone(),
        stores.archive.clone(),
        clock.clone(),
        Arc::new(SeededRng::new(stores.seed)),
    ))
}

/// A phone that loses the network halfway through an approval: the real
/// client, whose history invites fail as without a network once
/// `history_invites` more have gone out.
struct CutOff {
    inner: Arc<MatrixClient>,
    history_invites: AtomicU32,
}

#[async_trait]
impl MatrixGateway for CutOff {
    async fn invite_with_history(
        &self,
        room: &RoomId,
        user: &UserId,
        since: Timestamp,
        signed_by: Option<&MasterKey>,
    ) -> usir_types::Result<()> {
        let left = self
            .history_invites
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
        if left.is_err() {
            return Err(UsirError::network("upload: the network is gone"));
        }
        self.inner.invite_with_history(room, user, since, signed_by).await
    }
    async fn login_with_token(&self, token: &str, device_id: &DeviceId) -> usir_types::Result<Session> {
        self.inner.login_with_token(token, device_id).await
    }
    async fn restore_session(&self, session: Session) -> usir_types::Result<()> {
        self.inner.restore_session(session).await
    }
    fn session(&self) -> Option<Session> {
        self.inner.session()
    }
    async fn sync_once(&self, timeout: Duration) -> usir_types::Result<Vec<SyncItem>> {
        self.inner.sync_once(timeout).await
    }
    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        self.inner.subscribe()
    }
    fn position(&self) -> SyncPosition {
        self.inner.position()
    }
    async fn taken(&self, position: SyncPosition) -> usir_types::Result<()> {
        self.inner.taken(position).await
    }
    async fn create_room(&self, request: CreateRoom) -> usir_types::Result<RoomId> {
        self.inner.create_room(request).await
    }
    async fn invite(&self, room: &RoomId, user: &UserId) -> usir_types::Result<()> {
        self.inner.invite(room, user).await
    }
    async fn event(&self, room: &RoomId, event: &EventId) -> usir_types::Result<RoomEvent> {
        self.inner.event(room, event).await
    }
    async fn join(&self, room: &RoomId) -> usir_types::Result<()> {
        self.inner.join(room).await
    }
    async fn leave(&self, room: &RoomId) -> usir_types::Result<()> {
        self.inner.leave(room).await
    }
    async fn join_via(&self, room: &RoomId, via: &[String]) -> usir_types::Result<()> {
        self.inner.join_via(room, via).await
    }
    async fn knock(&self, room: &RoomId, via: &[String], reason: Option<&str>) -> usir_types::Result<()> {
        self.inner.knock(room, via, reason).await
    }
    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> usir_types::Result<()> {
        self.inner.kick(room, user, reason).await
    }
    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> usir_types::Result<()> {
        self.inner.ban(room, user, reason).await
    }
    async fn unban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> usir_types::Result<()> {
        self.inner.unban(room, user, reason).await
    }
    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> usir_types::Result<Option<Value>> {
        self.inner.state(room, event_type, state_key).await
    }
    async fn room_state(&self, room: &RoomId) -> usir_types::Result<Vec<RoomEvent>> {
        self.inner.room_state(room).await
    }
    async fn room_creator(&self, room: &RoomId) -> usir_types::Result<Option<UserId>> {
        self.inner.room_creator(room).await
    }
    async fn room_creation(&self, room: &RoomId) -> usir_types::Result<Option<RoomCreation>> {
        self.inner.room_creation(room).await
    }
    async fn members(&self, room: &RoomId) -> usir_types::Result<Vec<Member>> {
        self.inner.members(room).await
    }
    async fn complete_members(&self, room: &RoomId) -> usir_types::Result<Vec<Member>> {
        self.inner.complete_members(room).await
    }
    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> usir_types::Result<()> {
        self.inner.set_key_rule(room, rule).await
    }
    fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        self.inner.key_rule(room)
    }
    async fn send_state(&self, room: &RoomId, event: StateEvent) -> usir_types::Result<EventId> {
        self.inner.send_state(room, event).await
    }
    async fn send_message(&self, room: &RoomId, event_type: &str, content: Value) -> usir_types::Result<EventId> {
        self.inner.send_message(room, event_type, content).await
    }
    async fn devices(&self, user: &UserId) -> usir_types::Result<Vec<DeviceInfo>> {
        self.inner.devices(user).await
    }
    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Value,
    ) -> usir_types::Result<ToDeviceReport> {
        self.inner.send_to_device(event_type, targets, signed_by, content).await
    }
    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> usir_types::Result<Option<Value>> {
        self.inner.room_account_data(room, event_type).await
    }
    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> usir_types::Result<()> {
        self.inner.set_room_account_data(room, event_type, content).await
    }
    async fn set_own_room_profile(&self, room: &RoomId, profile: &RoomProfile) -> usir_types::Result<()> {
        self.inner.set_own_room_profile(room, profile).await
    }
    async fn profile_field(&self, user: &UserId, field: &str) -> usir_types::Result<Option<Value>> {
        self.inner.profile_field(user, field).await
    }
    async fn set_profile_field(&self, field: &str, value: Option<Value>) -> usir_types::Result<()> {
        self.inner.set_profile_field(field, value).await
    }
}

/// The accounts of these tests have no direct chats.
struct NoChats;

#[async_trait]
impl DirectContacts for NoChats {
    async fn registered(&self, _user: &UserId) -> usir_types::Result<Registered> {
        Ok(Registered::Nothing)
    }

    async fn blocked(&self, _user: &UserId) -> usir_types::Result<bool> {
        Ok(false)
    }
}

/// The clock of a phone some time from now.
struct Ahead(Duration);

#[async_trait]
impl Clock for Ahead {
    fn now(&self) -> Timestamp {
        DevClock.now().saturating_add(self.0)
    }

    async fn sleep(&self, duration: Duration) {
        DevClock.sleep(duration).await;
    }
}

/// One account's device: the real client, WP4's provider and the engine on
/// it.
struct Device {
    server: DevServer,
    /// What the server's modules do for the account.
    modules: Arc<dyn ServerApi>,
    matrix: Arc<MatrixClient>,
    identity: Arc<DeviceIdentity>,
    engine: Engine,
    stores: Stores,
    clock: Arc<DevClock>,
    /// How much later it is for the engine ([`Self::later`]).
    ahead: Duration,
    /// The events that the syncs brought in the timelines of the rooms.
    brought: Mutex<BTreeSet<EventId>>,
    http: reqwest::Client,
    id: UserId,
}

impl Device {
    fn new(
        server: DevServer,
        modules: Arc<dyn ServerApi>,
        matrix: Arc<MatrixClient>,
        stores: Stores,
        clock: Arc<DevClock>,
        http: reqwest::Client,
        id: UserId,
    ) -> Self {
        let identity = provider(&matrix, &stores, &clock);
        Self {
            engine: Self::engine_on(matrix.clone(), &modules, &identity, &stores, &id, Duration::ZERO),
            server,
            modules,
            matrix,
            identity,
            stores,
            clock,
            ahead: Duration::ZERO,
            brought: Mutex::default(),
            http,
            id,
        }
    }

    /// An engine for `me` on `matrix`, which is the device's client or stands
    /// in front of it, for which it is later by `ahead`.
    fn engine_on(
        matrix: Arc<dyn MatrixGateway>,
        modules: &Arc<dyn ServerApi>,
        identity: &Arc<DeviceIdentity>,
        stores: &Stores,
        me: &UserId,
        ahead: Duration,
    ) -> Engine {
        let parts = Parts {
            matrix,
            server: modules.clone(),
            identity: identity.clone(),
            contacts: Arc::new(NoChats),
            archive: stores.archive.clone(),
            clock: Arc::new(Ahead(ahead)),
            rng: Arc::new(SeededRng::new(stores.seed)),
        };
        Engine::new(parts, me.clone())
    }

    /// The same device after `wait`, which the test does not wait: a new
    /// engine on the archive, for which it is later.
    async fn later(&mut self, wait: Duration) {
        self.ahead += wait;
        let (modules, stores) = (&self.modules, &self.stores);
        self.engine = Self::engine_on(
            self.matrix.clone(),
            modules,
            &self.identity,
            stores,
            &self.id,
            self.ahead,
        );
        self.engine.start().await.expect("start from the archive");
    }

    /// The engine reads the archive and then asks the servers, as it does
    /// whenever the app starts.
    async fn begins(&self) {
        self.engine.start().await.expect("start from the archive");
        self.engine.tick().await.expect("ask the servers");
    }

    /// Creates a community, which the engine follows from then on.
    async fn creates(&self, name: &str, join_mode: JoinMode) -> CommunityRef {
        let new = NewCommunity {
            name: name.to_owned(),
            description: None,
            avatar: None,
            join_mode,
            retention_days: None,
        };
        let (community, _) = self.engine.create(new).await.expect("create a community");
        community
    }

    /// Syncs and hands every item to the engine, running its timer when due,
    /// until the view of `space` satisfies `done`.
    async fn until(&self, space: &RoomId, what: &str, done: impl Fn(&CommunityView) -> bool) -> CommunityView {
        let deadline = self.clock.now().saturating_add(STEP);
        loop {
            if let Some(view) = self.engine.view(space).filter(|v| done(v)) {
                return view;
            }
            assert!(
                self.clock.now() < deadline,
                "{} waited {STEP:?} for {what}; the view: {:#?}",
                self.id,
                self.engine.view(space)
            );
            self.step().await;
        }
    }

    /// Syncs as [`Self::until`] does until `check` passes.
    async fn until_true(&self, what: &str, check: impl AsyncFn() -> bool) {
        let deadline = self.clock.now().saturating_add(STEP);
        while !check().await {
            assert!(self.clock.now() < deadline, "{} waited {STEP:?} for {what}", self.id);
            self.step().await;
        }
    }

    /// Syncs until the client knows every one of `rooms`: they come with a
    /// sync after the join.
    async fn until_known(&self, rooms: &[RoomId]) {
        for room in rooms {
            self.until_true("the rooms it joined", async || {
                self.matrix.room_creator(room).await.is_ok_and(|c| c.is_some())
            })
            .await;
        }
    }

    /// One sync, every item to the provider and the engine, and the engine's
    /// timer when due.
    async fn step(&self) {
        let items = self.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
        self.takes(&items).await;
    }

    /// What one sync brought, and the engine's timer when due.
    async fn takes(&self, items: &[SyncItem]) {
        for item in items {
            if let SyncItem::Timeline(event) = item {
                self.brought.lock().unwrap().insert(event.event_id.clone());
            }
            self.identity
                .handle(item)
                .await
                .expect("the provider takes the sync item");
            self.engine.handle(item).await.expect("the engine takes the sync item");
        }
        let taken = self.matrix.taken(self.matrix.position()).await;
        taken.expect("the device notes that it is stored");
        let now = self.clock.now().saturating_add(self.ahead);
        if self.engine.next_deadline().is_some_and(|at| at <= now) {
            self.engine.tick().await.expect("the engine's timer");
        }
    }

    /// Makes a change while the syncs go on, which bring the answer of the
    /// community's server.
    async fn change(&self, space: &RoomId, change: Change) -> usir_types::Result<Effect> {
        let mut asked = pin!(self.engine.change(space, change));
        loop {
            match select(asked.as_mut(), pin!(self.step())).await {
                Either::Left((outcome, step)) => {
                    // Cut short, it could lose what the sync brought.
                    step.await;
                    return outcome;
                }
                Either::Right(((), _)) => {}
            }
        }
    }

    /// A change that the community's server confirms.
    async fn changes(&self, space: &RoomId, change: Change) {
        let named = format!("{change:?}");
        let effect = self.change(space, change).await;
        assert_eq!(effect.expect(&named), Effect::Applied, "{named}");
    }

    /// Sets up cross-signing: key bundles go only to cross-signed devices,
    /// and only cross-signed inviters build them.
    async fn cross_sign(&self) {
        self.matrix
            .bootstrap_cross_signing()
            .await
            .expect("set up cross-signing");
    }

    /// One message in `room`.
    async fn say(&self, room: &RoomId, body: &str) -> EventId {
        self.matrix
            .send_message(room, "m.room.message", json!({ "msgtype": "m.text", "body": body }))
            .await
            .expect("send a message")
    }

    /// One message in every channel of `view`.
    async fn say_in_each(&self, view: &CommunityView, body: &str) -> Vec<(RoomId, EventId)> {
        let mut sent = Vec::new();
        for room in rooms(view) {
            let event = self.say(&room, body).await;
            sent.push((room, event));
        }
        sent
    }

    /// Waits until this device reads every message of `messages`, which
    /// were sent before it joined.
    async fn reads(&self, messages: &[(RoomId, EventId)]) {
        self.until_true("the keys of the earlier messages", async || {
            let read = messages.iter().map(async |(room, event)| {
                self.page_back(room).await;
                let event = self.matrix.event(room, event).await;
                event.is_ok_and(|e| matches!(e.encryption, EventEncryption::Decrypted { .. }))
            });
            join_all(read).await.into_iter().all(|read| read)
        })
        .await;
    }

    /// Says something in the channel of each of `communities`, which `others`
    /// read.
    async fn tells(&self, others: &[&Device], communities: &[(RoomId, RoomId)]) -> Vec<(RoomId, EventId)> {
        let mut said = Vec::new();
        for (_, channel) in communities {
            said.push((channel.clone(), self.say(channel, "有人在吗").await));
        }
        join_all(others.iter().map(|other| other.reads_on(&said))).await;
        said
    }

    /// Waits until the syncs have brought `messages`, and this device can read
    /// them.
    async fn reads_on(&self, messages: &[(RoomId, EventId)]) {
        self.until_true("the messages", async || self.got(messages) == messages.len())
            .await;
        for (room, event) in messages {
            self.until_true("the key of a message", async || {
                let event = self.matrix.event(room, event).await.expect("the message");
                matches!(
                    event.encryption,
                    EventEncryption::Plain | EventEncryption::Decrypted { .. }
                )
            })
            .await;
        }
    }

    /// How many of `messages` the syncs brought.
    fn got(&self, messages: &[(RoomId, EventId)]) -> usize {
        let brought = self.brought.lock().unwrap();
        messages.iter().filter(|(_, event)| brought.contains(event)).count()
    }

    /// Pages back through `room` as a timeline does. A server that joined
    /// the room later fetches what came before over federation only then
    /// (backfill); `MatrixGateway::event` asks the member's own server,
    /// which does not. The gateway has no pages yet (WP3's channel
    /// conversations), so this is the plain client API.
    async fn page_back(&self, room: &RoomId) {
        let token = self.matrix.session().expect("logged in").access_token;
        let url = format!(
            "{}/_matrix/client/v3/rooms/{}/messages?dir=b&limit=50",
            self.server.homeserver_url(),
            encode(room.as_str())
        );
        let response = self.http.get(url).bearer_auth(token).send().await.expect("page back");
        assert!(
            response.status().is_success(),
            "paging back: HTTP {}",
            response.status()
        );
    }

    /// Waits until these announcements are pinned, the first one last.
    async fn until_pinned(&self, space: &RoomId, announcements: &[&EventId]) {
        self.until_true("the pinned announcements", async || {
            let pinned = self.engine.pinned(space).await.expect("read what is pinned");
            pinned.iter().eq(announcements.iter().copied())
        })
        .await;
    }

    fn view(&self, space: &RoomId) -> CommunityView {
        self.engine.view(space).expect("the engine follows the community")
    }

    /// A new engine on the archive, over a client that loses the network
    /// after `history_invites` more history invites ([`CutOff`]), until
    /// [`Self::restart`].
    async fn cut_off_after(&mut self, history_invites: u32) {
        let matrix = Arc::new(CutOff {
            inner: self.matrix.clone(),
            history_invites: AtomicU32::new(history_invites),
        });
        self.engine = Self::engine_on(
            matrix,
            &self.modules,
            &self.identity,
            &self.stores,
            &self.id,
            self.ahead,
        );
        self.begins().await;
    }

    /// The same device after a restart: the client on the same stores with
    /// the saved session (no key rules yet), and a new engine on the same
    /// archive.
    async fn restart(self) -> Device {
        let session = self.matrix.session().expect("logged in");
        let Device {
            server,
            modules,
            matrix,
            identity,
            engine,
            stores,
            clock,
            ahead: _,
            brought: _,
            http,
            id,
        } = self;
        // Close the stores before they are opened again.
        drop((engine, identity, matrix));
        let matrix = open(&server, &stores).await;
        matrix.restore_session(session).await.expect("restore the session");
        Device::new(server, modules, matrix, stores, clock, http, id)
    }
}

/// Percent-encodes everything but the unreserved characters.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// The default channels of a new community: general, announcements and
/// group files.
fn default_channels(view: &CommunityView) -> bool {
    let kinds: Vec<ChannelKind> = view.channels.iter().map(|c| c.kind).collect();
    kinds.contains(&ChannelKind::Chat)
        && kinds.contains(&ChannelKind::Announcement)
        && kinds.contains(&ChannelKind::Files)
        && view.channels.iter().all(|c| c.room.is_some())
}

/// A member in every listed channel.
fn in_every_channel(view: &CommunityView) -> bool {
    view.state == CommunityState::Member
        && default_channels(view)
        && view
            .channels
            .iter()
            .all(|c| matches!(c.access, ChannelAccess::Joined { .. }))
}

fn rooms(view: &CommunityView) -> Vec<RoomId> {
    view.channels.iter().filter_map(|c| c.room.clone()).collect()
}

/// Every channel of the view has its key rule on the device: that of an
/// encrypted community, or of an open one. Right after a join the client may
/// not know the room's creation yet; the engine sets the rule with the room's
/// next event.
fn key_rules_set(device: &Device, view: &CommunityView) -> bool {
    let space = view.community.space_id.clone();
    let rule = match view.join_mode {
        Some(JoinMode::Open) => KeyRule::Unencrypted,
        _ => KeyRule::Community { space },
    };
    rooms(view)
        .iter()
        .all(|room| device.matrix.key_rule(room).as_ref() == Some(&rule))
}

/// In every channel, each with its key rule.
fn settled(device: &Device) -> impl Fn(&CommunityView) -> bool + '_ {
    move |view| in_every_channel(view) && key_rules_set(device, view)
}

#[test]
fn members_on_both_servers_join_an_open_community() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let community = owner.creates("两台服务器的社群", JoinMode::Open).await;
        let space = community.space_id.clone();
        assert_eq!(Some(community.server_name.as_str()), owner.id.server_name());

        let view = owner.until(&space, "the default channels", settled(&owner)).await;
        assert_eq!(view.role, Role::Owner);
        assert_eq!(view.join_mode, Some(JoinMode::Open));

        // A member of the community's server: the reconciler joins them to
        // every channel.
        let local = world.device(&world.first).await;
        local.engine.join(community.clone()).await.expect("join the community");
        let view = local.until(&space, "the reconciler's joins", settled(&local)).await;
        assert_eq!(view.role, Role::Member);

        let news = view.channels.iter().find(|c| c.kind == ChannelKind::Announcement);
        let news = news.and_then(|c| c.room.as_ref()).expect("the announcements channel");
        let rules = owner.say(news, "先看群规").await;
        for number in 0..12 {
            owner.say(news, &format!("第 {number} 条")).await;
        }
        owner.engine.pin(&space, &rules, false).await.expect("pin the rules");

        // A member on the other server joins the space over federation. The
        // reconciler invites them to every channel, and their app accepts.
        let remote = world.device(&world.second).await;
        remote
            .engine
            .join(community.clone())
            .await
            .expect("join across servers");
        let view = remote.until(&space, "the channels", settled(&remote)).await;
        remote.until_known(std::slice::from_ref(&space)).await;
        remote.until_known(&rooms(&view)).await;

        // Their server knows what is pinned, and gets the message itself, from
        // before its first member came, only when somebody asks for older ones.
        remote.until_pinned(&space, &[&rules]).await;
        let state = async || remote.engine.announcement(&space, &rules).await;
        assert_eq!(state().await, Ok(AnnouncementState::Unknown));
        let older = remote.matrix.fill_gap(news, &TimelineGap::whole_timeline(), 100).await;
        older.expect("older announcements");
        assert_eq!(state().await, Ok(AnnouncementState::There));

        // The channels are not encrypted, and members write in the chats
        // without a key rule.
        let chat = view.channels.iter().find(|c| c.kind == ChannelKind::Chat);
        let chat = chat.and_then(|c| c.room.as_ref()).expect("a chat channel");
        let hello = remote.say(chat, "大家好").await;
        owner
            .until_true("the member's message, readable", async || {
                let event = owner.matrix.event(chat, &hello).await;
                event.is_ok_and(|e| matches!(e.encryption, EventEncryption::Plain))
            })
            .await;

        // An ordinary member sees the others without account IDs; the
        // owner sees them with.
        let members = remote.engine.members(&space).expect("followed");
        assert_eq!(members.len(), 3, "the owner and two members: {members:?}");
        assert!(members.iter().all(|m| m.user_id.is_none()));
        assert_eq!(members[0].role, Role::Owner);
        owner
            .until(&space, "both members", |_| {
                owner.engine.members(&space).is_some_and(|m| m.len() == 3)
            })
            .await;
        let seen: Vec<UserId> = owner
            .engine
            .members(&space)
            .expect("followed")
            .into_iter()
            .filter_map(|m| m.user_id)
            .collect();
        assert!(seen.contains(&local.id) && seen.contains(&remote.id), "{seen:?}");

        // After a restart the archive brings the community back, still
        // without key rules.
        let remote = remote.restart().await;
        remote.engine.start().await.expect("start from the archive");
        let view = remote.view(&space);
        assert!(in_every_channel(&view), "{view:#?}");
        assert!(key_rules_set(&remote, &view));

        // Leaving: the channels first, then the space, as the community's
        // server sees it.
        remote.engine.leave(&space).await.expect("leave");
        assert_eq!(remote.view(&space).state, CommunityState::Left);
        owner
            .until(&space, "the member leaving", |_| {
                owner.engine.members(&space).is_some_and(|m| m.len() == 2)
            })
            .await;
        let space_left = left_at(&owner, &space, &remote.id).await;
        for room in rooms(&view) {
            let channel_left = left_at(&owner, &room, &remote.id).await;
            assert!(channel_left <= space_left, "{room}: left the channel after the space");
        }
        // The next sync tells the app so too: by that the engine knows that
        // it is out of a space whose channels refuse it.
        remote
            .until_true("its own leave", async || {
                let own = remote.matrix.state(&space, "m.room.member", remote.id.as_str()).await;
                own.is_ok_and(|own| own.is_some_and(|own| own["membership"] == "leave"))
            })
            .await;
    });
}

/// A sync gives only the latest few events of a room. What changed before
/// them reaches a phone that was away all the same (#423).
#[test]
fn a_member_who_was_away_catches_up_with_the_space() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let community = owner.creates("经常改名的社群", JoinMode::Open).await;
        let space = community.space_id.clone();
        owner.until(&space, "the default channels", settled(&owner)).await;
        let member = world.device(&world.first).await;
        member.engine.join(community).await.expect("join");
        member.until(&space, "the channels", settled(&member)).await;

        let topic = StateEvent::new("m.room.topic", json!({ "topic": "新的简介" }));
        owner
            .matrix
            .send_state(&space, topic)
            .await
            .expect("set the description");
        for n in 1..=15 {
            let name = StateEvent::new("m.room.name", json!({ "name": format!("第 {n} 个名字") }));
            owner.matrix.send_state(&space, name).await.expect("rename");
        }
        let view = member
            .until(&space, "the last name", |v| v.name == "第 15 个名字")
            .await;
        assert_eq!(view.description.as_deref(), Some("新的简介"));
    });
}

impl Device {
    /// The rooms that this device's server has the account in.
    async fn joined_rooms(&self) -> Vec<RoomId> {
        let token = self.matrix.session().expect("logged in").access_token;
        let list = self.server.get_json("/_matrix/client/v3/joined_rooms", &token).await;
        let list = list.expect("the account's rooms")["joined_rooms"].take();
        serde_json::from_value(list).expect("room IDs")
    }

    /// What a backup of this device has of its communities.
    async fn backup(&self) -> Vec<(String, Vec<u8>)> {
        let records = self.stores.archive.records("community", "space/").await;
        records.expect("the archive")
    }

    /// This device's server deletes `rooms`, as it does by itself with those
    /// of a dissolved community: the channels after minutes, the space after
    /// days.
    async fn server_deletes(&self, rooms: &[RoomId]) {
        let token = self.matrix.session().expect("logged in").access_token;
        for room in rooms {
            let deleted = self.server.delete_room(room, &token).await;
            deleted.expect("delete the room");
        }
    }

    /// The phone was off and comes on again. The view once its state is
    /// `state` and it is in no channel any more.
    async fn comes_back(self, space: &RoomId, state: CommunityState) -> CommunityView {
        let device = self.restart().await;
        device.engine.start().await.expect("start from the archive");
        let out = |view: &CommunityView| {
            let mut channels = view.channels.iter();
            channels.all(|c| c.access == ChannelAccess::NotJoined)
        };
        device
            .until(space, "the end of the community", |v| v.state == state && out(v))
            .await
    }
}

/// A phone that was off when the community was dissolved shows it as
/// dissolved, on both servers (#526): for some days by what the space says,
/// and later, when the servers have deleted that as well, because it is gone.
/// A phone that starts then with a backup from before never saw the rooms,
/// and asks its server.
#[test]
fn a_phone_that_was_off_learns_that_the_community_was_dissolved() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let community = owner.creates("要解散的社群", JoinMode::Open).await;
        let space = community.space_id.clone();
        let view = owner.until(&space, "the default channels", settled(&owner)).await;
        let everything: Vec<RoomId> = rooms(&view).into_iter().chain([space.clone()]).collect();
        let (channels, the_space) = everything.split_at(everything.len() - 1);
        let mut phones = Vec::new();
        for server in [&world.first, &world.second, &world.first, &world.second] {
            let member = world.device(server).await;
            member.engine.join(community.clone()).await.expect("join");
            member.until(&space, "the channels", settled(&member)).await;
            member.until_known(&everything).await;
            phones.push(member);
        }

        let backup = phones[2].backup().await;
        let before = world.clock.now();
        owner.changes(&space, Change::Dissolve).await;
        let at = match owner.view(&space).state {
            CommunityState::Dissolved { at: Some(at) } => at,
            state => panic!("{state:?}"),
        };
        assert!(before <= at && at <= world.clock.now());
        // The community's server takes everyone out of the space, and tells
        // the other one. In the channels they stay until the room goes.
        owner
            .until_true("everyone to be out", async || {
                let mut out = true;
                for phone in &phones {
                    out &= !phone.joined_rooms().await.contains(&space);
                }
                out
            })
            .await;

        let elsewhere = world.device(&world.second).await;
        for server in [&owner, &elsewhere] {
            server.server_deletes(channels).await;
        }
        let late = phones.split_off(2);
        for (early, on) in phones.into_iter().zip(["the community's server", "the other one"]) {
            let dissolved = CommunityState::Dissolved { at: Some(at) };
            let view = early.comes_back(&space, dissolved).await;
            assert_eq!(view.name, "要解散的社群", "{on}");
        }
        for server in [&owner, &elsewhere] {
            server.server_deletes(the_space).await;
        }
        let phone = world.new_phone(&late[0], backup).await;
        let view = phone
            .until(&space, "the server to say what happened", |view| {
                view.state == CommunityState::Dissolved { at: None }
            })
            .await;
        assert_eq!(
            (view.name.as_str(), view.channels.len()),
            ("要解散的社群", channels.len())
        );
        for phone in late {
            let dissolved = CommunityState::Dissolved { at: None };
            let view = phone.comes_back(&space, dissolved).await;
            assert_eq!((view.name.as_str(), view.actions.len()), ("要解散的社群", 0));
        }
    });
}

/// Somebody came into a community on a new phone that had no sync yet and left
/// it again, and the app was closed before it had stored that. No sync says a
/// word about it: the phone asks its server, also when that has no more of the
/// community by then.
#[test]
fn a_community_left_before_the_first_sync_shows_as_left() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let community = owner.creates("来了又走的社群", JoinMode::Open).await;
        let space = &community.space_id;
        owner.until(space, "the default channels", settled(&owner)).await;
        for (server, is_deleted) in [(&world.first, false), (&world.second, false), (&world.second, true)] {
            let guest = world.device(server).await;
            guest.engine.join(community.clone()).await.expect("join");
            assert_eq!(guest.view(space).state, CommunityState::Member);
            guest.matrix.leave(space).await.expect("leave");
            if is_deleted {
                guest.server_deletes(std::slice::from_ref(space)).await;
            }
            let guest = guest.restart().await;
            guest.begins().await;
            let has_left = |view: &CommunityView| view.state == CommunityState::Left;
            let view = guest.until(space, "the phone to know that", has_left).await;
            assert_eq!(view.name, "来了又走的社群", "deleted: {is_deleted}");
            for _ in 0..3 {
                guest.step().await;
            }
            assert_eq!(guest.view(space).state, CommunityState::Left);
            assert!(!guest.joined_rooms().await.contains(space));
        }
    });
}

/// The fields of a profile, which a membership has as well.
const NAME: &str = "displayname";
const PICTURE: &str = "avatar_url";

impl Device {
    /// The account takes another name in its global profile. Its server
    /// writes it into every room the account is in.
    async fn takes_global_name(&self, name: &str) {
        let set = self.matrix.set_global_name(Some(name)).await;
        set.expect("set the global name");
    }

    /// The `field` of `user` in `room` on this device's server, and what that
    /// replaced.
    async fn shown_in(&self, room: &RoomId, user: &UserId, field: &str) -> [Option<String>; 2] {
        let token = self.matrix.session().expect("logged in").access_token;
        let room = format!("/_matrix/client/v3/rooms/{}", encode(room.as_str()));
        let get = async |path: String| {
            let event = self.server.get_json(&format!("{room}/{path}"), &token).await;
            event.unwrap_or_default()
        };
        let shown = |event: &Value| {
            let content = &event["content"];
            let shown = content[field].as_str();
            shown.filter(|_| content["membership"] == "join").map(ToOwned::to_owned)
        };
        let now = get(format!("state/m.room.member/{}?format=event", encode(user.as_str()))).await;
        let before = match now["unsigned"]["replaces_state"].as_str() {
            Some(before) => shown(&get(format!("event/{}", encode(before))).await),
            None => None,
        };
        [shown(&now), before]
    }

    /// Goes on syncing until each observer's server shows this account by the
    /// name given with it in all of its rooms, there in place of `before` if
    /// that is given.
    async fn until_named(&self, shown: &[(&Device, &[RoomId], &str)], before: Option<&str>) {
        self.until_shown(NAME, shown, before).await;
    }

    /// The same with any `field` of the profile.
    async fn until_shown(&self, field: &str, shown: &[(&Device, &[RoomId], &str)], before: Option<&str>) {
        let deadline = self.clock.now().saturating_add(STEP);
        loop {
            let mut other = Vec::new();
            for (observer, rooms, wanted) in shown {
                for room in *rooms {
                    let values = observer.shown_in(room, &self.id, field).await;
                    let replaced = before.is_none_or(|before| values[1].as_deref() == Some(before));
                    if values[0].as_deref() != Some(*wanted) || !replaced {
                        other.push((*wanted, room, values));
                    }
                }
            }
            if other.is_empty() {
                return;
            }
            assert!(
                self.clock.now() < deadline,
                "{} waited {STEP:?} for its {field} in the rooms: {other:#?}",
                self.id
            );
            self.step().await;
        }
    }
}

/// R04-18: an account has another name in each community, in the space and
/// in every channel, for the members on both servers. A new global name,
/// which its server writes into every room, does not replace them for long,
/// and shows where the account has no nickname. Its other devices know the
/// nickname, and it is back when the account leaves and returns.
#[test]
fn an_account_shows_with_another_name_in_each_community() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let mut communities = Vec::new();
        for name in ["读书会", "跑步团", "没有昵称的社群"] {
            let community = owner.creates(name, JoinMode::Open).await;
            let space = community.space_id.clone();
            let view = owner.until(&space, "the default channels", settled(&owner)).await;
            let everywhere: Vec<RoomId> = std::iter::once(space).chain(rooms(&view)).collect();
            communities.push((community, everywhere));
        }
        let [(books, in_books), (running, in_running), (third, in_third)] = communities.try_into().expect("three");
        let nicknames = [(&books, "书虫"), (&running, "飞毛腿")];
        let shown = [
            (&owner, &in_books[..], "书虫"),
            (&owner, &in_running[..], "飞毛腿"),
            (&owner, &in_third[..], "爱丽丝"),
        ];

        let sets_them = async |member: &Device| {
            member.takes_global_name("爱丽丝").await;
            for community in [&books, &running, &third] {
                member.engine.join(community.clone()).await.expect("join");
                member.until(&community.space_id, "the channels", settled(member)).await;
            }
            for (community, nickname) in nicknames {
                let set = member.engine.set_nickname(&community.space_id, Some(nickname)).await;
                set.expect("set a nickname");
                assert_eq!(member.view(&community.space_id).nickname.as_deref(), Some(nickname));
            }
            member.until_named(&shown, None).await;
        };
        let members = [world.device(&world.first).await, world.device(&world.second).await];
        futures::join!(sets_them(&members[0]), sets_them(&members[1]));
        for (community, nickname) in nicknames {
            let space = &community.space_id;
            let listed = async || {
                let shown = owner.engine.members(space).expect("followed");
                members.iter().all(|member| {
                    let entry = shown.iter().find(|m| m.user_id.as_ref() == Some(&member.id));
                    entry.is_some_and(|m| m.display_name.as_deref() == Some(nickname))
                })
            };
            owner.until_true("the nicknames in the member list", listed).await;
        }

        let keeps_them = async |member: &Device| {
            member.takes_global_name("爱丽丝二").await;
            member
                .until_named(&[(&owner, &in_third, "爱丽丝二")], Some("爱丽丝"))
                .await;
            member.until_named(&shown[..2], Some("爱丽丝二")).await;

            // Another device knows it from the account alone.
            let phone = world.another_device(member).await;
            for (community, nickname) in nicknames {
                let known = |view: &CommunityView| view.nickname.as_deref() == Some(nickname);
                phone.until(&community.space_id, "the nickname", known).await;
            }

            // The server fills the global name in again for one who returns.
            member.engine.leave(&books.space_id).await.expect("leave");
            for room in &in_books {
                left_at(&owner, room, &member.id).await;
            }
            member.engine.join(books.clone()).await.expect("join again");
            assert_eq!(member.view(&books.space_id).nickname.as_deref(), Some("书虫"));
            member.until(&books.space_id, "the channels", settled(member)).await;
            member.until_named(&shown[..1], None).await;

            let set = member.engine.set_nickname(&books.space_id, None).await;
            set.expect("take the nickname away");
            member.until_named(&[(&owner, &in_books, "爱丽丝二")], None).await;
        };
        futures::join!(keeps_them(&members[0]), keeps_them(&members[1]));
    });
}

impl Device {
    /// Puts a picture on the account's server, as the app does before
    /// anything shows it.
    async fn uploads(&self, used_for: MediaUse, bytes: &'static [u8]) -> Picture {
        let uri = self.matrix.reserve_media().await.expect("an address for a file");
        let (media_type, size) = ("image/png", bytes.len() as u64);
        let declaration = MediaDeclaration {
            uri: uri.clone(),
            used_for,
            size,
            media_type: Some(media_type.to_owned()),
        };
        let claim = self.modules.declare_media(&declaration).await;
        let claim_id = claim.expect("say what the file is for").id;
        let stream = stream::iter([Ok(bytes.to_vec())]).boxed();
        let sent = self.matrix.upload_media(&uri, media_type, size, stream).await;
        sent.expect("upload the picture");
        Picture { uri, claim_id }
    }

    /// The bytes of a file, by this device's server.
    async fn loads(&self, picture: &Picture) -> usir_types::Result<Vec<u8>> {
        let file = self.matrix.download_media(&picture.uri).await?;
        let parts: Vec<Vec<u8>> = file.bytes.try_collect().await?;
        Ok(parts.concat())
    }

    /// Goes on syncing until of the files for `what` the account's server
    /// keeps `pictures` and no others, each because an event shows it.
    async fn until_kept(&self, community: &CommunityRef, what: &InCommunity, pictures: &[&Picture]) {
        let wanted: BTreeSet<_> = pictures.iter().map(|picture| (&picture.uri, true)).collect();
        self.until_true("the pictures that its server keeps", async || {
            let list = self.modules.community_media(community, None).await;
            let files = list.expect("the files of the community").files;
            let of_these = files.iter().filter(|file| file.used_for == *what);
            let kept = of_these.map(|file| (&file.uri, file.event_id.is_some()));
            kept.collect::<BTreeSet<_>>() == wanted
        })
        .await;
    }
}

/// R04-18, R13-07: an account shows with another picture in a community than
/// elsewhere, in the space and in every channel, for the members on both
/// servers, also after it took another global one. Its server keeps the file
/// for as long as it shows and no longer, whichever device takes it away. So
/// does the community's with the picture of the community, also when that has
/// another owner by then, who never heard of the claim.
#[test]
fn a_picture_is_kept_for_as_long_as_it_shows() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let community = owner.creates("有头像的社群", JoinMode::Open).await;
        let space = &community.space_id;
        let view = owner.until(space, "the default channels", settled(&owner)).await;
        let everywhere: Vec<RoomId> = std::iter::once(space.clone()).chain(rooms(&view)).collect();
        let (near, far) = (world.device(&world.first).await, world.device(&world.second).await);
        for member in [&near, &far] {
            member.engine.join(community.clone()).await.expect("join the community");
            member.until(space, "the channels", settled(member)).await;
        }
        let members = |_: &CommunityView| owner.engine.members(space).is_some_and(|m| m.len() == 3);
        owner.until(space, "both members", members).await;
        // Only the owner and the admins see which files a server keeps.
        for member in [&near, &far] {
            owner.changes(space, Change::MakeAdmin(member.id.clone())).await;
            member.until(space, "the role", |v| v.role == Role::Admin).await;
        }

        let of_a_member = async {
            let mine = InCommunity::MemberPicture;
            let upload = async |bytes| {
                let used_for = MediaUse::Community(community.clone(), mine.clone());
                far.uploads(used_for, bytes).await
            };
            let shows = async |device: &Device, picture: &Picture, before: Option<&Picture>| {
                let shown = [(&owner, &everywhere[..], picture.uri.as_str())];
                let before = before.map(|before| before.uri.as_str());
                device.until_shown(PICTURE, &shown, before).await;
            };

            let first = upload(b"first").await;
            let set = far.engine.set_avatar(space, Some(&first)).await;
            set.expect("show a picture here");
            shows(&far, &first, None).await;
            far.until_kept(&community, &mine, &[&first]).await;
            assert_eq!(owner.loads(&first).await.expect("the picture"), b"first");

            let global = far.uploads(MediaUse::Profile, b"global").await;
            let set = far.matrix.set_global_avatar(Some(&global.uri)).await;
            set.expect("set the global picture");
            shows(&far, &first, Some(&global)).await;

            let second = upload(b"second").await;
            let set = far.engine.set_avatar(space, Some(&second)).await;
            set.expect("show another picture here");
            shows(&far, &second, None).await;
            far.until_kept(&community, &mine, &[&second]).await;
            let gone = far.loads(&first).await.expect_err("deleted");
            assert_eq!(gone.kind, ErrorKind::NotFound, "{gone:?}");

            // The account data tells its other device of the claim.
            let phone = world.another_device(&far).await;
            let known = |view: &CommunityView| view.own_avatar.as_deref() == Some(second.uri.as_str());
            phone.until(space, "the picture", known).await;
            let set = phone.engine.set_avatar(space, None).await;
            set.expect("take the picture away");
            shows(&phone, &global, None).await;
            phone.until_kept(&community, &mine, &[]).await;
        };
        let of_the_community = async {
            let ours = InCommunity::Picture;
            let upload = async |device: &Device, bytes| {
                let used_for = MediaUse::Community(community.clone(), ours.clone());
                device.uploads(used_for, bytes).await
            };
            let first = upload(&owner, b"of the first owner").await;
            owner.changes(space, Change::Avatar(Some(first.clone()))).await;
            owner.until_kept(&community, &ours, &[&first]).await;

            owner.changes(space, Change::TransferTo(near.id.clone())).await;
            near.until(space, "the community", |v| v.role == Role::Owner).await;
            let second = upload(&near, b"of the next owner").await;
            near.changes(space, Change::Avatar(Some(second.clone()))).await;
            near.until_kept(&community, &ours, &[&second]).await;
            second
        };
        let ((), picture) = futures::join!(of_a_member, of_the_community);

        let known = |view: &CommunityView| view.avatar.as_deref() == Some(picture.uri.as_str());
        far.until(space, "the picture of the community", known).await;
        assert_eq!(far.loads(&picture).await.expect("the picture"), b"of the next owner");
        // The transfer and far's avatar change above run at the same time, and
        // on the two servers they can cross: the community's server takes
        // near's ownership back for a moment and at once puts it right, and a
        // sync of near's may catch that moment. Wait until near is the owner
        // again before the owner-only change, as a phone's own view would
        // settle before it offered the action.
        near.until(space, "to be the owner once more", |v| v.role == Role::Owner)
            .await;
        near.changes(space, Change::Avatar(None)).await;
        near.until_kept(&community, &InCommunity::Picture, &[]).await;
        far.until(space, "no picture", |v| v.avatar.is_none()).await;
    });
}

/// What the owner and the admins change is confirmed by the community's
/// server and reaches the members on both servers; what they may not do
/// the servers refuse, also past the app.
#[test]
fn the_owner_and_the_admins_manage_a_community() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let community = owner.creates("起步的名字", JoinMode::Open).await;
        let space = community.space_id.clone();
        owner.until(&space, "the default channels", settled(&owner)).await;
        let near = world.device(&world.first).await;
        let far = world.device(&world.second).await;
        for device in [&near, &far] {
            device.engine.join(community.clone()).await.expect("join the community");
            device.until(&space, "the channels", settled(device)).await;
        }
        owner
            .until(&space, "both members", |_| {
                owner.engine.members(&space).is_some_and(|m| m.len() == 3)
            })
            .await;
        // As after a login: nobody writes in an encrypted channel without.
        for device in [&owner, &near, &far] {
            device.cross_sign().await;
        }

        // The profile and the settings.
        owner.changes(&space, Change::Name("新的名字".into())).await;
        owner
            .changes(&space, Change::Description(Some("一起读书".into())))
            .await;
        owner.changes(&space, Change::Retention { days: 30 }).await;
        owner
            .changes(&space, Change::FileUploaders(FileUploaders::Admins))
            .await;
        far.until(&space, "the new profile and settings", |v| {
            v.name == "新的名字"
                && v.description.as_deref() == Some("一起读书")
                && v.hints.contains(&Hint::Retention { days: 30 })
        })
        .await;
        // More than the server keeps.
        let refused = owner.change(&space, Change::Retention { days: 100_000 }).await;
        let refused = refused.expect_err("out of the server's limits");
        assert_eq!(refused.code, USIR_COMMUNITY_LIMIT_EXCEEDED, "{refused:?}");

        // A channel comes and goes.
        owner.changes(&space, Change::AddChannel { name: "新书".into() }).await;
        let with_four = |v: &CommunityView| v.channels.len() == 4 && in_every_channel(v);
        for device in [&owner, &near, &far] {
            device.until(&space, "the new channel", with_four).await;
        }
        let key = owner.view(&space).channels[3].key.clone();
        owner
            .changes(
                &space,
                Change::RenameChannel {
                    key: key.clone(),
                    name: "旧书".into(),
                },
            )
            .await;
        let to_the_front = Change::MoveChannel {
            key: key.clone(),
            position: 0,
        };
        owner.changes(&space, to_the_front).await;
        far.until(&space, "the channel's new name and place", |v| {
            v.channels[0].name == "旧书"
        })
        .await;
        owner.changes(&space, Change::RemoveChannel { key }).await;
        far.until(&space, "the end of the channel", |v| v.channels.len() == 3)
            .await;

        // An admin mutes a member on the other server, whose own server then
        // takes no message from them.
        owner.changes(&space, Change::MakeAdmin(near.id.clone())).await;
        near.until(&space, "the role", |v| v.role == Role::Admin).await;
        let mute = Change::Mute {
            user: far.id.clone(),
            until: near.clock.now().saturating_add(Duration::from_secs(600)),
        };
        near.changes(&space, mute).await;
        let view = far
            .until(&space, "the mute", |v| {
                v.hints.iter().any(|h| matches!(h, Hint::Muted { .. }))
            })
            .await;
        let chat = view.channels.iter().find(|c| c.kind == ChannelKind::Chat);
        let chat = chat.and_then(|c| c.room.clone()).expect("a chat channel");
        let text = || json!({ "msgtype": "m.text", "body": "有人吗" });
        far.until_true("its server to refuse a message", async || {
            let sent = far.matrix.send_message(&chat, "m.room.message", text()).await;
            sent.is_err_and(|e| e.kind == ErrorKind::Forbidden)
        })
        .await;
        near.changes(&space, Change::Unmute(far.id.clone())).await;
        far.until_true("its server to take one again", async || {
            far.matrix.send_message(&chat, "m.room.message", text()).await.is_ok()
        })
        .await;

        // The settings are the owner's: the app does not offer them to an
        // admin, and the server refuses them past the app.
        assert!(!near.view(&space).actions.contains(&Action::ChangeRetention));
        let refused = near.change(&space, Change::Retention { days: 90 }).await;
        assert_eq!(refused.expect_err("not the admin's").code, codes::M_FORBIDDEN);
        let settings = near
            .matrix
            .state(&space, SETTINGS, "")
            .await
            .expect("read the settings");
        let mut settings = settings.expect("the settings");
        settings["retention_days"] = json!(90);
        let past_the_app = near
            .matrix
            .send_state(&space, StateEvent::new(SETTINGS, settings))
            .await;
        assert_eq!(past_the_app.expect_err("not the admin's").kind, ErrorKind::Forbidden);

        // An admin on the other server hears over federation what became of
        // a change.
        owner.changes(&space, Change::MakeAdmin(far.id.clone())).await;
        far.until(&space, "the role", |v| v.role == Role::Admin).await;
        far.changes(&space, Change::MuteAll(true)).await;
        owner
            .until(&space, "everyone muted", |v| v.hints.contains(&Hint::MutedAll))
            .await;
        far.changes(&space, Change::MuteAll(false)).await;

        // Approval from now on: every channel is encrypted.
        owner.changes(&space, Change::JoinMode(JoinMode::Approval)).await;
        for device in [&owner, &near, &far] {
            device
                .until(&space, "the encryption", |v| {
                    v.join_mode == Some(JoinMode::Approval) && settled(device)(v)
                })
                .await;
        }
        let secret = owner.say(&chat, "从现在起加密").await;
        near.until_true("the message, decrypted", async || {
            let event = near.matrix.event(&chat, &secret).await;
            event.is_ok_and(|e| matches!(e.encryption, EventEncryption::Decrypted { .. }))
        })
        .await;

        // The owner and the admins pin announcements for everyone, on
        // either server.
        let board = owner.engine.fixed_channel(&space, ChannelKind::Announcement);
        let board = board.expect("the announcements channel");
        let saturday = owner.say(&board, "周六见").await;
        let sunday = owner.say(&board, "周日见").await;
        owner
            .engine
            .pin(&space, &sunday, false)
            .await
            .expect("pin as the owner");
        far.until_pinned(&space, &[&sunday]).await;
        far.engine.pin(&space, &saturday, false).await.expect("pin as an admin");
        for device in [&far, &owner, &near] {
            device.until_pinned(&space, &[&saturday, &sunday]).await;
        }
        owner.engine.unpin(&space, &saturday).await.expect("unpin");
        near.until_pinned(&space, &[&sunday]).await;
        // What the engine knows a deleted one by, once ten are pinned.
        owner.matrix.redact(&board, &sunday).await.expect("delete");
        let deleted = owner.matrix.event(&board, &sunday).await;
        assert_eq!(deleted.expect_err("a deleted message").kind, ErrorKind::NotFound);

        // The directory, and the question applicants answer.
        owner
            .changes(
                &space,
                Change::List {
                    category: "reading".into(),
                    tags: vec!["读书".into()],
                    lang: "zh-Hans".into(),
                },
            )
            .await;
        owner.changes(&space, Change::Unlist).await;
        let question = Some("为什么想加入？".to_owned());
        owner.changes(&space, Change::JoinQuestion(question)).await;
        owner.changes(&space, Change::JoinQuestion(None)).await;

        // The community goes to an admin and back. Neither has a role left
        // afterwards: the server takes a new owner off the list of admins.
        owner.changes(&space, Change::TransferTo(near.id.clone())).await;
        near.until(&space, "the community", |v| v.role == Role::Owner).await;
        let ordinary = [
            Action::PostInChat,
            Action::SetCommunityProfile,
            Action::Report,
            Action::Leave,
        ];
        let view = owner.until(&space, "the new owner", |v| v.role != Role::Owner).await;
        assert_eq!((view.role, view.actions), (Role::Member, ordinary.to_vec()));
        near.until_true("the list of admins without the owner", async || {
            let roles = near.matrix.state(&space, ROLES, "").await;
            roles.is_ok_and(|roles| roles.is_some_and(|roles| roles["admins"] == json!([far.id])))
        })
        .await;
        near.changes(&space, Change::TransferTo(owner.id.clone())).await;
        owner.until(&space, "the community", |v| v.role == Role::Owner).await;
        let view = near.until(&space, "the new owner", |v| v.role != Role::Owner).await;
        assert_eq!((view.role, view.actions), (Role::Member, ordinary.to_vec()));
        // Nor does the server take what the app does not offer them.
        let refused = near.engine.pin(&space, &saturday, false).await;
        assert_eq!(refused.expect_err("not a member's").code, codes::M_FORBIDDEN);
        let pinned = StateEvent::new("m.room.pinned_events", json!({ "pinned": [saturday] }));
        let past_the_app = near.matrix.send_state(&board, pinned).await;
        assert_eq!(past_the_app.expect_err("not a member's").kind, ErrorKind::Forbidden);

        // Out goes the other admin, who is none any more; a ban keeps them
        // out until it is lifted.
        owner
            .engine
            .remove(&space, &far.id, Some("试一试"))
            .await
            .expect("remove the admin");
        let view = far
            .until(&space, "the removal", |v| {
                v.state == CommunityState::Removed { by_operator: false }
            })
            .await;
        assert_eq!(view.reason.as_deref(), Some("试一试"));
        owner.engine.ban(&space, &far.id, None).await.expect("ban");
        owner
            .until(&space, "the ban", |_| {
                let banned = owner.engine.banned(&space).expect("followed");
                banned
                    .iter()
                    .any(|b| b.user_id == far.id && b.by == Some(owner.id.clone()))
            })
            .await;
        owner.engine.unban(&space, &far.id).await.expect("lift the ban");
        owner
            .until(&space, "the end of the ban", |_| {
                owner.engine.banned(&space).is_some_and(|b| b.is_empty())
            })
            .await;
        let roles = owner.matrix.state(&space, ROLES, "").await.expect("read the roles");
        assert_eq!(roles.expect("the roles")["admins"], json!([]));

        // The end of the community, also for a phone that is off until the
        // server has taken everyone out: it keeps the space for days, with
        // the marker and with how each member was taken out (#526).
        let dissolved = |v: &CommunityView| matches!(v.state, CommunityState::Dissolved { .. });
        // Asks the server, not the phone.
        let is_out = async |device: &Device| match device.matrix.room_state(&space).await {
            Ok(state) => !state.iter().any(|e| {
                e.event_type == "m.room.member"
                    && e.state_key.as_deref() == Some(device.id.as_str())
                    && e.content["membership"] == "join"
            }),
            Err(error) => error.kind == ErrorKind::Forbidden,
        };
        owner.changes(&space, Change::Dissolve).await;
        owner
            .until_true("the server to have taken everyone out", async || {
                is_out(&owner).await && is_out(&near).await
            })
            .await;
        assert_eq!(near.view(&space).state, CommunityState::Member);
        near.until(&space, "the end of the community", dissolved).await;
        // It stays so, also for who comes back to the app later.
        let owner = owner.restart().await;
        owner.engine.start().await.expect("start from the archive");
        owner.step().await;
        assert!(dissolved(&owner.view(&space)), "{:#?}", owner.view(&space));
    });
}

/// Who leaves, is removed or is banned gets no message that comes after that,
/// in an open community as little as in an encrypted one: no sync brings it,
/// and their server does not hand it over when asked for it, although it has
/// it, for a member who is still there. That their phone gets no key for it
/// either is for the client to see to (`leaving_the_space_ends_the_room_keys`
/// in `usir-testkit`).
#[test]
fn who_is_out_gets_no_later_message() {
    usir_testkit::block_on(async {
        let world = World::new();
        futures::join!(
            only_members_get_messages(&world, JoinMode::Open),
            only_members_get_messages(&world, JoinMode::Approval)
        );
    });
}

async fn only_members_get_messages(world: &World, join_mode: JoinMode) {
    let owner = world.device(&world.first).await;
    owner.cross_sign().await;
    let community = owner.creates("来来去去", join_mode).await;
    let space = community.space_id.clone();
    let view = owner.until(&space, "the default channels", settled(&owner)).await;
    let near = world.device(&world.first).await;
    let far = [&world.second; 3].map(|server| world.device(server));
    let [removed, banned, stays] = <[Device; 3]>::try_from(join_all(far).await).ok().expect("three");
    let members = [&near, &removed, &banned, &stays];
    join_all(members.map(|member| async {
        member.cross_sign().await;
        let community = community.clone();
        let asked = match join_mode {
            JoinMode::Open => member.engine.join(community).await,
            _ => member.engine.apply(community, None).await,
        };
        asked.expect("join or apply");
    }))
    .await;
    if join_mode != JoinMode::Open {
        owner.until(&space, "the applications", |v| v.applications == 4).await;
        for member in members {
            let sent = owner.engine.approve(&space, &member.id, &()).await.expect("approve");
            assert!(sent.stopped.is_none(), "{sent:?}");
        }
    }
    join_all(members.map(|member| member.until(&space, "the channels", settled(member)))).await;
    owner
        .until(&space, "everybody", |_| {
            let known = owner.engine.members(&space).expect("followed");
            known.iter().filter(|member| !member.invited).count() == 5
        })
        .await;
    let everybody_gets = async |members: &[&Device], messages: &[(RoomId, EventId)]| {
        let get = members
            .iter()
            .map(|member| member.until_true("the messages", async || member.got(messages) == messages.len()));
        join_all(get).await;
    };
    let before = owner.say_in_each(&view, "大家都在").await;
    everybody_gets(&members, &before).await;

    near.engine.leave(&space).await.expect("leave");
    owner.engine.remove(&space, &removed.id, None).await.expect("remove");
    owner.engine.ban(&space, &banned.id, None).await.expect("ban");
    // The community's server takes them out of the channels after the space.
    owner
        .until_true("the others to be out of every channel", async || {
            let inside = rooms(&view).into_iter().map(async |room| {
                let members = owner.matrix.members(&room).await.expect("the members");
                let mut joined = members.iter().filter(|member| member.membership == Membership::Join);
                joined.any(|member| [&near, &removed, &banned].iter().any(|out| out.id == member.user_id))
            });
            join_all(inside).await.iter().all(|inside| !inside)
        })
        .await;
    let later = owner.say_in_each(&view, "只说给还在的人").await;
    everybody_gets(&[&stays], &later).await;
    let out = [near, removed, banned];
    join_all(out.iter().map(|device| async {
        let is_out = |v: &CommunityView| v.state != CommunityState::Member;
        device.until(&space, "that it is out", is_out).await;
        // What comes next, if anything did.
        for _ in 0..3 {
            device.step().await;
        }
        assert_eq!(device.got(&later), 0, "{join_mode:?}: {:?}", device.view(&space).state);
        for (room, event) in &later {
            let refused = device.matrix.event(room, event).await;
            let refused = refused.expect_err("a message of a community that it is out of");
            assert!(
                matches!(refused.kind, ErrorKind::Forbidden | ErrorKind::NotFound),
                "{refused:?}"
            );
        }
    }))
    .await;
}

/// R05-13: the server of a community answers nobody, so its owner is not there
/// either. The members on another server go on talking, in an encrypted
/// community too, also when they open the app only then, and the app says what
/// is the matter. Once the server is back, the owner reads what they wrote.
///
/// `tests/e2e/wp6/owner_server_away.sh` runs it on its own.
#[test]
#[ignore = "nobody else can use the first server meanwhile"]
fn members_go_on_without_the_server_of_the_community() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let (alice, bob) = futures::join!(world.device(&world.second), world.device(&world.second));
        for device in [&owner, &alice, &bob] {
            device.cross_sign().await;
        }
        let mut channels = Vec::new();
        for join_mode in [JoinMode::Open, JoinMode::Approval] {
            let community = owner.creates("群主的服务器不在", join_mode).await;
            let space = &community.space_id;
            let view = owner.until(space, "the default channels", settled(&owner)).await;
            for member in [&alice, &bob] {
                if join_mode == JoinMode::Open {
                    member.engine.join(community.clone()).await.expect("join");
                    member.until(space, "the channels", settled(member)).await;
                } else {
                    approve(&owner, member, &community, "想一起读书").await;
                }
            }
            for device in [&owner, &alice, &bob] {
                let everybody = |_: &CommunityView| {
                    let known = device.engine.members(space).expect("followed");
                    known.iter().filter(|member| !member.invited).count() == 3
                };
                device.until(space, "everybody", everybody).await;
            }
            let general = view.channels.iter().find(|c| c.kind == ChannelKind::Chat);
            channels.push((space.clone(), general.and_then(|c| c.room.clone()).expect("a chat")));
        }
        owner.tells(&[&alice, &bob], &channels).await;

        let away = Away::first_server();
        let began = world.clock.now();
        let mut missed = alice.tells(&[&bob], &channels).await;
        missed.extend(bob.tells(&[&alice], &channels).await);
        let bob = bob.restart().await;
        bob.begins().await;
        missed.extend(bob.tells(&[&alice], &channels).await);
        let took = world.clock.now().saturating_duration_since(began);
        assert!(took < Duration::from_secs(20), "they waited for the server: {took:?}");
        for (space, _) in &channels {
            // Their own server asks the other one at most once a minute.
            alice
                .until_true("the app to say it", async || {
                    alice.engine.check_server(space).await.expect("ask their own server");
                    world.clock.sleep(Duration::from_secs(2)).await;
                    alice.view(space).hints.contains(&Hint::ServerUnreachable)
                })
                .await;
        }

        drop(away);
        owner.tells(&[&alice, &bob], &channels).await;
        owner.reads_on(&missed).await;
    });
}

/// While this is there, the first server takes requests and answers none.
struct Away;

impl Away {
    fn first_server() -> Self {
        assert!(Self::compose("pause"), "stop the first server");
        Self
    }

    /// Whether `docker compose` did it with the first server.
    fn compose(what: &str) -> bool {
        let services = concat!(env!("CARGO_MANIFEST_DIR"), "/../../server/deploy/dev/compose.yaml");
        let done = std::process::Command::new("docker")
            .args(["compose", "-f", services, what, "hs1"])
            .status();
        done.is_ok_and(|status| status.success())
    }
}

impl Drop for Away {
    fn drop(&mut self) {
        Self::compose("unpause");
    }
}

/// The account ID of a key identity is its key, so no server can put devices
/// of its own in its place: before anyone hands it the earlier messages, its
/// declaration has to name the master key that the servers show for it.
#[test]
fn a_key_identity_gets_the_history_only_with_its_own_declaration() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        owner.cross_sign().await;
        let (community, view) = approval_community(&owner, "只给本人").await;
        let space = community.space_id.clone();
        let earlier = owner.say_in_each(&view, "申请之前的消息").await;

        let kim = world.key_identity(&world.second).await;
        kim.cross_sign().await;
        kim.engine
            .apply(community.clone(), None)
            .await
            .expect("apply across servers");
        owner.until(&space, "the application", |v| v.applications == 1).await;

        // Kim's app has not declared anything yet.
        let refused = owner.engine.approve(&space, &kim.id, &()).await;
        assert_eq!(refused.expect_err("nothing proves who it is").code, IDENTITY_UNPROVEN);

        // Then the server shows what another key identity declared.
        let lee = world.key_identity(&world.second).await;
        lee.cross_sign().await;
        lee.identity.publish_declaration().await.expect("publish");
        let declared = lee.matrix.profile_field(&lee.id, DECLARATION).await.expect("read it");
        assert!(declared.is_some(), "lee declared");
        kim.matrix
            .set_profile_field(DECLARATION, declared)
            .await
            .expect("show it for kim");
        let refused = owner.engine.approve(&space, &kim.id, &()).await;
        assert_eq!(refused.expect_err("not kim's").code, IDENTITY_WARNING);
        let confirmed = owner.engine.confirm_identity(&kim.id).await;
        assert_eq!(confirmed.expect_err("nothing to confirm").kind, ErrorKind::NotFound);
        assert_eq!(owner.view(&space).applications, 1);
        assert_eq!(kim.view(&space).state, CommunityState::Applied);

        // With kim's own one, the approval goes through.
        kim.identity.publish_declaration().await.expect("publish");
        let sent = owner.engine.approve(&space, &kim.id, &()).await.expect("approve");
        assert!(sent.stopped.is_none(), "{sent:?}");
        let view = kim.until(&space, "the channel invitations", settled(&kim)).await;
        assert!(full_history(&view), "{view:#?}");
        kim.reads(&earlier).await;
    });
}

/// When `user` left `room`, as `observer`'s server has it; waits for
/// federation to bring the leave.
async fn left_at(observer: &Device, room: &RoomId, user: &UserId) -> Timestamp {
    let deadline = observer.clock.now().saturating_add(STEP);
    loop {
        let state = observer.matrix.room_state(room).await.expect("read the room's state");
        let left = state.iter().find(|e| {
            e.event_type == "m.room.member"
                && e.state_key.as_deref() == Some(user.as_str())
                && e.content["membership"] == "leave"
        });
        if let Some(event) = left {
            return event.origin_server_ts;
        }
        assert!(observer.clock.now() < deadline, "{user} is still in {room}");
        observer.clock.sleep(SYNC_TIMEOUT).await;
    }
}

/// An approval community of `owner`'s, with its default channels.
async fn approval_community(owner: &Device, name: &str) -> (CommunityRef, CommunityView) {
    let community = owner.creates(name, JoinMode::Approval).await;
    let view = owner
        .until(&community.space_id, "the default channels", settled(owner))
        .await;
    assert_eq!(view.join_mode, Some(JoinMode::Approval));
    assert!(view.hints.contains(&Hint::Encryption { encrypted: true }), "{view:#?}");
    (community, view)
}

/// `applicant` applies with `answer` and `approver`'s app approves.
async fn approve(approver: &Device, applicant: &Device, community: &CommunityRef, answer: &str) {
    let space = &community.space_id;
    applicant
        .engine
        .apply(community.clone(), Some(answer))
        .await
        .expect("apply");
    approver
        .until(space, "the application", |_| {
            approver
                .engine
                .applications(space)
                .is_some_and(|a| a.iter().any(|a| a.user_id == applicant.id))
        })
        .await;
    let sent = approver
        .engine
        .approve(space, &applicant.id, &())
        .await
        .expect("approve");
    assert!(sent.stopped.is_none(), "{sent:?}");
    // Announcements and group files first.
    assert_eq!(sent.invited, ["announcements", "files", "general"]);
    applicant
        .until(space, "the approval and the channel invitations", settled(applicant))
        .await;
}

/// Every channel shows its whole history.
fn full_history(view: &CommunityView) -> bool {
    view.channels.iter().all(|c| {
        c.access
            == ChannelAccess::Joined {
                history: HistoryAccess::Full,
            }
    })
}

#[test]
fn an_application_from_the_other_server_is_approved() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        owner.cross_sign().await;
        let (community, view) = approval_community(&owner, "要审核的社群").await;
        let space = community.space_id.clone();
        let earlier = owner.say_in_each(&view, "申请之前的消息").await;

        // The applicant on the other server knocks with the answer to the
        // join question; the owner's app lists the application with the
        // answer, which travels unencrypted as the knock's reason.
        let applicant = world.device(&world.second).await;
        applicant.cross_sign().await;
        applicant
            .engine
            .apply(community.clone(), Some("想一起读书"))
            .await
            .expect("apply across servers");
        assert_eq!(applicant.view(&space).state, CommunityState::Applied);
        owner.until(&space, "the application", |v| v.applications == 1).await;
        let applications = owner.engine.applications(&space).expect("followed");
        assert_eq!(applications.len(), 1, "{applications:?}");
        assert_eq!(applications[0].user_id, applicant.id);
        assert_eq!(applications[0].answer.as_deref(), Some("想一起读书"));
        let knock = owner
            .matrix
            .state(&space, "m.room.member", applicant.id.as_str())
            .await
            .expect("read the knock")
            .expect("the knock");
        assert_eq!(knock["membership"], "knock");
        assert_eq!(knock["reason"], "想一起读书");

        // Approving invites into the space, then into every channel with
        // the keys of its earlier messages; the applicant's app accepts
        // them all and reads what was said before.
        let sent = owner.engine.approve(&space, &applicant.id, &()).await.expect("approve");
        assert!(sent.stopped.is_none(), "{sent:?}");
        assert_eq!(sent.invited, ["announcements", "files", "general"]);
        let view = applicant
            .until(&space, "the approval and the channel invitations", settled(&applicant))
            .await;
        assert!(full_history(&view), "{view:#?}");
        applicant.reads(&earlier).await;
        owner
            .until(&space, "nobody waiting", |v| {
                v.applications == 0 && !v.hints.iter().any(|h| matches!(h, Hint::MembersWaiting { .. }))
            })
            .await;
        assert_eq!(owner.engine.applications(&space), Some(Vec::new()));
    });
}

/// As many channels as a community can have, 30: whoever is approved gets into
/// each of them with what was said there before, and into the one that comes
/// last.
#[test]
fn an_approved_member_gets_into_thirty_channels() {
    usir_testkit::block_on(async {
        let world = World::new();
        let (owner, member) = futures::join!(world.device(&world.first), world.device(&world.second));
        for device in [&owner, &member] {
            device.cross_sign().await;
        }
        let (community, _) = approval_community(&owner, "频道很多的社群").await;
        let space = &community.space_id;
        let listed = owner.matrix.state(space, CHANNELS, "").await;
        let mut listed = listed.expect("read the channels").expect("the channels");
        let channels = listed["channels"].as_array_mut().expect("a list");
        for n in channels.len()..29 {
            channels.push(json!({ "key": format!("chat{n}"), "name": format!("闲聊{n}"), "kind": "chat", "order": n }));
        }
        let asked = owner.matrix.send_state(space, StateEvent::new(CHANNELS, listed)).await;
        asked.expect("ask for the channels");
        let all = |device, count| move |view: &CommunityView| view.channels.len() == count && settled(device)(view);
        let view = owner.until(space, "29 channels", all(&owner, 29)).await;
        let earlier = owner.say_in_each(&view, "申请之前的消息").await;

        member
            .engine
            .apply(community.clone(), None)
            .await
            .expect("apply across servers");
        owner.until(space, "the application", |v| v.applications == 1).await;
        // The member's app accepts the first invitations while the owner's
        // still sends the others.
        let (sent, view) = futures::join!(
            owner.engine.approve(space, &member.id, &()),
            member.until(space, "the channel invitations", all(&member, 29)),
        );
        let sent = sent.expect("approve");
        assert!(sent.stopped.is_none(), "{sent:?}");
        assert_eq!(sent.invited.len(), 29);
        assert_eq!(sent.invited[..2], ["announcements", "files"]);
        assert!(full_history(&view), "{view:#?}");
        member.reads(&earlier).await;

        owner
            .changes(
                space,
                Change::AddChannel {
                    name: "最后一个".into(),
                },
            )
            .await;
        for device in [&owner, &member] {
            device.until(space, "the last channel", all(device, 30)).await;
        }
        let last = rooms(&owner.view(space)).pop().expect("the last channel");
        let said = owner.say(&last, "这里也有人").await;
        member.reads_on(&[(last, said)]).await;
    });
}

/// The server of a member loses the community, like one that goes back to a
/// backup from before they came in (#969). It says so to nobody, and the
/// others still have the member in there. The app comes back, once the server
/// has refused a message or the phone finds the rooms missing, and then reads
/// what was written meanwhile. The member shows by their nickname again.
#[test]
fn a_member_comes_back_after_their_server_lost_the_community() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        owner.cross_sign().await;
        let (community, view) = approval_community(&owner, "丢了又找回来的社群").await;
        let space = community.space_id;
        let channels = rooms(&view);
        let everywhere: Vec<RoomId> = std::iter::once(&space).chain(&channels).cloned().collect();
        let mut member = world.device(&world.second).await;
        member.cross_sign().await;
        approve(&owner, &member, &view.community, "想一起读书").await;
        member.until_known(&everywhere).await;
        let set = member.engine.set_nickname(&space, Some("书虫")).await;
        set.expect("set a nickname");
        let shown = [(&owner, &everywhere[..], "书虫")];
        member.until_named(&shown, None).await;
        let before = member.view(&space);

        for writes in [true, false] {
            member.server_deletes(&everywhere).await;
            assert_eq!(member.joined_rooms().await, []);
            let missed = owner.say_in_each(&view, "周六见").await;
            if writes {
                let chat = &channels[0];
                let text = json!({ "msgtype": "m.text", "body": "我也来" });
                let refused = member.matrix.send_message(chat, "m.room.message", text).await;
                assert_eq!(refused.expect_err("nobody knows the room").kind, ErrorKind::Forbidden);
                assert!(member.engine.come_back(chat).await.expect("come back"));
                let said = member.say(chat, "我也来").await;
                owner.reads(&[(chat.clone(), said)]).await;
            }
            // Soon after it starts, the app compares its rooms with the
            // server's.
            member = member.restart().await;
            member.engine.start().await.expect("start from the archive");
            member
                .until_true("its rooms", async || {
                    let joined = member.joined_rooms().await;
                    everywhere.iter().all(|room| joined.contains(room))
                })
                .await;
            member.reads(&missed).await;
            member.until_named(&shown, None).await;
            assert_eq!(member.view(&space), before);
        }
    });
}

/// Turning applications down. Synapse sends the leave only to the servers
/// in the room, and knocking over federation (MSC2403) leaves the rejection
/// out, so the community's server tells the applicant itself: its service
/// account sends `org.usir.community.application_closed` to every device
/// of the applicant, on any server (#296). Both applicants' apps show the
/// refusal with its reason, and applying again works from both, as does
/// withdrawing the application. A ban reaches the applicant on the other
/// server the same way as a refusal, and shows as the owner's, not the
/// operator's.
#[test]
fn applications_are_turned_down_and_may_be_made_again() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let (community, _) = approval_community(&owner, "名额有限的社群").await;
        let space = community.space_id.clone();
        let local = world.device(&world.first).await;
        let remote = world.device(&world.second).await;
        for applicant in [&local, &remote] {
            applicant
                .engine
                .apply(community.clone(), Some("想一起读书"))
                .await
                .expect("apply");
        }
        owner.until(&space, "both applications", |v| v.applications == 2).await;

        for applicant in [&local, &remote] {
            owner
                .engine
                .reject(&space, &applicant.id, Some("名额满了"))
                .await
                .expect("turn the application down");
        }
        owner.until(&space, "no applications", |v| v.applications == 0).await;
        for applicant in [&local, &remote] {
            let left = owner
                .matrix
                .state(&space, "m.room.member", applicant.id.as_str())
                .await
                .expect("read the membership")
                .expect("the membership");
            assert_eq!(
                (&left["membership"], &left["reason"]),
                (&json!("leave"), &json!("名额满了"))
            );
        }
        for applicant in [&local, &remote] {
            let view = applicant
                .until(&space, "the refusal", |v| v.state == CommunityState::Rejected)
                .await;
            assert_eq!(view.reason.as_deref(), Some("名额满了"));
        }

        for applicant in [&local, &remote] {
            applicant
                .engine
                .apply(community.clone(), Some("再申请一次"))
                .await
                .expect("apply again");
            assert_eq!(applicant.view(&space).state, CommunityState::Applied);
        }
        owner
            .until(&space, "the new applications", |v| v.applications == 2)
            .await;
        let applications = owner.engine.applications(&space).expect("followed");
        assert!(
            applications.iter().all(|a| a.answer.as_deref() == Some("再申请一次")),
            "{applications:?}"
        );

        // Both withdraw, and the owner hears of both: the module on the
        // applicant's server tells the community's server first, which
        // Synapse alone would not (#421).
        for applicant in [&local, &remote] {
            applicant.engine.leave(&space).await.expect("withdraw the application");
            assert_eq!(applicant.view(&space).state, CommunityState::Left);
        }
        owner
            .until(&space, "the applications withdrawn", |v| v.applications == 0)
            .await;
        remote
            .engine
            .apply(community.clone(), Some("还是想加入"))
            .await
            .expect("apply after withdrawing");
        let applied_again = |_: &CommunityView| {
            let applications = owner.engine.applications(&space).expect("followed");
            let [only] = applications.as_slice() else {
                return false;
            };
            only.user_id == remote.id && only.answer.as_deref() == Some("还是想加入")
        };
        owner.until(&space, "the last application", applied_again).await;

        // The owner bans the applicant on the other server.
        owner
            .matrix
            .ban(&space, &remote.id, Some("发广告"))
            .await
            .expect("ban the applicant");
        let view = remote
            .until(&space, "the ban", |v| matches!(v.state, CommunityState::Banned { .. }))
            .await;
        assert_eq!(view.state, CommunityState::Banned { by_operator: false });
        assert_eq!(view.reason.as_deref(), Some("发广告"));
    });
}

/// Where the account stands with a community that it is not in shows on every
/// device of it, with what the community says of itself: that somebody
/// applied on another device, or that the account was invited. The end of an
/// invitation, also by a ban, takes the community off the list again. A
/// phone that logs in later and starts with nothing finds the communities
/// of the account and what still stands: no application that was turned
/// down, though only the community's server told the applicant's devices so.
/// One that starts with a backup from when the account was in shows how
/// that ended, or at least that it did, and does not take the channels of an
/// earlier stay for those that the account is in.
#[test]
fn every_device_shows_where_the_account_stands() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        owner.cross_sign().await;
        owner.takes_global_name("老王").await;
        let name = "几台设备都看得到的社群";
        let (community, _) = approval_community(&owner, name).await;
        let space = community.space_id.clone();
        let shows = |view: &CommunityView, state: CommunityState| {
            assert_eq!(view.name, name);
            assert_eq!(view.join_mode, Some(JoinMode::Approval));
            assert_eq!((&view.community, view.state), (&community, state));
            assert_eq!((view.channels.len(), view.actions.len()), (0, 0));
        };

        for server in [&world.first, &world.second] {
            let invited = |view: &CommunityView| view.state == CommunityState::Invited;
            let phone = world.device(server).await;
            let tablet = world.another_device(&phone).await;
            owner.matrix.invite(&space, &phone.id).await.expect("invite");
            let later = world.another_device(&phone).await;
            for device in [&phone, &tablet, &later] {
                let view = device.until(&space, "the invitation", invited).await;
                shows(&view, CommunityState::Invited);
                let by = view.invited_by.expect("who sent it");
                assert_eq!((&by.user_id, by.display_name.as_deref()), (&owner.id, Some("老王")));
                assert_eq!(device.engine.member(&space, &by.handle), Some(owner.id.clone()));
            }
            tablet.engine.leave(&space).await.expect("decline");
            for device in [&phone, &tablet, &later] {
                let gone = async || device.engine.view(&space).is_none();
                device.until_true("the end of the invitation", gone).await;
            }
        }

        // The other server has nobody in the space, so no ban reaches it.
        let phone = world.device(&world.second).await;
        owner.matrix.invite(&space, &phone.id).await.expect("invite");
        phone
            .until(&space, "the invitation", |v| v.state == CommunityState::Invited)
            .await;
        let listed = async || {
            let members = owner.engine.members(&space).expect("followed");
            members.iter().any(|m| m.invited)
        };
        owner.until_true("the one invited", listed).await;
        owner.engine.ban(&space, &phone.id, None).await.expect("ban");
        let gone = async || phone.engine.view(&space).is_none();
        phone.until_true("the end of the invitation", gone).await;

        // Nor does it hear that an application was turned down.
        let phone = world.device(&world.second).await;
        phone.engine.apply(community.clone(), None).await.expect("apply");
        owner.until(&space, "the application", |v| v.applications == 1).await;
        let reason = Some("名额满了");
        owner.engine.reject(&space, &phone.id, reason).await.expect("reject");
        let refused = |view: &CommunityView| view.state == CommunityState::Rejected;
        let view = phone.until(&space, "the refusal", refused).await;
        assert_eq!(view.reason.as_deref(), reason);
        let later = world.another_device(&phone).await;
        later.step().await;
        assert_eq!(later.engine.view(&space), None);
        // Taking the application back there changed nothing here.
        phone.step().await;
        phone.until(&space, "the refusal", refused).await;
        owner.until(&space, "no application", |v| v.applications == 0).await;

        // The user applies on the phone, and both devices go in with the
        // approval.
        let applied = |view: &CommunityView| view.state == CommunityState::Applied && !view.name.is_empty();
        let phone = world.device(&world.second).await;
        phone.cross_sign().await;
        let tablet = world.another_device(&phone).await;
        phone
            .engine
            .apply(community.clone(), Some("想一起读书"))
            .await
            .expect("apply");
        for device in [&tablet, &phone] {
            let view = device.until(&space, "the application", applied).await;
            shows(&view, CommunityState::Applied);
        }
        owner.until(&space, "the application", |v| v.applications == 1).await;
        let sent = owner.engine.approve(&space, &phone.id, &()).await.expect("approve");
        assert!(sent.stopped.is_none(), "{sent:?}");
        for device in [&tablet, &phone] {
            device.until(&space, "the channels", settled(device)).await;
        }
        let later = world.another_device(&phone).await;
        later.until(&space, "the channels", settled(&later)).await;

        // Out of it since the backup. The server still shows the space to
        // who was removed, but not to who is banned: that comes with the
        // first sync.
        let is_in = async |member: &UserId| {
            let members = owner.engine.members(&space).expect("followed");
            members.iter().any(|m| m.user_id.as_ref() == Some(member) && !m.invited)
        };
        let backup = phone.backup().await;
        let reason = Some("很久没来");
        let removed = CommunityState::Removed { by_operator: false };
        owner
            .until_true("the new member", async || is_in(&phone.id).await)
            .await;
        owner.engine.remove(&space, &phone.id, reason).await.expect("remove");
        phone.until(&space, "the removal", |v| v.state == removed).await;
        let new = world.new_phone(&phone, backup).await;
        for _ in 0..2 {
            let view = new.view(&space);
            assert_eq!((view.state, view.reason.as_deref()), (removed, reason));
            new.step().await;
        }

        let phone = world.device(&world.second).await;
        phone.cross_sign().await;
        approve(&owner, &phone, &community, "也想一起读书").await;
        let backup = phone.backup().await;
        owner
            .until_true("the new member", async || is_in(&phone.id).await)
            .await;
        let reason = Some("发广告");
        owner.engine.ban(&space, &phone.id, reason).await.expect("ban");
        let banned = CommunityState::Banned { by_operator: false };
        let there = phone.until(&space, "the ban", |v| v.state == banned).await;
        let new = world.new_phone(&phone, backup).await;
        let view = new.view(&space);
        assert_eq!((view.state, view.since), (CommunityState::Left, None));
        assert_eq!(view.channels.len(), 3);
        new.step().await;
        let view = new.view(&space);
        assert_eq!((view.state, view.reason.as_deref()), (banned, reason));
        assert_eq!(view.since, there.since);

        // Out of it since, and in again, but only in one of the channels so
        // far: the backup has them from the stay before.
        let phone = world.device(&world.second).await;
        phone.cross_sign().await;
        approve(&owner, &phone, &community, "还想一起读书").await;
        let backup = phone.backup().await;
        owner
            .until_true("the new member", async || is_in(&phone.id).await)
            .await;
        phone.engine.leave(&space).await.expect("leave");
        // The community's server takes an application only from who is out.
        owner.until_true("the leave", async || !is_in(&phone.id).await).await;
        phone.engine.apply(community.clone(), None).await.expect("apply");
        owner.until(&space, "the application", |v| v.applications == 1).await;
        let channel = &there.channels[1];
        assert_eq!(channel.key, "announcements");
        for room in [&space, channel.room.as_ref().expect("its room")] {
            owner.matrix.invite(room, &phone.id).await.expect("invite");
        }
        let accesses =
            |view: &CommunityView| -> Vec<ChannelAccess> { view.channels.iter().map(|c| c.access).collect() };
        let is_in_one = |view: &CommunityView| {
            let accesses = accesses(view).into_iter();
            let is_in = |access: &ChannelAccess| matches!(access, ChannelAccess::Joined { .. });
            let waits = |access: &ChannelAccess| matches!(access, ChannelAccess::Waiting { .. });
            let [joined, waiting] = [accesses.clone().filter(is_in).count(), accesses.filter(waits).count()];
            (joined, waiting) == (1, view.channels.len() - 1)
        };
        phone.until(&space, "the first channel", is_in_one).await;
        let new = world.new_phone(&phone, backup).await;
        new.until(&space, "the first channel", is_in_one).await;
        owner
            .until(&space, "whom the others wait for", |v| {
                v.hints.contains(&Hint::MembersWaiting { count: 1 })
            })
            .await;
        let sent = owner
            .engine
            .complete_invites(&space, std::slice::from_ref(&phone.id), &())
            .await;
        assert_eq!(sent.expect("complete").len(), 1);
        new.until(&space, "the other channels", settled(&new)).await;
    });
}

/// Whether `user` may invite in `room`, as `device` reads its power levels.
async fn may_invite(device: &Device, room: &RoomId, user: &UserId) -> bool {
    let Ok(Some(levels)) = device.matrix.state(room, "m.room.power_levels", "").await else {
        return false;
    };
    let level = levels["users"][user.as_str()].as_i64().unwrap_or(0);
    level >= levels["invite"].as_i64().unwrap_or(0)
}

/// Verification 05's admin who joined later: an admin on another server
/// who got the history with their own invitations hands it on to the next
/// member, here one approved on another device that got no further than
/// the space, who waits on the reconciler's list. Neither app completes on
/// its own what another device started; bob decides to.
#[test]
fn an_admin_who_joined_later_completes_the_invitations_with_the_history() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        owner.cross_sign().await;
        let (community, view) = approval_community(&owner, "后来的管理员").await;
        let space = community.space_id.clone();
        let earlier = owner.say_in_each(&view, "管理员加入之前的消息").await;

        // bob on the other server is approved, then made an admin; the
        // reconciler gives him the admin level in every channel.
        let bob = world.device(&world.second).await;
        bob.cross_sign().await;
        // bob does not read the earlier messages before he hands them on:
        // his device counts the sessions it took from the key bundle as
        // used when it took them.
        approve(&owner, &bob, &community, "想帮忙管理").await;
        owner
            .matrix
            .send_state(
                &space,
                StateEvent::new(ROLES, json!({ "v": 1, "admins": [bob.id.as_str()] })),
            )
            .await
            .expect("make bob an admin");
        let view = bob.until(&space, "the admin role", |v| v.role == Role::Admin).await;
        for room in rooms(&view) {
            bob.until_true("the admin level", async || may_invite(&bob, &room, &bob.id).await)
                .await;
        }

        // carol on the community's server is approved into the space by an
        // app that got no further: her channels wait for an admin's
        // invitations, and the reconciler lists her.
        let carol = world.device(&world.first).await;
        carol.cross_sign().await;
        carol
            .engine
            .apply(community.clone(), Some("朋友介绍的"))
            .await
            .expect("apply");
        owner
            .until(&space, "carol's application", |v| v.applications == 1)
            .await;
        owner
            .matrix
            .invite(&space, &carol.id)
            .await
            .expect("approve into the space only");
        let view = carol
            .until(&space, "the wait for invitations", |v| {
                v.state == CommunityState::Member
                    && default_channels(v)
                    && v.channels
                        .iter()
                        .all(|c| matches!(c.access, ChannelAccess::Waiting { .. }))
            })
            .await;
        for channel in &view.channels {
            let ChannelAccess::Waiting { waiting } = channel.access else {
                unreachable!("checked above");
            };
            match channel.kind {
                ChannelKind::Chat => assert!(matches!(waiting, Waiting::Chat { .. }), "{channel:?}"),
                ChannelKind::Announcement | ChannelKind::Files => assert_eq!(waiting, Waiting::ForAdmin),
            }
        }
        bob.until(&space, "the reconciler's waiting list", |v| {
            v.hints.contains(&Hint::MembersWaiting { count: 1 })
        })
        .await;
        let waiting = bob.engine.waiting(&space).expect("followed");
        assert_eq!(waiting.len(), 1, "{waiting:?}");
        assert_eq!(waiting[0].user_id, carol.id);
        assert_eq!(waiting[0].channels, ["announcements", "files", "general"]);
        assert!(!waiting[0].continued_here);
        assert_eq!(bob.engine.next_deadline(), None, "bob's app waits for him");

        // bob's app completes the invitations, handing on the history he
        // took when he joined.
        let done = bob
            .engine
            .complete_invites(&space, std::slice::from_ref(&carol.id), &())
            .await
            .expect("complete the invitations");
        assert_eq!(done.len(), 1, "{done:?}");
        assert_eq!(done[0].0, carol.id);
        assert!(done[0].1.stopped.is_none(), "{done:?}");
        assert_eq!(done[0].1.invited, ["announcements", "files", "general"]);
        let view = carol.until(&space, "the channel invitations", settled(&carol)).await;
        assert!(full_history(&view), "{view:#?}");
        carol.reads(&earlier).await;
        bob.reads(&earlier).await;
        bob.until(&space, "nobody waiting", |v| {
            !v.hints.iter().any(|h| matches!(h, Hint::MembersWaiting { .. }))
        })
        .await;
    });
}

/// The acceptance test of the plan: the approver's phone sends part of the
/// invitations and loses the network; what did not go out shows on the
/// reconciler's waiting list, and the phone goes on with it when it is back
/// after a restart. The new member on the other server reads the earlier
/// messages of every channel.
#[test]
fn an_approval_cut_off_midway_goes_on_after_a_restart() {
    usir_testkit::block_on(async {
        let world = World::new();
        let mut owner = world.device(&world.first).await;
        owner.cross_sign().await;
        let (community, view) = approval_community(&owner, "断网的审核人").await;
        let space = community.space_id.clone();
        let earlier = owner.say_in_each(&view, "批准之前的消息").await;

        let carol = world.device(&world.second).await;
        carol.cross_sign().await;
        carol
            .engine
            .apply(community.clone(), Some("想一起读书"))
            .await
            .expect("apply across servers");
        owner
            .until(&space, "carol's application", |v| v.applications == 1)
            .await;

        // The network goes after announcements.
        owner.cut_off_after(1).await;
        let sent = owner.engine.approve(&space, &carol.id, &()).await.expect("approve");
        assert_eq!(sent.invited, ["announcements"], "{sent:?}");
        let (key, error) = sent.stopped.expect("stopped");
        assert_eq!((key.as_str(), error.kind), ("files", ErrorKind::Network));
        carol
            .until(&space, "the space and announcements", |v| {
                v.state == CommunityState::Member
                    && default_channels(v)
                    && v.channels.iter().all(|c| match c.kind {
                        ChannelKind::Announcement => {
                            c.access
                                == ChannelAccess::Joined {
                                    history: HistoryAccess::Full,
                                }
                        }
                        _ => matches!(c.access, ChannelAccess::Waiting { .. }),
                    })
            })
            .await;
        owner
            .until(&space, "the reconciler's waiting list", |_| {
                owner.engine.waiting(&space).is_some_and(|w| {
                    w.len() == 1
                        && w[0].user_id == carol.id
                        && w[0].channels == ["files", "general"]
                        && w[0].continued_here
                })
            })
            .await;

        // Back after a restart, the new client has the key rules again. It
        // knows the rooms from its stores: no sync needed.
        let owner = owner.restart().await;
        assert!(!key_rules_set(&owner, &view));
        owner.engine.start().await.expect("start from the archive");
        assert!(key_rules_set(&owner, &owner.view(&space)));
        // And the phone goes on at once.
        let due = owner.engine.next_deadline().expect("invitations to go on with");
        assert!(due <= owner.clock.now());
        owner.engine.tick().await.expect("go on with the invitations");
        let view = carol
            .until(&space, "the rest of the invitations", settled(&carol))
            .await;
        assert!(full_history(&view), "{view:#?}");
        carol.reads(&earlier).await;
        owner
            .until(&space, "nobody waiting", |v| {
                !v.hints.iter().any(|h| matches!(h, Hint::MembersWaiting { .. }))
            })
            .await;
        assert_eq!(owner.engine.next_deadline(), None);
    });
}

impl Device {
    /// The only report that the account sent in `space`.
    fn sent_report(&self, space: &RoomId) -> SentReport {
        let [sent] = <[_; 1]>::try_from(self.engine.sent_reports(space)).expect("one report");
        sent
    }

    /// Syncs until a report has come in for the community `space`, the only
    /// one.
    async fn gets_a_report(&self, space: &RoomId) -> ReceivedReport {
        self.until_true("the report", async || !self.engine.received_reports(space).is_empty())
            .await;
        let [got] = <[_; 1]>::try_from(self.engine.received_reports(space)).expect("one report");
        got
    }
}

/// A member reports a message to the owner and to an admin on the other
/// server. The admin changes phones before the old one saw the report, and
/// gets it on the new one with the next copies, an hour later. Once they
/// confirmed it nothing more goes out, and the copies that the owner's phone
/// finds in the end are one report.
#[test]
fn a_report_reaches_an_admin_who_changed_phones() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        owner.cross_sign().await;
        let (community, view) = approval_community(&owner, "有人捣乱的社群").await;
        let space = &community.space_id;
        let admin = world.device(&world.second).await;
        let mut reporter = world.device(&world.first).await;
        let spammer = world.device(&world.second).await;
        for member in [&admin, &reporter, &spammer] {
            member.cross_sign().await;
            approve(&owner, member, &community, "让我进来").await;
        }
        owner.changes(space, Change::MakeAdmin(admin.id.clone())).await;
        let recovery = RecoverySecret::Key(admin.matrix.generate_recovery_key().expect("a recovery key"));
        admin.matrix.enable_recovery(&recovery).await.expect("secret storage");
        let chat = view.channels.iter().find(|c| c.kind == ChannelKind::Chat);
        let chat = chat.expect("a chat channel");
        let spam = spammer.say(chat.room.as_ref().expect("its room"), "加我赚钱").await;
        let target = ReportTarget::Message(ReportedMessage {
            channel_key: chat.key.clone(),
            event_id: spam,
        });
        let both = [owner.id.clone(), admin.id.clone()];
        reporter
            .until_true("the message, and that the admin is one", async || {
                let to = reporter.engine.report_recipients(space, &target).await;
                to.is_ok_and(|to| to == both)
            })
            .await;

        let sent = reporter
            .engine
            .report(space, &target, ReportReason::Scam, Some("让大家转账"))
            .await
            .expect("report");
        assert_eq!(sent.report.user_id.as_ref(), Some(&spammer.id));
        assert_eq!(sent.state, SentReportState::Pending);
        let how_far = |owners, admins| [(owner.id.clone(), owners), (admin.id.clone(), admins)];
        assert_eq!(sent.recipients, how_far(ReportDelivery::Sent, ReportDelivery::Sent));

        let phone = world.another_device(&admin).await;
        admin.matrix.log_out().await.expect("the old phone is gone");
        phone.matrix.recover(&recovery).await.expect("recover");
        phone.until(space, "the community", |v| v.role == Role::Admin).await;
        let device = phone.matrix.session().expect("logged in").device_id;
        reporter
            .until_true("the admin's new phone", async || {
                let check = reporter.identity.check_contact(&admin.id).await;
                check.expect("ask who the admin is");
                let devices = reporter.matrix.devices(&admin.id).await.expect("their devices");
                devices.iter().any(|d| d.device_id == device && d.signed_by.is_some())
            })
            .await;
        reporter.later(Duration::from_secs(60 * 60)).await;
        reporter.step().await;

        // The new phone has no key for a message from before it.
        let got = phone.gets_a_report(space).await;
        assert_eq!((&got.reporter, &got.report), (&reporter.id, &sent.report));
        assert_eq!((got.reported.as_ref(), got.unconfirmed), (Some(&spammer.id), true));
        reporter
            .until_true("the confirmation", async || {
                reporter.sent_report(space).state == SentReportState::Arrived
            })
            .await;
        let recipients = reporter.sent_report(space).recipients;
        assert_eq!(recipients, how_far(ReportDelivery::Sent, ReportDelivery::Arrived));
        let week = Duration::from_secs(7 * 24 * 60 * 60);
        assert_eq!(
            reporter.engine.next_deadline(),
            Some(sent.report.sent.saturating_add(week))
        );

        let got = owner.gets_a_report(space).await;
        assert_eq!((&got.reporter, &got.report), (&reporter.id, &sent.report));
        assert_eq!((got.reported.as_ref(), got.unconfirmed), (Some(&spammer.id), false));
        reporter
            .until_true("the owner's confirmation", async || {
                let recipients = reporter.sent_report(space).recipients;
                recipients == how_far(ReportDelivery::Arrived, ReportDelivery::Arrived)
            })
            .await;
        owner.step().await;
        assert_eq!(owner.engine.received_reports(space), [got]);
    });
}

/// The large community that the two tests below print figures of: the
/// localpart of its owner, and its space. `python3 tests/e2e/wp2/scale.py ops
/// --members 5000 --keep` makes one; then `USIR_DEV_LARGE_COMMUNITY="<its
/// owner's localpart> <its space>" cargo test --release -p usir-community
/// --features usir-matrix/devserver --test devserver -- --ignored --nocapture
/// <the name of the test>`.
fn large_community() -> (String, RoomId) {
    let large = std::env::var("USIR_DEV_LARGE_COMMUNITY").expect("a large community");
    let (owner, space) = large.split_once(' ').expect("its owner and its space");
    (owner.to_owned(), RoomId::new(space))
}

/// What a community at the limit of its size costs a phone, printed for
/// `docs/status/wp6.md`: the first sync of a new phone, opening the app
/// again, and each message.
#[test]
#[ignore = "prints figures of a community that has to be made first"]
fn what_a_large_community_costs_a_phone() {
    usir_testkit::block_on(async {
        let (owner, space) = large_community();
        let world = World::new();
        let login = world.first.login_as(&owner).await.expect("log in on a new phone");
        let phone = world.new_device(&world.first, login).await;

        let first = measured("the first sync", phone.matrix.sync_once(SYNC_TIMEOUT)).await;
        measured("the engine takes it", phone.takes(&first.expect("sync"))).await;
        let view = phone.until(&space, "the channels", in_every_channel).await;
        let members = measured("the list of the members", async { phone.engine.members(&space) }).await;
        let members = members.expect("followed").len();
        println!(
            "{members} members in {} channels, {}",
            view.channels.len(),
            peak_memory()
        );

        let phone = measured("opening the app again", phone.restart()).await;
        let start = phone.engine.start();
        measured("the engine reads the archive", start).await.expect("start");
        let recall = async { while phone.engine.recall().await.is_some() {} };
        measured("the engine reads the members", recall).await;
        assert_eq!(phone.engine.members(&space).map(|all| all.len()), Some(members));
        phone.until(&space, "the key rules", settled(&phone)).await;

        let general = view.channels.iter().find(|c| c.kind == ChannelKind::Chat);
        let general = general.and_then(|c| c.room.clone()).expect("a channel to talk in");
        for _ in 0..3 {
            phone.say(&general, "大家好").await;
            let sync = measured("a sync with one message", phone.matrix.sync_once(SYNC_TIMEOUT)).await;
            measured("the engine takes it", phone.takes(&sync.expect("sync"))).await;
        }
    });
}

/// How soon the same community shows for somebody on another server, who is
/// the first there to join it, and how soon their phone has all members. To
/// measure it again the server has to forget the rooms (`DELETE
/// /_synapse/admin/v2/rooms/{room_id}` with `purge`): one that still has them
/// from before takes some seconds more for the join itself.
#[test]
#[ignore = "prints figures of a community that has to be made first"]
fn how_soon_a_large_community_shows_on_another_server() {
    usir_testkit::block_on(async {
        let (owner, space) = large_community();
        let world = World::new();
        // It is full, so one of those whom the script let in makes room.
        let leaver = world.first.login_as(&format!("{owner}x0")).await.expect("log in");
        let leaver = world.new_device(&world.first, leaver).await;
        leaver.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
        match leaver.matrix.leave(&space).await {
            // They did so the last time.
            Err(error) if error.kind == ErrorKind::NotFound => {}
            left => left.expect("leave"),
        }

        let community = CommunityRef {
            server_name: leaver.id.server_name().expect("an account").to_owned(),
            space_id: space.clone(),
        };
        let phone = world.device(&world.second).await;
        phone.step().await;
        let joins = async {
            let mut joins = pin!(phone.engine.join(community));
            loop {
                match select(joins.as_mut(), pin!(phone.step())).await {
                    Either::Left((joined, step)) => {
                        step.await;
                        return joined;
                    }
                    Either::Right(((), _)) => {}
                }
            }
        };
        measured("joining it", joins).await.expect("join");
        let view = phone.view(&space);
        assert_eq!(view.state, CommunityState::Member);
        println!("it shows as {} with {} channels", view.name, view.channels.len());
        let members = || phone.engine.members(&space).expect("followed").len();
        let everybody = async {
            while members() < 1000 {
                // The app waits as long for news.
                let items = phone.matrix.sync_once(Duration::from_secs(30)).await;
                phone.takes(&items.expect("sync")).await;
            }
        };
        measured("until it has all members", everybody).await;
        println!("{} members", members());
        phone.engine.leave(&space).await.expect("leave");
    });
}

/// Prints how long `step` took, and how much of that this process worked: it
/// waits for the server for the rest.
#[allow(clippy::disallowed_methods, reason = "it measures real time")]
async fn measured<T>(what: &str, step: impl Future<Output = T>) -> T {
    let (began, before) = (std::time::Instant::now(), worked());
    let outcome = step.await;
    let (took, work) = (began.elapsed(), worked().saturating_sub(before));
    println!("{what:<30} {took:>10.1?}, of which {work:>10.1?} of work");
    outcome
}

/// The processor time that all threads of this process have had.
fn worked() -> Duration {
    let threads = std::fs::read_dir("/proc/self/task").expect("the threads of this process");
    let of_each = threads.flatten().map(|thread| {
        let times = std::fs::read_to_string(thread.path().join("schedstat")).unwrap_or_default();
        times.split(' ').next().and_then(|ns| ns.parse().ok()).unwrap_or(0)
    });
    Duration::from_nanos(of_each.sum())
}

/// The most memory that this process had so far.
fn peak_memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").expect("the state of this process");
    let peak = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    format!("{} of memory at most", peak.expect("the memory").trim())
}
