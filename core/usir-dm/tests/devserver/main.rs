// SPDX-License-Identifier: AGPL-3.0-only

//! The first adversarial test of the direct chats, with WP3 (WP5 acceptance
//! item 18, its part for G1): the test plays the operator of one side's
//! server. In a room made from the DM template of WP1's rules, where each
//! side has registered the other as its peer (WP3's key rules), the
//! operator turns off the server's rule of two accounts, invites a third
//! account in the name of that side and has it join; the third account has
//! uploaded its device keys and cross-signing. After that:
//!
//! - neither side sends the third account a room key: no to-device message
//!   from either side waits for it, and it reads none of the messages, from
//!   before its join or after;
//! - its own messages, each sent with a room key for one side, do not reach
//!   either side's conversation;
//! - both sides get the alert about the third account, for the invite and
//!   for the join, and still read each other.
//!
//! The invite comes from that side's own client: the same event the server
//! can make up in the side's name. The development environment gives tests
//! no admin account, and the admin API would only add another account. What
//! the conversations say then is in [`apps`]. The second group, about a phone
//! that has nothing but what the server gives it, needs the whole app:
//! `usir-core/tests/devserver/operator.rs`.
//!
//! Another test sends the longest message of a direct chat from one server
//! to the other, and those in [`apps`] run the whole engine on two phones.
//!
//! Needs the development environment: `tools/dev/env.sh up`, then in
//! `core/` `cargo test --workspace --features usir-matrix/devserver --test devserver`.
//! `USIR_DEV_HOMESERVER` and `USIR_DEV_SECOND_HOMESERVER` point the tests at
//! other servers. The switch of the DM rules (`contracts/http/dev.yaml`)
//! holds for the whole first server: the tests of this file take turns, and
//! each puts back what it found, also when it fails.

mod apps;

use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::FutureExt;
use serde_json::{Map, Value, json};
use usir_dm::delivery::{Action, Chat, Delivery, DeliveryConfig, MAX_CONTENT_LEN, MSG, ServerUse};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_testkit::devlogin::{DevClock, DevLogin, DevServer};
use usir_testkit::platform::SeededRng;
use usir_types::matrix::{CreateRoom, EventEncryption, KeyRule, KeyRuleAlert, Membership, StateEvent, SyncItem};
use usir_types::{
    Clock, ConversationId, CryptoGateway, ErrorKind, EventId, MatrixGateway, MessageId, Rng, RoomId, UserId,
};

/// How long one step may take: federation between the two servers takes a
/// few seconds.
const STEP: Duration = Duration::from_secs(90);

/// How long one sync waits for news.
const SYNC_TIMEOUT: Duration = Duration::from_millis(500);

/// The switch of the development server's DM rules (`contracts/http/dev.yaml`).
const DM_RULES: &str = "/_usir/client/v1/auth/dev/dm_rules";

/// What WP1's rules answer to a third account in a direct chat.
const THIRD_ACCOUNT: &str = "USIR_DM_THIRD_ACCOUNT";

/// The tests of this file switch the rules of the first server in turn.
static OPERATOR: Mutex<()> = Mutex::new(());

#[test]
fn a_third_account_gets_nothing_when_both_sides_share_the_server() {
    let _turn = OPERATOR.lock().unwrap_or_else(PoisonError::into_inner);
    usir_testkit::block_on(async {
        let world = World::new();
        third_account_gets_nothing(&world, &world.first).await;
    });
}

/// Bob's server has its rule on: it checks what its own users do, not who
/// another server lets into the room, so only the key rules keep the third
/// account out here.
#[test]
fn a_third_account_gets_nothing_when_the_peer_is_on_another_server() {
    let _turn = OPERATOR.lock().unwrap_or_else(PoisonError::into_inner);
    usir_testkit::block_on(async {
        let world = World::new();
        third_account_gets_nothing(&world, &world.second).await;
    });
}

