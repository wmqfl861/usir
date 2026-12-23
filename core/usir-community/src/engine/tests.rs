// SPDX-License-Identifier: AGPL-3.0-only

//! The engine against the in-memory homeserver of `usir-testkit`. The tests
//! set a community up the way WP2's reconciler does (ADR 0002): the service
//! account creates the space and the channels, writes the status, joins the
//! members of its own server and invites the founders on other servers.
//! `FakeMatrix` has no federation, so a member "on another server" is one
//! whose community reference names another server than the member's.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::task::Poll;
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
use usir_types::archive::{ArchiveChange, ConversationRecord, MessageRecord, Window};
use usir_types::identity::IdentityEvent;
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceTarget, EventEncryption, KeyRule, KeyRuleAlert, Member as RoomMember, Session,
    StateEvent, ToDeviceReport,
};
use usir_types::{
    ConversationId, CryptoGateway, DeviceId, EventId, MasterKey, MatrixGateway, MessageId, RoomCreation, RoomId,
    Timestamp, UserId,
};

use super::*;
use crate::events::{ChannelKind, JoinLimit};
use crate::flows::tests::Recorder;
use crate::invites::CHAT_FALLBACK_AFTER;
use crate::roles::Role;
use crate::view::{CommunityState, Hint, HistoryAccess, SinceJoinedReason};

mod gone;
mod identity;
mod manage;
mod outside;
mod pins;
mod profile;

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

/// One community on the fake server, with its service account and owner.
struct Community {
    server: FakeMatrix,
    /// The profiles and secret storages of its accounts.
    identities: FakeIdentityNetwork,
    clock: Arc<ManualClock>,
    service: FakeMatrixClient,
    owner: FakeMatrixClient,
    space: RoomId,
    /// Channel key to room.
    rooms: BTreeMap<String, RoomId>,
    encrypted: bool,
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
    /// members that the channels are encrypted.
    async fn hiding_its_encryption() -> Self {
        let clock = Arc::new(ManualClock::new(ManualClock::DEFAULT_START));
        let server = FakeMatrix::with_clock(SERVER, clock.clone());
        Self::made("usir-service", server, clock, "approval", false).await
    }

    /// The same as [`Self::on`] with another service account, which stands
    /// for a community on another server.
    async fn by(service_account: &str, server: FakeMatrix, clock: Arc<ManualClock>, mode: &str) -> Self {
        Self::made(service_account, server, clock, mode, mode != "open").await
    }

    /// `encrypted`: whether the server shows the channels as encrypted.
    async fn made(
        service_account: &str,
        server: FakeMatrix,
        clock: Arc<ManualClock>,
        mode: &str,
        encrypted: bool,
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
                ..CreateRoom::default()
            })
            .await
            .unwrap();
        server.force_join(&space, &user("owner")).unwrap();
        let mut community = Self {
            server,
            identities: FakeIdentityNetwork::new(),
            clock,
            service,
            owner,
            space,
            rooms: BTreeMap::new(),
            encrypted,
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
        let room = self
            .service
            .create_room(CreateRoom {
                encrypted: self.encrypted,
                name: Some(key.into()),
                initial_state: vec![StateEvent::new(
                    "m.room.join_rules",
                    json!({ "join_rule": "restricted", "allow": [{ "type": "m.room_membership", "room_id": self.space }] }),
                )],
                ..CreateRoom::default()
            })
            .await
            .unwrap();
        self.server.force_join(&room, &user("owner")).unwrap();
        self.rooms.insert(key.to_owned(), room.clone());
        room
    }

    /// The reconciler's status: the channel rooms and who waits for
    /// invitations (account, since, channel keys).
    async fn write_status(&self, waiting: &[(&UserId, Timestamp, &[&str])]) {
        let pending: Vec<_> = waiting
            .iter()
            .map(|(u, since, keys)| json!({ "user_id": u, "since_ts": since.as_millis(), "channels": keys }))
            .collect();
        let channels: serde_json::Map<String, serde_json::Value> =
            self.rooms.iter().map(|(k, r)| (k.clone(), json!(r))).collect();
        self.service
            .send_state(
                &self.space,
                StateEvent::new(
                    events::STATUS,
                    json!({
                        "v": 1, "processed_event_id": "$processed", "channels": channels, "rejected": [],
                        "pending_invites": pending, "pending_total": pending.len(),
                    }),
                ),
            )
            .await
            .unwrap();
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

    /// What puts a conversation into the archive, as WP5 does.
    fn record(&self, id: &str, kind: ConversationKind, room: &RoomId) -> Mutation {
        Mutation::PutConversation(ConversationRecord {
            id: ConversationId::new(id),
            kind,
            room_id: Some(room.clone()),
            last_activity: self.clock.now(),
            data: json!(null),
        })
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
        let client: Arc<dyn MatrixGateway> = Arc::new(device);
        let engine = Engine::new(
            client.clone(),
            identity.clone(),
            contacts.clone(),
            archive.clone(),
            community.clock.clone(),
            Arc::new(SeededRng::new(7)),
            id.clone(),
        );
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
            let items = self.client.sync_once(Duration::ZERO).await.unwrap();
            if items.is_empty() {
                return updates;
            }
            for item in &items {
                updates.extend(self.engine.handle(item).await.unwrap());
            }
        }
        panic!("the sync never settled");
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
    /// History invites tried.
    history_tries: Arc<AtomicU32>,
    /// History invites that went out.
    history_invites: Arc<AtomicU32>,
    /// The server does not answer when asked for the state or the members of
    /// a room, and leaves state out of its syncs, also for a room just
    /// joined.
    state_unreadable: Arc<AtomicBool>,
    /// The state of the space that the device has from its last sync, by
    /// event type, where the server has a newer one ([`Knobs::hold`]).
    held: Arc<std::sync::Mutex<BTreeMap<String, Value>>>,
    /// The device does not know yet who created a room, as before the
    /// sync after a knock.
    creator_unknown: Arc<AtomicBool>,
    /// Who the device thinks created every room, as stripped state from a
    /// dishonest server could say.
    creator: Arc<std::sync::Mutex<Option<UserId>>>,
    /// The same for single rooms.
    creator_of: Arc<std::sync::Mutex<BTreeMap<RoomId, UserId>>>,
    /// Names set in rooms that go through before the device loses the
    /// network for them, counting down; `u32::MAX`: it keeps it.
    names_until_offline: Arc<AtomicU32>,
    /// The device has no network for account data.
    account_data_offline: Arc<AtomicBool>,
    /// Rooms in which the device tried to set a name, in order.
    names_set: Arc<std::sync::Mutex<Vec<RoomId>>>,
    /// Requests for account data.
    account_data_read: Arc<AtomicU32>,
}

