// SPDX-License-Identifier: AGPL-3.0-only

//! The community engine on the real client (`usir-matrix`) against the
//! local development environment: two Synapse servers with the U社 modules,
//! `hs1.usir.test` and `hs2.usir.test`, which federate. What only real
//! servers show: WP2's reconciler creating the channels and joining or
//! listing the members, federation between the community's server and a
//! member's, knocking across servers, and the restricted joins of a member
//! on another server.
//!
//! Needs the development environment: `tools/dev/env.sh up`, then in
//! `core/` `cargo test --workspace --features usir-matrix/devserver --test devserver`.
//! `USIR_DEV_HOMESERVER` and `USIR_DEV_SECOND_HOMESERVER` point the tests at
//! other servers. Every test uses new accounts with random names, because
//! the servers keep their data. Communities are created over C3 directly
//! until WP3's `ServerApi` has the call.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use usir_community::view::Hint;
use usir_community::{
    ChannelAccess, ChannelKind, CommunityRef, CommunityState, CommunityView, Engine, JoinMode, Role, Waiting,
};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::devlogin::DevServer;
use usir_testkit::platform::SeededRng;
use usir_types::matrix::KeyRule;
use usir_types::{Clock, MatrixGateway, Rng, RoomId, Timestamp, UserId};

/// How long one step may take: federation, the reconciler and the
/// restricted joins of #76 all take a few seconds.
const STEP: Duration = Duration::from_secs(90);

/// How long one sync waits for news.
const SYNC_TIMEOUT: Duration = Duration::from_millis(500);

/// The wall clock and tokio's timer: the servers are real, so the engine's
/// retries wait for real too.
struct WallClock;

#[async_trait]
impl Clock for WallClock {
    #[allow(
        clippy::disallowed_methods,
        reason = "a test against real servers runs on the wall clock"
    )]
    fn now(&self) -> Timestamp {
        let since_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp::from_millis(i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX))
    }

    #[allow(clippy::disallowed_methods, reason = "a test against real servers waits for real")]
    async fn sleep(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
    }
}

/// The two servers, the stores of the devices and an HTTP client for C3.
struct World {
    first: DevServer,
    second: DevServer,
    dir: tempfile::TempDir,
    next: AtomicU64,
    clock: Arc<WallClock>,
    http: reqwest::Client,
}

impl World {
    fn new() -> Self {
        // DevServer installs the process-wide TLS provider reqwest needs.
        let first = DevServer::from_env();
        let second = DevServer::second_from_env();
        Self {
            first,
            second,
            dir: tempfile::tempdir().expect("temporary directory"),
            next: AtomicU64::new(1),
            clock: Arc::new(WallClock),
            http: reqwest::Client::new(),
        }
    }

    /// A new account on `server`, logged in on a new device with its engine.
    async fn device(&self, server: &DevServer) -> Device {
        let login = server
            .login()
            .await
            .expect("development login; is the development environment up (tools/dev/env.sh up)?");
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let mut store_key = [0u8; 32];
        SeededRng::new(n).fill_bytes(&mut store_key);
        let store_dir = self.dir.path().join(format!("device{n}"));
        let matrix = open(server, &store_dir, &store_key).await;
        let session = matrix
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .expect("log in");
        assert_eq!(session.user_id, login.user_id);
        let archive = Arc::new(MemoryArchive::new());
        Device {
            engine: engine(&matrix, &archive, &self.clock, n, &login.user_id),
            server: server.clone(),
            matrix,
            archive,
            clock: self.clock.clone(),
            id: login.user_id,
            store_dir,
            store_key,
            seed: n,
        }
    }

    /// Creates a community on the owner's server, as the app will through
    /// WP3's `ServerApi` (C3 `createCommunity`).
    async fn create_community(&self, owner: &Device, name: &str, join_mode: &str) -> CommunityRef {
        let token = owner.matrix.session().expect("logged in").access_token;
        let url = format!("{}/_usir/client/v1/communities", owner.server.homeserver_url());
        let response = self
            .http
            .post(url)
            .bearer_auth(token)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(json!({ "v": 1, "name": name, "join_mode": join_mode }).to_string())
            .send()
            .await
            .expect("ask the server to create the community");
        let status = response.status();
        let bytes = response.bytes().await.expect("read the answer");
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        assert!(
            status.is_success(),
            "creating a community: HTTP {status} {}",
            body["errcode"]
        );
        CommunityRef {
            server_name: body["server_name"].as_str().expect("server_name").to_owned(),
            space_id: RoomId::new(body["space_id"].as_str().expect("space_id")),
        }
    }
}

async fn open(server: &DevServer, store_dir: &std::path::Path, store_key: &[u8; 32]) -> Arc<MatrixClient> {
    let config = MatrixConfig::new(server.homeserver_url(), store_dir);
    Arc::new(MatrixClient::new(config, store_key).await.expect("open the client"))
}

fn engine(
    matrix: &Arc<MatrixClient>,
    archive: &Arc<MemoryArchive>,
    clock: &Arc<WallClock>,
    seed: u64,
    me: &UserId,
) -> Engine {
    let matrix: Arc<dyn MatrixGateway> = matrix.clone();
    Engine::new(
        matrix,
        archive.clone(),
        clock.clone(),
        Arc::new(SeededRng::new(seed)),
        me.clone(),
    )
}

/// One account's device: the real client and the engine on it.
struct Device {
    server: DevServer,
    matrix: Arc<MatrixClient>,
    archive: Arc<MemoryArchive>,
    engine: Engine,
    clock: Arc<WallClock>,
    id: UserId,
    store_dir: PathBuf,
    store_key: [u8; 32],
    seed: u64,
}