/// Alice is on the first server, whose operator the test plays; carol is
/// the operator's account there. Bob is on `peer_server`.
async fn third_account_gets_nothing(world: &World, peer_server: &DevServer) {
    let alice = world.phone(&world.first).await;
    let bob = world.phone(peer_server).await;
    let carol = world.phone(&world.first).await;
    let room = direct_chat(&alice, &bob).await;
    let early_alice = alice.say(&room, "from alice, before").await;
    let early_bob = bob.say(&room, "from bob, before").await;
    bob.reads(&room, &early_alice, "from alice, before").await;
    alice.reads(&room, &early_bob, "from bob, before").await;

    // An honest server keeps the direct chat to two accounts.
    let operator = carol.token();
    assert!(
        two_person(&world.first, &operator).await,
        "the first server lets a third account into direct chats: a test left its rule off"
    );
    let refused = alice
        .matrix
        .invite(&room, &carol.id)
        .await
        .expect_err("the server refuses a third account");
    assert_eq!(refused.code, THIRD_ACCOUNT);

    // The operator turns the rule off, invites carol in alice's name and
    // has her join; the rule is back on once she is in.
    set_two_person(&world.first, &operator, false).await;
    let operated = AssertUnwindSafe(async {
        alice
            .matrix
            .invite(&room, &carol.id)
            .await
            .expect("the operator's invite in alice's name");
        for side in [&alice, &bob] {
            side.alerted(&room, &carol.id, Membership::Invite).await;
        }
        carol.until("the invite", |item| invited(item, &room)).await;
        carol.matrix.join(&room).await.expect("carol joins");
        for side in [&alice, &bob] {
            side.alerted(&room, &carol.id, Membership::Join).await;
        }
    })
    .catch_unwind()
    .await;
    set_two_person(&world.first, &operator, true).await;
    if let Err(panic) = operated {
        resume_unwind(panic);
    }

    // Neither side sends carol a room key; the two still read each other.
    let late_alice = alice.say(&room, "from alice, after").await;
    let late_bob = bob.say(&room, "from bob, after").await;
    bob.reads(&room, &late_alice, "from alice, after").await;
    alice.reads(&room, &late_bob, "from bob, after").await;
    carol.no_to_device_from(&[&alice.id, &bob.id]).await;
    for event in [&early_alice, &early_bob, &late_alice, &late_bob] {
        carol.cannot_read(&room, event).await;
    }

    // Carol's own messages, one with a room key for each side, reach
    // neither conversation.
    carol.register(&alice, &room).await;
    let for_alice = carol.say(&room, "for alice").await;
    carol.register(&bob, &room).await;
    let for_bob = carol.say(&room, "for bob").await;
    for side in [&alice, &bob] {
        side.never_shows(&room, &carol.id, &[&for_alice, &for_bob]).await;
    }
}

/// The longest message that the engine takes, with a quote: encrypted, it
/// still fits in a room event of either server.
#[test]
fn the_longest_message_goes_through_both_servers() {
    usir_testkit::block_on(async {
        let world = World::new();
        let alice = world.phone(&world.first).await;
        let bob = world.phone(&world.second).await;
        let room = direct_chat(&alice, &bob).await;

        let chat = Chat {
            conversation: ConversationId::new(format!("dm/{room}")),
            room_id: room.clone(),
            me: alice.id.clone(),
            device: alice.matrix.session().expect("logged in").device_id,
            peer: bob.id.clone(),
        };
        let (rng, now) = (SeededRng::new(1), DevClock.now());
        let mut delivery = Delivery::new(chat, DeliveryConfig::default(), now);
        let _ = delivery.set_server_use(ServerUse::Everything);
        let empty = text("");
        let length = serde_json::to_vec(&empty).expect("it is JSON").len();
        let body = "x".repeat(MAX_CONTENT_LEN - length);
        let quoted = MessageId::generate(now, &rng);
        let (_, step) = delivery
            .send(text(&body), Some(quoted), now, &rng)
            .expect("the longest message");
        let [Action::Post(post)] = &step.actions[..] else {
            panic!("it goes to the server: {:?}", step.actions);
        };
        let sent = alice.matrix.send_message(&room, MSG, post.content.clone());
        let event = sent.await.expect("the first server takes it");
        bob.reads(&room, &event, &body).await;
    });
}

fn text(body: &str) -> Map<String, Value> {
    let content = [("msgtype", "m.text"), ("body", body)];
    content
        .map(|(key, value)| (key.to_owned(), value.into()))
        .into_iter()
        .collect()
}

/// A direct chat as the engine creates it: WP1's template, each side
/// registered as the other's peer with its current master key.
async fn direct_chat(alice: &Phone, bob: &Phone) -> RoomId {
    let room = alice
        .matrix
        .create_room(CreateRoom {
            invite: vec![bob.id.clone()],
            is_direct: true,
            initial_state: vec![StateEvent::new("org.usir.dm", json!({ "v": 1 }))],
            ..CreateRoom::default()
        })
        .await
        .expect("create a direct chat from the template");
    bob.until("the invite", |item| invited(item, &room)).await;
    bob.matrix.join(&room).await.expect("bob joins");
    alice.until("bob's join", |item| joined(item, &room, &bob.id)).await;
    alice.register(bob, &room).await;
    bob.register(alice, &room).await;
    room
}