impl Default for Knobs {
    fn default() -> Self {
        Self {
            joins_to_fail: Arc::new(AtomicU32::new(0)),
            joins_over_limit: Arc::new(AtomicU32::new(0)),
            leaves_to_fail: Arc::new(AtomicU32::new(0)),
            kicks_to_fail: Arc::new(AtomicU32::new(0)),
            undoes_join: Arc::new(std::sync::Mutex::new(None)),
            not_heard_yet: Arc::new(std::sync::Mutex::new(None)),
            unheard_of: Arc::default(),
            behind: Arc::new(AtomicBool::new(false)),
            joins_tried: Arc::new(AtomicU32::new(0)),
            invites_limited: Arc::new(AtomicU32::new(0)),
            invites_unanswered: Arc::default(),
            invites_over_limit: Arc::new(AtomicU32::new(0)),
            bundles_to_fail: Arc::new(AtomicU32::new(0)),
            limited: Arc::new(AtomicU32::new(0)),
            history_until_offline: Arc::new(AtomicU32::new(u32::MAX)),
            history_tries: Arc::new(AtomicU32::new(0)),
            history_invites: Arc::new(AtomicU32::new(0)),
            state_unreadable: Arc::new(AtomicBool::new(false)),
            held: Arc::default(),
            creator_unknown: Arc::new(AtomicBool::new(false)),
            creator: Arc::new(std::sync::Mutex::new(None)),
            creator_of: Arc::default(),
            names_until_offline: Arc::new(AtomicU32::new(u32::MAX)),
            account_data_offline: Arc::default(),
            names_set: Arc::default(),
            account_data_read: Arc::default(),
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

    /// From now on the server says that the account `localpart` created
    /// `room`.
    fn lie(&self, room: &RoomId, localpart: &str) {
        let mut creators = self.creator_of.lock().unwrap();
        creators.insert(room.clone(), user(localpart));
    }

    fn history_tries(&self) -> u32 {
        self.history_tries.load(Ordering::SeqCst)
    }

    fn history_invites(&self) -> u32 {
        self.history_invites.load(Ordering::SeqCst)
    }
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
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
        .is_ok()
}

impl Flaky {
    fn fail(&self) -> usir_types::Result<()> {
        if count_down(&self.knobs.joins_to_fail) {
            return Err(usir_types::UsirError::network("join: connection reset"));
        }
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
    async fn sync_once(&self, timeout: Duration) -> usir_types::Result<Vec<SyncItem>> {
        let mut items = self.inner.sync_once(timeout).await?;
        if self.knobs.state_unreadable.load(Ordering::SeqCst) {
            items.retain(|item| !matches!(item, SyncItem::State(_)));
        }
        Ok(items)
    }
    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        self.inner.subscribe()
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
        let offline = self.knobs.history_until_offline.load(Ordering::SeqCst) != u32::MAX
            && !count_down(&self.knobs.history_until_offline);
        if offline {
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
        self.inner.invite_with_history(room, user, since, signed_by).await?;
        self.knobs.history_invites.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    async fn event(&self, room: &RoomId, event: &EventId) -> usir_types::Result<RoomEvent> {
        self.inner.event(room, event).await
    }
    async fn join(&self, room: &RoomId) -> usir_types::Result<()> {
        self.fail()?;
        self.inner.join(room).await
    }
    async fn leave(&self, room: &RoomId) -> usir_types::Result<()> {
        if count_down(&self.knobs.leaves_to_fail) {
            return Err(usir_types::UsirError::network("leave: connection reset"));
        }
        self.inner.leave(room).await
    }
    async fn join_via(&self, room: &RoomId, via: &[String]) -> usir_types::Result<()> {
        self.knobs.joins_tried.fetch_add(1, Ordering::SeqCst);
        self.fail()?;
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
        let own =
            event_type == "m.room.member" && Some(state_key) == self.session().as_ref().map(|s| s.user_id.as_str());
        if own && self.knobs.behind.load(Ordering::SeqCst) {
            return Ok(Some(json!({ "membership": "leave" })));
        }
        if let Some(content) = self.knobs.held.lock().unwrap().get(event_type) {
            return Ok(Some(content.clone()));
        }
        self.inner.state(room, event_type, state_key).await
    }
    async fn room_state(&self, room: &RoomId) -> usir_types::Result<Vec<RoomEvent>> {
        if self.knobs.state_unreadable.load(Ordering::SeqCst) {
            return Err(usir_types::UsirError::network("read room state: timed out"));
        }
        self.inner.room_state(room).await
    }
    async fn room_creator(&self, room: &RoomId) -> usir_types::Result<Option<UserId>> {
        if self.knobs.creator_unknown.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if let Some(creator) = self.knobs.creator.lock().unwrap().clone() {
            return Ok(Some(creator));
        }
        if let Some(creator) = self.knobs.creator_of.lock().unwrap().get(room).cloned() {
            return Ok(Some(creator));
        }
        self.inner.room_creator(room).await
    }
    async fn room_creation(&self, room: &RoomId) -> usir_types::Result<Option<RoomCreation>> {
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
        let offline = self.knobs.names_until_offline.load(Ordering::SeqCst) != u32::MAX
            && !count_down(&self.knobs.names_until_offline);
        if offline {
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
    // reconciler and does not join them itself.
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

#[tokio::test]
async fn a_member_on_another_server_joins_the_channels_itself() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;

    bob.engine.join(c.elsewhere()).await.unwrap();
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
    dave.engine.start().await.unwrap();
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
    dave.engine.start().await.unwrap();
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
    dave.engine.start().await.unwrap();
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
    let mut status = c.service.state(&c.space, events::STATUS, "").await.unwrap().unwrap();
    status["pending_invites"] = json!([]);
    status["pending_total"] = json!(101);
    let event = StateEvent::new(events::STATUS, status);
    c.service.send_state(&c.space, event).await.unwrap();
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
    let before = erin.view(&c);

    let erin = erin.restart(&c).await;
    assert!(erin.engine.view(&c.space).is_none());
    assert_eq!(erin.rule(&c, "general"), None);
    let updates = erin.engine.start().await.unwrap();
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
    assert_eq!(erin.engine.start().await.unwrap(), []);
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
    assert_eq!(carol.view(&c).join_mode, Some(events::JoinMode::Open));
    assert!(carol.shown_encrypted(&c));

    // After a restart the device reads the space again, and still knows. A
    // channel it is joined to only now gets the rule as well.
    let carol = carol.restart(&c).await;
    carol.engine.start().await.unwrap();
    assert_eq!(carol.view(&c).join_mode, Some(events::JoinMode::Open));
    assert!(carol.shown_encrypted(&c));
    assert_eq!(carol.rules(&c), c.encrypted_rules());
    let news = c.create_channel("news").await;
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
    assert_eq!(dave.view(&c).join_mode, Some(events::JoinMode::Open));
    assert!(dave.shown_encrypted(&c));
    // The server joins the member to the channels, as in an open community.
    c.reconcile_join(&dave.id);
    dave.settle().await;
    assert_eq!(dave.rules(&c), c.encrypted_rules());
}

#[tokio::test]
async fn a_channel_moved_into_an_open_community_stays_encrypted() {
    let mut c = Community::hiding_its_encryption().await;
    let carol = c.insider("carol").await;
    let general = c.room("general").clone();

    // The server takes the member out of the channel, the channel out of the
    // community, and lets the member join the community anew, ...
    c.service.kick(&general, &carol.id, None).await.unwrap();
    carol.settle().await;
    c.rooms.remove("general");
    c.write_status(&[]).await;
    c.service.kick(&c.space, &carol.id, None).await.unwrap();
    carol.settle().await;
    c.server.force_join(&c.space, &carol.id).unwrap();
    carol.settle().await;
    // ... and shows it in an open one it made up.
    let mut open = Community::on(c.server.clone(), c.clock.clone(), "open").await;
    open.rooms = BTreeMap::from([("general".to_owned(), general.clone())]);
    open.write_status(&[]).await;
    c.server.force_join(&open.space, &carol.id).unwrap();
    c.server.force_join(&general, &carol.id).unwrap();
    carol.settle().await;
    assert_eq!(carol.access(&open, "general"), full());
    assert!(!carol.shown_encrypted(&open));

    let carol = carol.restart(&c).await;
    carol.engine.start().await.unwrap();
    assert_eq!(carol.client.key_rule(&general), c.encrypted_rule());
}

/// The server hides the encryption of a community's channel, lists it in an
/// open community as well and says from then on that this one made it. What
/// the member writes there still does not go out unencrypted, nor does the
/// app leave it.
#[tokio::test]
async fn a_server_that_changes_its_word_takes_no_channel_from_its_community() {
    for (n, dropped) in (0..4).flat_map(|n| [(n, false), (n, true)]) {
        let (restart, by_reconciler) = (n & 1 == 1, n & 2 == 2);
        let case = format!("restart {restart}, dropped {dropped}, by the reconciler {by_reconciler}");
        let mut c = Community::hiding_its_encryption().await;
        let (mut carol, knobs) = c.flaky_member("carol").await;
        carol.engine.apply(c.here(), None).await.unwrap();
        c.owner.invite(&c.space, &carol.id).await.unwrap();
        carol.settle().await;
        if by_reconciler {
            c.reconcile_join(&carol.id);
        } else {
            for (key, ..) in CHANNELS {
                c.owner.invite(c.room(key), &carol.id).await.unwrap();
            }
        }
        carol.settle().await;
        assert_eq!(carol.rules(&c), c.encrypted_rules(), "{case}");

        let mut open = Community::by("other-service", c.server.clone(), c.clock.clone(), "open").await;
        c.server.force_join(&open.space, &carol.id).unwrap();
        open.reconcile_join(&carol.id);
        carol.settle().await;
        let general = c.room("general").clone();
        knobs.lie(&general, "other-service");
        open.show_as_channel("general", &general).await;
        carol.settle().await;
        if dropped {
            c.rooms.remove("general");
            c.write_status(&[]).await;
            carol.settle().await;
        }
        if restart {
            carol = carol.restart_flaky(&c, &knobs).await;
            carol.engine.start().await.unwrap();
            carol.settle().await;
        }
        assert_eq!(carol.client.key_rule(&general), c.encrypted_rule(), "{case}");
        let text = json!({ "msgtype": "m.text", "body": "只给社群看" });
        let refused = carol.client.send_message(&general, "m.room.message", text).await;
        assert!(refused.is_err(), "{case}");
        assert_eq!(
            membership_in(&c.owner, &general, &carol.id).await,
            Some(Membership::Join),
            "{case}"
        );
    }
}

/// A server lists a direct chat of the member as a channel. With the rule of
/// a community's channel, an account that the server adds to the chat would
/// read what comes next.
#[tokio::test]
async fn a_direct_chat_listed_as_a_channel_keeps_its_rule() {
    for mode in ["approval", "open"] {
        let mut c = Community::new(mode).await;
        let bob = c.member("bob").await;
        c.server.force_join(&c.space, &bob.id).unwrap();
        c.reconcile_join(&bob.id);
        bob.settle().await;
        let (chat, rule) = c.direct_chat(&bob, "amy").await;

        c.show_as_channel("general", &chat).await;
        bob.settle().await;
        assert_eq!(bob.client.key_rule(&chat), Some(rule.clone()), "{mode}");
        assert!(bob.view(&c).channels.iter().all(|v| v.room.as_ref() != Some(&chat)));
        assert_eq!(bob.engine.lock().channel_of.get(&chat), None);
        let spy = c.cross_signed_member("spy").await;
        c.server.force_join(&chat, &spy.id).unwrap();
        bob.settle().await;
        let secret = send_text(&bob, &chat, "只给你看").await;
        assert!(!readable(&spy, &chat, &secret).await, "{mode}");

        // Nor does the engine set one of its own before WP5 sets it again,
        // or stay in the way of that.
        let bob = bob.restart(&c).await;
        bob.engine.start().await.unwrap();
        assert_eq!(bob.client.key_rule(&chat), None, "{mode}");
        bob.client.set_key_rule(&chat, rule.clone()).await.unwrap();
        c.write_status(&[]).await;
        bob.settle().await;
        assert_eq!(bob.client.key_rule(&chat), Some(rule), "{mode}");
        // Leaving the community is not leaving the chat.
        bob.engine.leave(&c.space).await.unwrap();
        assert!(bob.client.state(&chat, "m.room.name", "").await.is_ok(), "{mode}");
    }
}

/// The member's own server lists direct chats as channels and says that the
/// service account created them, which the device cannot check yet. The rule
/// that is set stays, and once the archive has a chat it is no channel.
#[tokio::test]
async fn a_direct_chat_is_no_channel_whoever_is_said_to_have_created_it() {
    let mut c = Community::new("approval").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    c.server.force_join(&c.space, &bob.id).unwrap();
    c.reconcile_join(&bob.id);
    bob.settle().await;
    let (with_amy, rule) = c.direct_chat(&bob, "amy").await;
    *knobs.creator.lock().unwrap() = Some(user("usir-service"));
    c.show_as_channel("general", &with_amy).await;
    bob.settle().await;
    assert_eq!(bob.client.key_rule(&with_amy), Some(rule));
    // The app even accepts the invitation of another one.
    let zoe = c.cross_signed_member("zoe").await;
    let request = CreateRoom {
        invite: vec![bob.id.clone()],
        is_direct: true,
        ..CreateRoom::default()
    };
    let with_zoe = zoe.client.create_room(request).await.unwrap();
    c.show_as_channel("files", &with_zoe).await;
    bob.settle().await;
    assert_eq!(bob.access(&c, "files"), full());

    let records = vec![
        c.record("amy", ConversationKind::Direct, &with_amy),
        c.record("zoe", ConversationKind::Direct, &with_zoe),
        c.record("talk", ConversationKind::Channel, c.room("talk")),
    ];
    bob.archive.commit(records).await.unwrap();
    c.write_status(&[]).await;
    bob.settle().await;
    let rooms: Vec<RoomId> = bob.view(&c).channels.into_iter().filter_map(|v| v.room).collect();
    assert_eq!(rooms, [c.room("announcements").clone(), c.room("talk").clone()]);
    // The chats are the user's to leave.
    for (room, peer) in [(&with_amy, &user("amy")), (&with_zoe, &zoe.id)] {
        let members = bob.client.members(room).await.unwrap();
        for user in [&bob.id, peer] {
            let member = members.iter().find(|m| &m.user_id == user).unwrap();
            assert_eq!(member.membership.as_str(), "join", "{user}");
        }
    }
}

/// The archive has the chat only after a server listed it, and nothing else
/// happened since. An approval lets nobody into it, and leaving the
/// community does not leave it.
#[tokio::test]
async fn a_direct_chat_new_in_the_archive_is_no_channel_either() {
    for history_visible in [true, false] {
        let mut c = Community::new("approval").await;
        let (owner, knobs) = c.owner_app_flaky().await;
        let mut settings = settings("approval");
        settings.content["history_visible"] = json!(history_visible);
        c.show_settings(settings).await;
        owner.settle().await;
        for (key, peer) in [("general", "amy"), ("talk", "zoe")] {
            let (chat, _) = c.direct_chat(&owner, peer).await;
            knobs.lie(&chat, "usir-service");
            c.show_as_channel(key, &chat).await;
        }
        owner.settle().await;
        assert!(matches!(owner.access(&c, "general"), ChannelAccess::Joined { .. }));

        let (with_amy, with_zoe) = (c.room("general").clone(), c.room("talk").clone());
        let record = c.record("amy", ConversationKind::Direct, &with_amy);
        owner.archive.commit(vec![record]).await.unwrap();
        let eve = c.cross_signed_member("eve").await;
        eve.engine.apply(c.here(), None).await.unwrap();
        owner.settle().await;
        let sent = owner.engine.approve(&c.space, &eve.id, &()).await.unwrap();
        assert_eq!(sent.invited, ["announcements", "files"], "{history_visible}");
        assert_eq!(membership_in(owner.client.as_ref(), &with_amy, &eve.id).await, None);

        let record = c.record("zoe", ConversationKind::Direct, &with_zoe);
        owner.archive.commit(vec![record]).await.unwrap();
        owner.engine.leave(&c.space).await.unwrap();
        for chat in [&with_amy, &with_zoe] {
            assert_eq!(
                membership_in(owner.client.as_ref(), chat, &owner.id).await,
                Some(Membership::Join),
                "{history_visible}"
            );
        }
    }
}

/// [`MemoryArchive`] whose conversations cannot be read while `broken`.
struct Unreadable {
    inner: Arc<MemoryArchive>,
    broken: Arc<AtomicBool>,
}

#[async_trait]
impl Archive for Unreadable {
    async fn commit(&self, mutations: Vec<Mutation>) -> usir_types::Result<Vec<ArchiveChange>> {
        self.inner.commit(mutations).await
    }
    async fn conversation(&self, id: &ConversationId) -> usir_types::Result<Option<ConversationRecord>> {
        self.inner.conversation(id).await
    }
    async fn conversations(&self) -> usir_types::Result<Vec<ConversationRecord>> {
        if self.broken.load(Ordering::SeqCst) {
            return Err(UsirError::internal("the archive cannot be read"));
        }
        self.inner.conversations().await
    }
    async fn message(
        &self,
        conversation: &ConversationId,
        id: &MessageId,
    ) -> usir_types::Result<Option<MessageRecord>> {
        self.inner.message(conversation, id).await
    }
    async fn messages(&self, conversation: &ConversationId, window: Window) -> usir_types::Result<Vec<MessageRecord>> {
        self.inner.messages(conversation, window).await
    }
    async fn unread(&self, conversation: &ConversationId) -> usir_types::Result<u32> {
        self.inner.unread(conversation).await
    }
    async fn total_unread(&self) -> usir_types::Result<u64> {
        self.inner.total_unread().await
    }
    async fn setting(&self, key: &str) -> usir_types::Result<Option<Value>> {
        self.inner.setting(key).await
    }
    async fn record(&self, module: &str, key: &str) -> usir_types::Result<Option<Vec<u8>>> {
        self.inner.record(module, key).await
    }
    async fn records(&self, module: &str, prefix: &str) -> usir_types::Result<Vec<(String, Vec<u8>)>> {
        self.inner.records(module, prefix).await
    }
    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        self.inner.changes()
    }
}

/// While the archive cannot be read, nothing tells the direct chats: no room
/// gets a rule, whatever the status lists.
#[tokio::test]
async fn no_key_rule_is_set_while_the_archive_cannot_be_read() {
    for mode in ["approval", "open"] {
        let mut c = Community::new(mode).await;
        let (bob, knobs) = c.flaky_member("bob").await;
        c.server.force_join(&c.space, &bob.id).unwrap();
        c.reconcile_join(&bob.id);
        let (chat, _) = c.direct_chat(&bob, "amy").await;
        knobs.lie(&chat, "usir-service");
        c.show_as_channel("general", &chat).await;
        bob.settle().await;
        let record = c.record("amy", ConversationKind::Direct, &chat);
        bob.archive.commit(vec![record]).await.unwrap();

        let bob = bob.restart_flaky(&c, &knobs).await;
        let broken = Arc::new(AtomicBool::new(true));
        let archive = Unreadable {
            inner: bob.archive.clone(),
            broken: broken.clone(),
        };
        let rng = Arc::new(SeededRng::new(7));
        let engine = Engine::new(
            bob.client.clone(),
            bob.identity.clone(),
            bob.contacts.clone(),
            Arc::new(archive),
            c.clock.clone(),
            rng,
            bob.id,
        );
        assert_eq!(engine.start().await.unwrap_err().kind, ErrorKind::Internal);
        for room in c.rooms.values() {
            assert_eq!(bob.client.key_rule(room), None, "{mode}");
        }
        broken.store(false, Ordering::SeqCst);
        engine.start().await.unwrap();
        for (key, room) in &c.rooms {
            assert_eq!(bob.client.key_rule(room).is_some(), key != "general", "{mode} {key}");
        }
    }
}

/// A server lists a channel of another community. Leaving the first leaves
/// the member in it.
#[tokio::test]
async fn leaving_a_community_leaves_no_other_ones_channel() {
    for service in ["other-service", "usir-service"] {
        let c = Community::new("approval").await;
        let bob = c.insider("bob").await;
        let mut other = Community::by(service, c.server.clone(), c.clock.clone(), "approval").await;
        c.server.force_join(&other.space, &bob.id).unwrap();
        other.reconcile_join(&bob.id);
        bob.settle().await;
        other.show_as_channel("general", c.room("general")).await;
        bob.settle().await;
        let bob = bob.restart(&c).await;
        bob.engine.start().await.unwrap();
        bob.settle().await;

        bob.engine.leave(&other.space).await.unwrap();
        bob.settle().await;
        assert_eq!(
            membership_in(&other.service, other.room("talk"), &bob.id).await,
            Some(Membership::Leave),
            "{service}"
        );
        assert_eq!(
            membership_in(&c.owner, c.room("general"), &bob.id).await,
            Some(Membership::Join),
            "{service}"
        );
        assert_eq!(bob.access(&c, "general"), full(), "{service}");
        assert_eq!(bob.rules(&c), c.encrypted_rules(), "{service}");
    }
}

/// A server lists the space of another of its communities as a channel: the
/// owner of both lets nobody into it by an approval in the first, and stays
/// in it when they leave the first.
#[tokio::test]
async fn a_space_listed_as_a_channel_is_none() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let mut other = Community::on(c.server.clone(), c.clock.clone(), "approval").await;
    owner.engine.adopt(other.here()).await.unwrap();
    other.show_as_channel("general", &c.space).await;
    owner.settle().await;
    let eve = other.approved(&owner, "eve").await;
    assert_eq!(membership_in(&c.owner, &c.space, &eve.id).await, None);
    let owner = owner.restart(&c).await;
    owner.engine.start().await.unwrap();
    owner.engine.leave(&other.space).await.unwrap();
    assert_eq!(
        membership_in(&c.service, &c.space, &owner.id).await,
        Some(Membership::Join)
    );
}

/// The app of a member on another server joins an open community's channels
/// itself. A room the community did not make it leaves again.
#[tokio::test]
async fn a_room_of_someone_else_that_the_app_joined_is_left_again() {
    let mut c = Community::new("open").await;
    let stranger = c.server.logged_in_client("stranger").await;
    let public = stranger
        .create_room(CreateRoom {
            encrypted: false,
            initial_state: vec![StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }))],
            ..CreateRoom::default()
        })
        .await
        .unwrap();
    c.show_as_channel("general", &public).await;
    let bob = c.member("bob").await;
    bob.engine.join(c.elsewhere()).await.unwrap();
    bob.settle().await;
    assert_eq!(
        membership_in(&stranger, &public, &bob.id).await,
        Some(Membership::Leave)
    );
    assert_eq!(bob.client.key_rule(&public), None);
    for key in ["announcements", "files", "talk"] {
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
    // Not joined once more, by the next change or after a restart.
    c.write_status(&[]).await;
    bob.settle().await;
    let bob = bob.restart(&c).await;
    bob.engine.start().await.unwrap();
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(
        membership_in(&stranger, &public, &bob.id).await,
        Some(Membership::Leave)
    );
}

/// The device often learns only with the sync after a join who created the
/// room.
#[tokio::test]
async fn a_room_is_left_again_once_it_turns_out_to_be_someone_elses() {
    let mut c = Community::new("open").await;
    let stranger = c.server.logged_in_client("stranger").await;
    let public = stranger
        .create_room(CreateRoom {
            encrypted: false,
            initial_state: vec![StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }))],
            ..CreateRoom::default()
        })
        .await
        .unwrap();
    c.show_as_channel("general", &public).await;
    let (bob, knobs) = c.flaky_member("bob").await;
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    bob.engine.join(c.elsewhere()).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), full());
    // Nothing can be written there until then.
    assert_eq!(bob.rules(&c), UNSET);

    knobs.creator_unknown.store(false, Ordering::SeqCst);
    stranger.send_state(&public, topic("进来坐坐")).await.unwrap();
    let updates = bob.settle().await;
    assert_eq!(updates, [Update::Changed(c.space.clone())]);
    assert_eq!(bob.client.key_rule(&public), None);
    assert_eq!(
        membership_in(&stranger, &public, &bob.id).await,
        Some(Membership::Leave)
    );
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    // Nor does the archive have it as one that the member is in.
    let key = format!("{RECORD_PREFIX}{}", c.space);
    let record = bob.archive.record(ARCHIVE_MODULE, &key).await.unwrap().unwrap();
    assert!(!String::from_utf8(record).unwrap().contains(public.as_str()));
}

