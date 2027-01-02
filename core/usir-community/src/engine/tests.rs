// SPDX-License-Identifier: AGPL-3.0-only

//! The engine against the in-memory homeserver of `usir-testkit`. The tests
//! set a community up the way WP2's reconciler does (ADR 0002): the service
//! account creates the space and the channels, writes the status, joins the
//! members of its own server and invites the founders on other servers.
//! `FakeMatrix` has no federation, so a member "on another server" is one
//! whose community reference names another server than the member's.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

use async_trait::async_trait;
use futures::future::BoxFuture;
use futures::stream::BoxStream;
use futures::{FutureExt, StreamExt};
use serde_json::json;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::clock::ManualClock;
use usir_testkit::identity::{FakeIdentity, FakeIdentityNetwork};
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::platform::SeededRng;
use usir_testkit::server_api::{FakeServer, FakeServerApi};
use usir_types::identity::IdentityEvent;
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceTarget, EventEncryption, KeyRule, KeyRuleAlert, Member as RoomMember, Session,
    StateEvent, SyncPosition, ToDeviceReport,
};
use usir_types::room_creation::PROVABLE_VERSION;
use usir_types::server_api::{CommunityMedia, CommunityPreview, NewCommunity, Reachability, ServerAddress};
use usir_types::{
    CryptoGateway, DeviceId, EventId, JoinMode, MasterKey, MatrixGateway, RoomCreation, RoomId, Timestamp, UserId,
};

use super::*;
use crate::events::{ChannelKind, JoinLimit};
use crate::flows::Progress;
use crate::flows::tests::Recorder;
use crate::invites::CHAT_FALLBACK_AFTER;
use crate::roles::Role;
use crate::view::{CommunityState, Hint, HistoryAccess, SinceJoinedReason};

mod again;
mod comeback;
mod forget;
mod frozen;
mod gone;
mod identity;
mod manage;
mod members;
mod operator;
mod origin;
mod outside;
mod outsiders;
mod people;
mod pictures;
mod pins;
mod profile;
mod protocol;
mod random;
mod recipients;
mod records;
mod reports;
mod server;
mod start;
mod tasks;

const SERVER: &str = "hs1.usir.test";
const ELSEWHERE: &str = "hs2.usir.test";

/// Key, name, kind and order of the channels, in the channel list's order.
const CHANNELS: [(&str, &str, &str, u32); 4] = [
    ("general", "综合", "chat", 0),
    ("announcements", "群公告", "announcement", 1),
    ("files", "群文件", "files", 2),
    ("talk", "闲聊", "chat", 3),
];

fn user(localpart: &str) -> UserId {
    UserId::new(format!("@{localpart}:{SERVER}"))
}

fn channel_list(channels: &[(&str, &str, &str, u32)]) -> serde_json::Value {
    let channels: Vec<_> = channels
        .iter()
        .map(|(key, name, kind, order)| json!({ "key": key, "name": name, "kind": kind, "order": order }))
        .collect();
    json!({ "v": 1, "channels": channels })
}

/// What the creation event of a room has that was created as `origin` says
/// ([`events::ORIGIN_FIELD`]).
fn created_as(origin: Value) -> serde_json::Map<String, Value> {
    [(events::ORIGIN_FIELD.to_owned(), origin)].into_iter().collect()
}

/// One community on the fake server, with its service account and owner.
struct Community {
    server: FakeMatrix,
    /// The server modules, and what they were asked.
    modules: FakeServer,
    script: Arc<Script>,
    /// The profiles and secret storages of its accounts.
    identities: FakeIdentityNetwork,
    clock: Arc<ManualClock>,
    service: FakeMatrixClient,
    owner: FakeMatrixClient,
    space: RoomId,
    /// Channel key to room.
    rooms: BTreeMap<String, RoomId>,
    /// Whether the server shows new channels as encrypted.
    encrypted: bool,
    /// Whether they are created in an encrypted community.
    created_encrypted: bool,
    /// How often the reconciler has written its status.
    statuses: AtomicU32,
}

/// The settings of a community of [`Community::new`] with this join mode.
fn settings(mode: &str) -> StateEvent {
    StateEvent::new(
        events::SETTINGS,
        json!({
            "v": 1, "owner": user("owner"), "join_mode": mode, "retention_days": 90,
            "history_visible": true, "file_uploaders": "members",
        }),
    )
}

/// The same for a community that asks for approval, whose new members do not
/// see the earlier messages of the chat channels.
fn settings_without_history() -> StateEvent {
    let mut settings = settings("approval");
    settings.content["history_visible"] = json!(false);
    settings
}

impl Community {
    /// `mode`: `open` or `approval`.
    async fn new(mode: &str) -> Self {
        let clock = Arc::new(ManualClock::new(ManualClock::DEFAULT_START));
        let server = FakeMatrix::with_clock(SERVER, clock.clone());
        Self::on(server, clock, mode).await
    }

    /// The same on a server there is already.
    async fn on(server: FakeMatrix, clock: Arc<ManualClock>, mode: &str) -> Self {
        Self::by("usir-service", server, clock, mode).await
    }

    /// A community that asks for approval, on a server that hides from its
    /// members that the channels are encrypted. It did not create them so
    /// either.
    async fn hiding_its_encryption() -> Self {
        Self::shown_open("approval", false).await
    }

    /// A community with this join mode whose channels the server shows as
    /// not encrypted. `created`: whether its rooms were created in an
    /// encrypted one.
    async fn shown_open(mode: &str, created: bool) -> Self {
        let clock = Arc::new(ManualClock::new(ManualClock::DEFAULT_START));
        let server = FakeMatrix::with_clock(SERVER, clock.clone());
        Self::made("usir-service", server, clock, mode, [created, false]).await
    }

    /// The same as [`Self::on`] with another service account, which stands
    /// for a community on another server.
    async fn by(service_account: &str, server: FakeMatrix, clock: Arc<ManualClock>, mode: &str) -> Self {
        Self::made(service_account, server, clock, mode, [mode != "open"; 2]).await
    }

    /// `encrypted`: whether its rooms are created in an encrypted community,
    /// and whether the server shows the channels as encrypted.
    async fn made(
        service_account: &str,
        server: FakeMatrix,
        clock: Arc<ManualClock>,
        mode: &str,
        [created_encrypted, encrypted]: [bool; 2],
    ) -> Self {
        let service = server.logged_in_client(service_account).await;
        let owner = server.logged_in_client("owner").await;
        let space = service
            .create_room(CreateRoom {
                encrypted: false,
                name: Some("读书会".into()),
                initial_state: vec![
                    StateEvent::new(
                        "m.room.join_rules",
                        json!({ "join_rule": if mode == "open" { "public" } else { "knock" } }),
                    ),
                    StateEvent::new(
                        "m.room.power_levels",
                        json!({
                            "users": { user(service_account).as_str(): 100, user("owner").as_str(): 90 },
                            "users_default": 0, "kick": 50, "ban": 50, "invite": 50,
                        }),
                    ),
                    settings(mode),
                    StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [] })),
                    StateEvent::new(events::CHANNELS, channel_list(&CHANNELS)),
                ],
                creation_content: created_as(json!({ "v": 1, "encrypted": created_encrypted })),
                ..CreateRoom::default()
            })
            .await
            .unwrap();
        server.force_join(&space, &user("owner")).unwrap();
        let mut community = Self {
            modules: FakeServer::new(&server),
            script: Arc::default(),
            server,
            identities: FakeIdentityNetwork::new(),
            clock,
            service,
            owner,
            space,
            rooms: BTreeMap::new(),
            encrypted,
            created_encrypted,
            statuses: AtomicU32::new(0),
        };
        for (key, ..) in CHANNELS {
            community.create_channel(key).await;
        }
        community.write_status(&[]).await;
        community
    }

    /// The service account creates a channel room, restricted to the
    /// space's members; the owner joins it as a founder.
    async fn create_channel(&mut self, key: &str) -> RoomId {
        let room = self.channel_by(&self.service, self.origin_of(key)).await;
        self.rooms.insert(key.to_owned(), room.clone());
        room
    }

    /// What the service account creates the channel `key` as.
    fn origin_of(&self, key: &str) -> Value {
        let listed = CHANNELS.iter().find(|(k, ..)| *k == key);
        let kind = listed.map_or("chat", |(_, _, kind, _)| *kind);
        json!({ "v": 1, "space_id": self.space, "key": key, "kind": kind, "encrypted": self.created_encrypted })
    }

    /// A room for the members of the space with the owner in it, which
    /// `creator` creates as `origin` says and which says the same of itself.
    async fn channel_by(&self, creator: &FakeMatrixClient, origin: Value) -> RoomId {
        let allow = json!([{ "type": "m.room_membership", "room_id": self.space }]);
        let room = creator
            .create_room(CreateRoom {
                encrypted: self.encrypted,
                name: origin["key"].as_str().map(ToOwned::to_owned),
                initial_state: vec![
                    StateEvent::new(
                        "m.room.join_rules",
                        json!({ "join_rule": "restricted", "allow": allow }),
                    ),
                    StateEvent::new(events::CHANNEL_MARKER, origin.clone()),
                ],
                creation_content: created_as(origin),
                ..CreateRoom::default()
            })
            .await
            .unwrap();
        self.server.force_join(&room, &user("owner")).unwrap();
        room
    }

    /// From now on the server shows `room` as created by `creator` as
    /// `origin` says, which is not what the ID of the room stands for.
    fn show_as_created(&self, room: &RoomId, creator: &UserId, origin: Value) {
        let mut content = created_as(origin);
        content.insert("room_version".to_owned(), json!(PROVABLE_VERSION));
        self.server.show_creation(room, creator, content.into()).unwrap();
    }

    /// The reconciler's status: the channel rooms and who waits for
    /// invitations (account, since, channel keys). Each time it has seen to
    /// something else, which is none of what the members have asked for.
    async fn write_status(&self, waiting: &[(&UserId, Timestamp, &[&str])]) {
        let pending: Vec<_> = waiting
            .iter()
            .map(|(u, since, keys)| json!({ "user_id": u, "since_ts": since.as_millis(), "channels": keys }))
            .collect();
        let channels: serde_json::Map<String, serde_json::Value> =
            self.rooms.iter().map(|(k, r)| (k.clone(), json!(r))).collect();
        let processed = format!("$processed {}", self.statuses.fetch_add(1, Ordering::SeqCst));
        self.service
            .send_state(
                &self.space,
                StateEvent::new(
                    events::STATUS,
                    json!({
                        "v": 1, "processed_event_id": processed, "channels": channels, "rejected": [],
                        "pending_invites": pending, "pending_total": pending.len(),
                    }),
                ),
            )
            .await
            .unwrap();
    }

    /// So many wait that the status names none of those here.
    async fn write_status_of_too_many(&self) {
        let mut status = self
            .service
            .state(&self.space, events::STATUS, "")
            .await
            .unwrap()
            .unwrap();
        status["pending_invites"] = json!([]);
        status["pending_total"] = json!(101);
        let event = StateEvent::new(events::STATUS, status);
        self.service.send_state(&self.space, event).await.unwrap();
    }

    /// The server shows these settings from now on.
    async fn show_settings(&self, settings: StateEvent) {
        self.service.send_state(&self.space, settings).await.unwrap();
    }

    /// The community as a link on this server names it.
    fn here(&self) -> CommunityRef {
        CommunityRef {
            server_name: SERVER.into(),
            space_id: self.space.clone(),
        }
    }

    /// The same community as seen from an account on another server.
    fn elsewhere(&self) -> CommunityRef {
        CommunityRef {
            server_name: ELSEWHERE.into(),
            space_id: self.space.clone(),
        }
    }

    fn room(&self, key: &str) -> &RoomId {
        &self.rooms[key]
    }

    /// The rule of its channels while they are encrypted.
    fn encrypted_rule(&self) -> Option<KeyRule> {
        let space = self.space.clone();
        Some(KeyRule::Community { space })
    }

    /// [`Member::rules`] while they are encrypted.
    fn encrypted_rules(&self) -> [Option<KeyRule>; 4] {
        std::array::from_fn(|_| self.encrypted_rule())
    }

    /// The reconciler joins a member of its own server to every channel.
    fn reconcile_join(&self, member: &UserId) {
        for room in self.rooms.values() {
            self.server.force_join(room, member).unwrap();
        }
    }

    async fn member(&self, localpart: &str) -> Member {
        let client = self.server.logged_in_client(localpart).await;
        Member::new(self, client, Arc::new(MemoryArchive::new()), user(localpart))
    }

    /// The server shows `room` as the channel `key`, whoever made it.
    async fn show_as_channel(&mut self, key: &str, room: &RoomId) {
        self.rooms.insert(key.to_owned(), room.clone());
        self.write_status(&[]).await;
    }

    /// A direct chat that `member` started with `localpart`, with the rule
    /// WP5 sets for it.
    async fn direct_chat(&self, member: &Member, localpart: &str) -> (RoomId, KeyRule) {
        let peer = self.server.logged_in_client(localpart).await;
        peer.bootstrap_cross_signing().await.unwrap();
        let room = member
            .client
            .create_room(CreateRoom {
                invite: vec![user(localpart)],
                is_direct: true,
                ..CreateRoom::default()
            })
            .await
            .unwrap();
        peer.join(&room).await.unwrap();
        member.settle().await;
        let rule = KeyRule::Direct {
            peer: user(localpart),
            master_key: peer.own_cross_signing().await.unwrap().master_key.unwrap(),
        };
        member.client.set_key_rule(&room, rule.clone()).await.unwrap();
        (room, rule)
    }

    /// A member who applied, was let in and is in every channel.
    async fn insider(&self, localpart: &str) -> Member {
        let member = self.member(localpart).await;
        member.engine.apply(self.here(), None).await.unwrap();
        self.owner.invite(&self.space, &member.id).await.unwrap();
        member.settle().await;
        for (key, ..) in CHANNELS {
            self.owner.invite(self.room(key), &member.id).await.unwrap();
        }
        member.settle().await;
        assert_eq!(member.rules(self), self.encrypted_rules());
        member
    }

    /// The owner's app on the owner's device, ready for history invites:
    /// cross-signing set up and the community followed.
    async fn owner_app(&self) -> Member {
        self.owner.bootstrap_cross_signing().await.unwrap();
        let owner = Member::new(self, self.owner.clone(), Arc::new(MemoryArchive::new()), user("owner"));
        owner.engine.adopt(self.here()).await.unwrap();
        owner.settle().await;
        owner
    }

    /// The owner's app on a [`Flaky`] device, ready for history invites,
    /// with the knobs of the device.
    async fn owner_app_flaky(&self) -> (Member, Knobs) {
        let (owner, knobs) = self.flaky_admin(self.owner.clone(), "owner").await;
        owner.engine.adopt(self.here()).await.unwrap();
        owner.settle().await;
        (owner, knobs)
    }

    /// The app of `localpart` on a [`Flaky`] device of `client`, with
    /// cross-signing set up.
    async fn flaky_admin(&self, client: FakeMatrixClient, localpart: &str) -> (Member, Knobs) {
        client.bootstrap_cross_signing().await.unwrap();
        let knobs = Knobs::default();
        let client = Flaky {
            inner: client,
            knobs: knobs.clone(),
        };
        let member = Member::new(self, client, Arc::new(MemoryArchive::new()), user(localpart));
        (member, knobs)
    }

    /// A member with cross-signing, whose device history invites reach.
    async fn cross_signed_member(&self, localpart: &str) -> Member {
        let client = self.server.logged_in_client(localpart).await;
        client.bootstrap_cross_signing().await.unwrap();
        Member::new(self, client, Arc::new(MemoryArchive::new()), user(localpart))
    }

    /// A new member who applied and whom `approver`'s app approved.
    async fn approved(&self, approver: &Member, localpart: &str) -> Member {
        let member = self.cross_signed_member(localpart).await;
        member.engine.apply(self.here(), Some("想一起读书")).await.unwrap();
        approver.settle().await;
        let sent = approver.engine.approve(&self.space, &member.id, &()).await.unwrap();
        assert_eq!(sent.stopped, None);
        member.settle().await;
        member
    }

    /// A member whose joins fail as the knobs say.
    async fn flaky_member(&self, localpart: &str) -> (Member, Knobs) {
        let knobs = Knobs::default();
        let client = Flaky {
            inner: self.server.logged_in_client(localpart).await,
            knobs: knobs.clone(),
        };
        let member = Member::new(self, client, Arc::new(MemoryArchive::new()), user(localpart));
        (member, knobs)
    }
}

impl Engine {
    /// What the app does when it starts: [`Self::start`], [`Self::recall`],
    /// and the first of what is due then.
    async fn begin(&self) -> Result<Vec<Update>> {
        let mut updates = self.start().await?;
        while let Some(more) = self.recall().await {
            updates.extend(more);
        }
        self.catch_up_all(self.clock.now(), &mut updates).await?;
        Ok(updates)
    }
}

/// One member's device with its engine.
struct Member {
    client: Arc<dyn MatrixGateway>,
    identity: Arc<FakeIdentity>,
    contacts: Arc<Contacts>,
    archive: Arc<MemoryArchive>,
    engine: Engine,
    id: UserId,
}

/// What the direct chats of a device know people by, as the engine of WP5
/// answers.
struct Contacts {
    registered: std::sync::Mutex<BTreeMap<UserId, Registered>>,
    blocked: std::sync::Mutex<BTreeSet<UserId>>,
    /// What the user confirms comes to them so.
    events: std::sync::Mutex<BoxStream<'static, IdentityEvent>>,
    /// They cannot be asked.
    broken: AtomicBool,
    /// Their answer does not come while set.
    stuck: AtomicBool,
}

impl Contacts {
    fn new(identity: &FakeIdentity) -> Arc<Self> {
        Arc::new(Self {
            registered: std::sync::Mutex::default(),
            blocked: std::sync::Mutex::default(),
            events: std::sync::Mutex::new(identity.subscribe()),
            broken: AtomicBool::new(false),
            stuck: AtomicBool::new(false),
        })
    }

    /// From now on they know `user` so, until the user confirms another
    /// master key.
    fn say(&self, user: &UserId, registered: Registered) {
        self.take_in();
        self.registered.lock().unwrap().insert(user.clone(), registered);
    }

    /// The user blocks `user`.
    fn block(&self, user: &UserId) {
        self.blocked.lock().unwrap().insert(user.clone());
    }

    fn take_in(&self) {
        let mut events = self.events.lock().unwrap();
        while let Some(Some(event)) = events.next().now_or_never() {
            if let IdentityEvent::ContactConfirmed {
                user_id, master_key, ..
            } = event
            {
                let mut registered = self.registered.lock().unwrap();
                registered.insert(user_id, Registered::Key(master_key));
            }
        }
    }
}

#[async_trait]
impl DirectContacts for Contacts {
    async fn registered(&self, user: &UserId) -> usir_types::Result<Registered> {
        while self.stuck.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        if self.broken.load(Ordering::SeqCst) {
            return Err(UsirError::closed("the direct chats have ended"));
        }
        self.take_in();
        let registered = self.registered.lock().unwrap();
        Ok(registered.get(user).cloned().unwrap_or(Registered::Nothing))
    }

    async fn blocked(&self, user: &UserId) -> usir_types::Result<bool> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(UsirError::closed("the direct chats have ended"));
        }
        Ok(self.blocked.lock().unwrap().contains(user))
    }
}

/// What a device has of the server modules.
struct Modules {
    inner: FakeServerApi,
    script: Arc<Script>,
    /// The account of the device.
    id: UserId,
    /// Sees the rooms as the server has them.
    service: FakeMatrixClient,
    clock: Arc<ManualClock>,
}

/// What the server modules were asked to do, and what goes wrong with it.
#[derive(Default)]
struct Script {
    /// The numbers under which they were to create communities.
    requests: std::sync::Mutex<Vec<String>>,
    /// How the next of these requests fail, the first one first. With
    /// `true` the server does what it was asked all the same.
    failures: std::sync::Mutex<VecDeque<(bool, UsirError)>>,
    /// How often they were asked for something else.
    questions: AtomicU32,
    /// What a community shows does not come while set.
    stuck: AtomicBool,
    /// The pictures that they have.
    uploads: pictures::Uploads,
}

#[async_trait]
impl ServerApi for Modules {
    fn address(&self) -> &ServerAddress {
        self.inner.address()
    }

    fn server_time(&self) -> Option<Timestamp> {
        self.inner.server_time()
    }

    async fn create_community(&self, new: &NewCommunity, request_id: &str) -> usir_types::Result<CommunityRef> {
        self.script.requests.lock().unwrap().push(request_id.to_owned());
        let failure = self.script.failures.lock().unwrap().pop_front();
        if let Some((done, error)) = failure {
            if done {
                self.inner.create_community(new, request_id).await?;
            }
            return Err(error);
        }
        self.inner.create_community(new, request_id).await
    }

    async fn preview_community(&self, community: &CommunityRef) -> usir_types::Result<CommunityPreview> {
        self.script.questions.fetch_add(1, Ordering::SeqCst);
        while self.script.stuck.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        self.inner.preview_community(community).await
    }

    async fn community_media(
        &self,
        community: &CommunityRef,
        cursor: Option<&str>,
    ) -> usir_types::Result<CommunityMedia> {
        self.script.questions.fetch_add(1, Ordering::SeqCst);
        let page = self.inner.community_media(community, cursor).await?;
        self.script.uploads.list(page)
    }

    async fn confirm_media(&self, claim_id: &str, shown_by: Option<(&RoomId, &EventId)>) -> usir_types::Result<()> {
        self.script.uploads.confirm(self, claim_id, shown_by).await
    }

    async fn release_media(&self, claim_id: &str) -> usir_types::Result<()> {
        self.script.uploads.release(claim_id)
    }

    async fn server_reachability(&self, server_name: &str) -> usir_types::Result<Reachability> {
        self.script.questions.fetch_add(1, Ordering::SeqCst);
        self.inner.server_reachability(server_name).await
    }
}

/// A device of the fake server, with what it checks identities with: the
/// client itself, also where a [`Flaky`] one stands in front of it.
trait Device: MatrixGateway + 'static {
    fn client(&self) -> FakeMatrixClient;
}