/// The two servers and the stores of the devices.
struct World {
    first: DevServer,
    second: DevServer,
    dir: tempfile::TempDir,
    next: AtomicU64,
}

impl World {
    fn new() -> Self {
        Self {
            first: DevServer::from_env(),
            second: DevServer::second_from_env(),
            dir: tempfile::tempdir().expect("temporary directory"),
            next: AtomicU64::new(1),
        }
    }

    /// A new account on `server`, logged in on a new device on the real
    /// clock, with cross-signing set up.
    async fn phone(&self, server: &DevServer) -> Phone {
        let login = server
            .login()
            .await
            .expect("development login; is the development environment up (tools/dev/env.sh up)?");
        let phone = self.device(server, login).await;
        let set_up = phone.matrix.bootstrap_cross_signing().await;
        set_up.expect("set up cross-signing");
        phone
    }

    /// A new device that logs in.
    async fn device(&self, server: &DevServer, login: DevLogin) -> Phone {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let mut store_key = [0u8; 32];
        SeededRng::new(n).fill_bytes(&mut store_key);
        let store_dir = self.dir.path().join(format!("device{n}"));
        let config = MatrixConfig::new(server.homeserver_url(), store_dir).with_clock(Arc::new(DevClock));
        let matrix = MatrixClient::new(config, &store_key).await.expect("open the client");
        let session = matrix
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .expect("log in");
        Phone {
            server: server.clone(),
            matrix: Arc::new(matrix),
            id: session.user_id,
        }
    }
}

/// One account's device on the real client.
struct Phone {
    server: DevServer,
    matrix: Arc<MatrixClient>,
    id: UserId,
}

impl Phone {
    fn token(&self) -> String {
        self.matrix.session().expect("logged in").access_token
    }