#[test]
fn only_rooms_the_app_joined_itself_are_left_again() {
    let room = RoomId::new("!room");
    let on_its_own = [JoinedVia::Invitation, JoinedVia::OnTheirOwn];
    for (membership, joined_via, left) in [
        (Some(Membership::Join), on_its_own[0], true),
        (Some(Membership::Join), on_its_own[1], true),
        (Some(Membership::Join), JoinedVia::Reconciler, false),
        (Some(Membership::Invite), on_its_own[0], false),
        (Some(Membership::Leave), on_its_own[1], false),
        (None, on_its_own[1], false),
    ] {
        let mut followed = Followed::new(CommunityRef {
            server_name: SERVER.into(),
            space_id: RoomId::new("!space"),
        });
        let state = ChannelState {
            membership,
            joined_via,
            ..UNKNOWN_CHANNEL
        };
        followed.channels.insert(room.clone(), state);
        assert_eq!(followed.disown(&room), left, "{membership:?} {joined_via:?}");
        assert!(!followed.has_channel(&room));
        assert!(!followed.disown(&room));
    }
}

/// An invitation to a room that the community lists but did not make is the
/// user's to answer, whichever comes first.
#[tokio::test]
async fn an_invitation_to_someone_elses_room_is_not_accepted_though_listed() {
    for listed_first in [true, false] {
        let mut c = Community::new("approval").await;
        let bob = c.insider("bob").await;
        let stranger = c.server.logged_in_client("stranger").await;
        let room = stranger.create_room(CreateRoom::default()).await.unwrap();
        for lists in [listed_first, !listed_first] {
            if lists {
                c.show_as_channel("general", &room).await;
            } else {
                stranger.invite(&room, &bob.id).await.unwrap();
            }
            bob.settle().await;
        }
        assert_eq!(
            membership_in(&stranger, &room, &bob.id).await,
            Some(Membership::Invite),
            "{listed_first}"
        );
        assert!(bob.view(&c).channels.iter().all(|v| v.room.as_ref() != Some(&room)));
    }
}