impl Device for FakeMatrixClient {
    fn client(&self) -> FakeMatrixClient {
        self.clone()
    }
}

impl Device for Flaky {
    fn client(&self) -> FakeMatrixClient {
        self.inner.clone()
    }
}

impl Member {
    fn new(community: &Community, device: impl Device, archive: Arc<MemoryArchive>, id: UserId) -> Self {
        let identity = FakeIdentity::new(
            &community.identities,
            Arc::new(device.client()),
            community.clock.clone(),
            Arc::new(SeededRng::new(8)),
        );
        let contacts = Contacts::new(&identity);
        Self::knowing(community, device, Arc::new(identity), contacts, archive, id)
    }

    /// The same with what the device knows of others.
    fn knowing(
        community: &Community,
        device: impl Device,
        identity: Arc<FakeIdentity>,
        contacts: Arc<Contacts>,
        archive: Arc<MemoryArchive>,
        id: UserId,
    ) -> Self {
        let token = device.client().session().map(|session| session.access_token);
        let modules = Modules {
            inner: community.modules.api(token.as_deref()),
            script: community.script.clone(),
            id: id.clone(),
            service: community.service.clone(),
            clock: community.clock.clone(),
        };
        let client: Arc<dyn MatrixGateway> = Arc::new(device);
        let parts = Parts {
            matrix: client.clone(),
            server: Arc::new(modules),
            identity: identity.clone(),
            contacts: contacts.clone(),
            archive: archive.clone(),
            clock: community.clock.clone(),
            rng: Arc::new(SeededRng::new(7)),
        };
        let engine = Engine::new(parts, id.clone());
        Self {
            client,
            identity,
            contacts,
            archive,
            engine,
            id,
        }
    }

    /// Syncs and hands every item to the engine until the server has
    /// nothing more; the engine's own joins bring further items.
    async fn settle(&self) -> Vec<Update> {
        let mut updates = Vec::new();
        for _ in 0..10 {
            let mut items = self.client.sync_once(Duration::ZERO).await.unwrap();
            if items.is_empty() {
                return updates;
            }
            sort_by_room(&mut items, &self.id);
            for item in &items {
                updates.extend(self.engine.handle(item).await.unwrap());
            }
            self.client.taken(self.client.position()).await.unwrap();
        }
        panic!("the sync never settled");
    }

    /// What the app hears that calls without updates did to `community`: it
    /// makes the next one at once.
    async fn hears_at_once(&self, community: &Community) -> bool {
        let is_due = self
            .engine
            .next_deadline()
            .is_some_and(|at| at <= community.clock.now());
        is_due && changed(&self.engine.tick().await.unwrap(), &community.space)
    }

    /// Joins the community from another server. No invitation to its
    /// channels comes, and the app joins them on its own.
    async fn join_uninvited(&self, community: &Community) {
        self.engine.join(community.elsewhere()).await.unwrap();
        self.stay_uninvited(community).await;
    }

    /// No invitation comes in the time that the app waits for one, whether
    /// or not the channels let it in then.
    async fn stay_uninvited(&self, community: &Community) {
        community.clock.advance(INVITED_WITHIN);
        with_time(&community.clock, self.engine.tick()).await.unwrap();
    }

    /// The same device after a restart: a new client on the same session
    /// (no key rules yet) and a new engine on the same archive.
    async fn restart(&self, community: &Community) -> Member {
        self.restart_flaky(community, &Knobs::default()).await
    }

    /// The same for a [`Flaky`] device.
    async fn restart_flaky(&self, community: &Community, knobs: &Knobs) -> Member {
        let client = community.server.client();
        client.restore_session(self.client.session().unwrap()).await.unwrap();
        let client = Flaky {
            inner: client,
            knobs: knobs.clone(),
        };
        Member::knowing(
            community,
            client,
            self.identity.clone(),
            self.contacts.clone(),
            self.archive.clone(),
            self.id.clone(),
        )
    }

    fn view(&self, community: &Community) -> CommunityView {
        self.engine.view(&community.space).expect("followed")
    }

    fn access(&self, community: &Community, key: &str) -> ChannelAccess {
        self.view(community)
            .channels
            .into_iter()
            .find(|c| c.key == key)
            .expect("listed")
            .access
    }

    fn rule(&self, community: &Community, key: &str) -> Option<KeyRule> {
        self.client.key_rule(community.room(key))
    }

    /// The key rules of all [`CHANNELS`], in that order.
    fn rules(&self, community: &Community) -> [Option<KeyRule>; 4] {
        CHANNELS.map(|(key, ..)| self.rule(community, key))
    }

    /// Whether the app shows the community as encrypted.
    fn shown_encrypted(&self, community: &Community) -> bool {
        let hints = self.view(community).hints;
        let encrypted = hints.contains(&Hint::Encryption { encrypted: true });
        assert_ne!(encrypted, hints.contains(&Hint::Encryption { encrypted: false }));
        encrypted
    }
}

/// Puts what a sync brought in the order of a server's answer: the rooms the
/// account is in, then those it left, then the invitations and the
/// applications. Only what happened in one room is in the order in which it
/// did.
fn sort_by_room(items: &mut [SyncItem], me: &UserId) {
    let mut left = BTreeSet::new();
    for item in items.iter() {
        if let SyncItem::State(e) | SyncItem::Timeline(e) = item
            && e.event_type == "m.room.member"
            && e.state_key.as_deref() == Some(me.as_str())
        {
            match membership(&e.content) {
                Some(Membership::Leave | Membership::Ban) => left.insert(e.room_id.clone()),
                _ => left.remove(&e.room_id),
            };
        }
    }
    let of = |room: &RoomId| (u8::from(left.contains(room)), Some(room.clone()));
    items.sort_by_key(|item| match item {
        SyncItem::Gap { room_id, .. } | SyncItem::RoomAccountData { room_id, .. } => of(room_id),
        SyncItem::Members { .. } => (8, None),
        SyncItem::State(e) | SyncItem::Timeline(e) => of(&e.room_id),
        SyncItem::Invited { room_id, .. } => (2, Some(room_id.clone())),
        SyncItem::Knocked { room_id } => (3, Some(room_id.clone())),
        SyncItem::ToDevice(_) => (4, None),
        SyncItem::Gone { .. } => (5, None),
        SyncItem::KeyRuleAlert(_) => (6, None),
        SyncItem::OwnDevices | SyncItem::PushRules | SyncItem::PeerDevices { .. } => (7, None),
    });
}

/// [`Member::rules`] of an open community, and before the engine starts.
const OPEN: [Option<KeyRule>; 4] = [const { Some(KeyRule::Unencrypted) }; 4];
const UNSET: [Option<KeyRule>; 4] = [const { None }; 4];

/// What a test turns on a [`Flaky`] device, and what the device counts.
#[derive(Clone)]
struct Knobs {
    /// Joins that fail with a network error, counting down.
    joins_to_fail: Arc<AtomicU32>,
    /// Joins that the account's server refuses because it is in as many
    /// communities as it may be, counting down.
    joins_over_limit: Arc<AtomicU32>,
    /// Leaves that fail with a network error, counting down.
    leaves_to_fail: Arc<AtomicU32>,
    /// Rooms that the device leaves before it loses the network for that,
    /// counting down; `u32::MAX`: it keeps it.
    leaves_until_offline: Arc<AtomicU32>,
    /// Removals that fail with a network error, counting down.
    kicks_to_fail: Arc<AtomicU32>,
    /// The service account that takes the member out of the space when the
    /// app comes to the first channel, as for a join over a limit.
    undoes_join: Arc<std::sync::Mutex<Option<(FakeMatrixClient, RoomId)>>>,
    /// The channel whose server has not heard yet, at the next join, that
    /// the member is in the space again, while this device's last sync still
    /// has how they left it before.
    not_heard_yet: Arc<std::sync::Mutex<Option<RoomId>>>,
    /// Rooms whose server has not heard that the member is in the space:
    /// they refuse them.
    unheard_of: Arc<std::sync::Mutex<BTreeSet<RoomId>>>,
    /// The device's last sync is from before the join.
    behind: Arc<AtomicBool>,
    /// Joins by the join rule tried.
    joins_tried: Arc<AtomicU32>,
    /// The servers to ask that the device named for each invitation that it
    /// accepted.
    accepted_via: Arc<std::sync::Mutex<Vec<Vec<String>>>>,
    /// Invitations without history that the server answers with a rate
    /// limit of [`LIMIT`], counting down.
    invites_limited: Arc<AtomicU32>,
    /// The server's answer to an invitation without history does not come
    /// while set, although the invitation went out.
    invites_unanswered: Arc<AtomicBool>,
    /// Invitations without history that the server refuses because the
    /// community is full, counting down.
    invites_over_limit: Arc<AtomicU32>,
    /// History invites the server refuses over the account's daily budget
    /// of system files (413 `M_TOO_LARGE`), counting down.
    bundles_to_fail: Arc<AtomicU32>,
    /// History invites that the server answers with a rate limit of
    /// [`LIMIT`], counting down.
    limited: Arc<AtomicU32>,
    /// History invites that still go out before the device loses the
    /// network, counting down; `u32::MAX`: it keeps it.
    history_until_offline: Arc<AtomicU32>,
    /// History invites for which the server names another master key than
    /// for a check of who the account is, counting down.
    other_keys: Arc<AtomicU32>,
    /// History invites tried.
    history_tries: Arc<AtomicU32>,
    /// History invites that went out.
    history_invites: Arc<AtomicU32>,
    /// The server does not answer when asked for the state or the members of
    /// a room, and leaves state out of its syncs, also for a room just
    /// joined.
    state_unreadable: Arc<AtomicBool>,
    /// The server's answer about the whole state of a room does not come
    /// while set.
    states_unanswered: Arc<AtomicBool>,
    /// What the server's next answer about the whole state of a room waits
    /// for.
    state_waits_for: Arc<std::sync::Mutex<Option<BoxFuture<'static, ()>>>>,
    /// The device does not have the members of any room while set, and the
    /// server's answer about all of them does not come.
    members_unanswered: Arc<AtomicBool>,
    /// Nor does its answer about one of them.
    member_unanswered: Arc<AtomicBool>,
    /// The rooms that the device asked the server for the whole state of, in
    /// order.
    states_read: Arc<std::sync::Mutex<Vec<RoomId>>>,
    /// The state of the space that the device has from its last sync, by
    /// event type, where the server has a newer one ([`Knobs::hold`]).
    held: Arc<std::sync::Mutex<BTreeMap<String, Value>>>,
    /// The device does not know yet how or by whom a room was created, as
    /// before the sync after a knock or a join.
    creator_unknown: Arc<AtomicBool>,
    /// Who the device is told created every room, as stripped state from a
    /// dishonest server could say.
    creator: Arc<std::sync::Mutex<Option<UserId>>>,
    /// The error that `room_creation` fails with while set.
    room_creation_error: Arc<std::sync::Mutex<Option<UsirError>>>,
    /// The servers do not say of an invitation to a channel that it is one.
    unmarked: Arc<AtomicBool>,
    /// The event types that the device cannot read in its own store, which
    /// fails.
    unreadable: Arc<std::sync::Mutex<BTreeSet<&'static str>>>,
    /// The rooms of which the device cannot read whether the account is in
    /// there, for the same reason.
    own_unreadable: Arc<std::sync::Mutex<BTreeSet<RoomId>>>,
    /// The event types whose newest events no sync has brought yet: the device
    /// has none of them.
    unsynced: Arc<std::sync::Mutex<BTreeSet<&'static str>>>,
    /// What comes of the state events that the device sends.
    states_sent: Arc<Replies>,
    /// Names set in rooms that go through before the device loses the
    /// network for them, counting down; `u32::MAX`: it keeps it.
    names_until_offline: Arc<AtomicU32>,
    /// The device has no network for account data.
    account_data_offline: Arc<AtomicBool>,
    /// Rooms of which no sync brings the member events any more, and what
    /// the device has for the account's own.
    missed: Arc<std::sync::Mutex<BTreeMap<RoomId, Value>>>,
    /// How many milliseconds the server's clock is ahead of the device's.
    ahead: Arc<AtomicU64>,
    /// The account's own member events that the syncs brought last. The
    /// device keeps them of the rooms that the account left.
    own: Arc<std::sync::Mutex<BTreeMap<RoomId, Value>>>,
    /// Rooms in which the device tried to set a name, in order.
    names_set: Arc<std::sync::Mutex<Vec<RoomId>>>,
    /// Requests for account data.
    account_data_read: Arc<AtomicU32>,
    /// The community's server does not answer the account's own about joins.
    joins_unanswered: Arc<AtomicBool>,
    /// Joins that the server asks to wait with.
    joins_limited: Arc<AtomicU32>,
    /// Accounts that no to-device message of this device reaches: what the
    /// sending fails with.
    unreachable: Arc<std::sync::Mutex<BTreeMap<UserId, UsirError>>>,
    /// Devices that no to-device message of this device reaches, while it
    /// reaches others of the account.
    unreachable_devices: Arc<std::sync::Mutex<BTreeSet<DeviceId>>>,
    /// The server does not answer when asked for a message.
    messages_unreadable: Arc<AtomicBool>,
    /// The to-device messages that this device sent, by type and account.
    to_device: Arc<std::sync::Mutex<Vec<(String, UserId)>>>,
}

impl Default for Knobs {
    fn default() -> Self {
        Self {
            joins_to_fail: Arc::new(AtomicU32::new(0)),
            joins_over_limit: Arc::new(AtomicU32::new(0)),
            leaves_to_fail: Arc::new(AtomicU32::new(0)),
            leaves_until_offline: Arc::new(AtomicU32::new(u32::MAX)),
            kicks_to_fail: Arc::new(AtomicU32::new(0)),
            undoes_join: Arc::new(std::sync::Mutex::new(None)),
            not_heard_yet: Arc::new(std::sync::Mutex::new(None)),
            unheard_of: Arc::default(),
            behind: Arc::new(AtomicBool::new(false)),
            joins_tried: Arc::new(AtomicU32::new(0)),
            accepted_via: Arc::default(),
            invites_limited: Arc::new(AtomicU32::new(0)),
            invites_unanswered: Arc::default(),
            invites_over_limit: Arc::new(AtomicU32::new(0)),
            bundles_to_fail: Arc::new(AtomicU32::new(0)),
            limited: Arc::new(AtomicU32::new(0)),
            history_until_offline: Arc::new(AtomicU32::new(u32::MAX)),
            other_keys: Arc::default(),
            history_tries: Arc::new(AtomicU32::new(0)),
            history_invites: Arc::new(AtomicU32::new(0)),
            state_unreadable: Arc::new(AtomicBool::new(false)),
            states_unanswered: Arc::default(),
            state_waits_for: Arc::default(),
            members_unanswered: Arc::default(),
            member_unanswered: Arc::default(),
            states_read: Arc::default(),
            held: Arc::default(),
            creator_unknown: Arc::new(AtomicBool::new(false)),
            creator: Arc::new(std::sync::Mutex::new(None)),
            room_creation_error: Arc::new(std::sync::Mutex::new(None)),
            unmarked: Arc::default(),
            unreadable: Arc::default(),
            own_unreadable: Arc::default(),
            unsynced: Arc::default(),
            states_sent: Arc::default(),
            names_until_offline: Arc::new(AtomicU32::new(u32::MAX)),
            account_data_offline: Arc::default(),
            missed: Arc::default(),
            ahead: Arc::default(),
            own: Arc::default(),
            names_set: Arc::default(),
            account_data_read: Arc::default(),
            joins_unanswered: Arc::default(),
            joins_limited: Arc::default(),
            unreachable: Arc::default(),
            unreachable_devices: Arc::default(),
            messages_unreadable: Arc::default(),
            to_device: Arc::default(),
        }
    }
}

impl Knobs {
    /// These rooms refuse the member, and no others ([`Knobs::unheard_of`]).
    fn refuse<'a>(&self, rooms: impl IntoIterator<Item = &'a RoomId>) {
        *self.unheard_of.lock().unwrap() = rooms.into_iter().cloned().collect();
    }

    /// The device loses the network after `n` more history invites.
    fn offline_after(&self, n: u32) {
        self.history_until_offline.store(n, Ordering::SeqCst);
    }

    /// The network is back.
    fn online(&self) {
        self.history_until_offline.store(u32::MAX, Ordering::SeqCst);
    }

    /// The device has what these state events of `community` say now, until
    /// [`Knobs::release`].
    async fn hold(&self, community: &Community, event_types: &[&str]) {
        for event_type in event_types {
            let content = community.service.state(&community.space, event_type, "").await;
            let content = content.unwrap().unwrap();
            self.held.lock().unwrap().insert((*event_type).to_owned(), content);
        }
    }

    /// The device has the newest state again.
    fn release(&self) {
        self.held.lock().unwrap().clear();
    }

    /// Gives `event` the time of the server's clock. That of a creation event
    /// is part of what the ID of the room proves.
    fn stamp(&self, event: &mut RoomEvent) {
        if event.event_type != "m.room.create" {
            let ahead = Duration::from_millis(self.ahead.load(Ordering::SeqCst));
            event.origin_server_ts = event.origin_server_ts.saturating_add(ahead);
        }
    }

    /// The rooms whose state the device asked for since the last call.
    fn states_read(&self) -> Vec<RoomId> {
        std::mem::take(&mut self.states_read.lock().unwrap())
    }

    fn history_tries(&self) -> u32 {
        self.history_tries.load(Ordering::SeqCst)
    }

    fn history_invites(&self) -> u32 {
        self.history_invites.load(Ordering::SeqCst)
    }
}

/// What comes of a request.
#[derive(Clone)]
enum Reply {
    /// The server does what it was asked.
    Done,
    /// It does, but nobody hears of it.
    Lost,
    /// It does not.
    Fails(UsirError),
}

/// What comes of the next requests of a kind, the first one first; the server
/// does what the others ask.
#[derive(Default)]
struct Replies(std::sync::Mutex<VecDeque<Reply>>);

impl Replies {
    fn say(&self, replies: impl IntoIterator<Item = Reply>) {
        self.0.lock().unwrap().extend(replies);
    }

    /// For the next request: with `Err` the server does nothing, with
    /// `Ok(Err)` it does, and nobody hears of it.
    fn next(&self) -> usir_types::Result<usir_types::Result<()>> {
        match self.0.lock().unwrap().pop_front() {
            None | Some(Reply::Done) => Ok(Ok(())),
            Some(Reply::Lost) => Ok(Err(no_network())),
            Some(Reply::Fails(error)) => Err(error),
        }
    }
}

fn no_network() -> UsirError {
    UsirError::network("connection reset")
}

/// How long the server asks to wait for [`Knobs::limited`].
const LIMIT: Duration = Duration::from_secs(5);

/// A device of [`FakeMatrix`] that fails as its [`Knobs`] say.
struct Flaky {
    inner: FakeMatrixClient,
    knobs: Knobs,
}

fn count_down(counter: &AtomicU32) -> bool {
    counter
        .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
        .is_ok()
}

/// Whether the network is gone, after as many requests as `counter` still
/// allowed; `u32::MAX`: it stays.
fn is_offline(counter: &AtomicU32) -> bool {
    counter.load(Ordering::SeqCst) != u32::MAX && !count_down(counter)
}

impl Flaky {
    fn fail(&self) -> usir_types::Result<()> {
        if count_down(&self.knobs.joins_to_fail) {
            return Err(usir_types::UsirError::network("join: connection reset"));
        }
        Self::limit(&self.knobs.joins_limited)?;
        Self::over_limit(&self.knobs.joins_over_limit)
    }

    /// Over the members of a community or the communities of an account.
    fn over_limit(counter: &AtomicU32) -> usir_types::Result<()> {
        if count_down(counter) {
            return Err(usir_types::UsirError::new(
                usir_types::ErrorKind::Forbidden,
                "USIR_COMMUNITY_LIMIT_EXCEEDED",
                "HTTP 403",
            ));
        }
        Ok(())
    }

    /// Whether a state event is the account's own member event.
    fn is_own(&self, event_type: &str, state_key: Option<&str>) -> bool {
        let session = self.session();
        event_type == "m.room.member" && state_key == session.as_ref().map(|session| session.user_id.as_str())
    }

    /// Whether the account has an invitation to `room`, with which the join
    /// rule does not matter.
    async fn is_invited(&self, room: &RoomId) -> bool {
        let me = self.session().expect("logged in").user_id;
        let own = self.inner.state(room, "m.room.member", me.as_str()).await;
        matches!(own, Ok(Some(content)) if content["membership"] == "invite")
    }

    /// The content of a state event as the device has it from its last sync,
    /// where the server has a newer one.
    fn has_instead(&self, room: &RoomId, event_type: &str, state_key: Option<&str>) -> Option<Value> {
        if self.is_own(event_type, state_key) {
            if self.knobs.behind.load(Ordering::SeqCst) {
                return Some(json!({ "membership": "leave" }));
            }
            if let Some(content) = self.knobs.missed.lock().unwrap().get(room) {
                return Some(content.clone());
            }
        }
        self.knobs.held.lock().unwrap().get(event_type).cloned()
    }

    fn account_data(&self) -> usir_types::Result<()> {
        if self.knobs.account_data_offline.load(Ordering::SeqCst) {
            return Err(usir_types::UsirError::network("account data: connection reset"));
        }
        Ok(())
    }

    fn limit(counter: &AtomicU32) -> usir_types::Result<()> {
        if count_down(counter) {
            return Err(
                usir_types::UsirError::new(usir_types::ErrorKind::RateLimited, "M_LIMIT_EXCEEDED", "HTTP 429")
                    .with_retry_after_ms(LIMIT.as_millis() as u64),
            );
        }
        Ok(())
    }
}