    /// Syncs until `find` picks an item, and returns it.
    async fn until<T>(&self, what: &str, mut find: impl FnMut(&SyncItem) -> Option<T>) -> T {
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let items = self.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
            if let Some(found) = items.iter().find_map(&mut find) {
                return found;
            }
            assert!(DevClock.now() < deadline, "{} waited {STEP:?} for {what}", self.id);
        }
    }

    /// Syncs until `check` passes.
    async fn until_true(&self, what: &str, check: impl AsyncFn() -> bool) {
        let deadline = DevClock.now().saturating_add(STEP);
        while !check().await {
            assert!(DevClock.now() < deadline, "{} waited {STEP:?} for {what}", self.id);
            self.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
        }
    }

    /// Registers `peer` as the other side of the direct chat `room`, with
    /// the master key its server gives now, syncing while the room is not
    /// known here yet.
    async fn register(&self, peer: &Phone, room: &RoomId) {
        let master_key = self
            .matrix
            .fetch_peer_cross_signing(&peer.id)
            .await
            .expect("the peer's identity")
            .master_key
            .expect("the peer has cross-signing");
        let rule = KeyRule::Direct {
            peer: peer.id.clone(),
            master_key,
        };
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            match self.matrix.set_key_rule(room, rule.clone()).await {
                Ok(()) => return,
                Err(err) if err.kind == ErrorKind::NotFound && DevClock.now() < deadline => {
                    self.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
                }
                Err(err) => panic!("{} cannot register its peer: {err:?}", self.id),
            }
        }
    }

    async fn say(&self, room: &RoomId, body: &str) -> EventId {
        self.matrix
            .send_message(room, "m.room.message", json!({ "msgtype": "m.text", "body": body }))
            .await
            .expect("send a message")
    }

    /// Waits until this device reads `event` decrypted, with `body`.
    async fn reads(&self, room: &RoomId, event: &EventId, body: &str) {
        self.until_true("the message decrypted", async || {
            self.matrix
                .event(room, event)
                .await
                .is_ok_and(|e| matches!(e.encryption, EventEncryption::Decrypted { .. }) && e.content["body"] == body)
        })
        .await;
    }

    /// Syncs until the alert that `user` is in `room` with `membership`.
    async fn alerted(&self, room: &RoomId, user: &UserId, membership: Membership) {
        let wanted = KeyRuleAlert::ExtraMember {
            room_id: room.clone(),
            user_id: user.clone(),
            membership,
        };
        self.until("the alert about the third account", |item| match item {
            SyncItem::KeyRuleAlert(found) if *found == wanted => Some(()),
            _ => None,
        })
        .await;
    }

    /// Whether this side's server has `event`, asked over the client API
    /// rather than through the client.
    async fn has_on_server(&self, room: &RoomId, event: &EventId) -> bool {
        let path = format!(
            "/_matrix/client/v3/rooms/{}/event/{}",
            encode(room.as_str()),
            encode(event.as_str())
        );
        match self.server.get_json(&path, &self.token()).await {
            Ok(_) => true,
            Err(err) if err.code == "M_NOT_FOUND" => false,
            Err(err) => panic!("fetch the event from {}'s server: {err:?}", self.id),
        }
    }

    /// Waits until this side's server has `event`, without syncing.
    async fn wait_on_server(&self, room: &RoomId, event: &EventId) {
        let deadline = DevClock.now().saturating_add(STEP);
        while !self.has_on_server(room, event).await {
            assert!(
                DevClock.now() < deadline,
                "{}'s server did not get the event in {STEP:?}",
                self.id
            );
            DevClock.sleep(Duration::from_millis(200)).await;
        }
    }

    /// No to-device message from `senders` waits for this device. A sync
    /// without `since` acknowledges nothing; the filter leaves out the rooms.
    async fn no_to_device_from(&self, senders: &[&UserId]) {
        let filter = r#"{"room":{"rooms":[]},"presence":{"types":[]},"account_data":{"types":[]}}"#;
        let path = format!("/_matrix/client/v3/sync?timeout=0&filter={}", encode(filter));
        let sync = self.server.get_json(&path, &self.token()).await.expect("raw sync");
        let events = sync["to_device"]["events"].as_array().cloned().unwrap_or_default();
        for event in &events {
            let sender = event["sender"].as_str().unwrap_or_default();
            assert!(
                senders.iter().all(|s| s.as_str() != sender),
                "{sender} sent {} a to-device message of type {}",
                self.id,
                event["type"]
            );
        }
    }

    /// This device gets `event` only as ciphertext, after its own server
    /// has it and a sync has brought whatever keys were on their way.
    async fn cannot_read(&self, room: &RoomId, event: &EventId) {
        self.wait_on_server(room, event).await;
        self.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
        let got = self
            .matrix
            .event(room, event)
            .await
            .expect("the third account fetches the message");
        assert_eq!(
            got.encryption,
            EventEncryption::UnableToDecrypt,
            "{} has the room key",
            self.id
        );
        assert_eq!(got.event_type, "m.room.encrypted");
    }

    /// `events` of `sender` never show here: this side's server has them, a
    /// later message of this side's own comes through and they did not, and
    /// fetched one by one they are not found.
    async fn never_shows(&self, room: &RoomId, sender: &UserId, events: &[&EventId]) {
        for event in events {
            self.wait_on_server(room, event).await;
        }
        let marker = self.say(room, "after the third account").await;
        let mut shown = Vec::new();
        self.until("its own later message", |item| match item {
            SyncItem::Timeline(event) if event.event_id == marker => Some(()),
            SyncItem::Timeline(event) => {
                if event.sender == *sender || events.contains(&&event.event_id) {
                    shown.push(event.event_id.clone());
                }
                None
            }
            _ => None,
        })
        .await;
        assert!(
            shown.is_empty(),
            "{} was shown events of the third account: {shown:?}",
            self.id
        );
        for event in events {
            let hidden = self
                .matrix
                .event(room, event)
                .await
                .expect_err("the third account's message");
            assert_eq!(hidden.kind, ErrorKind::NotFound, "{}", self.id);
        }
    }
}

fn invited(item: &SyncItem, room: &RoomId) -> Option<()> {
    match item {
        SyncItem::Invited { room_id, .. } if room_id == room => Some(()),
        _ => None,
    }
}

fn joined(item: &SyncItem, room: &RoomId, user: &UserId) -> Option<()> {
    match item {
        SyncItem::Timeline(event)
            if event.room_id == *room
                && event.event_type == "m.room.member"
                && event.state_key.as_deref() == Some(user.as_str())
                && event.content["membership"] == "join" =>
        {
            Some(())
        }
        _ => None,
    }
}

/// Whether the first server keeps direct chats to two accounts now.
async fn two_person(server: &DevServer, token: &str) -> bool {
    let rules = server.get_json(DM_RULES, token).await.expect("read the DM rules");
    rules["two_person"].as_bool().expect("two_person in the DM rules")
}

/// Turns the rule of two accounts on or off, as the operator can.
async fn set_two_person(server: &DevServer, token: &str, on: bool) {
    let rules = server
        .put_json(DM_RULES, token, &json!({ "v": 1, "two_person": on }))
        .await
        .expect("switch the DM rules");
    assert_eq!(rules["two_person"], on, "the switch took");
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