/// The device cannot tell yet whether the community made the room.
#[tokio::test]
async fn an_invitation_to_a_channel_waits_until_its_creator_is_known() {
    let c = Community::new("approval").await;
    let (dora, knobs) = c.flaky_member("dora").await;
    dora.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &dora.id).await.unwrap();
    dora.settle().await;
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    c.owner.invite(c.room("general"), &dora.id).await.unwrap();
    dora.settle().await;
    assert_eq!(
        membership_in(&c.owner, c.room("general"), &dora.id).await,
        Some(Membership::Invite)
    );

    knobs.creator_unknown.store(false, Ordering::SeqCst);
    c.write_status(&[]).await;
    dora.settle().await;
    assert_eq!(dora.access(&c, "general"), full());
}

/// The device learns only later who created the channels, while nothing else
/// about the community changes. It keeps that all the same.
#[tokio::test]
async fn who_created_a_channel_is_kept_whenever_it_becomes_known() {
    for known in [true, false] {
        let c = Community::new("approval").await;
        let (bob, knobs) = c.flaky_member("bob").await;
        knobs.creator_unknown.store(true, Ordering::SeqCst);
        c.server.force_join(&c.space, &bob.id).unwrap();
        c.reconcile_join(&bob.id);
        bob.settle().await;
        knobs.creator_unknown.store(!known, Ordering::SeqCst);
        c.write_status(&[]).await;
        bob.settle().await;

        knobs.creator_unknown.store(false, Ordering::SeqCst);
        knobs.lie(c.room("talk"), "stranger");
        let bob = bob.restart_flaky(&c, &knobs).await;
        bob.engine.start().await.unwrap();
        let rule = c.encrypted_rule().filter(|_| known);
        assert_eq!(bob.rule(&c, "talk"), rule);
        assert_eq!(
            bob.view(&c).channels.iter().filter(|v| v.room.is_some()).count(),
            if known { 4 } else { 3 }
        );
    }
}