#[async_trait]
impl MatrixGateway for Flaky {
    async fn login_with_token(&self, token: &str, device_id: &DeviceId) -> usir_types::Result<Session> {
        self.inner.login_with_token(token, device_id).await
    }
    async fn restore_session(&self, session: Session) -> usir_types::Result<()> {
        self.inner.restore_session(session).await
    }
    fn session(&self) -> Option<Session> {
        self.inner.session()
    }
    async fn log_out(&self) -> usir_types::Result<()> {
        self.inner.log_out().await
    }
    async fn sync_once(&self, timeout: Duration) -> usir_types::Result<Vec<SyncItem>> {
        let mut items = self.inner.sync_once(timeout).await?;
        if self.knobs.state_unreadable.load(Ordering::SeqCst) {
            items.retain(|item| !matches!(item, SyncItem::State(_)));
        }
        let missed = self.knobs.missed.lock().unwrap();
        items.retain(|item| match item {
            SyncItem::State(e) | SyncItem::Timeline(e) => {
                e.event_type != "m.room.member" || !missed.contains_key(&e.room_id)
            }
            _ => true,
        });
        drop(missed);
        let me = self.session().map(|session| session.user_id.to_string());
        for item in &mut items {
            let (SyncItem::State(e) | SyncItem::Timeline(e)) = item else {
                continue;
            };
            self.knobs.stamp(e);
            if e.event_type == "m.room.member" && e.state_key == me {
                let mut own = self.knobs.own.lock().unwrap();
                own.insert(e.room_id.clone(), e.content.clone());
            }
        }
        Ok(items)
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
        Self::limit(&self.knobs.invites_limited)?;
        Self::over_limit(&self.knobs.invites_over_limit)?;
        self.inner.invite(room, user).await?;
        while self.knobs.invites_unanswered.load(Ordering::SeqCst) {
            tokio::task::yield_now().await;
        }
        Ok(())
    }
    async fn invite_with_history(
        &self,
        room: &RoomId,
        user: &UserId,
        since: Timestamp,
        signed_by: Option<&MasterKey>,
    ) -> usir_types::Result<()> {
        self.knobs.history_tries.fetch_add(1, Ordering::SeqCst);
        if is_offline(&self.knobs.history_until_offline) {
            return Err(usir_types::UsirError::network("upload: connection reset"));
        }
        Self::limit(&self.knobs.limited)?;
        if count_down(&self.knobs.bundles_to_fail) {
            return Err(usir_types::UsirError::new(
                usir_types::ErrorKind::InvalidInput,
                "M_TOO_LARGE",
                "upload: the daily budget of system files is spent",
            ));
        }
        if count_down(&self.knobs.other_keys) {
            return Err(usir_types::UsirError::new(
                usir_types::ErrorKind::Conflict,
                usir_types::matrix::codes::PEER_KEY_CHANGED,
                "the account does not have the checked master key",
            ));
        }
        self.inner.invite_with_history(room, user, since, signed_by).await?;
        self.knobs.history_invites.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    async fn event(&self, room: &RoomId, event: &EventId) -> usir_types::Result<RoomEvent> {
        if self.knobs.messages_unreadable.load(Ordering::SeqCst) {
            return Err(UsirError::network("event: no network"));
        }
        self.inner.event(room, event).await
    }
    /// The account's server does not find the invitation, as long as it loads
    /// the room for another account of its own.
    async fn join(&self, _room: &RoomId) -> usir_types::Result<()> {
        Err(UsirError::not_found("join: no servers have been provided"))
    }
    async fn leave(&self, room: &RoomId) -> usir_types::Result<()> {
        if count_down(&self.knobs.leaves_to_fail) || is_offline(&self.knobs.leaves_until_offline) {
            return Err(usir_types::UsirError::network("leave: connection reset"));
        }
        self.inner.leave(room).await
    }
    async fn join_via(&self, room: &RoomId, via: &[String]) -> usir_types::Result<()> {
        if self.is_invited(room).await {
            self.knobs.accepted_via.lock().unwrap().push(via.to_vec());
            self.fail()?;
            return self.inner.join_via(room, via).await;
        }
        self.knobs.joins_tried.fetch_add(1, Ordering::SeqCst);
        self.fail()?;
        if self.knobs.joins_unanswered.load(Ordering::SeqCst) {
            return Err(usir_types::UsirError::new(
                usir_types::ErrorKind::Unavailable,
                "M_UNKNOWN",
                "join: HTTP 502",
            ));
        }
        let undo = {
            let mut undo = self.knobs.undoes_join.lock().unwrap();
            undo.take_if(|(_, space)| space != room)
        };
        if let Some((service, space)) = undo {
            let me = self.inner.session().expect("logged in").user_id;
            service.kick(&space, &me, None).await?;
        }
        let refuses = self.knobs.not_heard_yet.lock().unwrap().take_if(|r| r == room);
        let unheard_of = self.knobs.unheard_of.lock().unwrap().contains(room);
        if refuses.is_some() || unheard_of {
            return Err(usir_types::UsirError::new(
                usir_types::ErrorKind::Forbidden,
                RESTRICTED_JOIN_DENIED,
                "join: HTTP 403",
            ));
        }
        self.inner.join_via(room, via).await
    }
    async fn knock(&self, room: &RoomId, via: &[String], reason: Option<&str>) -> usir_types::Result<()> {
        self.inner.knock(room, via, reason).await
    }
    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> usir_types::Result<()> {
        if count_down(&self.knobs.kicks_to_fail) {
            return Err(usir_types::UsirError::network("kick: connection reset"));
        }
        self.inner.kick(room, user, reason).await
    }
    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> usir_types::Result<()> {
        self.inner.ban(room, user, reason).await
    }
    async fn unban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> usir_types::Result<()> {
        self.inner.unban(room, user, reason).await
    }
    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> usir_types::Result<Option<Value>> {
        if let Some(content) = self.has_instead(room, event_type, Some(state_key)) {
            return Ok(Some(content));
        }
        if event_type == events::CHANNEL_MARKER && self.knobs.unmarked.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let own = self.is_own(event_type, Some(state_key));
        let is_unreadable = own && self.knobs.own_unreadable.lock().unwrap().contains(room);
        if is_unreadable || self.knobs.unreadable.lock().unwrap().contains(event_type) {
            return Err(usir_types::UsirError::internal("read state: the store failed"));
        }
        if event_type == "m.room.member" && !own && self.knobs.member_unanswered.load(Ordering::SeqCst) {
            return std::future::pending().await;
        }
        let told = self.inner.state(room, event_type, state_key).await;
        match told {
            Err(e) if own && e.kind == usir_types::ErrorKind::Forbidden => {
                let kept = self.knobs.own.lock().unwrap().get(room).cloned();
                kept.map(Some).ok_or(e)
            }
            told => told,
        }
    }
    async fn room_state(&self, room: &RoomId) -> usir_types::Result<Vec<RoomEvent>> {
        self.knobs.states_read.lock().unwrap().push(room.clone());
        if self.knobs.state_unreadable.load(Ordering::SeqCst) {
            return Err(usir_types::UsirError::network("read room state: timed out"));
        }
        if self.knobs.states_unanswered.load(Ordering::SeqCst) {
            return std::future::pending().await;
        }
        let waits_for = self.knobs.state_waits_for.lock().unwrap().take();
        if let Some(it) = waits_for {
            it.await;
        }
        let mut state = self.inner.room_state(room).await?;
        state.iter_mut().for_each(|event| self.knobs.stamp(event));
        Ok(state)
    }
    async fn state_events(&self, room: &RoomId, event_type: &str) -> usir_types::Result<Vec<RoomEvent>> {
        if self.knobs.unreadable.lock().unwrap().contains(event_type) {
            return Err(usir_types::UsirError::internal("read state events: the store failed"));
        }
        if event_type == "m.room.member" && self.knobs.members_unanswered.load(Ordering::SeqCst) {
            return std::future::pending().await;
        }
        if self.knobs.unsynced.lock().unwrap().contains(event_type) {
            return Ok(Vec::new());
        }
        let mut events = self.inner.state_events(room, event_type).await?;
        for event in &mut events {
            if let Some(content) = self.has_instead(room, event_type, event.state_key.as_deref()) {
                event.content = content;
            }
            self.knobs.stamp(event);
        }
        Ok(events)
    }
    async fn room_creator(&self, room: &RoomId) -> usir_types::Result<Option<UserId>> {
        if self.knobs.creator_unknown.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if let Some(creator) = self.knobs.creator.lock().unwrap().clone() {
            return Ok(Some(creator));
        }
        self.inner.room_creator(room).await
    }
    async fn room_creation(&self, room: &RoomId) -> usir_types::Result<Option<RoomCreation>> {
        if let Some(error) = self.knobs.room_creation_error.lock().unwrap().clone() {
            return Err(error);
        }
        if self.knobs.creator_unknown.load(Ordering::SeqCst) {
            return Ok(None);
        }
        self.inner.room_creation(room).await
    }
    async fn members(&self, room: &RoomId) -> usir_types::Result<Vec<RoomMember>> {
        if self.knobs.state_unreadable.load(Ordering::SeqCst) {
            return Err(usir_types::UsirError::network("read members: timed out"));
        }
        self.inner.members(room).await
    }
    async fn complete_members(&self, room: &RoomId) -> usir_types::Result<Vec<RoomMember>> {
        self.inner.complete_members(room).await
    }
    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> usir_types::Result<()> {
        self.inner.set_key_rule(room, rule).await
    }
    fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        self.inner.key_rule(room)
    }
    async fn send_state(&self, room: &RoomId, event: StateEvent) -> usir_types::Result<EventId> {
        let reply = self.knobs.states_sent.next()?;
        let sent = self.inner.send_state(room, event).await?;
        reply.map(|()| sent)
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
        let account = targets.first().expect("somebody to send to").user_id.clone();
        // Other work goes on while it is under way.
        tokio::task::yield_now().await;
        if let Some(error) = self.knobs.unreachable.lock().unwrap().get(&account) {
            return Err(error.clone());
        }
        let (failed, reached): (Vec<_>, Vec<_>) = {
            let unreachable = self.knobs.unreachable_devices.lock().unwrap();
            let targets = targets.iter().cloned();
            targets.partition(|target| unreachable.contains(&target.device_id))
        };
        if !reached.is_empty() {
            let sent = (event_type.to_owned(), account);
            self.knobs.to_device.lock().unwrap().push(sent);
        }
        let mut sent = self
            .inner
            .send_to_device(event_type, &reached, signed_by, content)
            .await?;
        sent.failed.extend(failed);
        Ok(sent)
    }
    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> usir_types::Result<Option<Value>> {
        self.knobs.account_data_read.fetch_add(1, Ordering::SeqCst);
        self.account_data()?;
        self.inner.room_account_data(room, event_type).await
    }
    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> usir_types::Result<()> {
        self.account_data()?;
        self.inner.set_room_account_data(room, event_type, content).await
    }
    async fn set_own_room_profile(&self, room: &RoomId, profile: &RoomProfile) -> usir_types::Result<()> {
        self.knobs.names_set.lock().unwrap().push(room.clone());
        if is_offline(&self.knobs.names_until_offline) {
            return Err(usir_types::UsirError::network("set a name: connection reset"));
        }
        self.inner.set_own_room_profile(room, profile).await
    }
    async fn profile_field(&self, user: &UserId, field: &str) -> usir_types::Result<Option<Value>> {
        self.inner.profile_field(user, field).await
    }
    async fn set_profile_field(&self, field: &str, value: Option<Value>) -> usir_types::Result<()> {
        self.inner.set_profile_field(field, value).await
    }
}

fn full() -> ChannelAccess {
    ChannelAccess::Joined {
        history: HistoryAccess::Full,
    }
}

/// `view` without the hint that the service account has a device, which goes
/// with a restart. The fake one has a device, and the real one never does.
fn without_warning(mut view: CommunityView) -> CommunityView {
    view.hints.retain(|hint| *hint != Hint::ServiceDevice);
    view
}

fn changed(updates: &[Update], space: &RoomId) -> bool {
    updates.contains(&Update::Changed(space.clone()))
}

/// The member's membership in a room as the room's members see it.
async fn membership_in(observer: &dyn MatrixGateway, room: &RoomId, member: &UserId) -> Option<Membership> {
    observer
        .members(room)
        .await
        .unwrap()
        .into_iter()
        .find(|m| &m.user_id == member)
        .and_then(|m| Membership::parse_matrix(m.membership))
}

impl Membership {
    fn parse_matrix(m: usir_types::matrix::Membership) -> Option<Self> {
        serde_json::from_value(json!(m.as_str())).ok()
    }
}

/// An event of a room that needs no key rule.
fn topic(topic: &str) -> StateEvent {
    StateEvent::new("m.room.topic", json!({ "topic": topic }))
}

async fn send_text(member: &Member, room: &RoomId, body: &str) -> EventId {
    member
        .client
        .send_message(room, "m.room.message", json!({ "msgtype": "m.text", "body": body }))
        .await
        .unwrap()
}

/// Whether `member`'s device can read `event`.
async fn readable(member: &Member, room: &RoomId, event: &EventId) -> bool {
    let event = member.client.event(room, event).await.unwrap();
    matches!(event.encryption, EventEncryption::Decrypted { .. })
}

/// One message from `sender` in every channel, by channel key.
async fn one_message_each(c: &Community, sender: &Member, body: &str) -> Vec<(String, EventId)> {
    let mut out = Vec::new();
    for (key, ..) in CHANNELS {
        out.push((key.to_owned(), send_text(sender, c.room(key), body).await));
    }
    out
}

/// A reporter that does something, once, when a batch has come so far.
struct Midway<F> {
    at: (Step, usize),
    act: std::sync::Mutex<Option<F>>,
}

impl<F: FnOnce() + Send> Midway<F> {
    /// When the announcements are out.
    fn new(act: F) -> Self {
        Self::at((Step::Channels, 2), act)
    }

    fn at(at: (Step, usize), act: F) -> Self {
        let act = std::sync::Mutex::new(Some(act));
        Self { at, act }
    }
}

#[async_trait]
impl<F: FnOnce() + Send> Reporter for Midway<F> {
    fn progress(&self, progress: Progress) {
        if (progress.step, progress.done) == self.at
            && let Some(act) = self.act.lock().unwrap().take()
        {
            act();
        }
    }

    fn is_cancelled(&self) -> bool {
        false
    }

    async fn cancelled(&self) {
        std::future::pending().await
    }
}

#[tokio::test]
async fn a_local_member_of_an_open_community_is_joined_by_the_reconciler() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;

    let updates = alice.engine.join(c.here()).await.unwrap();
    assert!(changed(&updates, &c.space));
    let view = alice.view(&c);
    assert_eq!(view.state, CommunityState::Member);
    assert_eq!(view.name, "读书会");
    // On the community's server the app leaves the channels to the
    // reconciler, however long that takes, and does not join them itself.
    c.clock.advance(Duration::from_secs(60 * 60));
    assert_eq!(alice.engine.next_deadline(), None);
    alice.engine.tick().await.unwrap();
    c.owner.send_state(&c.space, topic("每周一本")).await.unwrap();
    alice.settle().await;
    assert_eq!(alice.access(&c, "general"), ChannelAccess::NotJoined);
    assert_eq!(membership_in(&c.owner, c.room("general"), &alice.id).await, None);

    c.reconcile_join(&alice.id);
    let updates = alice.settle().await;
    assert!(changed(&updates, &c.space));
    for (key, ..) in CHANNELS {
        assert_eq!(alice.access(&c, key), full(), "{key}");
    }
    // Not encrypted, so nobody gets room keys.
    assert_eq!(alice.rules(&c), OPEN);
    let view = alice.view(&c);
    let keys: Vec<_> = view.channels.iter().map(|ch| ch.key.as_str()).collect();
    assert_eq!(keys, ["general", "announcements", "files", "talk"]);
    assert!(view.hints.contains(&Hint::Encryption { encrypted: false }));
}

/// The service account invites members of other servers. As long as their
/// invitations keep coming the app leaves the channels to it, and what is
/// left then it joins on its own.
#[tokio::test]
async fn a_member_on_another_server_waits_for_the_invitations_to_the_channels() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    let tried = || knobs.joins_tried.load(Ordering::SeqCst);
    let nearly = INVITED_WITHIN - Duration::from_millis(1);
    bob.engine.join(c.elsewhere()).await.unwrap();
    bob.settle().await;
    for key in ["announcements", "files", "general"] {
        c.clock.advance(nearly);
        assert!(bob.engine.tick().await.unwrap().is_empty());
        assert_eq!(bob.access(&c, key), ChannelAccess::NotJoined, "{key}");
        c.service.invite(c.room(key), &bob.id).await.unwrap();
        bob.settle().await;
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
    assert_eq!(tried(), 1, "the space");
    c.clock.advance(nearly);
    // What else there is to hear of the community does not put it off.
    c.write_status(&[]).await;
    bob.settle().await;
    assert!(bob.engine.tick().await.unwrap().is_empty());
    assert_eq!(bob.access(&c, "talk"), ChannelAccess::NotJoined);
    let next = c.clock.now().saturating_add(Duration::from_millis(1));
    assert_eq!(bob.engine.next_deadline(), Some(next));
    c.clock.set(next);
    assert!(changed(&bob.engine.tick().await.unwrap(), &c.space));
    assert_eq!(bob.access(&c, "talk"), full());
    assert_eq!(tried(), 2);
    assert_eq!(bob.engine.next_deadline(), None);
}

/// The account's own server may need to be told whom to ask about an
/// invitation: the server of whoever sent it, or else the community's.
#[tokio::test]
async fn an_invitation_is_accepted_through_the_servers_that_have_it() {
    let c = Community::new("open").await;
    let inviters = user("owner").server_name().unwrap().to_owned();
    for (name, server) in [("bob", ELSEWHERE), ("carol", &inviters)] {
        let (member, knobs) = c.flaky_member(name).await;
        let community = CommunityRef {
            server_name: server.to_owned(),
            space_id: c.space.clone(),
        };
        member.engine.join(community).await.unwrap();
        member.settle().await;
        c.owner.invite(c.room("general"), &member.id).await.unwrap();
        member.settle().await;
        assert_eq!(member.access(&c, "general"), full(), "{name}");
        let mut asked = vec![inviters.clone(), server.to_owned()];
        asked.dedup();
        assert_eq!(*knobs.accepted_via.lock().unwrap(), [asked], "{name}");
    }
}

/// Anybody may invite a member to a channel in the name of the service
/// account, as far as the app can tell, and an invitation may turn out not
/// to work. Neither keeps a member out.
#[tokio::test]
async fn an_invitation_of_no_use_does_not_keep_a_member_out() {
    for (doubtful, closed) in [(true, false), (true, true), (false, false), (false, true)] {
        let case = format!("not from the community: {doubtful}, the app was closed: {closed}");
        let c = Community::new("open").await;
        let (mut bob, knobs) = c.flaky_member("bob").await;
        bob.engine.join(c.elsewhere()).await.unwrap();
        bob.settle().await;
        if doubtful {
            *knobs.creator.lock().unwrap() = Some(user("stranger"));
        } else {
            knobs.joins_over_limit.store(1, Ordering::SeqCst);
        }
        c.service.invite(c.room("general"), &bob.id).await.unwrap();
        let shown = if closed {
            // The sync still brought the invitation.
            bob.client.sync_once(Duration::ZERO).await.unwrap();
            bob = bob.restart_flaky(&c, &knobs).await;
            bob.engine.begin().await.unwrap();
            ChannelAccess::Invited
        } else {
            bob.settle().await;
            ChannelAccess::NotJoined
        };
        assert_eq!(bob.access(&c, "general"), shown, "{case}");
        *knobs.creator.lock().unwrap() = None;
        bob.stay_uninvited(&c).await;
        for (key, ..) in CHANNELS {
            assert_eq!(bob.access(&c, key), full(), "{case}: {key}");
        }
        assert_eq!(bob.engine.next_deadline(), None, "{case}");
    }
}

/// The network can fail just when the app gets to an invitation. A channel
/// that shows as invited already stays so until it works; of one that was
/// left the app hears that there is something to wait for again.
#[tokio::test]
async fn an_invitation_that_is_not_accepted_at_once_shows() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.engine.join(c.elsewhere()).await.unwrap();
    bob.settle().await;
    c.service.invite(c.room("general"), &bob.id).await.unwrap();
    // The app is closed before the engine gets to it.
    bob.client.sync_once(Duration::ZERO).await.unwrap();
    let bob = bob.restart_flaky(&c, &knobs).await;
    knobs.joins_to_fail.store(u32::MAX, Ordering::SeqCst);
    bob.engine.begin().await.unwrap();
    assert_eq!(bob.access(&c, "general"), ChannelAccess::Invited);
    let items = bob.client.sync_once(Duration::ZERO).await.unwrap();
    let invited = items.iter().find(|item| matches!(item, SyncItem::Invited { .. }));
    assert_eq!(bob.engine.handle(invited.unwrap()).await.unwrap(), []);
    assert_eq!(bob.access(&c, "general"), ChannelAccess::Invited);
    knobs.joins_to_fail.store(0, Ordering::SeqCst);
    c.clock.advance(RETRY_AFTER);
    bob.engine.tick().await.unwrap();
    assert_eq!(bob.access(&c, "general"), full());

    let c = Community::new("approval").await;
    let (carol, knobs) = c.flaky_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &carol.id).await.unwrap();
    carol.settle().await;
    c.owner.invite(c.room("general"), &carol.id).await.unwrap();
    carol.settle().await;
    carol.client.leave(c.room("general")).await.unwrap();
    carol.settle().await;
    assert_eq!(carol.access(&c, "general"), ChannelAccess::NotJoined);
    c.owner.invite(c.room("general"), &carol.id).await.unwrap();
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    assert!(changed(&carol.settle().await, &c.space));
    assert!(matches!(carol.access(&c, "general"), ChannelAccess::Waiting { .. }));
    c.clock.advance(RETRY_AFTER);
    carol.engine.tick().await.unwrap();
    assert_eq!(carol.access(&c, "general"), full());
}