impl Device {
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
            let items = self.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
            for item in &items {
                self.engine.handle(item).await.expect("the engine takes the sync item");
            }
            if self.engine.next_deadline().is_some_and(|at| at <= self.clock.now()) {
                self.engine.tick().await.expect("the engine's timer");
            }
        }
    }

    fn view(&self, space: &RoomId) -> CommunityView {
        self.engine.view(space).expect("the engine follows the community")
    }

    /// The same device after a restart: the client on the same stores with
    /// the saved session (no key rules yet), and a new engine on the same
    /// archive.
    async fn restart(self) -> Device {
        let session = self.matrix.session().expect("logged in");
        let Device {
            server,
            matrix,
            archive,
            engine: old_engine,
            clock,
            id,
            store_dir,
            store_key,
            seed,
        } = self;
        // Close the stores before they are opened again.
        drop(old_engine);
        drop(matrix);
        let matrix = open(&server, &store_dir, &store_key).await;
        matrix.restore_session(session).await.expect("restore the session");
        Device {
            engine: engine(&matrix, &archive, &clock, seed, &id),
            server,
            matrix,
            archive,
            clock,
            id,
            store_dir,
            store_key,
            seed,
        }
    }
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

/// Every channel of the view has the community's key rule on the device.
/// Right after a join the client may not know the room's creation yet; the
/// engine sets the rule with the room's next event.
fn key_rules_set(device: &Device, view: &CommunityView) -> bool {
    rooms(view)
        .iter()
        .all(|room| device.matrix.key_rule(room) == Some(KeyRule::Community))
}

/// In every channel, each with the community's key rule.
fn settled(device: &Device) -> impl Fn(&CommunityView) -> bool + '_ {
    move |view| in_every_channel(view) && key_rules_set(device, view)
}

#[test]
fn members_on_both_servers_join_an_open_community() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let community = world.create_community(&owner, "两台服务器的社群", "open").await;
        let space = community.space_id.clone();
        assert_eq!(Some(community.server_name.as_str()), owner.id.server_name());

        owner
            .engine
            .adopt(community.clone())
            .await
            .expect("follow the new community");
        let view = owner.until(&space, "the default channels", settled(&owner)).await;
        assert_eq!(view.role, Role::Owner);
        assert_eq!(view.join_mode, Some(JoinMode::Open));

        // A member of the community's server: the reconciler joins them to
        // every channel.
        let local = world.device(&world.first).await;
        local.engine.join(community.clone()).await.expect("join the community");
        let view = local.until(&space, "the reconciler's joins", settled(&local)).await;
        assert_eq!(view.role, Role::Member);

        // A member on the other server joins the space over federation and
        // the channels by the restricted rule, on their own.
        let remote = world.device(&world.second).await;
        remote
            .engine
            .join(community.clone())
            .await
            .expect("join across servers");
        let view = remote.until(&space, "the joins on their own", settled(&remote)).await;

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

        // After a restart the archive brings the community back and the key
        // rules are set again on the new client.
        let remote = remote.restart().await;
        assert!(!key_rules_set(&remote, &view));
        remote.engine.start().await.expect("start from the archive");
        let view = remote.view(&space);
        assert!(in_every_channel(&view), "{view:#?}");
        // The client knows the rooms from its stores: no sync needed.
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

#[test]
fn an_application_from_the_other_server_is_approved() {
    usir_testkit::block_on(async {
        let world = World::new();
        let owner = world.device(&world.first).await;
        let community = world.create_community(&owner, "要审核的社群", "approval").await;
        let space = community.space_id.clone();
        owner
            .engine
            .adopt(community.clone())
            .await
            .expect("follow the new community");
        let view = owner.until(&space, "the default channels", settled(&owner)).await;
        assert_eq!(view.join_mode, Some(JoinMode::Approval));

        // The applicant on the other server knocks with the answer to the
        // join question; the owner's app counts the application and the
        // answer travels with it.
        let applicant = world.device(&world.second).await;
        applicant
            .engine
            .apply(community.clone(), Some("想一起读书"))
            .await
            .expect("apply across servers");
        assert_eq!(applicant.view(&space).state, CommunityState::Applied);
        owner.until(&space, "the application", |v| v.applications == 1).await;
        let knock = owner
            .matrix
            .state(&space, "m.room.member", applicant.id.as_str())
            .await
            .expect("read the knock")
            .expect("the knock");
        assert_eq!(knock["membership"], "knock");
        assert_eq!(knock["reason"], "想一起读书");

        // Approving invites into the space; the applicant's app accepts.
        // In an encrypted community the channels then wait for an admin's
        // invitations, which the reconciler lists.
        owner.matrix.invite(&space, &applicant.id).await.expect("approve");
        let view = applicant
            .until(&space, "the approval and the wait for invitations", |v| {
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
        let view = owner
            .until(&space, "the reconciler's waiting list", |v| {
                v.applications == 0 && v.hints.contains(&Hint::MembersWaiting { count: 1 })
            })
            .await;

        // The owner's app invites to every channel, announcements and group
        // files first. Until WP3's invitation with the history the owner
        // sends plain invitations; the applicant's app accepts them all.
        let mut order = view.channels.clone();
        order.sort_by_key(|c| (c.kind == ChannelKind::Chat, c.order));
        for channel in &order {
            let room = channel.room.clone().expect("created");
            owner
                .matrix
                .invite(&room, &applicant.id)
                .await
                .expect("invite to the channel");
        }
        applicant
            .until(&space, "the channel invitations", settled(&applicant))
            .await;
        owner
            .until(&space, "nobody waiting", |v| {
                !v.hints.iter().any(|h| matches!(h, Hint::MembersWaiting { .. }))
            })
            .await;
    });
}