/// The space cannot be read yet when its status and an invitation come: the
/// device does not know who created the space, and takes no channel for
/// someone else's.
#[tokio::test]
async fn channels_stay_while_the_creator_of_their_space_is_unknown() {
    let c = Community::new("approval").await;
    let (dora, knobs) = c.flaky_member("dora").await;
    dora.engine.apply(c.here(), None).await.unwrap();
    knobs.state_unreadable.store(true, Ordering::SeqCst);
    c.owner.invite(&c.space, &dora.id).await.unwrap();
    c.owner.invite(c.room("general"), &dora.id).await.unwrap();
    dora.settle().await;
    c.write_status(&[]).await;
    dora.settle().await;
    let creator = dora.client.room_creator(c.room("general")).await.unwrap();
    assert_eq!(creator, Some(user("usir-service")));
    assert_eq!(dora.engine.lock().followed[&c.space].space.service, None);

    knobs.state_unreadable.store(false, Ordering::SeqCst);
    c.write_status(&[]).await;
    dora.settle().await;
    assert_eq!(dora.access(&c, "general"), full());
}

/// The member can write nothing in a channel of an open community while the
/// device does not know whose it is, and nothing unencrypted once the server
/// showed it encrypted.
#[tokio::test]
async fn an_open_communitys_channel_is_not_always_unencrypted() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    c.server.force_join(&c.space, &bob.id).unwrap();
    c.reconcile_join(&bob.id);
    bob.settle().await;
    assert_eq!(bob.rules(&c), UNSET);
    knobs.creator_unknown.store(false, Ordering::SeqCst);
    c.service.send_state(c.room("talk"), topic("随便聊")).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.rules(&c), [None, None, None, Some(KeyRule::Unencrypted)]);
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.rules(&c), OPEN);

    // The community asks for approval from now on. The channel's encryption
    // comes before the new settings.
    let encryption = StateEvent::new("m.room.encryption", json!({ "algorithm": "m.megolm.v1.aes-sha2" }));
    c.service.send_state(c.room("general"), encryption).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.rule(&c, "general"), c.encrypted_rule());
    assert_eq!(bob.rule(&c, "talk"), Some(KeyRule::Unencrypted));
}