/// After one of no use comes one from the community. The app cannot accept
/// it at once, and leaves the channel to that one nevertheless.
#[tokio::test]
async fn an_invitation_counts_whatever_came_before_it() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    let tried = || knobs.joins_tried.load(Ordering::SeqCst);
    bob.engine.join(c.elsewhere()).await.unwrap();
    bob.settle().await;
    *knobs.creator.lock().unwrap() = Some(user("stranger"));
    c.service.invite(c.room("general"), &bob.id).await.unwrap();
    bob.settle().await;
    *knobs.creator.lock().unwrap() = None;
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    c.owner.invite(c.room("general"), &bob.id).await.unwrap();
    bob.settle().await;
    let before = tried();
    bob.stay_uninvited(&c).await;
    assert_eq!(bob.access(&c, "talk"), full());
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    assert_eq!(tried(), before + 3, "all but that one");
    c.clock.set(bob.engine.next_deadline().expect("another try"));
    bob.engine.tick().await.unwrap();
    assert_eq!(bob.access(&c, "general"), full());
    assert_eq!(tried(), before + 3);
}

#[tokio::test]
async fn a_member_on_another_server_joins_the_channels_itself() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;

    bob.join_uninvited(&c).await;
    for (key, ..) in CHANNELS {
        assert_eq!(bob.access(&c, key), full(), "{key}");
        assert_eq!(
            membership_in(&c.owner, c.room(key), &bob.id).await,
            Some(Membership::Join),
            "{key}"
        );
    }
    // The joins come back through the sync and change nothing.
    bob.settle().await;
    assert_eq!(bob.access(&c, "talk"), full());
    assert_eq!(bob.rules(&c), OPEN);

    // A new channel: the reconciler invites founders on other servers, and
    // the invitation may come before the status lists the room.
    let mut c = c;
    let news = c.create_channel("news").await;
    c.service.invite(&news, &bob.id).await.unwrap();
    bob.settle().await;
    assert_eq!(membership_in(&c.owner, &news, &bob.id).await, Some(Membership::Invite));
    c.service
        .send_state(
            &c.space,
            StateEvent::new(
                events::CHANNELS,
                channel_list(&[
                    CHANNELS[0],
                    CHANNELS[1],
                    CHANNELS[2],
                    CHANNELS[3],
                    ("news", "新闻", "chat", 4),
                ]),
            ),
        )
        .await
        .unwrap();
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(membership_in(&c.owner, &news, &bob.id).await, Some(Membership::Join));
    assert_eq!(bob.access(&c, "news"), full());
    assert_eq!(bob.client.key_rule(&news), Some(KeyRule::Unencrypted));
    // A room of no community is not the engine's, open or not.
    assert_eq!(bob.engine.key_rule(&RoomId::new("!elsewhere")).await, None);
}

#[tokio::test]
async fn an_approved_applicant_accepts_the_invitations_in_order() {
    let c = Community::new("approval").await;
    let carol = c.member("carol").await;

    carol.engine.apply(c.here(), Some("想一起读书")).await.unwrap();
    assert_eq!(carol.view(&c).state, CommunityState::Applied);
    // The owner sees the application with its answer, and approves it.
    let owner = Member::new(&c, c.owner.clone(), Arc::new(MemoryArchive::new()), user("owner"));
    owner.engine.adopt(c.here()).await.unwrap();
    assert_eq!(owner.view(&c).applications, 1);
    // The answer goes out as it is, as the reason of the knock.
    let knock = c
        .owner
        .room_state(&c.space)
        .await
        .unwrap()
        .into_iter()
        .find(|e| e.event_type == "m.room.member" && e.state_key.as_deref() == Some(carol.id.as_str()))
        .unwrap();
    assert_eq!(knock.content["membership"], "knock");
    assert_eq!(knock.content["reason"], "想一起读书");
    c.owner.invite(&c.space, &carol.id).await.unwrap();

    // The approval is the invitation the applicant asked for.
    carol.settle().await;
    let joined_at = c.clock.now();
    let view = carol.view(&c);
    assert_eq!(view.state, CommunityState::Member);
    assert!(view.hints.contains(&Hint::Encryption { encrypted: true }));
    // Nothing joined on its own in an encrypted community: every channel
    // waits for the approver, the chats with their fallback.
    assert_eq!(
        carol.access(&c, "announcements"),
        ChannelAccess::Waiting {
            waiting: Waiting::ForAdmin
        }
    );
    assert_eq!(
        carol.access(&c, "general"),
        ChannelAccess::Waiting {
            waiting: Waiting::Chat {
                fallback_at: joined_at.saturating_add(CHAT_FALLBACK_AFTER)
            }
        }
    );

    // The approver's app invites to every channel, announcements and files
    // first; the applicant's app accepts each one.
    c.write_status(&[(&carol.id, joined_at, &["general", "announcements", "files", "talk"])])
        .await;
    for key in ["announcements", "files", "general", "talk"] {
        c.owner.invite(c.room(key), &carol.id).await.unwrap();
    }
    carol.settle().await;
    for (key, ..) in CHANNELS {
        assert_eq!(carol.access(&c, key), full(), "{key}");
        assert_eq!(carol.rule(&c, key), c.encrypted_rule(), "{key}");
    }
    assert_eq!(carol.engine.next_deadline(), None);
}

#[tokio::test]
async fn invitations_to_rooms_the_space_does_not_list_are_left_to_the_user() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;

    // A room made to look like a channel of the community.
    let mallory = c.server.logged_in_client("mallory").await;
    let forged = mallory
        .create_room(CreateRoom {
            name: Some("综合".into()),
            initial_state: vec![StateEvent::new(
                events::CHANNEL_MARKER,
                json!({ "v": 1, "space_id": c.space, "key": "general" }),
            )],
            ..CreateRoom::default()
        })
        .await
        .unwrap();
    mallory.invite(&forged, &alice.id).await.unwrap();
    let updates = alice.settle().await;
    assert!(updates.is_empty(), "{updates:?}");
    assert_eq!(
        membership_in(&mallory, &forged, &alice.id).await,
        Some(Membership::Invite)
    );

    // So is an invitation to a space the account did not apply to.
    let other = mallory.create_room(CreateRoom::default()).await.unwrap();
    mallory.invite(&other, &alice.id).await.unwrap();
    alice.settle().await;
    assert_eq!(
        membership_in(&mallory, &other, &alice.id).await,
        Some(Membership::Invite)
    );
}

#[tokio::test]
async fn channel_invitations_need_the_space() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    // In the space, but the reconciler has not joined her to any channel.
    alice.engine.join(c.here()).await.unwrap();
    alice.engine.leave(&c.space).await.unwrap();
    alice.settle().await;
    c.owner.invite(c.room("general"), &alice.id).await.unwrap();
    alice.settle().await;
    assert_eq!(
        membership_in(&c.owner, c.room("general"), &alice.id).await,
        Some(Membership::Invite)
    );
    assert_eq!(alice.view(&c).state, CommunityState::Left);
}

#[tokio::test]
async fn chat_channels_fall_back_after_24_hours_and_the_rest_wait() {
    let c = Community::new("approval").await;
    let dave = c.member("dave").await;
    dave.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    let joined_at = c.clock.now();
    c.write_status(&[(&dave.id, joined_at, &["general", "announcements", "files", "talk"])])
        .await;
    // The approver went offline after the announcements.
    c.owner.invite(c.room("announcements"), &dave.id).await.unwrap();
    dave.settle().await;
    assert_eq!(dave.access(&c, "announcements"), full());

    let due = joined_at.saturating_add(CHAT_FALLBACK_AFTER);
    assert_eq!(dave.engine.next_deadline(), Some(due));
    c.clock.set(Timestamp::from_millis(due.as_millis() - 1));
    assert!(dave.engine.tick().await.unwrap().is_empty());
    assert_eq!(membership_in(&c.owner, c.room("general"), &dave.id).await, None);

    c.clock.set(due);
    let updates = dave.engine.tick().await.unwrap();
    assert!(changed(&updates, &c.space));
    for key in ["general", "talk"] {
        assert_eq!(
            dave.access(&c, key),
            ChannelAccess::Joined {
                history: HistoryAccess::SinceJoined {
                    joined_at: Some(due),
                    reason: SinceJoinedReason::WithoutHistoryKeys,
                }
            },
            "{key}"
        );
    }
    // Group files never fall back.
    assert_eq!(
        dave.access(&c, "files"),
        ChannelAccess::Waiting {
            waiting: Waiting::ForAdmin
        }
    );
    assert_eq!(membership_in(&c.owner, c.room("files"), &dave.id).await, None);
    assert_eq!(dave.engine.next_deadline(), None);

    // The sync brings the joins back; the fallback stays marked, also
    // after a restart in between.
    let dave = dave.restart(&c).await;
    dave.engine.begin().await.unwrap();
    dave.settle().await;
    assert!(matches!(
        dave.access(&c, "talk"),
        ChannelAccess::Joined {
            history: HistoryAccess::SinceJoined {
                reason: SinceJoinedReason::WithoutHistoryKeys,
                ..
            }
        }
    ));
    for key in ["general", "talk"] {
        assert_eq!(dave.rule(&c, key), c.encrypted_rule(), "{key}");
    }
}

/// A member who waits for their channels, `localpart`, up to when the chats
/// are due; with the switches of their device.
async fn waits_a_day(c: &Community, localpart: &str) -> (Member, Knobs, Timestamp) {
    let client = c.server.logged_in_client(localpart).await;
    let (dave, knobs) = c.flaky_admin(client, localpart).await;
    dave.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    c.write_status(&[(&dave.id, c.clock.now(), &IN_ORDER)]).await;
    dave.settle().await;
    let due = c.clock.now().saturating_add(CHAT_FALLBACK_AFTER);
    assert_eq!(dave.engine.next_deadline(), Some(due));
    c.clock.set(due);
    (dave, knobs, due)
}

/// A new phone that has its communities from a backup reads them once it has
/// the network, also when nothing happens in them.
#[tokio::test]
async fn a_start_without_the_network_is_made_up_for() {
    let c = Community::new("open").await;
    let mut members = Vec::new();
    for name in ["bob", "eve"] {
        let member = c.member(name).await;
        member.engine.join(c.here()).await.unwrap();
        c.reconcile_join(&member.id);
        member.settle().await;
        members.push(member);
    }
    let list = |phone: &Member| phone.engine.members(&c.space).unwrap().len();
    let all = list(&members[1]);
    let bob = &members[0];
    let knobs = Knobs::default();
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    let bob = bob.new_flaky_phone(&c, bob.backup().await, &knobs).await;
    for _ in 0..2 {
        assert_eq!(list(&bob), all - 1);
        let next = c.clock.now() + RETRY_AFTER;
        assert_eq!(bob.engine.next_deadline(), Some(next));
        c.clock.set(next);
        bob.engine.tick().await.unwrap();
    }
    knobs.state_unreadable.store(false, Ordering::SeqCst);
    c.clock.advance(RETRY_AFTER);
    bob.engine.tick().await.unwrap();
    assert_eq!(list(&bob), all);
    assert_eq!(bob.engine.next_deadline(), None);
}

/// Without the network, joining after a day is tried once a minute.
#[tokio::test]
async fn the_fallback_waits_for_the_network() {
    let c = Community::new("approval").await;
    let (dave, knobs, due) = waits_a_day(&c, "dave").await;
    let minute = |n: u32| Some(due.saturating_add(RETRY_AFTER * n));
    // The space cannot be read, then one of the two chats not be joined.
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    let before = knobs.joins_tried.load(Ordering::SeqCst);
    assert_eq!(dave.engine.tick().await.unwrap(), []);
    assert_eq!(knobs.joins_tried.load(Ordering::SeqCst), before);
    assert_eq!(dave.engine.next_deadline(), minute(1));
    knobs.state_unreadable.store(false, Ordering::SeqCst);
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    c.clock.set(minute(1).unwrap());
    dave.engine.tick().await.unwrap();
    assert!(matches!(dave.access(&c, "general"), ChannelAccess::Waiting { .. }));
    assert!(matches!(dave.access(&c, "talk"), ChannelAccess::Joined { .. }));
    assert_eq!(dave.engine.next_deadline(), minute(2));
    c.clock.set(minute(2).unwrap());
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    dave.engine.tick().await.unwrap();
    let general = dave.access(&c, "general");
    let ChannelAccess::Joined { history } = general else {
        panic!("{general:?}");
    };
    assert_ne!(history, HistoryAccess::Full);
    assert_eq!(dave.engine.next_deadline(), None);

    // The app closes before the next sync. It still knows that the earlier
    // messages are missing, which no server can tell it.
    let dave = dave.restart_flaky(&c, &knobs).await;
    dave.engine.begin().await.unwrap();
    assert_eq!(dave.access(&c, "general"), general);
}

/// While the phone was off an admin invited the member after all: the
/// app does not go ahead without the history when it opens.
#[tokio::test]
async fn the_fallback_leaves_channels_the_member_was_invited_to() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let earlier = one_message_each(&c, &owner, "之前的消息").await;
    let (dave, ..) = waits_a_day(&c, "dave").await;
    owner.settle().await;
    let users = std::slice::from_ref(&dave.id);
    let sent = owner.engine.complete_invites(&c.space, users, &()).await.unwrap();
    assert_eq!(sent[0].1.invited, IN_ORDER);
    c.write_status(&[]).await;

    let dave = dave.restart(&c).await;
    dave.engine.begin().await.unwrap();
    dave.engine.tick().await.unwrap();
    assert_eq!(c.channels_of(&dave.id).await, [Some(Membership::Invite); 4]);
    assert_eq!(dave.engine.next_deadline(), None);
    dave.settle().await;
    reads_every_channel(&c, &dave, &earlier).await;
}

/// The admin lost the network halfway: only the channels that the waiting
/// list still has for the member are joined without the history.
#[tokio::test]
async fn the_fallback_joins_only_what_the_waiting_list_still_has() {
    let c = Community::new("approval").await;
    let (dave, _, due) = waits_a_day(&c, "dave").await;
    for key in ["announcements", "files", "general"] {
        c.owner.invite(c.room(key), &dave.id).await.unwrap();
    }
    let joined_at = due.saturating_sub(CHAT_FALLBACK_AFTER);
    c.write_status(&[(&dave.id, joined_at, &["talk"])]).await;
    dave.engine.tick().await.unwrap();
    for (key, expected) in [("general", Membership::Invite), ("talk", Membership::Join)] {
        let is = membership_in(&c.owner, c.room(key), &dave.id).await;
        assert_eq!(is, Some(expected), "{key}");
    }
    assert_eq!(dave.engine.next_deadline(), None);
}

/// Reading the space again also shows channels that are new to the phone:
/// an invitation that had to wait for that is accepted then.
#[tokio::test]
async fn the_fallback_accepts_invitations_to_channels_it_learns_of() {
    let mut c = Community::new("approval").await;
    let (dave, _, due) = waits_a_day(&c, "dave").await;
    let news = c.create_channel("news").await;
    c.service.invite(&news, &dave.id).await.unwrap();
    dave.settle().await;
    let mut listed = CHANNELS.to_vec();
    listed.push(("news", "新闻", "chat", 4));
    c.service
        .send_state(&c.space, StateEvent::new(events::CHANNELS, channel_list(&listed)))
        .await
        .unwrap();
    let joined_at = due.saturating_sub(CHAT_FALLBACK_AFTER);
    c.write_status(&[(&dave.id, joined_at, &IN_ORDER)]).await;
    dave.engine.tick().await.unwrap();
    assert_eq!(dave.access(&c, "news"), full());
    assert_ne!(dave.access(&c, "general"), full());
}

/// The list shows only the first hundred: a member further back has to go by
/// what comes in.
#[tokio::test]
async fn the_fallback_counts_on_a_list_that_shows_everyone() {
    let c = Community::new("approval").await;
    let (dave, ..) = waits_a_day(&c, "dave").await;
    c.write_status_of_too_many().await;
    dave.engine.tick().await.unwrap();
    assert!(matches!(dave.access(&c, "general"), ChannelAccess::Joined { .. }));
}

#[tokio::test]
async fn a_restart_reads_the_archive_and_sets_the_key_rules_again() {
    let c = Community::new("approval").await;
    let erin = c.member("erin").await;
    erin.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &erin.id).await.unwrap();
    erin.settle().await;
    for key in ["announcements", "files", "general"] {
        c.owner.invite(c.room(key), &erin.id).await.unwrap();
    }
    erin.settle().await;
    let before = without_warning(erin.view(&c));

    let erin = erin.restart(&c).await;
    assert!(erin.engine.view(&c.space).is_none());
    assert_eq!(erin.rule(&c, "general"), None);
    let updates = erin.engine.begin().await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(erin.view(&c), before);
    for key in ["announcements", "files", "general"] {
        assert_eq!(erin.rule(&c, key), c.encrypted_rule(), "{key}");
    }
    // Not in this channel, so no rule for it.
    assert_eq!(erin.rule(&c, "talk"), None);
    assert!(matches!(erin.access(&c, "talk"), ChannelAccess::Waiting { .. }));
}

/// After going back to an earlier version of the app: what a later one kept
/// stays for it.
#[tokio::test]
async fn a_record_of_a_later_version_is_left_alone() {
    let c = Community::new("approval").await;
    let erin = c.member("erin").await;
    erin.engine.apply(c.here(), None).await.unwrap();
    let (key, bytes) = erin
        .archive
        .records(ARCHIVE_MODULE, RECORD_PREFIX)
        .await
        .unwrap()
        .remove(0);
    let mut record: Value = serde_json::from_slice(&bytes).unwrap();
    record["v"] = json!(RECORD_VERSION + 1);
    let later = serde_json::to_vec(&record).unwrap();
    let set = Mutation::SetRecord {
        module: ARCHIVE_MODULE.to_owned(),
        key: key.clone(),
        value: Some(later.clone()),
    };
    erin.archive.commit(vec![set]).await.unwrap();

    let erin = erin.restart(&c).await;
    assert_eq!(erin.engine.begin().await.unwrap(), []);
    assert_eq!(erin.engine.communities(), []);
    assert_eq!(erin.archive.record(ARCHIVE_MODULE, &key).await.unwrap(), Some(later));
}

#[tokio::test]
async fn an_open_community_that_starts_to_ask_for_approval_gets_the_key_rules() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;
    assert!(!alice.shown_encrypted(&c));
    assert_eq!(alice.rules(&c), OPEN);

    // The settings come first; the reconciler turns the encryption on after.
    c.show_settings(settings("approval")).await;
    alice.settle().await;
    assert!(alice.shown_encrypted(&c));
    assert_eq!(alice.rules(&c), c.encrypted_rules());
}

#[tokio::test]
async fn an_open_community_has_no_invitations_to_complete() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let bob = c.cross_signed_member("bob").await;
    bob.engine.join(c.here()).await.unwrap();
    // The reconciler has a waiting list only for encrypted communities.
    c.write_status(&[(&bob.id, c.clock.now(), &["general", "files"])]).await;
    owner.settle().await;
    let completed = owner
        .engine
        .complete_invites(&c.space, std::slice::from_ref(&bob.id), &());
    assert_eq!(completed.await.unwrap(), []);
    assert_eq!(membership_in(&c.owner, c.room("general"), &bob.id).await, None);
    assert_eq!(owner.rules(&c), OPEN);
}

#[tokio::test]
async fn a_community_seen_encrypted_never_counts_as_open_again() {
    let mut c = Community::hiding_its_encryption().await;
    let carol = c.insider("carol").await;

    // The server says anyone may join, which a community that asked for
    // approval cannot go back to.
    c.show_settings(settings("open")).await;
    carol.settle().await;
    assert_eq!(carol.view(&c).join_mode, Some(JoinMode::Open));
    assert!(carol.shown_encrypted(&c));

    // After a restart the device reads the space again, and still knows. A
    // channel it is joined to only now gets the rule as well.
    let carol = carol.restart(&c).await;
    carol.engine.begin().await.unwrap();
    assert_eq!(carol.view(&c).join_mode, Some(JoinMode::Open));
    assert!(carol.shown_encrypted(&c));
    assert_eq!(carol.rules(&c), c.encrypted_rules());
    let news = c.create_channel("news").await;
    let mut listed = CHANNELS.to_vec();
    listed.push(("news", "新闻", "chat", 4));
    c.service
        .send_state(&c.space, StateEvent::new(events::CHANNELS, channel_list(&listed)))
        .await
        .unwrap();
    c.write_status(&[]).await;
    c.server.force_join(&news, &carol.id).unwrap();
    carol.settle().await;
    assert_eq!(carol.client.key_rule(&news), c.encrypted_rule());
}

#[tokio::test]
async fn a_community_that_took_an_application_counts_as_encrypted() {
    let c = Community::hiding_its_encryption().await;
    let dave = c.member("dave").await;
    // The device sees none of the settings before it is let in, but a
    // community that can be applied to asks for approval.
    dave.engine.apply(c.here(), None).await.unwrap();
    c.show_settings(settings("open")).await;
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    assert_eq!(dave.view(&c).join_mode, Some(JoinMode::Open));
    assert!(dave.shown_encrypted(&c));
    // The server joins the member to the channels, as in an open community.
    c.reconcile_join(&dave.id);
    dave.settle().await;
    assert_eq!(dave.rules(&c), c.encrypted_rules());
}

#[tokio::test]
async fn channels_count_as_encrypted_while_the_settings_cannot_be_read() {
    let c = Community::new("open").await;
    c.show_settings(StateEvent::new(events::SETTINGS, json!({ "v": 99 })))
        .await;
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;
    assert_eq!(alice.view(&c).join_mode, None);
    assert_eq!(alice.rules(&c), c.encrypted_rules());
}

#[tokio::test]
async fn a_restart_sets_the_key_rules_of_a_dissolved_community_too() {
    let c = Community::new("approval").await;
    let erin = c.insider("erin").await;
    c.service
        .send_state(
            &c.space,
            StateEvent::new(
                events::DISSOLVED,
                json!({ "v": 1, "dissolved_ts": c.clock.now().as_millis() }),
            ),
        )
        .await
        .unwrap();
    erin.settle().await;
    assert!(matches!(erin.view(&c).state, CommunityState::Dissolved { .. }));

    let erin = erin.restart(&c).await;
    assert_eq!(erin.rules(&c), UNSET);
    erin.engine.begin().await.unwrap();
    assert_eq!(erin.rules(&c), c.encrypted_rules());
}

