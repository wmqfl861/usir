// SPDX-License-Identifier: AGPL-3.0-only

//! The engine against the in-memory homeserver of `usir-testkit`. The tests
//! set a community up the way WP2's reconciler does (ADR 0002): the service
//! account creates the space and the channels, writes the status, joins the
//! members of its own server and invites the founders on other servers.
//! `FakeMatrix` has no federation, so a member "on another server" is one
//! whose community reference names another server than the member's.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde_json::json;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::clock::ManualClock;
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::platform::SeededRng;
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceTarget, KeyRule, KeyRuleAlert, Member as RoomMember, Session, StateEvent,
    ToDeviceReport,
};
use usir_types::{DeviceId, EventId, MatrixGateway, RoomId, Timestamp, UserId};

use super::*;
use crate::events::ChannelKind;
use crate::invites::CHAT_FALLBACK_AFTER;
use crate::roles::Role;
use crate::view::{CommunityState, Hint, HistoryAccess, SinceJoinedReason};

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
    clock: Arc<ManualClock>,
    service: FakeMatrixClient,
    owner: FakeMatrixClient,
    space: RoomId,
    /// Channel key to room.
    rooms: BTreeMap<String, RoomId>,
    encrypted: bool,
}

impl Community {
    /// `mode`: `open` or `approval`.
    async fn new(mode: &str) -> Self {
        let clock = Arc::new(ManualClock::new(ManualClock::DEFAULT_START));
        let server = FakeMatrix::with_clock(SERVER, clock.clone());
        let service = server.logged_in_client("usir-service").await;
        let owner = server.logged_in_client("owner").await;
        let encrypted = mode != "open";
        let space = service
            .create_room(CreateRoom {
                encrypted: false,
                name: Some("读书会".into()),
                initial_state: vec![
                    StateEvent::new(
                        "m.room.join_rules",
                        json!({ "join_rule": if encrypted { "knock" } else { "public" } }),
                    ),
                    StateEvent::new(
                        "m.room.power_levels",
                        json!({
                            "users": { user("usir-service").as_str(): 100, user("owner").as_str(): 100 },
                            "users_default": 0, "kick": 50, "ban": 50, "invite": 50,
                        }),
                    ),
                    StateEvent::new(
                        events::SETTINGS,
                        json!({
                            "v": 1, "owner": user("owner"), "join_mode": mode, "retention_days": 90,
                            "history_visible": true, "file_uploaders": "members",
                        }),
                    ),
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

    /// The reconciler joins a member of its own server to every channel.
    fn reconcile_join(&self, member: &UserId) {
        for room in self.rooms.values() {
            self.server.force_join(room, member).unwrap();
        }
    }

    async fn member(&self, localpart: &str) -> Member {
        let client = self.server.logged_in_client(localpart).await;
        Member::new(
            Arc::new(client),
            Arc::new(MemoryArchive::new()),
            self.clock.clone(),
            user(localpart),
        )
    }

    /// A member whose joins fail with a network error while `failing` says.
    async fn flaky_member(&self, localpart: &str) -> (Member, Arc<AtomicU32>) {
        let failing = Arc::new(AtomicU32::new(0));
        let client = Flaky {
            inner: self.server.logged_in_client(localpart).await,
            joins_to_fail: failing.clone(),
        };
        let member = Member::new(
            Arc::new(client),
            Arc::new(MemoryArchive::new()),
            self.clock.clone(),
            user(localpart),
        );
        (member, failing)
    }
}

/// One member's device with its engine.
struct Member {
    client: Arc<dyn MatrixGateway>,
    archive: Arc<MemoryArchive>,
    engine: Engine,
    id: UserId,
}

impl Member {
    fn new(client: Arc<dyn MatrixGateway>, archive: Arc<MemoryArchive>, clock: Arc<ManualClock>, id: UserId) -> Self {
        let engine = Engine::new(
            client.clone(),
            archive.clone(),
            clock,
            Arc::new(SeededRng::new(7)),
            id.clone(),
        );
        Self {
            client,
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
        let client = community.server.client();
        client.restore_session(self.client.session().unwrap()).await.unwrap();
        Member::new(
            Arc::new(client),
            self.archive.clone(),
            community.clock.clone(),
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
}

/// A device of [`FakeMatrix`] whose joins fail with a network error as long
/// as `joins_to_fail` is above zero, counting down.
struct Flaky {
    inner: FakeMatrixClient,
    joins_to_fail: Arc<AtomicU32>,
}

impl Flaky {
    fn fail(&self) -> usir_types::Result<()> {
        match self
            .joins_to_fail
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
        {
            Ok(_) => Err(usir_types::UsirError::network("join: connection reset")),
            Err(_) => Ok(()),
        }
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
        self.inner.sync_once(timeout).await
    }
    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        self.inner.subscribe()
    }
    async fn create_room(&self, request: CreateRoom) -> usir_types::Result<RoomId> {
        self.inner.create_room(request).await
    }
    async fn invite(&self, room: &RoomId, user: &UserId) -> usir_types::Result<()> {
        self.inner.invite(room, user).await
    }
    async fn join(&self, room: &RoomId) -> usir_types::Result<()> {
        self.fail()?;
        self.inner.join(room).await
    }
    async fn leave(&self, room: &RoomId) -> usir_types::Result<()> {
        self.inner.leave(room).await
    }
    async fn join_via(&self, room: &RoomId, via: &[String]) -> usir_types::Result<()> {
        self.fail()?;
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
    async fn members(&self, room: &RoomId) -> usir_types::Result<Vec<RoomMember>> {
        self.inner.members(room).await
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
        content: Value,
    ) -> usir_types::Result<ToDeviceReport> {
        self.inner.send_to_device(event_type, targets, content).await
    }
    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> usir_types::Result<Option<Value>> {
        self.inner.room_account_data(room, event_type).await
    }
    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> usir_types::Result<()> {
        self.inner.set_room_account_data(room, event_type, content).await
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
async fn membership_in(observer: &FakeMatrixClient, room: &RoomId, member: &UserId) -> Option<Membership> {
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
        assert_eq!(alice.rule(&c, key), Some(KeyRule::Community), "{key}");
    }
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
        assert_eq!(bob.rule(&c, key), Some(KeyRule::Community), "{key}");
    }
    // The joins come back through the sync and change nothing.
    bob.settle().await;
    assert_eq!(bob.access(&c, "talk"), full());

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
    assert_eq!(bob.client.key_rule(&news), Some(KeyRule::Community));
}

#[tokio::test]
async fn an_approved_applicant_accepts_the_invitations_in_order() {
    let c = Community::new("approval").await;
    let carol = c.member("carol").await;

    carol.engine.apply(c.here(), Some("想一起读书")).await.unwrap();
    assert_eq!(carol.view(&c).state, CommunityState::Applied);
    // The owner sees the application with its answer, and approves it.
    let owner = Member::new(
        Arc::new(c.owner.clone()),
        Arc::new(MemoryArchive::new()),
        c.clock.clone(),
        user("owner"),
    );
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
        assert_eq!(carol.rule(&c, key), Some(KeyRule::Community), "{key}");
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
        assert_eq!(dave.rule(&c, key), Some(KeyRule::Community), "{key}");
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

    // The sync brings the joins back; the fallback stays marked.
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
        assert_eq!(erin.rule(&c, key), Some(KeyRule::Community), "{key}");
    }
    // Not in this channel, so no rule for it.
    assert_eq!(erin.rule(&c, "talk"), None);
    assert!(matches!(erin.access(&c, "talk"), ChannelAccess::Waiting { .. }));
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
    let offline = Member::new(
        Arc::new(c.server.client()),
        alice.archive.clone(),
        c.clock.clone(),
        alice.id.clone(),
    );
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
    let c = Community::new("open").await;
    let alice = c.member("alice").await;
    alice.engine.join(c.here()).await.unwrap();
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

    let owner = Member::new(
        Arc::new(c.owner.clone()),
        Arc::new(MemoryArchive::new()),
        c.clock.clone(),
        user("owner"),
    );
    owner.engine.adopt(c.here()).await.unwrap();
    let list = owner.engine.members(&c.space).unwrap();
    assert!(list.iter().all(|m| m.user_id.is_some()));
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
    assert_eq!(alice.view(&c).state, CommunityState::Dissolved { at });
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
    let (carol, failing) = c.flaky_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &carol.id).await.unwrap();
    failing.store(1, Ordering::SeqCst);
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
    let (carol, failing) = c.flaky_member("carol").await;
    carol.engine.apply(c.here(), None).await.unwrap();
    c.owner.invite(&c.space, &carol.id).await.unwrap();
    carol.settle().await;
    // The channel invitation arrives, and the network drops right then.
    failing.store(1, Ordering::SeqCst);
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
    assert_eq!(carol.rule(&c, "announcements"), Some(KeyRule::Community));
}

#[tokio::test]
async fn own_joins_that_failed_are_tried_again() {
    let c = Community::new("open").await;
    let (bob, failing) = c.flaky_member("bob").await;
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
    failing.store(1, Ordering::SeqCst);
    c.write_status(&[]).await;
    bob.settle().await;
    assert_eq!(bob.access(&c, "news"), ChannelAccess::NotJoined);
    let retry = bob.engine.next_deadline().expect("a retry");
    c.clock.set(retry);
    bob.engine.tick().await.unwrap();
    assert_eq!(bob.access(&c, "news"), full());
    assert_eq!(membership_in(&c.owner, &news, &bob.id).await, Some(Membership::Join));
}