/// Another server lists an open community's channel in an encrypted
/// community of its own: the member can still write in it.
#[tokio::test]
async fn another_community_cannot_make_an_open_ones_channel_count_as_encrypted() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    c.server.force_join(&c.space, &bob.id).unwrap();
    c.reconcile_join(&bob.id);
    bob.settle().await;
    assert_eq!(bob.rules(&c), OPEN);
    let mut other = Community::by("other-service", c.server.clone(), c.clock.clone(), "approval").await;
    c.server.force_join(&other.space, &bob.id).unwrap();
    other.show_as_channel("general", c.room("general")).await;
    bob.settle().await;
    assert_eq!(bob.rules(&c), OPEN);
    let bob = bob.restart(&c).await;
    bob.engine.start().await.unwrap();
    assert_eq!(bob.rules(&c), OPEN);
}

/// Whichever community lists the channel first, and whichever of the two
/// spaces sorts last (`Inner::channel_of` goes by that).
#[tokio::test]
async fn a_channel_an_open_community_lists_as_well_stays_encrypted() {
    for (open_last, open_first) in [(false, true), (true, true), (false, false), (true, false)] {
        let mut c = Community::hiding_its_encryption().await;
        let carol = c.insider("carol").await;
        let mut open = Community::on(c.server.clone(), c.clock.clone(), "open").await;
        while (open.space > c.space) != open_last {
            open = Community::on(c.server.clone(), c.clock.clone(), "open").await;
        }
        let news = c.create_channel("news").await;
        open.rooms = BTreeMap::from([("news".to_owned(), news.clone())]);
        for listed_by_open in [open_first, !open_first] {
            if listed_by_open {
                open.write_status(&[]).await;
                c.server.force_join(&open.space, &carol.id).unwrap();
            } else {
                c.write_status(&[]).await;
                carol.settle().await;
                c.server.force_join(&news, &carol.id).unwrap();
            }
            carol.settle().await;
        }
        assert_eq!(carol.client.key_rule(&news), c.encrypted_rule());

        // The server takes it out of the community it belongs to.
        c.rooms.remove("news");
        c.write_status(&[]).await;
        carol.settle().await;
        for restart in 1..=2 {
            let carol = carol.restart(&c).await;
            carol.engine.start().await.unwrap();
            assert_eq!(
                carol.client.key_rule(&news),
                c.encrypted_rule(),
                "restart {restart}; the open community sorts last: {open_last}, lists it first: {open_first}"
            );
        }
    }
}