#[tokio::test]
async fn the_archive_keeps_the_community_while_the_server_is_away() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    let bob = c.member("bob").await;
    alice.engine.join(c.here()).await.unwrap();
    bob.engine.join(c.here()).await.unwrap();
    c.reconcile_join(&alice.id);
    alice.settle().await;
    assert_eq!(alice.engine.members(&c.space).unwrap().len(), 3);
    let before = alice.view(&c);

    // A client with no session cannot read the space: as if offline.
    let offline = Member::new(&c, c.server.client(), alice.archive.clone(), alice.id.clone());
    offline.engine.begin().await.unwrap();
    assert_eq!(offline.view(&c), before);
    // The record keeps the member and the owner, not the other ordinary
    // members, who come back with the next read of the space.
    let members = offline.engine.members(&c.space).unwrap();
    assert_eq!(members.len(), 2);
    assert_eq!(members[0].role, Role::Owner);
}

#[tokio::test]
async fn key_rule_alerts_reach_the_user() {
    let c = Community::new("approval").await;
    let alice = c.member("alice").await;
    alice.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &alice.id).await.unwrap();
    alice.settle().await;
    c.reconcile_join(&alice.id);
    let updates = alice.settle().await;
    // The fake service account has a device.
    let alerts: Vec<_> = updates
        .iter()
        .filter_map(|u| match u {
            Update::Alert {
                space,
                alert: KeyRuleAlert::CreatorDevice { user_id, .. },
            } => Some((space.clone(), user_id.clone())),
            _ => None,
        })
        .collect();
    assert!(!alerts.is_empty());
    assert!(
        alerts
            .iter()
            .all(|(space, creator)| *space == c.space && *creator == user("usir-service"))
    );

    // The view says so until the app closes, and once the warning comes again.
    let warns = |member: &Member| member.view(&c).hints.contains(&Hint::ServiceDevice);
    assert!(changed(&updates, &c.space) && warns(&alice));
    let again = alice.restart(&c).await;
    again.engine.begin().await.unwrap();
    assert!(!warns(&again));
    assert!(changed(&again.settle().await, &c.space));
    assert!(warns(&again));
}

#[tokio::test]
async fn leaving_leaves_the_channels_then_the_space() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    bob.join_uninvited(&c).await;
    bob.settle().await;

    bob.engine.leave(&c.space).await.unwrap();
    // Somebody who is out of it leaves nothing.
    assert_eq!(bob.engine.leave(&c.space).await.unwrap(), []);
    bob.settle().await;
    assert_eq!(bob.view(&c).state, CommunityState::Left);
    for key in ["general", "files"] {
        assert_eq!(
            membership_in(&c.owner, c.room(key), &bob.id).await,
            Some(Membership::Leave),
            "{key}"
        );
        assert_eq!(bob.access(&c, key), ChannelAccess::NotJoined, "{key}");
    }
    assert_eq!(
        membership_in(&c.owner, &c.space, &bob.id).await,
        Some(Membership::Leave)
    );
    // Out of the space, an invitation to one of its channels is not
    // accepted on its own.
    c.owner.invite(c.room("general"), &bob.id).await.unwrap();
    bob.settle().await;
    assert_eq!(
        membership_in(&c.owner, c.room("general"), &bob.id).await,
        Some(Membership::Invite)
    );
    // The community stays on the phone, marked as left.
    let bob = bob.restart(&c).await;
    bob.engine.begin().await.unwrap();
    assert_eq!(bob.view(&c).state, CommunityState::Left);

    // Joining again joins the channels again, that one by the invitation.
    bob.engine.join(c.elsewhere()).await.unwrap();
    assert_eq!(bob.access(&c, "general"), full());
    assert_eq!(
        membership_in(&c.owner, c.room("general"), &bob.id).await,
        Some(Membership::Join)
    );
    assert_eq!(bob.access(&c, "files"), ChannelAccess::NotJoined);
    bob.stay_uninvited(&c).await;
    assert_eq!(bob.access(&c, "files"), full());
}

/// The network goes in the middle of it: the app hears at once which channels
/// the account is out of already.
#[tokio::test]
async fn leaving_that_stops_half_way_shows() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.join_uninvited(&c).await;
    bob.settle().await;
    knobs.leaves_until_offline.store(2, Ordering::SeqCst);
    let error = bob.engine.leave(&c.space).await.unwrap_err();
    assert_eq!(error.kind, usir_types::ErrorKind::Network);
    assert!(bob.hears_at_once(&c).await);
    assert_eq!(bob.view(&c).state, CommunityState::Member);
    let accesses = CHANNELS.map(|(key, ..)| bob.access(&c, key));
    let out = accesses.iter().filter(|access| **access == ChannelAccess::NotJoined);
    assert_eq!(out.count(), 2, "{accesses:?}");
    // So does the app that starts again without a network.
    let kept = KeptCommunities::read(&*bob.archive, bob.id.clone()).await.unwrap();
    let kept = kept.view(&c.space, c.clock.now()).unwrap();
    assert_eq!(kept.channels, bob.view(&c).channels);

    knobs.leaves_until_offline.store(u32::MAX, Ordering::SeqCst);
    bob.engine.leave(&c.space).await.unwrap();
    assert_eq!(bob.view(&c).state, CommunityState::Left);
}

/// A community is never without an owner, who has to hand it over first.
#[tokio::test]
async fn the_owner_does_not_leave() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let error = owner.engine.leave(&c.space).await.unwrap_err();
    assert_eq!(error.code, codes::M_FORBIDDEN);
    for room in c.rooms.values().chain([&c.space]) {
        let own = membership_in(&c.service, room, &owner.id).await;
        assert_eq!(own, Some(Membership::Join), "{room}");
    }
}

#[tokio::test]
async fn removals_say_who_made_them() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    let bob = c.member("bob").await;
    for m in [&alice, &bob] {
        m.engine.join(c.here()).await.unwrap();
        c.reconcile_join(&m.id);
        m.settle().await;
    }
    c.owner.kick(&c.space, &alice.id, Some("刷屏")).await.unwrap();
    alice.settle().await;
    assert_eq!(alice.view(&c).state, CommunityState::Removed { by_operator: false });
    // The service account removing someone without an admin's cause is the
    // server's operator at work.
    c.service.kick(&c.space, &bob.id, None).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.view(&c).state, CommunityState::Removed { by_operator: true });
    assert!(bob.view(&c).actions.is_empty());
    // They have nothing to leave.
    c.owner.ban(&c.space, &alice.id, None).await.unwrap();
    alice.settle().await;
    for m in [&alice, &bob] {
        assert_eq!(m.engine.leave(&c.space).await.unwrap(), []);
    }
}

/// `sender` changes the membership of `member` in the space, as a sync
/// brings it. `FakeMatrix` does not tell an applicant how the application
/// ended.
fn membership_event(c: &Community, member: &UserId, sender: &UserId, membership: &str) -> SyncItem {
    SyncItem::Timeline(RoomEvent {
        room_id: c.space.clone(),
        event_id: EventId::new(format!("${membership}")),
        sender: sender.clone(),
        event_type: "m.room.member".into(),
        state_key: Some(member.as_str().to_owned()),
        origin_server_ts: c.clock.now(),
        content: json!({ "membership": membership }),
        encryption: EventEncryption::Plain,
        replaces: None,
        sent_as: None,
    })
}

#[tokio::test]
async fn leaving_and_applying_again_at_once_is_an_application() {
    let c = Community::new("approval").await;
    for (name, restart) in [("bob", false), ("carol", true)] {
        let mut bob = c.insider(name).await;
        bob.engine.leave(&c.space).await.unwrap();
        bob.engine.apply(c.here(), Some("还是想加入")).await.unwrap();
        if restart {
            bob = bob.restart(&c).await;
            bob.engine.begin().await.unwrap();
        }
        // Only now a sync brings the leave.
        let items = bob.client.sync_once(Duration::ZERO).await.unwrap();
        let left = |item: &&SyncItem| {
            matches!(item, SyncItem::Timeline(event) if event.room_id == c.space
                && event.state_key.as_deref() == Some(bob.id.as_str())
                && event.content["membership"] == "leave")
        };
        let old = items.iter().find(left).expect("the leave comes with the sync");
        bob.engine.handle(old).await.unwrap();
        assert_eq!(bob.view(&c).state, CommunityState::Applied, "{name}");

        // Once: the next leave ends this application, for example where the
        // account is used elsewhere.
        if restart {
            bob = bob.restart(&c).await;
            bob.engine.begin().await.unwrap();
        }
        assert_eq!(bob.view(&c).state, CommunityState::Applied, "{name}");
        let left = membership_event(&c, &bob.id, &bob.id, "leave");
        bob.engine.handle(&left).await.unwrap();
        assert_eq!(bob.view(&c).state, CommunityState::Left, "{name}");
    }
}

#[tokio::test]
async fn a_refusal_right_after_applying_again_counts() {
    let c = Community::new("approval").await;
    let bob = c.insider("bob").await;
    bob.engine.leave(&c.space).await.unwrap();
    bob.engine.apply(c.here(), None).await.unwrap();
    // The sync names only the last leave, which the owner made.
    let refused = membership_event(&c, &bob.id, &user("owner"), "leave");
    bob.engine.handle(&refused).await.unwrap();
    assert_eq!(bob.view(&c).state, CommunityState::Rejected);
    // No leave of this device is still to come.
    bob.engine.apply(c.here(), None).await.unwrap();
    let left = membership_event(&c, &bob.id, &bob.id, "leave");
    bob.engine.handle(&left).await.unwrap();
    assert_eq!(bob.view(&c).state, CommunityState::Left);
}

#[tokio::test]
async fn an_application_withdrawn_at_once_stays_withdrawn() {
    let c = Community::new("approval").await;
    let bob = c.insider("bob").await;
    bob.engine.leave(&c.space).await.unwrap();
    // The events of an application and of its withdrawal come with one sync,
    // when both are done.
    for membership in ["knock", "leave"] {
        let old = membership_event(&c, &bob.id, &bob.id, membership);
        bob.engine.handle(&old).await.unwrap();
        assert_eq!(bob.view(&c).state, CommunityState::Left, "{membership}");
    }
    // An application this device learns of only now is a new one.
    let applied = membership_event(&c, &bob.id, &bob.id, "knock");
    bob.engine.handle(&applied).await.unwrap();
    assert_eq!(bob.view(&c).state, CommunityState::Applied);
}

/// The leave that undoes `member`'s join, as the community's server or the
/// member's own writes it (`error` of `org.usir.cause`).
fn undone(c: &Community, member: &UserId, sender: &UserId, limit: &str, max: u32) -> SyncItem {
    let error = json!({ "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "limit": limit, "max": max });
    SyncItem::Timeline(RoomEvent {
        room_id: c.space.clone(),
        event_id: EventId::new("$undone"),
        sender: sender.clone(),
        event_type: "m.room.member".into(),
        state_key: Some(member.as_str().to_owned()),
        origin_server_ts: c.clock.now(),
        content: json!({
            "membership": "leave",
            events::CAUSE_FIELD: { "v": 1, "event_id": "$join", "error": error },
        }),
        encryption: EventEncryption::Plain,
        replaces: None,
        sent_as: None,
    })
}

#[tokio::test]
async fn a_join_that_a_server_undid_shows_why_until_the_member_joins_again() {
    let c = Community::new("open").await;
    for (name, sender, limit, max, reached) in [
        // The community's server, for a member of another one.
        ("bob", user("usir-service"), "members", 5000, JoinLimit::Members),
        // The member's own server, in the member's name.
        (
            "carol",
            user("carol"),
            "joined_communities",
            200,
            JoinLimit::JoinedCommunities,
        ),
    ] {
        let member = c.member(name).await;
        member.engine.join(c.here()).await.unwrap();
        assert_eq!(member.view(&c).state, CommunityState::Member, "{name}");
        c.service.kick(&c.space, &member.id, None).await.unwrap();
        let updates = member.engine.handle(&undone(&c, &member.id, &sender, limit, max)).await;
        assert!(changed(&updates.unwrap(), &c.space), "{name}");
        let undone = CommunityState::JoinUndone {
            limit: Some(reached),
            max: Some(max),
        };
        assert_eq!(member.view(&c).state, undone, "{name}");
        assert_eq!(member.view(&c).since, Some(c.clock.now()), "{name}");
        assert!(member.view(&c).actions.is_empty(), "{name}");

        // Still so after a restart, until the member joins again.
        let member = member.restart(&c).await;
        member.engine.begin().await.unwrap();
        assert_eq!(member.view(&c).state, undone, "{name}");
        member.engine.join(c.here()).await.unwrap();
        assert_eq!(member.view(&c).state, CommunityState::Member, "{name}");
        assert_eq!(member.view(&c).since, None, "{name}");
        member.engine.leave(&c.space).await.unwrap();
        assert_eq!(member.view(&c).state, CommunityState::Left, "{name}");
    }
}

#[tokio::test]
async fn applying_after_an_undone_join_is_an_application() {
    let c = Community::new("approval").await;
    let bob = c.insider("bob").await;
    c.service.kick(&c.space, &bob.id, None).await.unwrap();
    let full = undone(&c, &bob.id, &user("usir-service"), "members", 5000);
    bob.engine.handle(&full).await.unwrap();
    assert!(matches!(bob.view(&c).state, CommunityState::JoinUndone { .. }));
    bob.engine.apply(c.here(), None).await.unwrap();
    assert_eq!(bob.view(&c).state, CommunityState::Applied);
}

#[tokio::test]
async fn a_member_removed_right_after_joining_asks_no_further_channel() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    *knobs.undoes_join.lock().unwrap() = Some((c.service.clone(), c.space.clone()));
    bob.engine.join(c.elsewhere()).await.unwrap();
    // The first channel refuses him; without a wait he learns that he is
    // out of the space, and leaves the other channels alone.
    c.clock.advance(INVITED_WITHIN);
    let mut joins = Box::pin(bob.engine.tick());
    let joined = futures::poll!(joins.as_mut());
    assert!(matches!(joined, Poll::Ready(Ok(_))), "{joined:?}");
    drop(joins);
    assert_eq!(knobs.joins_tried.load(Ordering::SeqCst), 2, "the space and one channel");
    bob.settle().await;
    assert!(matches!(bob.view(&c).state, CommunityState::Removed { .. }));

    // He may try again, and joins the channels then.
    bob.join_uninvited(&c).await;
    for (key, ..) in CHANNELS {
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
}

#[tokio::test]
async fn an_old_leave_does_not_keep_a_member_out_of_the_channels() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.join_uninvited(&c).await;
    bob.settle().await;
    bob.engine.leave(&c.space).await.unwrap();
    bob.settle().await;

    // He joins again. The first channel's server has not heard of it, and
    // neither has this device's last sync: that he is out of the space by
    // it is how he left before.
    *knobs.not_heard_yet.lock().unwrap() = Some(c.room("general").clone());
    knobs.behind.store(true, Ordering::SeqCst);
    bob.engine.join(c.elsewhere()).await.unwrap();
    c.clock.advance(INVITED_WITHIN);
    let mut joins = Box::pin(bob.engine.tick());
    assert!(matches!(futures::poll!(joins.as_mut()), Poll::Ready(Ok(_))));
    drop(joins);
    assert_eq!(bob.view(&c).state, CommunityState::Member);
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    let minute = c.clock.now().saturating_add(RETRY_AFTER);
    assert_eq!(bob.engine.next_deadline(), Some(minute));

    // The sync with the join lets him into every channel.
    knobs.behind.store(false, Ordering::SeqCst);
    bob.settle().await;
    for (key, ..) in CHANNELS {
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
    assert_eq!(bob.engine.next_deadline(), None);
}

/// A member leaves and comes back before this device has synced. Then one
/// sync brings both, and how they got out of the channels after the join of
/// the space.
#[tokio::test]
async fn a_member_who_comes_back_at_once_gets_into_the_channels() {
    for (elsewhere, invited) in [(false, true), (false, false), (true, true), (true, false)] {
        let case = format!("left with another client: {elsewhere}, invited: {invited}");
        let c = Community::new("open").await;
        let bob = c.member("bob").await;
        bob.join_uninvited(&c).await;
        bob.settle().await;
        if elsewhere {
            bob.client.leave(&c.space).await.unwrap();
            for room in c.rooms.values() {
                c.service.kick(room, &bob.id, None).await.unwrap();
            }
        } else {
            bob.engine.leave(&c.space).await.unwrap();
        }
        c.clock.advance(Duration::from_secs(1));
        bob.engine.join(c.elsewhere()).await.unwrap();
        if invited {
            for room in c.rooms.values() {
                c.service.invite(room, &bob.id).await.unwrap();
            }
        }
        bob.settle().await;
        if !invited {
            bob.stay_uninvited(&c).await;
        }
        for (key, ..) in CHANNELS {
            assert_eq!(bob.access(&c, key), full(), "{case}, {key}");
        }
        assert_eq!(bob.engine.next_deadline(), None, "{case}");
    }
}

/// The app knows by its own clock when it joined, until the server says so.
/// How the member left before has the time of the server, whose clock may be
/// ahead. The server left the end of the first membership out of the sync.
#[tokio::test]
async fn an_old_leave_is_older_than_the_join_whatever_the_clocks_say() {
    for (readable, leaves_first) in [(true, true), (true, false), (false, true), (false, false)] {
        let case = format!("the space could be read: {readable}, the leaves came first: {leaves_first}");
        let c = Community::new("open").await;
        let (bob, knobs) = c.flaky_member("bob").await;
        knobs.ahead.store(3_600_000, Ordering::SeqCst);
        bob.join_uninvited(&c).await;
        bob.settle().await;
        bob.engine.leave(&c.space).await.unwrap();
        let mut leaves = bob.client.sync_once(Duration::ZERO).await.unwrap();
        leaves.retain(|item| matches!(item, SyncItem::Timeline(e) if e.room_id != c.space));
        assert_eq!(leaves.len(), CHANNELS.len(), "{case}");
        c.clock.advance(Duration::from_secs(1));
        knobs.state_unreadable.store(!readable, Ordering::SeqCst);
        bob.engine.join(c.elsewhere()).await.unwrap();
        knobs.state_unreadable.store(false, Ordering::SeqCst);
        let news = bob.client.sync_once(Duration::ZERO).await.unwrap();
        let joined = news.into_iter().find_map(|item| match item {
            SyncItem::Timeline(e) if e.content["membership"] == "join" => Some(SyncItem::State(e)),
            _ => None,
        });
        let items = if leaves_first {
            leaves.into_iter().chain(joined).collect::<Vec<_>>()
        } else {
            joined.into_iter().chain(leaves).collect()
        };
        assert_eq!(items.len(), CHANNELS.len() + 1, "{case}");
        for item in &items {
            bob.engine.handle(item).await.unwrap();
        }
        bob.stay_uninvited(&c).await;
        for (key, ..) in CHANNELS {
            assert_eq!(bob.access(&c, key), full(), "{case}, {key}");
        }
    }
}

/// The phone keeps how the member left the channels, which says nothing any
/// more once they are back in the space.
#[tokio::test]
async fn how_a_member_left_does_not_keep_them_out_after_a_restart() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.join_uninvited(&c).await;
    bob.settle().await;
    bob.engine.leave(&c.space).await.unwrap();
    bob.settle().await;
    let bob = bob.restart_flaky(&c, &knobs).await;
    bob.engine.begin().await.unwrap();
    bob.join_uninvited(&c).await;
    for (key, ..) in CHANNELS {
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
}

/// With another client a member can leave a single channel. The reconciler
/// does not bring them back, and neither does the app, also when they left
/// as soon as they were in. Whoever invites them can.
#[tokio::test]
async fn a_channel_left_with_another_client_stays_left_until_an_invitation() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    bob.engine.join(c.elsewhere()).await.unwrap();
    for room in c.rooms.values() {
        c.service.invite(room, &bob.id).await.unwrap();
    }
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), full());
    bob.client.leave(c.room("general")).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.engine.next_deadline(), None);
    c.clock.advance(Duration::from_secs(3_600));
    bob.engine.tick().await.unwrap();
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    c.owner.invite(c.room("general"), &bob.id).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), full());
}

/// Whoever is in the space and was taken out of a channel gets in again: the
/// reconciler invites them, or else the app joins on its own after the same
/// wait. While they are banned from it there is no point in trying.
#[tokio::test]
async fn a_member_taken_out_of_a_channel_gets_in_again() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    let tried = || knobs.joins_tried.load(Ordering::SeqCst);
    bob.join_uninvited(&c).await;
    bob.settle().await;
    let general = c.room("general");
    for (invited, banned) in [(false, false), (true, false), (false, true)] {
        let case = format!("invited: {invited}, banned: {banned}");
        c.clock.advance(Duration::from_secs(3_600));
        let before = tried();
        if banned {
            c.service.ban(general, &bob.id, None).await.unwrap();
            bob.settle().await;
            assert_eq!(bob.engine.next_deadline(), None, "{case}");
            c.service.unban(general, &bob.id, None).await.unwrap();
        } else {
            c.service.kick(general, &bob.id, None).await.unwrap();
        }
        bob.settle().await;
        assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined, "{case}");
        let due = c.clock.now().saturating_add(INVITED_WITHIN);
        assert_eq!(bob.engine.next_deadline(), Some(due), "{case}");
        if invited {
            c.service.invite(general, &bob.id).await.unwrap();
            bob.settle().await;
        } else {
            bob.stay_uninvited(&c).await;
        }
        assert_eq!(bob.access(&c, "general"), full(), "{case}");
        assert_eq!(tried(), before + u32::from(!invited), "{case}");
        bob.settle().await;
    }
}

/// The invitation was on its way when the app joined the channel on its
/// own. An invitation means the account is not in the channel, so the app
/// looks again, and finds that it is in it after all.
#[tokio::test]
async fn an_invitation_to_a_channel_the_member_is_in_looks_again() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    bob.join_uninvited(&c).await;
    bob.settle().await;
    let late = SyncItem::Invited {
        room_id: c.room("general").clone(),
        inviter: Some(user("usir-service")),
    };
    assert!(changed(&bob.engine.handle(&late).await.unwrap(), &c.space));
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), full());
    assert_eq!(
        membership_in(&c.owner, c.room("general"), &bob.id).await,
        Some(Membership::Join)
    );
}