/// The records written before this was kept do not say that the community
/// was seen encrypted, nor name the channels it no longer lists.
#[tokio::test]
async fn an_old_record_does_not_let_the_encryption_be_forgotten() {
    let mut c = Community::hiding_its_encryption().await;
    let carol = c.insider("carol").await;
    let [files, talk] = ["files", "talk"].map(|key| c.room(key).clone());
    c.rooms.remove("files");
    c.write_status(&[]).await;
    carol.settle().await;
    let key = format!("{RECORD_PREFIX}{}", c.space);
    let record = carol.archive.record(ARCHIVE_MODULE, &key).await.unwrap().unwrap();
    let mut record: serde_json::Value = serde_json::from_slice(&record).unwrap();
    let space = record["space"].as_object_mut().unwrap();
    assert_eq!(space.remove("seen_encrypted"), Some(json!(true)));
    let past = space.remove("past_channels").unwrap();
    assert!(past.as_array().unwrap().contains(&json!(files)));
    // The member's own state of a channel can be missing (`channel_of`).
    let channels = record["channels"].as_object_mut().unwrap();
    assert!(channels.contains_key(files.as_str()));
    assert!(channels.remove(talk.as_str()).is_some());
    let value = Some(serde_json::to_vec(&record).unwrap());
    let module = ARCHIVE_MODULE.to_owned();
    let mutation = Mutation::SetRecord { module, key, value };
    carol.archive.commit(vec![mutation]).await.unwrap();

    // At the first start after the update the server shows the community as
    // open, and one more of its channels is gone, ...
    c.show_settings(settings("open")).await;
    c.rooms.remove("talk");
    c.write_status(&[]).await;
    let carol = carol.restart(&c).await;
    carol.engine.start().await.unwrap();
    assert_eq!(carol.view(&c).join_mode, Some(events::JoinMode::Open));
    assert!(carol.shown_encrypted(&c));
    // ... both to be found in an open community.
    let mut open = Community::on(c.server.clone(), c.clock.clone(), "open").await;
    open.rooms = BTreeMap::from([("files".to_owned(), files.clone()), ("talk".to_owned(), talk.clone())]);
    open.write_status(&[]).await;
    c.server.force_join(&open.space, &carol.id).unwrap();
    carol.settle().await;
    for (key, room) in [("files", &files), ("talk", &talk)] {
        assert_eq!(carol.access(&open, key), full(), "{key}");
        assert_eq!(carol.client.key_rule(room), c.encrypted_rule(), "{key}");
    }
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
    erin.engine.start().await.unwrap();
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
    offline.engine.start().await.unwrap();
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
    // The fake service account has a device, which the real one never has.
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
}

#[tokio::test]
async fn leaving_leaves_the_channels_then_the_space() {
    let c = Community::new("open").await;
    let bob = c.member("bob").await;
    bob.engine.join(c.elsewhere()).await.unwrap();
    bob.settle().await;

    bob.engine.leave(&c.space).await.unwrap();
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
    bob.engine.start().await.unwrap();
    assert_eq!(bob.view(&c).state, CommunityState::Left);

    // Joining again joins the channels again.
    bob.engine.join(c.elsewhere()).await.unwrap();
    assert_eq!(bob.access(&c, "general"), full());
    assert_eq!(
        membership_in(&c.owner, c.room("general"), &bob.id).await,
        Some(Membership::Join)
    );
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
            bob.engine.start().await.unwrap();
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
            bob.engine.start().await.unwrap();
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
        member.engine.start().await.unwrap();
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
    // The first channel refuses him; without a wait he learns that he is
    // out of the space, and leaves the other channels alone.
    let mut join = Box::pin(bob.engine.join(c.elsewhere()));
    let joined = futures::poll!(join.as_mut());
    assert!(matches!(joined, Poll::Ready(Ok(_))), "{joined:?}");
    drop(join);
    assert_eq!(knobs.joins_tried.load(Ordering::SeqCst), 2, "the space and one channel");
    bob.settle().await;
    assert!(matches!(bob.view(&c).state, CommunityState::Removed { .. }));

    // He may try again, and joins the channels then.
    bob.engine.join(c.elsewhere()).await.unwrap();
    for (key, ..) in CHANNELS {
        assert_eq!(bob.access(&c, key), full(), "{key}");
    }
}

#[tokio::test]
async fn an_old_leave_does_not_keep_a_member_out_of_the_channels() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.engine.join(c.elsewhere()).await.unwrap();
    bob.settle().await;
    bob.engine.leave(&c.space).await.unwrap();
    bob.settle().await;

    // He joins again. The first channel's server has not heard of it, and
    // neither has this device's last sync: that he is out of the space by
    // it is how he left before.
    *knobs.not_heard_yet.lock().unwrap() = Some(c.room("general").clone());
    knobs.behind.store(true, Ordering::SeqCst);
    let mut join = Box::pin(bob.engine.join(c.elsewhere()));
    assert!(matches!(futures::poll!(join.as_mut()), Poll::Ready(Ok(_))));
    drop(join);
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

/// Lets `future` finish, with the clock going on whenever it waits.
async fn with_time<T>(clock: &ManualClock, future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    loop {
        if let Some(out) = (&mut future).now_or_never() {
            return out;
        }
        assert!(clock.advance_to_next().is_some(), "stuck without a sleep");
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
    with_time(&c.clock, bob.engine.join(c.elsewhere())).await.unwrap();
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

    // After a restart it asks right away.
    let bob = bob.restart_flaky(&c, &knobs).await;
    let before = tried();
    with_time(&c.clock, bob.engine.start()).await.unwrap();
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
    with_time(&c.clock, bob.engine.join(c.elsewhere())).await.unwrap();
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
    with_time(&c.clock, bob.engine.join(c.elsewhere())).await.unwrap();
    round(1).await;
    round(2).await;
    // The same on another of their devices.
    let other = c.server.logged_in_client("bob").await;
    other.leave(&c.space).await.unwrap();
    other.join_via(&c.space, &[]).await.unwrap();
    with_time(&c.clock, bob.settle()).await;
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
    with_time(&c.clock, bob.engine.join(c.elsewhere())).await.unwrap();

    // It cannot be accepted at once, and is not passed over later.
    knobs.joins_to_fail.store(1, Ordering::SeqCst);
    c.service.invite(c.room("general"), &bob.id).await.unwrap();
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    let before = tried();
    c.clock.set(bob.engine.next_deadline().unwrap());
    with_time(&c.clock, bob.engine.tick()).await.unwrap();
    assert_eq!(bob.access(&c, "general"), full());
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
    with_time(&c.clock, bob.engine.join(c.elsewhere())).await.unwrap();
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
    bob.engine.join(c.elsewhere()).await.unwrap();
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    assert_eq!(bob.access(&c, "talk"), full());

    // Not asked again and again while he stays.
    set_rule(rule.expect("the channel's join rule")).await.unwrap();
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.access(&c, "general"), ChannelAccess::NotJoined);
    // Out and in again: everything is tried anew.
    bob.engine.leave(&c.space).await.unwrap();
    bob.engine.join(c.elsewhere()).await.unwrap();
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
    carol.engine.start().await.unwrap();
    assert_eq!(carol.access(&c, "announcements"), full());
    carol.settle().await;
    assert_eq!(carol.rule(&c, "announcements"), c.encrypted_rule());
}

#[tokio::test]
async fn own_joins_that_failed_are_tried_again() {
    let c = Community::new("open").await;
    let (bob, knobs) = c.flaky_member("bob").await;
    bob.engine.join(c.elsewhere()).await.unwrap();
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
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.access(&c, "news"), ChannelAccess::NotJoined);
    let retry = bob.engine.next_deadline().expect("a retry");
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