/// An invitation that the app could not accept yet is over once it is taken
/// back.
#[tokio::test]
async fn an_invitation_taken_back_does_not_keep_a_member_out() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.engine.join(c.elsewhere()).await.unwrap();
    bob.settle().await;
    knobs.joins_to_fail.store(u32::MAX, Ordering::SeqCst);
    c.service.invite(c.room("general"), &bob.id).await.unwrap();
    let items = bob.client.sync_once(Duration::ZERO).await.unwrap();
    for item in &items {
        with_time(&c.clock, bob.engine.handle(item)).await.unwrap();
    }
    knobs.joins_to_fail.store(0, Ordering::SeqCst);
    c.service.kick(c.room("general"), &bob.id, None).await.unwrap();
    bob.settle().await;
    bob.stay_uninvited(&c).await;
    for (key, ..) in CHANNELS {
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
}

/// Whether a future said that it can go on.
#[derive(Default)]
struct GoesOn(AtomicBool);

impl Wake for GoesOn {
    fn wake(self: Arc<Self>) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Lets `future` finish, with the clock going on whenever it waits. It may
/// also let others go first, which takes no time unless it does nothing else.
async fn with_time<T>(clock: &ManualClock, future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let goes_on = Arc::new(GoesOn::default());
    let mut turns = 0;
    loop {
        let waker = Waker::from(goes_on.clone());
        if let Poll::Ready(out) = future.as_mut().poll(&mut Context::from_waker(&waker)) {
            return out;
        }
        // Whatever it lets go first is told so by the runtime.
        tokio::task::yield_now().await;
        turns += 1;
        let waits = !goes_on.0.swap(false, Ordering::SeqCst) || turns > 50;
        if waits && clock.advance_to_next().is_some() {
            turns = 0;
        }
        assert!(turns < 100, "stuck without a sleep");
    }
}

/// In a community of thousands it takes minutes until its server has heard
/// of a member on another one.
#[tokio::test]
async fn a_member_the_server_has_not_heard_of_asks_again_until_it_has() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    let tried = || knobs.joins_tried.load(Ordering::SeqCst);
    knobs.refuse(c.rooms.values());
    bob.join_uninvited(&c).await;
    // The space; the first channel for ten seconds, the others once.
    let round = 21 + 3;
    assert_eq!(tried(), 1 + round);

    for minutes in [1, 2, 4, 8, 16, 32, 60, 60] {
        let next = c.clock.now().saturating_add(Duration::from_secs(minutes * 60));
        assert_eq!(bob.engine.next_deadline(), Some(next));
        // Nothing that happens in the community starts it all over, nor
        // does his own join, which his server has sent along by then.
        c.write_status(&[]).await;
        bob.settle().await;
        c.clock.set(Timestamp::from_millis(next.as_millis() - 1));
        assert!(bob.engine.tick().await.unwrap().is_empty());
        let before = tried();
        c.clock.set(next);
        let updates = with_time(&c.clock, bob.engine.tick()).await.unwrap();
        assert!(changed(&updates, &c.space));
        assert_eq!(tried(), before + round, "after {minutes}");
        assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    }

    // After a restart it asks as soon as it has waited for invitations.
    let bob = bob.restart_flaky(&c, &knobs).await;
    let before = tried();
    bob.engine.begin().await.unwrap();
    assert_eq!(tried(), before);
    bob.stay_uninvited(&c).await;
    assert_eq!(tried(), before + round);
    knobs.refuse([]);
    c.clock.set(bob.engine.next_deadline().unwrap());
    bob.engine.tick().await.unwrap();
    for (key, ..) in CHANNELS {
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
    assert_eq!(bob.engine.next_deadline(), None);
}

/// Once some of the channels let the member in, the others will soon: the
/// waits start small again. So they do in the next membership.
#[tokio::test]
async fn the_waits_for_channels_start_small_again() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    let round = async |minutes: i64| {
        let next = bob.engine.next_deadline().expect("another round");
        assert_eq!(next.as_millis() - c.clock.now().as_millis(), minutes * 60_000);
        c.clock.set(next);
        with_time(&c.clock, bob.engine.tick()).await.unwrap();
    };
    knobs.refuse(c.rooms.values());
    bob.join_uninvited(&c).await;
    round(1).await;
    round(2).await;
    knobs.refuse([c.room("talk")]);
    round(4).await;
    assert_eq!(bob.access(&c, "general"), full());
    assert_eq!(bob.access(&c, "talk"), ChannelAccess::NotJoined);
    round(1).await;
    round(2).await;

    bob.engine.leave(&c.space).await.unwrap();
    assert_eq!(bob.engine.next_deadline(), None);
    knobs.refuse(c.rooms.values());
    bob.join_uninvited(&c).await;
    round(1).await;
    round(2).await;
    // The same on another of their devices.
    let other = c.server.logged_in_client("bob").await;
    other.leave(&c.space).await.unwrap();
    other.join_via(&c.space, &[]).await.unwrap();
    bob.settle().await;
    bob.stay_uninvited(&c).await;
    round(1).await;
    round(2).await;
}

/// The server invites members of other servers to its channels. Their own
/// servers sign that join, so it works while the channels still refuse them.
#[tokio::test]
async fn an_invitation_lets_in_a_member_the_server_has_not_heard_of() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    let tried = || knobs.joins_tried.load(Ordering::SeqCst);
    knobs.refuse(c.rooms.values());
    bob.join_uninvited(&c).await;

    // It cannot be accepted at once, and is not passed over later.
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    c.service.invite(c.room("general"), &bob.id).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    let before = tried();
    c.clock.set(bob.engine.next_deadline().unwrap());
    bob.engine.tick().await.unwrap();
    assert_eq!(bob.access(&c, "general"), full());
    assert_eq!(tried(), before, "more invitations may come");
    bob.stay_uninvited(&c).await;
    assert_eq!(tried(), before + 21 + 2, "the other three");

    let before = tried();
    for key in ["announcements", "files", "talk"] {
        c.service.invite(c.room(key), &bob.id).await.unwrap();
        bob.settle().await;
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
    assert_eq!(tried(), before);
    assert_eq!(bob.engine.next_deadline(), None);
}

#[tokio::test]
async fn a_dissolved_community_is_not_asked_again() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    knobs.refuse(c.rooms.values());
    bob.join_uninvited(&c).await;
    assert!(bob.engine.next_deadline().is_some());
    let marker = json!({ "v": 1, "dissolved_ts": c.clock.now().as_millis() });
    let marker = StateEvent::new(events::DISSOLVED, marker);
    c.service.send_state(&c.space, marker).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.engine.next_deadline(), None);
}

#[tokio::test]
async fn channels_that_let_nobody_in_are_tried_again_after_joining_anew() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    let general = c.room("general");
    let rule = c.service.state(general, "m.room.join_rules", "").await.unwrap();
    let set_rule = |content: Value| {
        c.service
            .send_state(general, StateEvent::new("m.room.join_rules", content))
    };
    set_rule(json!({ "join_rule": "invite" })).await.unwrap();
    bob.join_uninvited(&c).await;
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    assert_eq!(bob.access(&c, "talk"), full());

    // Not asked again and again while he stays.
    set_rule(rule.expect("the channel's join rule")).await.unwrap();
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    // Out and in again: everything is tried anew.
    bob.engine.leave(&c.space).await.unwrap();
    bob.join_uninvited(&c).await;
    assert_eq!(bob.access(&c, "general"), full());
}

#[tokio::test]
async fn ordinary_members_get_handles_and_no_account_ids() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    let bob = c.member("bob").await;
    for m in [&alice, &bob] {
        m.engine.join(c.here()).await.unwrap();
    }
    alice.settle().await;
    let list = alice.engine.members(&c.space).unwrap();
    // The owner, alice and bob; never the service account.
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].role, Role::Owner);
    assert!(list.iter().all(|m| m.user_id.is_none()));
    let handles: Vec<_> = list.iter().map(|m| m.handle.clone()).collect();
    assert!(handles.iter().all(|h| h.len() == 32));
    let found: BTreeSet<UserId> = handles
        .iter()
        .map(|h| alice.engine.member(&c.space, h).unwrap())
        .collect();
    assert!(found.contains(&bob.id) && found.contains(&user("owner")));
    // Handles stay the same while the engine runs, and belong to one space.
    assert_eq!(alice.engine.members(&c.space).unwrap()[0].handle, handles[0]);
    assert_eq!(alice.engine.member(&RoomId::new("!other"), &handles[0]), None);

    let owner = Member::new(&c, c.owner.clone(), Arc::new(MemoryArchive::new()), user("owner"));
    owner.engine.adopt(c.here()).await.unwrap();
    let list = owner.engine.members(&c.space).unwrap();
    assert!(list.iter().all(|m| m.user_id.is_some()));
}

#[tokio::test]
async fn who_sent_a_message_keeps_their_handle_after_they_left() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    let bob = c.member("bob").await;
    for m in [&alice, &bob] {
        m.engine.join(c.here()).await.unwrap();
    }
    let shown = RoomProfile {
        displayname: Some("Bob".into()),
        avatar_url: Some("mxc://hs1.usir.test/bob".into()),
    };
    bob.client.set_own_room_profile(&c.space, &shown).await.unwrap();
    let dave = c.member("dave").await;
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    alice.settle().await;
    let sender = |user: &UserId| alice.engine.sender(&c.space, user).unwrap();
    let before = sender(&bob.id);
    assert_eq!(
        (&before.display_name, &before.avatar),
        (&shown.displayname, &shown.avatar_url)
    );
    assert_eq!(before.role, Some(Role::Member));
    // Invited is not in yet.
    assert_eq!(sender(&dave.id).role, None);
    let listed = alice.engine.members(&c.space).unwrap();
    assert!(listed.iter().any(|m| m.handle == before.handle));
    assert_eq!(sender(&user("owner")).role, Some(Role::Owner));

    c.service.kick(&c.space, &bob.id, None).await.unwrap();
    alice.settle().await;
    let after = sender(&bob.id);
    assert_eq!((after.handle.as_str(), after.role), (before.handle.as_str(), None));
    assert_eq!(after.display_name.as_deref(), Some("Bob"));
    assert_eq!(alice.engine.member(&c.space, &after.handle), Some(bob.id.clone()));

    // One who left before this phone was there has a handle as well.
    let carol = sender(&user("carol"));
    assert_eq!((carol.display_name, carol.role), (None, None));
    assert_eq!(alice.engine.member(&c.space, &carol.handle), Some(user("carol")));
    assert_eq!(alice.engine.sender(&RoomId::new("!other"), &bob.id), None);
}

#[tokio::test]
async fn an_approved_applicant_is_listed_as_invited_until_they_join() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let carol = c.insider("carol").await;
    let bob = c.cross_signed_member("bob").await;
    let listed = |viewer: &Member| {
        let list = viewer.engine.members(&c.space).unwrap();
        let entry = list
            .into_iter()
            .find(|m| viewer.engine.member(&c.space, &m.handle).as_ref() == Some(&bob.id));
        entry.map(|m| m.invited)
    };
    bob.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    assert_eq!(listed(&owner), None);
    owner.engine.approve(&c.space, &bob.id, &()).await.unwrap();
    for (joined, invited) in [(false, Some(true)), (true, Some(false))] {
        if joined {
            bob.settle().await;
        }
        for viewer in [&owner, &carol] {
            viewer.settle().await;
            assert_eq!(listed(viewer), invited, "{}, joined: {joined}", viewer.id);
        }
    }
}

#[tokio::test]
async fn a_space_joined_outside_the_engine_is_found() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    alice.client.join_via(&c.space, &[SERVER.to_owned()]).await.unwrap();
    let updates = alice.settle().await;
    assert!(changed(&updates, &c.space));
    let view = alice.view(&c);
    assert_eq!(view.community, c.here());
    assert_eq!(view.state, CommunityState::Member);

    // A joined room that is not a space is left alone.
    let mallory = c.server.logged_in_client("mallory").await;
    let room = mallory.create_room(CreateRoom::default()).await.unwrap();
    mallory.invite(&room, &alice.id).await.unwrap();
    alice.client.join(&room).await.unwrap();
    assert!(alice.settle().await.is_empty());
    assert!(alice.engine.view(&room).is_none());
}

#[tokio::test]
async fn an_unreachable_server_and_a_dissolved_community_show_in_the_view() {
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();

    let updates = alice.engine.set_server_reachable(SERVER, false);
    assert_eq!(updates, [Update::Changed(c.space.clone())]);
    assert!(alice.view(&c).hints.contains(&Hint::ServerUnreachable));
    assert!(alice.engine.set_server_reachable(SERVER, false).is_empty());
    alice.engine.set_server_reachable(SERVER, true);
    assert!(!alice.view(&c).hints.contains(&Hint::ServerUnreachable));

    let at = c.clock.now();
    c.service
        .send_state(
            &c.space,
            StateEvent::new(events::DISSOLVED, json!({ "v": 1, "dissolved_ts": at.as_millis() })),
        )
        .await
        .unwrap();
    alice.settle().await;
    assert_eq!(alice.view(&c).state, CommunityState::Dissolved { at: Some(at) });
    // The community is not read from Matrix any more, but stays listed.
    assert_eq!(alice.engine.communities().len(), 1);
}

#[tokio::test]
async fn kinds_follow_the_channel_list() {
    let c = Community::new("approval").await;
    let carol = c.member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &carol.id).await.unwrap();
    carol.settle().await;
    let kinds: Vec<_> = carol.view(&c).channels.iter().map(|ch| ch.kind).collect();
    assert_eq!(
        kinds,
        [
            ChannelKind::Chat,
            ChannelKind::Announcement,
            ChannelKind::Files,
            ChannelKind::Chat
        ]
    );
}

#[tokio::test]
async fn an_approval_that_could_not_be_accepted_is_tried_again() {
    let c = Community::new("approval").await;
    let (carol, knobs) = c.flaky_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &carol.id).await.unwrap();
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    carol.settle().await;
    assert_eq!(carol.view(&c).state, CommunityState::Applied);
    let retry = c.clock.now().saturating_add(RETRY_AFTER);
    assert_eq!(carol.engine.next_deadline(), Some(retry));

    // Nothing before the retry is due; at the retry the approval goes through.
    assert!(carol.engine.tick().await.unwrap().is_empty());
    c.clock.set(retry);
    let updates = carol.engine.tick().await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(carol.view(&c).state, CommunityState::Member);
    assert_eq!(
        membership_in(&c.owner, &c.space, &carol.id).await,
        Some(Membership::Join)
    );
}

#[tokio::test]
async fn invitations_not_accepted_yet_survive_a_restart() {
    let c = Community::new("approval").await;
    let (carol, knobs) = c.flaky_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &carol.id).await.unwrap();
    carol.settle().await;
    // The channel invitation arrives, and the network drops right then.
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    c.owner.invite(c.room("announcements"), &carol.id).await.unwrap();
    carol.settle().await;
    assert!(matches!(
        carol.access(&c, "announcements"),
        ChannelAccess::Waiting { .. }
    ));

    // The server does not send the invitation again; the record has it.
    let carol = carol.restart(&c).await;
    carol.engine.begin().await.unwrap();
    assert_eq!(carol.access(&c, "announcements"), full());
    carol.settle().await;
    assert_eq!(carol.rule(&c, "announcements"), c.encrypted_rule());
}

#[tokio::test]
async fn own_joins_that_failed_are_tried_again() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.join_uninvited(&c).await;
    bob.settle().await;
    // A channel created later; its first join attempt fails.
    let mut c = c;
    let news = c.create_channel("news").await;
    c.service
        .send_state(
            &c.space,
            StateEvent::new(
                events::CHANNELS,
                channel_list(&[
                    CHANNELS[0],
                    CHANNELS[1],
                    CHANNELS[2],
                    CHANNELS[3],
                    ("news", "新闻", "chat", 4),
                ]),
            ),
        )
        .await
        .unwrap();
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    c.clock.advance(Duration::from_secs(60 * 60));
    c.write_status(&[]).await;
    bob.settle().await;
    // The invitation to it may still come.
    let wait = c.clock.now().saturating_add(INVITED_WITHIN);
    assert_eq!(bob.engine.next_deadline(), Some(wait));
    bob.stay_uninvited(&c).await;
    assert_eq!(bob.access(&c, "news"), ChannelAccess::NotJoined);
    let retry = bob.engine.next_deadline().expect("a retry");
    assert_eq!(retry, wait.saturating_add(RETRY_AFTER));
    c.clock.set(retry);
    bob.engine.tick().await.unwrap();
    assert_eq!(bob.access(&c, "news"), full());
    assert_eq!(membership_in(&c.owner, &news, &bob.id).await, Some(Membership::Join));
}

#[tokio::test]
async fn an_approval_hands_over_the_history_of_every_channel() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let earlier = one_message_each(&c, &owner, "加入前的消息").await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), Some("想一起读书")).await.unwrap();

    // The owner reviews the application with its answer.
    owner.settle().await;
    let applications = owner.engine.applications(&c.space).unwrap();
    assert_eq!(applications.len(), 1);
    assert_eq!(applications[0].user_id, carol.id);
    assert_eq!(applications[0].answer.as_deref(), Some("想一起读书"));
    assert_eq!(carol.engine.applications(&c.space), Some(Vec::new()));

    // Approving invites into the space and every channel, announcements
    // and group files first, each with its history.
    let sent = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert_eq!(sent.invited, ["announcements", "files", "general", "talk"]);
    assert_eq!(sent.stopped, None);
    carol.settle().await;
    assert_eq!(carol.view(&c).state, CommunityState::Member);
    for (key, event) in &earlier {
        assert_eq!(carol.access(&c, key), full(), "{key}");
        assert!(readable(&carol, c.room(key), event).await, "{key}");
        assert_eq!(carol.rule(&c, key), c.encrypted_rule(), "{key}");
    }
    owner.settle().await;
    assert_eq!(owner.engine.applications(&c.space), Some(Vec::new()));
}

#[tokio::test]
async fn chat_channels_hand_over_only_the_retention_period() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let old = one_message_each(&c, &owner, "保留期以前").await;
    // The community keeps chat messages 90 days.
    c.clock.advance(Duration::from_secs(91 * 24 * 60 * 60));
    let carol = c.approved(&owner, "carol").await;
    for (key, event) in &old {
        let chat = matches!(key.as_str(), "general" | "talk");
        assert_eq!(readable(&carol, c.room(key), event).await, !chat, "{key}");
    }
}

#[tokio::test]
async fn with_history_off_chat_channels_hand_over_nothing() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let earlier = one_message_each(&c, &owner, "关掉之前").await;
    c.show_settings(settings_without_history()).await;
    owner.settle().await;
    let carol = c.approved(&owner, "carol").await;
    for (key, event) in &earlier {
        let chat = matches!(key.as_str(), "general" | "talk");
        assert_eq!(readable(&carol, c.room(key), event).await, !chat, "{key}");
    }
    assert!(matches!(
        carol.access(&c, "general"),
        ChannelAccess::Joined {
            history: HistoryAccess::SinceJoined {
                reason: SinceJoinedReason::HistoryOff,
                ..
            }
        }
    ));
}

#[tokio::test]
async fn an_admin_who_joined_later_hands_over_the_history_too() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let earlier = one_message_each(&c, &owner, "管理员加入前").await;
    let bob = c.approved(&owner, "bob").await;
    // The owner appoints bob; the history bob got with his invitations he
    // hands on to the next member he approves.
    c.owner
        .send_state(
            &c.space,
            StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [bob.id] })),
        )
        .await
        .unwrap();
    bob.settle().await;
    assert_eq!(bob.view(&c).role, Role::Admin);
    let carol = c.approved(&bob, "carol").await;
    for (key, event) in &earlier {
        assert!(readable(&carol, c.room(key), event).await, "{key}");
    }
}

#[tokio::test]
async fn rejecting_withdraws_the_application() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await;
    dave.engine.apply(c.here(), Some("路过")).await.unwrap();
    owner.settle().await;
    owner.engine.reject(&c.space, &dave.id, Some("名额满了")).await.unwrap();
    let knock = c
        .owner
        .state(&c.space, "m.room.member", dave.id.as_str())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(knock["membership"], "leave");
    assert_eq!(knock["reason"], "名额满了");
    owner.settle().await;
    assert_eq!(owner.engine.applications(&c.space), Some(Vec::new()));
    dave.settle().await;
    let view = dave.view(&c);
    assert_eq!(view.state, CommunityState::Rejected);
    assert_eq!(view.reason.as_deref(), Some("名额满了"));
}

/// The app may write errors to its log: what the engine refuses, it says in
/// fixed words.
#[tokio::test]
async fn errors_name_no_account_and_no_room() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let erin = c.insider("erin").await;
    owner.settle().await;
    let (elsewhere, nobody) = (RoomId::new("!elsewhere"), user("nobody"));
    let refused = [
        owner.engine.approve(&elsewhere, &nobody, &()).await.unwrap_err(),
        owner.engine.approve(&c.space, &nobody, &()).await.unwrap_err(),
        owner.engine.invite(&c.space, &erin.id, &()).await.unwrap_err(),
        erin.engine.approve(&c.space, &nobody, &()).await.unwrap_err(),
        erin.engine.leave(&elsewhere).await.unwrap_err(),
    ];
    for error in refused {
        for name in ["@", "!", ":", "erin", "nobody", "elsewhere", "读书会"] {
            assert!(!error.message.contains(name), "{error}");
        }
    }
}

#[tokio::test]
async fn only_reviewers_approve_and_only_applications() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    let dave = c.cross_signed_member("dave").await;
    dave.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    carol.settle().await;

    // An applicant is no member, let alone a reviewer.
    let refused = carol.engine.approve(&c.space, &dave.id, &()).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
    // No application, nothing to approve or reject.
    let erin = user("erin");
    let missing = owner.engine.approve(&c.space, &erin, &()).await.unwrap_err();
    assert_eq!(missing.kind, ErrorKind::NotFound);
    let missing = owner.engine.reject(&c.space, &erin, None).await.unwrap_err();
    assert_eq!(missing.kind, ErrorKind::NotFound);
    // An ordinary member reviews nothing either.
    let carol_in = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert_eq!(carol_in.stopped, None);
    carol.settle().await;
    assert_eq!(carol.view(&c).state, CommunityState::Member);
    assert_eq!(carol.engine.applications(&c.space), Some(Vec::new()));
    let refused = carol.engine.approve(&c.space, &dave.id, &()).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
    let refused = carol.engine.invite(&c.space, &erin, &()).await.unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
}

#[tokio::test]
async fn neither_a_member_nor_somebody_banned_is_invited() {
    for mode in ["approval", "open"] {
        let c = Community::new(mode).await;
        let owner = c.owner_app().await;
        let erin = c.cross_signed_member("erin").await;
        c.server.force_join(&c.space, &erin.id).unwrap();
        let dave = c.cross_signed_member("dave").await;
        c.owner.ban(&c.space, &dave.id, None).await.unwrap();
        owner.settle().await;
        let refused = [
            (&erin.id, "USIR_COMMUNITY_ALREADY_MEMBER"),
            (&owner.id, "USIR_COMMUNITY_ALREADY_MEMBER"),
            (&dave.id, "USIR_COMMUNITY_BANNED"),
        ];
        for (id, code) in refused {
            let e = owner.engine.invite(&c.space, id, &()).await.unwrap_err();
            assert_eq!((e.kind, e.code.as_str()), (ErrorKind::Conflict, code), "{mode}");
        }
    }
}

#[tokio::test]
async fn an_open_community_invites_into_the_space_only() {
    let c = Community::new("open").await;
    let owner = c.owner_app().await;
    let refused = owner.engine.approve(&c.space, &user("erin"), &()).await.unwrap_err();
    assert_eq!(
        refused.kind,
        ErrorKind::Forbidden,
        "no applications in an open community"
    );
    let erin = c.member("erin").await;
    let sent = owner.engine.invite(&c.space, &erin.id, &()).await.unwrap();
    assert!(sent.invited.is_empty());
    assert_eq!(
        membership_in(&c.owner, &c.space, &erin.id).await,
        Some(Membership::Invite)
    );
    for (key, ..) in CHANNELS {
        assert_eq!(membership_in(&c.owner, c.room(key), &erin.id).await, None, "{key}");
    }
}

/// Every channel key, in the channel list's order.
const EVERY: &[&str] = &["general", "announcements", "files", "talk"];

/// The approval order of every channel.
const IN_ORDER: [&str; 4] = ["announcements", "files", "general", "talk"];

/// `member` is in every channel and reads each of `earlier`.
async fn reads_every_channel(c: &Community, member: &Member, earlier: &[(String, EventId)]) {
    member.settle().await;
    for (key, event) in earlier {
        assert_eq!(member.access(c, key), full(), "{key}");
        assert!(readable(member, c.room(key), event).await, "{key}");
    }
}

#[tokio::test]
async fn an_approval_cut_off_midway_goes_on_after_a_restart() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let earlier = one_message_each(&c, &owner, "断网之前").await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;

    // The phone loses the network after announcements.
    knobs.offline_after(1);
    let sent = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert_eq!(sent.invited, ["announcements"]);
    let (key, error) = sent.stopped.expect("stopped");
    assert_eq!((key.as_str(), error.kind), ("files", ErrorKind::Network));
    carol.settle().await;
    assert_eq!(carol.view(&c).state, CommunityState::Member);
    assert_eq!(carol.access(&c, "announcements"), full());

    // The phone restarts before the reconciler lists carol: nothing to do
    // until it does.
    let owner = owner.restart(&c).await;
    owner.engine.begin().await.unwrap();
    owner.settle().await;
    assert_eq!(owner.engine.next_deadline(), None);
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, &["general", "files", "talk"])]).await;
    owner.settle().await;
    let waiting = owner.engine.waiting(&c.space).unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].user_id, carol.id);
    assert_eq!(waiting[0].channels, ["files", "general", "talk"]);
    assert!(waiting[0].continued_here);

    // Then it goes on straight away.
    let due = owner.engine.next_deadline().expect("invitations to go on with");
    assert!(due <= c.clock.now());
    let updates = owner.engine.tick().await.unwrap();
    assert!(changed(&updates, &c.space));
    reads_every_channel(&c, &carol, &earlier).await;
    // Done: nothing more to go on with.
    assert!(!owner.engine.waiting(&c.space).unwrap()[0].continued_here);
    assert_eq!(owner.engine.next_deadline(), None);
}

#[tokio::test]
async fn the_approver_goes_on_once_the_network_is_back() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let earlier = one_message_each(&c, &owner, "断网之前").await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    knobs.offline_after(2);
    let sent = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert_eq!(sent.invited, ["announcements", "files"]);
    carol.settle().await;
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, &["general", "talk"])]).await;
    owner.settle().await;

    // A minute later, still offline: it tries once and waits again.
    let tries = knobs.history_tries();
    let retry = owner.engine.next_deadline().expect("a retry");
    assert_eq!(retry, now.saturating_add(RETRY_AFTER));
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_tries(), tries, "nothing before the minute is up");
    c.clock.set(retry);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_tries(), tries + 1);
    let retry = owner.engine.next_deadline().expect("another retry");
    assert_eq!(retry, c.clock.now().saturating_add(RETRY_AFTER));

    // Back online.
    knobs.online();
    c.clock.set(retry);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 4);
    reads_every_channel(&c, &carol, &earlier).await;
}

/// The list of those who wait says which of them this phone goes on with. The
/// app hears of it although nothing comes from the server.
#[tokio::test]
async fn the_app_hears_whose_invitations_the_phone_goes_on_with() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let carol = c.cross_signed_member("carol").await;
    let dave = c.cross_signed_member("dave").await;
    let now = c.clock.now();
    let missing: &[&str] = &["general", "talk"];
    for member in [&carol, &dave] {
        c.server.force_join(&c.space, &member.id).unwrap();
    }
    c.write_status(&[(&carol.id, now, missing), (&dave.id, now, missing)])
        .await;
    owner.settle().await;
    let goes_on = |member: &Member| {
        let waiting = owner.engine.waiting(&c.space).unwrap();
        let own = waiting.iter().find(|w| w.user_id == member.id);
        own.unwrap().continued_here
    };
    let begins_with = async |member: &Member| {
        assert!(!goes_on(member));
        knobs.offline_after(1);
        let whom = std::slice::from_ref(&member.id);
        let done = owner.engine.complete_invites(&c.space, whom, &()).await.unwrap();
        assert_eq!(done[0].1.invited, ["general"]);
        assert!(goes_on(member));
        assert!(owner.hears_at_once(&c).await);
    };

    // The rest goes out a little later, while something else goes on.
    begins_with(&carol).await;
    knobs.online();
    knobs.limited.store(1, Ordering::SeqCst);
    let whom = std::slice::from_ref(&carol.id);
    let complete = owner.engine.complete_invites(&c.space, whom, &());
    let meanwhile = async {
        while knobs.limited.load(Ordering::SeqCst) > 0 {
            tokio::task::yield_now().await;
        }
        assert!(owner.hears_at_once(&c).await);
        assert_eq!(owner.engine.tick().await.unwrap(), []);
        c.clock.advance(LIMIT);
    };
    let (done, ()) = futures::join!(complete, meanwhile);
    assert!(done.unwrap()[0].1.stopped.is_none());
    assert!(!goes_on(&carol));
    assert!(owner.hears_at_once(&c).await);

    // It lets go of them after some weeks.
    begins_with(&dave).await;
    c.clock.advance(CONTINUE_FOR);
    assert!(goes_on(&dave));
    assert!(owner.hears_at_once(&c).await);
    assert!(!goes_on(&dave));
    assert_eq!(owner.engine.next_deadline(), None);
}

#[tokio::test]
async fn a_spent_budget_puts_the_invitations_off_until_the_next_day() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let earlier = one_message_each(&c, &owner, "额度用完之前").await;
    let carol = c.cross_signed_member("carol").await;
    let dave = c.cross_signed_member("dave").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    dave.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;

    // Late in the day the budget is spent: the space invitations go out,
    // the batches stop at the first key bundle.
    c.clock.advance(Duration::from_secs(20 * 60 * 60));
    knobs.bundles_to_fail.store(2, Ordering::SeqCst);
    for member in [&carol, &dave] {
        let sent = owner.engine.approve(&c.space, &member.id, &()).await.unwrap();
        assert!(sent.invited.is_empty());
        let (key, error) = sent.stopped.expect("stopped");
        assert_eq!((key.as_str(), error.code.as_str()), ("announcements", "M_TOO_LARGE"));
        member.settle().await;
        assert_eq!(member.view(&c).state, CommunityState::Member);
    }
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, EVERY), (&dave.id, now, EVERY)]).await;
    owner.settle().await;

    // Nothing more today; shortly after midnight UTC it goes on.
    let midnight = next_budget_day(now);
    assert_eq!(midnight, ManualClock::DEFAULT_START.saturating_add(BUDGET_DAY));
    let due = owner.engine.next_deadline().expect("the next day");
    assert!(
        midnight <= due && due < midnight.saturating_add(NEXT_DAY_SPREAD),
        "{due:?}"
    );
    let tries = knobs.history_tries();
    c.clock.set(midnight.saturating_sub(Duration::from_secs(1)));
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_tries(), tries);

    // Still spent then: carol stops again and dave waits with her.
    c.clock.set(due);
    knobs.bundles_to_fail.store(1, Ordering::SeqCst);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_tries(), tries + 1, "one try only");
    assert_eq!(knobs.history_invites(), 0);

    // The day after, dave goes first, having stopped fewer times: should
    // carol's bundle be the one too large, she no longer holds him up. The
    // phone loses the network after his four channels.
    let due = owner.engine.next_deadline().expect("the day after");
    assert!(due >= midnight.saturating_add(BUDGET_DAY));
    c.clock.set(due);
    knobs.offline_after(4);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 4);
    reads_every_channel(&c, &dave, &earlier).await;
    carol.settle().await;
    assert_eq!(
        carol.access(&c, "announcements"),
        ChannelAccess::Waiting {
            waiting: Waiting::ForAdmin
        }
    );

    // A minute later carol gets every channel with the history too.
    knobs.online();
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 8);
    reads_every_channel(&c, &carol, &earlier).await;
}

/// What a batch of `total` invitations tells its reporter from `done` on
/// while nothing holds it up.
fn channels_from(done: usize, total: usize) -> Vec<(Step, usize, usize)> {
    (done..=total).map(|n| (Step::Channels, n, total)).collect()
}

#[tokio::test]
async fn approvals_and_completions_report_every_invitation() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let carol = c.cross_signed_member("carol").await;
    let dave = c.cross_signed_member("dave").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    dave.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;

    // The space, then the four channels.
    let reporter = Recorder::default();
    owner.engine.approve(&c.space, &carol.id, &reporter).await.unwrap();
    let mut whole = vec![(Step::Space, 0, 5), (Step::Space, 1, 5)];
    whole.extend(channels_from(1, 5));
    assert_eq!(reporter.seen(), whole);

    // dave's stops after announcements, and says how far it got.
    knobs.offline_after(1);
    let reporter = Recorder::default();
    owner.engine.approve(&c.space, &dave.id, &reporter).await.unwrap();
    assert_eq!(reporter.seen().last(), Some(&(Step::Channels, 2, 5)));
    knobs.online();

    // Both are still on the waiting list, which lags behind: what went out
    // already counts as dealt with, for both members together.
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, EVERY), (&dave.id, now, EVERY)]).await;
    carol.settle().await;
    dave.settle().await;
    owner.settle().await;
    let reporter = Recorder::default();
    let done = owner
        .engine
        .complete_invites(&c.space, &[carol.id.clone(), dave.id.clone()], &reporter)
        .await
        .unwrap();
    let invited: Vec<_> = done.iter().map(|(_, sent)| sent.invited.len()).collect();
    assert_eq!(invited, [0, 3]);
    assert_eq!(
        reporter.seen(),
        [(Step::Channels, 4, 8), (Step::Channels, 5, 8)]
            .into_iter()
            .chain(channels_from(6, 8))
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn a_cancelled_approval_is_left_to_the_admin() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let earlier = one_message_each(&c, &owner, "取消之前").await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;

    // Cancelled before anything went out: the application still waits.
    let reporter = Recorder::cancelling_on(Step::Space, 0, 5);
    reporter.cancel();
    let cancelled = owner.engine.approve(&c.space, &carol.id, &reporter).await.unwrap_err();
    assert_eq!(cancelled.kind, ErrorKind::Cancelled);
    assert!(reporter.seen().is_empty());
    owner.settle().await;
    assert_eq!(owner.engine.applications(&c.space).unwrap().len(), 1);
    carol.settle().await;
    assert_eq!(carol.view(&c).state, CommunityState::Applied);

    // Approved after all, and cancelled once the space and announcements
    // went out: carol is a member, and nothing more goes out.
    let reporter = Recorder::cancelling_on(Step::Channels, 2, 5);
    let cancelled = owner.engine.approve(&c.space, &carol.id, &reporter).await.unwrap_err();
    assert_eq!(cancelled.kind, ErrorKind::Cancelled);
    assert_eq!(knobs.history_invites(), 1);
    carol.settle().await;
    assert_eq!(carol.access(&c, "announcements"), full());
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, &["files", "general", "talk"])]).await;
    owner.settle().await;

    // This device does not go on with it, not after a restart either.
    let waiting = owner.engine.waiting(&c.space).unwrap();
    assert_eq!(waiting.len(), 1);
    assert!(!waiting[0].continued_here);
    assert_eq!(owner.engine.next_deadline(), None);
    let restarted = owner.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    restarted.settle().await;
    assert_eq!(restarted.engine.next_deadline(), None);
    restarted.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 1);

    // The admin decides again.
    let done = owner
        .engine
        .complete_invites(&c.space, std::slice::from_ref(&carol.id), &())
        .await
        .unwrap();
    assert_eq!(done[0].1.invited, ["files", "general", "talk"]);
    reads_every_channel(&c, &carol, &earlier).await;
}

#[tokio::test]
async fn a_cancelled_completion_stops_at_the_member_it_was_at() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    // Three approvals that got no further than the space.
    knobs.offline_after(0);
    let mut members = Vec::new();
    for name in ["bob", "carol", "dave"] {
        let member = c.cross_signed_member(name).await;
        member.engine.apply(c.here(), None).await.unwrap();
        owner.settle().await;
        owner.engine.approve(&c.space, &member.id, &()).await.unwrap();
        member.settle().await;
        members.push(member);
    }
    let now = c.clock.now();
    let listed: Vec<_> = members.iter().map(|m| (&m.id, now, EVERY)).collect();
    c.write_status(&listed).await;
    owner.settle().await;
    knobs.online();
    let here = |owner: &Member| -> Vec<bool> {
        let waiting = owner.engine.waiting(&c.space).unwrap();
        waiting.iter().map(|w| w.continued_here).collect()
    };
    assert_eq!(here(&owner), [true, true, true]);

    // Cancelled at carol, after her announcements.
    let everyone: Vec<UserId> = members.iter().map(|m| m.id.clone()).collect();
    let reporter = Recorder::cancelling_on(Step::Channels, 5, 12);
    let cancelled = owner
        .engine
        .complete_invites(&c.space, &everyone, &reporter)
        .await
        .unwrap_err();
    assert_eq!(cancelled.kind, ErrorKind::Cancelled);
    assert_eq!(knobs.history_invites(), 5);
    // bob is done and carol left to the admin; dave is as he was.
    assert_eq!(here(&owner), [false, false, true]);

    // Asked again, cancelled with carol's last channel: dave is not touched.
    let reporter = Recorder::cancelling_on(Step::Channels, 8, 12);
    let cancelled = owner
        .engine
        .complete_invites(&c.space, &everyone, &reporter)
        .await
        .unwrap_err();
    assert_eq!(cancelled.kind, ErrorKind::Cancelled);
    assert_eq!(here(&owner), [false, false, true]);
}

#[tokio::test]
async fn an_approval_can_be_cancelled_while_another_runs() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let carol = c.cross_signed_member("carol").await;
    let dave = c.cross_signed_member("dave").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    dave.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;

    // carol's approval waits out a rate limit; dave's waits for it.
    knobs.limited.store(1, Ordering::SeqCst);
    let (of_carol, of_dave) = (Recorder::default(), Recorder::default());
    let mut first = Box::pin(owner.engine.approve(&c.space, &carol.id, &of_carol));
    assert!(futures::poll!(first.as_mut()).is_pending());
    assert_eq!(of_carol.seen().last(), Some(&(Step::RateLimited(LIMIT), 1, 5)));
    let mut second = Box::pin(owner.engine.approve(&c.space, &dave.id, &of_dave));
    assert!(futures::poll!(second.as_mut()).is_pending());
    assert!(of_dave.seen().is_empty());

    // Cancelled there, it ends at once, and carol's goes on.
    of_dave.cancel();
    let cancelled = second.await.unwrap_err();
    assert_eq!(cancelled.kind, ErrorKind::Cancelled);
    c.clock.advance(LIMIT);
    let sent = first.await.unwrap();
    assert_eq!(sent.invited, IN_ORDER);
    assert_eq!(sent.waits.rate_limited, 1);
    owner.settle().await;
    let waiting = owner.engine.applications(&c.space).unwrap();
    assert_eq!(waiting.iter().map(|a| &a.user_id).collect::<Vec<_>>(), [&dave.id]);
}

#[tokio::test]
async fn an_approval_holds_up_neither_the_sync_nor_the_user() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;

    // carol's approval waits out a rate limit at the first channel.
    knobs.limited.store(1, Ordering::SeqCst);
    let mut approval = Box::pin(owner.engine.approve(&c.space, &carol.id, &()));
    assert!(futures::poll!(approval.as_mut()).is_pending());

    // Meanwhile she joins, dave applies and the owner turns him down.
    carol.settle().await;
    let dave = c.member("dave").await;
    dave.engine.apply(c.here(), None).await.unwrap();
    owner.settle().now_or_never().expect("the sync goes on");
    let applications = owner.engine.applications(&c.space).unwrap();
    assert_eq!(applications.iter().map(|a| &a.user_id).collect::<Vec<_>>(), [&dave.id]);
    let rejected = owner.engine.reject(&c.space, &dave.id, None).now_or_never();
    rejected.expect("so does the user").unwrap();

    // The reconciler lists carol already: a tick leaves her to the approval
    // that is under way, and has nothing else to do.
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, EVERY)]).await;
    owner.settle().await;
    assert!(owner.engine.waiting(&c.space).unwrap()[0].continued_here);
    assert_eq!(owner.engine.next_deadline(), None);
    let tries = knobs.history_tries();
    owner
        .engine
        .tick()
        .now_or_never()
        .expect("nothing to wait for")
        .unwrap();
    assert_eq!(knobs.history_tries(), tries);

    c.clock.advance(LIMIT);
    assert_eq!(approval.await.unwrap().invited, IN_ORDER);
    assert_eq!(knobs.history_invites(), 4);
}

#[tokio::test]
async fn an_approval_stops_for_a_member_who_is_gone() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    for how in ["left", "banned"] {
        let member = c.cross_signed_member(how).await;
        member.engine.apply(c.here(), None).await.unwrap();
        owner.settle().await;
        // In the space, and the approval waits at the first channel.
        knobs.limited.store(1, Ordering::SeqCst);
        let mut approval = Box::pin(owner.engine.approve(&c.space, &member.id, &()));
        assert!(futures::poll!(approval.as_mut()).is_pending(), "{how}");
        member.settle().await;
        assert_eq!(member.view(&c).state, CommunityState::Member, "{how}");
        let now = c.clock.now();
        c.write_status(&[(&member.id, now, EVERY)]).await;
        match how {
            "left" => {
                member.engine.leave(&c.space).await.unwrap();
            }
            _ => c.service.ban(&c.space, &member.id, None).await.unwrap(),
        }
        owner.settle().await;

        // The wait over, no channel's messages go out to the account.
        c.clock.advance(LIMIT);
        let sent = approval.await.unwrap();
        assert!(sent.invited.is_empty(), "{how}");
        let (key, error) = sent.stopped.expect("stopped");
        assert_eq!(
            (key.as_str(), error.kind),
            ("announcements", ErrorKind::NotFound),
            "{how}"
        );
        assert_eq!(knobs.history_invites(), 0, "{how}");
        assert!(!owner.engine.waiting(&c.space).unwrap()[0].continued_here, "{how}");
        assert_eq!(owner.engine.next_deadline(), None, "{how}");
    }
}

/// Also where they would not get the messages.
#[tokio::test]
async fn a_member_who_is_gone_gets_no_plain_invitation_either() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    c.show_settings(settings_without_history()).await;
    let dave = c.cross_signed_member("dave").await;
    dave.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    // In the space, and the approval waits at the first chat channel.
    let limited = Midway::new(|| knobs.invites_limited.store(1, Ordering::SeqCst));
    let mut approval = Box::pin(owner.engine.approve(&c.space, &dave.id, &limited));
    assert!(futures::poll!(approval.as_mut()).is_pending());
    dave.settle().await;
    dave.engine.leave(&c.space).await.unwrap();
    owner.settle().await;

    c.clock.advance(LIMIT);
    let sent = approval.await.unwrap();
    assert_eq!(sent.invited, ["announcements", "files"]);
    let (key, error) = sent.stopped.expect("stopped");
    assert_eq!((key.as_str(), error.kind), ("general", ErrorKind::NotFound));
    let invited = membership_in(&c.owner, c.room("general"), &dave.id).await;
    assert_ne!(invited, Some(Membership::Invite));
}