/// The approver's device does not know who created the channels, as before
/// it is in them itself. It hands over nothing yet and goes on later.
#[tokio::test]
async fn an_approval_stops_at_a_channel_of_unknown_origin() {
    let c = Community::new("approval").await;
    let (owner, knobs) = c.owner_app_flaky().await;
    let carol = c.cross_signed_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    owner.settle().await;
    knobs.creator_unknown.store(true, Ordering::SeqCst);
    let sent = owner.engine.approve(&c.space, &carol.id, &()).await.unwrap();
    assert!(sent.invited.is_empty());
    let (at, error) = sent.stopped.unwrap();
    assert_eq!((at.as_str(), error.kind), ("announcements", ErrorKind::NotFound));
    assert_eq!(knobs.history_tries(), 0);

    knobs.creator_unknown.store(false, Ordering::SeqCst);
    let all = ["announcements", "files", "general", "talk"];
    c.write_status(&[(&carol.id, c.clock.now(), &all)]).await;
    owner.settle().await;
    c.clock.advance(RETRY_AFTER);
    owner.engine.tick().await.unwrap();
    assert_eq!(knobs.history_invites(), 4);
}

/// The owner of one community is a member of another. A server lists the
/// other's channel in the first, and an account of its own applies there: an
/// approval must not hand over the other's messages, or let the account in.
#[tokio::test]
async fn an_approval_gives_nothing_of_another_communitys_channel() {
    for service in ["other-service", "usir-service"] {
        let c = Community::new("approval").await;
        let owner = c.owner_app().await;
        let earlier = one_message_each(&c, &owner, "以前的").await;
        let mut other = Community::by(service, c.server.clone(), c.clock.clone(), "approval").await;
        owner.engine.adopt(other.here()).await.unwrap();
        other.show_as_channel("general", c.room("general")).await;
        owner.settle().await;

        let eve = other.cross_signed_member("eve").await;
        eve.engine.apply(other.here(), None).await.unwrap();
        owner.settle().await;
        let sent = owner.engine.approve(&other.space, &eve.id, &()).await.unwrap();
        assert_eq!(sent.stopped, None, "{service}");
        assert_eq!(sent.invited, ["announcements", "files", "talk"], "{service}");
        eve.settle().await;
        assert_eq!(
            membership_in(&c.owner, c.room("general"), &eve.id).await,
            None,
            "{service}"
        );
        // Even if she gets into the channel some other way.
        c.server.force_join(c.room("general"), &eve.id).unwrap();
        eve.settle().await;
        for (key, event) in earlier.iter().filter(|(key, _)| key == "general") {
            assert!(!readable(&eve, c.room(key), event).await, "{service}");
        }
    }
}

/// The same, and the server of both changes its word on who created the
/// channel: it stays that of the community the device first knew it for.
#[tokio::test]
async fn an_approval_gives_nothing_of_a_channel_whose_creator_changes() {
    for (restart, dropped) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut c = Community::new("approval").await;
        let (mut owner, knobs) = c.owner_app_flaky().await;
        let earlier = one_message_each(&c, &owner, "以前的").await;
        let mut other = Community::by("other-service", c.server.clone(), c.clock.clone(), "approval").await;
        owner.engine.adopt(other.here()).await.unwrap();
        let general = c.room("general").clone();
        knobs.lie(&general, "other-service");
        if restart {
            owner = owner.restart_flaky(&c, &knobs).await;
            owner.engine.start().await.unwrap();
        }
        other.show_as_channel("general", &general).await;
        owner.settle().await;
        if dropped {
            c.rooms.remove("general");
            c.write_status(&[]).await;
            owner.settle().await;
        } else {
            assert_eq!(owner.access(&c, "general"), full());
        }

        let eve = other.cross_signed_member("eve").await;
        eve.engine.apply(other.here(), None).await.unwrap();
        owner.settle().await;
        let sent = owner.engine.approve(&other.space, &eve.id, &()).await.unwrap();
        assert_eq!(sent.invited, ["announcements", "files", "talk"], "{restart} {dropped}");
        assert_eq!(membership_in(&c.owner, &general, &eve.id).await, None);
        c.server.force_join(&general, &eve.id).unwrap();
        eve.settle().await;
        let (_, event) = earlier.iter().find(|(key, _)| key == "general").unwrap();
        assert!(!readable(&eve, &general, event).await, "{restart} {dropped}");
    }
}

#[tokio::test]
async fn with_history_off_chat_channels_hand_over_nothing() {
    let c = Community::new("approval").await;
    let owner = c.owner_app().await;
    let earlier = one_message_each(&c, &owner, "关掉之前").await;
    c.owner
        .send_state(
            &c.space,
            StateEvent::new(
                events::SETTINGS,
                json!({
                    "v": 1, "owner": user("owner"), "join_mode": "approval", "retention_days": 90,
                    "history_visible": false, "file_uploaders": "members",
                }),
            ),
        )
        .await
        .unwrap();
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
    owner.engine.start().await.unwrap();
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
    restarted.engine.start().await.unwrap();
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
    carol.engine.start().await.unwrap();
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
    let waiting = owner.engine.waiting(&c.space).unwrap();
    assert_eq!(
        waiting
            .iter()
            .map(|w| (&w.user_id, w.continued_here))
            .collect::<Vec<_>>(),
        [(&carol.id, false), (&dave.id, true)]
    );

    // dave's invitations still do not go out a month later: the phone
    // stops going on with them.
    c.clock.advance(CONTINUE_FOR);
    owner.engine.tick().await.unwrap();
    assert!(!owner.engine.waiting(&c.space).unwrap()[1].continued_here);
    knobs.online();
    assert_eq!(owner.engine.next_deadline(), None);
    let restarted = owner.restart(&c).await;
    restarted.engine.start().await.unwrap();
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
    dave.engine.start().await.unwrap();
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
    dave.engine.start().await.unwrap();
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

    // The ban first: an applicant sees who the owner is, but not the
    // admins. So one of theirs looks like the operator's, until the notice
    // says an owner or admin banned.
    let by_owner = ban_of(&c, &frank.id, "owner", "$ban-frank", ts);
    frank.engine.handle(&by_owner).await.unwrap();
    assert_eq!(frank.view(&c).state, CommunityState::Banned { by_operator: false });
    dave.engine
        .handle(&ban_of(&c, &dave.id, "admin", "$ban-dave", ts))
        .await
        .unwrap();
    assert_eq!(dave.view(&c).state, CommunityState::Banned { by_operator: true });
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
        .handle(&ban_of(&c, &erin.id, "admin", "$again", later))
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

    // Still unknown after a day: the notice is dropped.
    c.clock.advance(CLOSING_KEPT);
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