#[tokio::test]
async fn an_application_gone_while_its_approval_waits_is_not_approved() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    for how in ["approved", "invited"] {
        let member = c.cross_signed_member(how).await;
        member.engine.apply(c.here(), None).await.unwrap();
        owner.settle().await;
        // The invitation into the space has to wait.
        knobs.invites_limited.store(1, Ordering::SeqCst);
        let mut approval: BoxFuture<'_, _> = match how {
            "invited" => Box::pin(owner.engine.invite(&c.space, &member.id, &())),
            _ => Box::pin(owner.engine.approve(&c.space, &member.id, &())),
        };
        assert!(futures::poll!(approval.as_mut()).is_pending(), "{how}");
        // Turned down by another admin. Withdrawn, which FakeMatrix cannot
        // do, it is gone from the owner's app the same way.
        c.owner.kick(&c.space, &member.id, None).await.unwrap();
        owner.settle().await;
        assert!(owner.engine.applications(&c.space).unwrap().is_empty(), "{how}");

        c.clock.advance(LIMIT);
        let ended = approval.await;
        let now = membership_in(&c.owner, &c.space, &member.id).await;
        if how == "invited" {
            // Asked in on purpose, applied or not.
            assert_eq!(ended.unwrap().stopped, None);
            assert_eq!(now, Some(Membership::Invite));
        } else {
            assert_eq!(ended.unwrap_err().kind, ErrorKind::NotFound, "{how}");
            assert_eq!(now, Some(Membership::Leave), "{how}");
            assert_eq!(owner.engine.next_deadline(), None, "{how}");
        }
    }
}

#[tokio::test]
async fn a_full_community_leaves_the_application_waiting() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    knobs.invites_over_limit.store(1, Ordering::SeqCst);
    let refused = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap_err();
    assert_eq!(refused.code, "USIR_COMMUNITY_LIMIT_EXCEEDED");
    assert_eq!(owner.engine.applications(&c.space).unwrap().len(), 1);
    // This device does not go on with it: nothing went out.
    assert_eq!(knobs.history_tries(), 0);
    assert_eq!(owner.engine.next_deadline(), None);

    // Somebody left: the same application is approved.
    let sent = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert_eq!((sent.invited.len(), sent.stopped), (CHANNELS.len(), None));
    carol.settle().await;
    assert_eq!(carol.view(&c).state, CommunityState::Member);
}

#[tokio::test]
async fn an_approval_that_cannot_be_accepted_shows_as_an_invitation() {
    let c = Community::new("approval").await;
    let (carol, knobs) = c.flaky_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    // Meanwhile she joined as many communities as her server lets her.
    knobs.joins_over_limit.store(1, Ordering::SeqCst);
    c.owner.invite(&c.space, &carol.id).await.unwrap();
    let updates = carol.settle().await;
    assert!(changed(&updates, &c.space));
    assert_eq!(carol.view(&c).state, CommunityState::Invited);
    // Nothing to try again on its own, also after a restart.
    assert_eq!(carol.engine.next_deadline(), None);
    let carol = carol.restart(&c).await;
    carol.engine.begin().await.unwrap();
    carol.settle().await;
    assert_eq!(carol.view(&c).state, CommunityState::Invited);

    // Out of another community, she accepts it herself.
    carol.engine.join(c.here()).await.unwrap();
    assert_eq!(carol.view(&c).state, CommunityState::Member);
}

#[tokio::test]
async fn admins_complete_what_another_device_started_only_when_asked() {
    let c = Community::new("approval").await;
    let (owner, owner_knobs) = c.owner_app_flaky().await;
    let earlier = one_message_each(&c, &owner, "补交之前").await;
    let bob = c.approved(&owner, "bob").await;
    c.owner
        .send_state(
            &c.space,
            StateEvent::new(events::ROLES, json!({ "v": 1, "admins": [bob.id] })),
        )
        .await
        .unwrap();
    bob.settle().await;
    assert_eq!(bob.view(&c).role, Role::Admin);

    // The owner's phone loses the network right after the space invitation.
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    let before = owner_knobs.history_invites();
    owner_knobs.offline_after(0);
    let sent = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert!(sent.invited.is_empty());
    carol.settle().await;
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, EVERY)]).await;
    owner.settle().await;
    bob.settle().await;

    // bob sees carol waiting, started on another device; his app leaves
    // her to him, however long she waits.
    let waiting = bob.engine.waiting(&c.space).unwrap();
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].user_id, carol.id);
    assert_eq!(waiting[0].channels, IN_ORDER);
    assert!(!waiting[0].continued_here);
    assert!(owner.engine.waiting(&c.space).unwrap()[0].continued_here);
    assert_eq!(bob.engine.next_deadline(), None);
    c.clock.advance(Duration::from_secs(60 * 60));
    bob.engine.tick().await.unwrap();
    assert_eq!(
        carol.access(&c, "announcements"),
        ChannelAccess::Waiting {
            waiting: Waiting::ForAdmin
        }
    );

    // bob decides to complete: every channel with the history.
    let done = bob
        .engine
        .complete_invites(&c.space, std::slice::from_ref(&carol.id), &())
        .await
        .unwrap();
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].0, carol.id);
    assert_eq!(done[0].1.invited, IN_ORDER);
    assert_eq!(done[0].1.stopped, None);
    reads_every_channel(&c, &carol, &earlier).await;

    // The owner's phone, back online, finds nothing left to send although
    // the waiting list has not caught up yet.
    owner_knobs.online();
    let due = owner.engine.next_deadline().expect("the owner's retry");
    c.clock.set(due.max(c.clock.now()));
    owner.engine.tick().await.unwrap();
    assert_eq!(owner_knobs.history_invites(), before);
    assert!(!owner.engine.waiting(&c.space).unwrap()[0].continued_here);
    assert_eq!(owner.engine.next_deadline(), None);

    // Members not on the list are skipped; only the owner and admins
    // complete invitations.
    let none = bob
        .engine
        .complete_invites(&c.space, &[user("erin")], &())
        .await
        .unwrap();
    assert!(none.is_empty());
    let refused = carol
        .engine
        .complete_invites(&c.space, std::slice::from_ref(&bob.id), &())
        .await
        .unwrap_err();
    assert_eq!(refused.kind, ErrorKind::Forbidden);
    assert_eq!(carol.engine.waiting(&c.space), Some(Vec::new()));
}

#[tokio::test]
async fn a_member_who_leaves_or_waits_a_month_is_let_go() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let carol = c.cross_signed_member("carol").await;
    let dave = c.cross_signed_member("dave").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    dave.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    knobs.offline_after(0);
    for member in [&carol, &dave] {
        owner.engine.approve(&c.space, &member.id, &()).await.unwrap();
        member.settle().await;
    }
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, EVERY), (&dave.id, now, EVERY)]).await;
    owner.settle().await;

    // carol leaves; the list has not caught up, but the owner's phone lets
    // her go.
    carol.engine.leave(&c.space).await.unwrap();
    owner.settle().await;
    let restarted = owner.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    for phone in [&owner, &restarted] {
        let waiting = phone.engine.waiting(&c.space).unwrap();
        assert_eq!(
            waiting
                .iter()
                .map(|w| (&w.user_id, w.continued_here))
                .collect::<Vec<_>>(),
            [(&carol.id, false), (&dave.id, true)]
        );
    }

    // dave's invitations still do not go out a month later: the phone
    // stops going on with them.
    c.clock.advance(CONTINUE_FOR);
    owner.engine.tick().await.unwrap();
    assert!(!owner.engine.waiting(&c.space).unwrap()[1].continued_here);
    knobs.online();
    assert_eq!(owner.engine.next_deadline(), None);
    let restarted = owner.restart(&c).await;
    restarted.engine.begin().await.unwrap();
    assert_eq!(restarted.engine.next_deadline(), None);
    assert_eq!(knobs.history_invites(), 0);
}

#[tokio::test]
async fn an_admin_who_is_no_longer_one_stops_going_on() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let bob_client = c.server.logged_in_client("bob").await;
    let (bob, knobs) = c.flaky_admin(bob_client, "bob").await;
    bob.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    owner.engine.approve(&c.space, &bob.id, &()).await.unwrap();
    bob.settle().await;
    let roles = |admins: Vec<&UserId>| StateEvent::new(events::ROLES, json!({ "v": 1, "admins": admins }));
    c.owner.send_state(&c.space, roles(vec![&bob.id])).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.view(&c).role, Role::Admin);

    // bob approves carol and loses the network right away; then the owner
    // takes his role away.
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    bob.settle().await;
    knobs.offline_after(0);
    bob.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    carol.settle().await;
    let now = c.clock.now();
    c.write_status(&[(&carol.id, now, EVERY)]).await;
    bob.settle().await;
    assert!(bob.engine.next_deadline().is_some());
    c.owner.send_state(&c.space, roles(Vec::new())).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.view(&c).role, Role::Member);
    assert_eq!(bob.engine.next_deadline(), None);
    knobs.online();
    c.clock.advance(RETRY_AFTER);
    bob.engine.tick().await.unwrap();
    assert_eq!(knobs.history_tries(), 1, "only the try that lost the network");
}

/// `org.usir.community.application_closed` as the community's server sends
/// it (C4).
fn closing(space: &RoomId, server: &str, outcome: &str, event_id: &str, ts: Timestamp, reason: Option<&str>) -> Value {
    let mut content = json!({
        "v": 1,
        "community": { "server_name": server, "space_id": space },
        "outcome": outcome,
        "event_id": event_id,
        "ts": ts.as_millis(),
    });
    if let Some(reason) = reason {
        content["reason"] = json!(reason);
    }
    content
}

impl Community {
    /// The service account tells `applicant`'s devices how the
    /// application ended.
    fn notify(&self, sender: &UserId, applicant: &UserId, content: Value) {
        self.server
            .send_plain_to_device(sender, applicant, None, events::APPLICATION_CLOSED, content)
            .unwrap();
    }

    /// A notice from the community's service account.
    fn closed(&self, applicant: &UserId, outcome: &str, event_id: &str, reason: Option<&str>) {
        let content = closing(&self.space, SERVER, outcome, event_id, self.clock.now(), reason);
        self.notify(&user("usir-service"), applicant, content);
    }
}

#[tokio::test]
async fn an_applicant_hears_that_the_application_was_turned_down() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let dave = c.cross_signed_member("dave").await;
    c.server.make_remote_applicant(&dave.id);
    dave.engine.apply(c.here(), Some("路过")).await.unwrap();
    owner.settle().await;
    owner.engine.reject(&c.space, &dave.id, Some("名额满了")).await.unwrap();
    // No server tells an applicant on another one.
    dave.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Applied);

    c.clock.advance(Duration::from_secs(5));
    c.closed(&dave.id, "refused", "$refused", Some("名额满了"));
    let updates = dave.settle().await;
    assert!(changed(&updates, &c.space));
    let view = dave.view(&c);
    assert_eq!(view.state, CommunityState::Rejected);
    assert_eq!(view.reason.as_deref(), Some("名额满了"));
    // It stays so after a restart.
    let dave = dave.restart(&c).await;
    dave.engine.begin().await.unwrap();
    assert_eq!(dave.view(&c).state, CommunityState::Rejected);

    // An invitation now is for the user to accept, not the app.
    c.owner.invite(&c.space, &dave.id).await.unwrap();
    dave.settle().await;
    assert_eq!(
        membership_in(&c.owner, &c.space, &dave.id).await,
        Some(Membership::Invite)
    );
    // Applying again works.
    c.owner.kick(&c.space, &dave.id, None).await.unwrap();
    dave.engine.apply(c.here(), Some("再申请一次")).await.unwrap();
    assert_eq!(dave.view(&c).state, CommunityState::Applied);
    assert_eq!(dave.view(&c).reason, None);
}

#[tokio::test]
async fn bans_and_dissolutions_reach_the_applicant() {
    let c = Community::new("approval").await;
    let dave = c.cross_signed_member("dave").await;
    let erin = c.cross_signed_member("erin").await;
    for applicant in [&dave, &erin] {
        applicant.engine.apply(c.here(), None).await.unwrap();
    }
    c.clock.advance(Duration::from_secs(5));
    c.closed(&dave.id, "banned", "$ban", Some("发广告"));
    dave.settle().await;
    let view = dave.view(&c);
    // The community's server sends the notice only for an owner's or an
    // admin's ban.
    assert_eq!(view.state, CommunityState::Banned { by_operator: false });
    assert_eq!(view.reason.as_deref(), Some("发广告"));

    let at = c.clock.now();
    c.closed(&erin.id, "dissolved", "$gone", None);
    erin.settle().await;
    let view = erin.view(&c);
    assert_eq!(view.state, CommunityState::Dissolved { at: Some(at) });
    assert_eq!(view.reason, None);
}

#[tokio::test]
async fn notices_that_cannot_be_checked_change_nothing() {
    let c = Community::new("approval").await;
    let dave = c.cross_signed_member("dave").await;
    dave.engine.apply(c.here(), None).await.unwrap();
    dave.settle().await;
    let now = c.clock.now();
    let service = user("usir-service");
    let refusal = |space: &RoomId, server: &str| closing(space, server, "refused", "$r", now, None);
    let mut notices = Vec::new();
    // Not from the account that created the space: the owner, an account
    // of that server that is not the creator, the service account of
    // another server.
    for sender in [
        user("owner"),
        user("mallory"),
        UserId::new(format!("@usir-service:{ELSEWHERE}")),
    ] {
        notices.push((sender, refusal(&c.space, SERVER)));
    }
    // Naming another server than the community's, from that server.
    notices.push((
        UserId::new(format!("@usir-service:{ELSEWHERE}")),
        refusal(&c.space, ELSEWHERE),
    ));
    // A space it did not apply to.
    notices.push((
        service.clone(),
        refusal(&RoomId::new("!elsewhere:hs1.usir.test"), SERVER),
    ));
    // Content that does not parse.
    let mut unknown = refusal(&c.space, SERVER);
    unknown["outcome"] = json!("approved");
    let mut no_event = refusal(&c.space, SERVER);
    no_event.as_object_mut().unwrap().remove("event_id");
    notices.push((service.clone(), unknown));
    notices.push((service.clone(), no_event));
    for (sender, content) in notices {
        c.notify(&sender, &dave.id, content.clone());
        assert!(!changed(&dave.settle().await, &c.space), "{sender} {content}");
        assert_eq!(dave.view(&c).state, CommunityState::Applied, "{sender} {content}");
    }
    assert_eq!(dave.engine.view(&RoomId::new("!elsewhere:hs1.usir.test")), None);

    // The genuine one counts.
    c.notify(&service, &dave.id, refusal(&c.space, SERVER));
    dave.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Rejected);
}

#[tokio::test]
async fn a_notice_about_an_earlier_application_is_ignored() {
    let c = Community::new("approval").await;
    let dave = c.cross_signed_member("dave").await;
    let applied_at = c.clock.now();
    dave.engine.apply(c.here(), None).await.unwrap();
    dave.settle().await;
    let applied = |dave: &Member| dave.view(&c).state == CommunityState::Applied;

    // An event three minutes before the application ended an earlier one;
    // within two minutes it may be this one, by a server's slower clock.
    let earlier = applied_at.saturating_sub(Duration::from_secs(3 * 60));
    let content = closing(&c.space, SERVER, "refused", "$earlier", earlier, None);
    c.notify(&user("usir-service"), &dave.id, content);
    dave.settle().await;
    assert!(applied(&dave));
    let skewed = applied_at.saturating_sub(Duration::from_secs(60));
    let refusal = closing(&c.space, SERVER, "refused", "$skewed", skewed, None);
    c.notify(&user("usir-service"), &dave.id, refusal.clone());
    dave.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Rejected);

    // The same event once more, after applying again: it counts once, also
    // after a restart.
    c.clock.advance(Duration::from_secs(30));
    dave.engine.apply(c.here(), None).await.unwrap();
    c.notify(&user("usir-service"), &dave.id, refusal.clone());
    dave.settle().await;
    assert!(applied(&dave));
    let dave = dave.restart(&c).await;
    dave.engine.begin().await.unwrap();
    c.notify(&user("usir-service"), &dave.id, refusal);
    dave.settle().await;
    assert!(applied(&dave));
    c.closed(&dave.id, "refused", "$again", None);
    dave.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Rejected);
}

/// The ban as a sync brings it to an applicant of the community's own
/// server, from `sender`.
fn ban_of(c: &Community, applicant: &UserId, sender: &str, event_id: &str, ts: Timestamp) -> SyncItem {
    SyncItem::Timeline(RoomEvent {
        room_id: c.space.clone(),
        event_id: EventId::new(event_id),
        sender: user(sender),
        event_type: "m.room.member".into(),
        state_key: Some(applicant.as_str().to_owned()),
        origin_server_ts: ts,
        content: json!({ "membership": "ban", "reason": "发广告" }),
        encryption: EventEncryption::Plain,
        replaces: None,
        sent_as: None,
    })
}

#[tokio::test]
async fn the_notice_says_who_banned_an_applicant_of_the_community_server() {
    let c = Community::new("approval").await;
    let dave = c.cross_signed_member("dave").await;
    let erin = c.cross_signed_member("erin").await;
    let frank = c.cross_signed_member("frank").await;
    for applicant in [&dave, &erin, &frank] {
        applicant.engine.apply(c.here(), None).await.unwrap();
        applicant.settle().await;
    }
    c.clock.advance(Duration::from_secs(5));
    let ts = c.clock.now();

    // The ban first: an applicant does not see who the admins are, but who
    // created the space. That account bans for the operator.
    let by_operator = ban_of(&c, &frank.id, "usir-service", "$ban-frank", ts);
    frank.engine.handle(&by_operator).await.unwrap();
    assert_eq!(frank.view(&c).state, CommunityState::Banned { by_operator: true });
    dave.engine
        .handle(&ban_of(&c, &dave.id, "admin", "$ban-dave", ts))
        .await
        .unwrap();
    assert_eq!(dave.view(&c).state, CommunityState::Banned { by_operator: false });
    c.notify(
        &user("usir-service"),
        &dave.id,
        closing(&c.space, SERVER, "banned", "$ban-dave", ts, Some("发广告")),
    );
    dave.settle().await;
    let view = dave.view(&c);
    assert_eq!(view.state, CommunityState::Banned { by_operator: false });
    assert_eq!(view.reason.as_deref(), Some("发广告"));
    // A notice for another event than the one that ended it says nothing.
    let other = closing(
        &c.space,
        SERVER,
        "banned",
        "$other",
        ts.saturating_add(Duration::from_secs(1)),
        None,
    );
    c.notify(&user("usir-service"), &dave.id, other);
    assert!(!changed(&dave.settle().await, &c.space));

    // The notice first, then the ban: what the notice said stays.
    c.notify(
        &user("usir-service"),
        &erin.id,
        closing(&c.space, SERVER, "banned", "$ban-erin", ts, Some("发广告")),
    );
    erin.settle().await;
    erin.engine
        .handle(&ban_of(&c, &erin.id, "admin", "$ban-erin", ts))
        .await
        .unwrap();
    assert_eq!(erin.view(&c).state, CommunityState::Banned { by_operator: false });

    // It says nothing about a later ban.
    erin.engine.apply(c.here(), None).await.unwrap();
    let later = ts.saturating_add(Duration::from_secs(60));
    erin.engine
        .handle(&ban_of(&c, &erin.id, "usir-service", "$again", later))
        .await
        .unwrap();
    assert_eq!(erin.view(&c).state, CommunityState::Banned { by_operator: true });
}

#[tokio::test]
async fn a_notice_waits_until_the_device_knows_who_created_the_space() {
    let c = Community::new("approval").await;
    let (dave, knobs) = c.flaky_admin(c.server.logged_in_client("dave").await, "dave").await;
    let (erin, erin_knobs) = c.flaky_admin(c.server.logged_in_client("erin").await, "erin").await;
    for applicant in [&dave, &erin] {
        applicant.engine.apply(c.here(), None).await.unwrap();
        applicant.settle().await;
    }
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    erin_knobs.creator_unknown.store(true, Ordering::SeqCst);
    let received = c.clock.now();
    c.closed(&dave.id, "refused", "$refused", None);
    c.closed(&erin.id, "refused", "$refused-erin", None);
    dave.settle().await;
    erin.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Applied);
    assert_eq!(dave.engine.next_deadline(), Some(received.saturating_add(RETRY_AFTER)));

    // The next sync told it.
    knobs.creator_unknown.store(false, Ordering::SeqCst);
    c.clock.advance(RETRY_AFTER);
    let updates = dave.engine.tick().await.unwrap();
    assert!(changed(&updates, &c.space));
    assert_eq!(dave.view(&c).state, CommunityState::Rejected);
    assert_eq!(dave.engine.next_deadline(), None);

    // As long as it is unknown, this device looks once a minute, and drops the
    // notice after a day.
    erin.engine.tick().await.unwrap();
    let next = c.clock.now().saturating_add(RETRY_AFTER);
    assert_eq!(erin.engine.next_deadline(), Some(next));
    c.clock.set(received.saturating_add(CLOSING_KEPT));
    erin.engine.tick().await.unwrap();
    assert_eq!(erin.engine.next_deadline(), None);
    erin_knobs.creator_unknown.store(false, Ordering::SeqCst);
    erin.engine.tick().await.unwrap();
    assert_eq!(erin.view(&c).state, CommunityState::Applied);
}

#[tokio::test]
async fn the_space_creator_counts_only_on_the_community_server() {
    let c = Community::new("approval").await;
    let (dave, knobs) = c.flaky_admin(c.server.logged_in_client("dave").await, "dave").await;
    dave.engine.apply(c.here(), None).await.unwrap();
    dave.settle().await;
    // The stripped state says an account of another server created the
    // space, and that account sends the notice.
    let stranger = UserId::new(format!("@usir-service:{ELSEWHERE}"));
    *knobs.creator.lock().unwrap() = Some(stranger.clone());
    let content = closing(&c.space, SERVER, "refused", "$r", c.clock.now(), None);
    c.notify(&stranger, &dave.id, content.clone());
    dave.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Applied);
    // Nor does a notice that names that server as the community's.
    let elsewhere = closing(&c.space, ELSEWHERE, "refused", "$r", c.clock.now(), None);
    c.notify(&stranger, &dave.id, elsewhere);
    dave.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Applied);
    *knobs.creator.lock().unwrap() = None;
    c.notify(&user("usir-service"), &dave.id, content);
    dave.settle().await;
    assert_eq!(dave.view(&c).state, CommunityState::Rejected);
}
