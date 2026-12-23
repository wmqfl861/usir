// SPDX-License-Identifier: AGPL-3.0-only

//! Two whole phones on two servers: the engine on the real client, with
//! WP4's provider, signaling through the servers and WebRTC channels.
//!
//! - While the apps are closed, messages and receipts go through both
//!   servers. Once both are open they go past them, straight or, when one
//!   side hides its address, through the relays of the two servers. With
//!   "never through the server" on, neither server gets another event in the
//!   room (acceptance item 5), and what waited goes as soon as the peer opens
//!   its app (item 9). A message that the user makes an exception for is the
//!   only new event of the room on both.
//! - When the operator of one side's server puts a third account into the
//!   room, both conversations say so and take in none of its messages (item
//!   18).

use std::collections::BTreeSet;
use std::pin::pin;
use std::sync::Arc;

use futures::StreamExt;
use futures::future::{Either, select};
use tokio::task::JoinHandle;
use usir_dm::delivery::{DM_KEY, OutgoingState, OutgoingStatus, Path, RECORD_MODULE};
use usir_dm::engine::{ChatAlert, ChatChange, ChatState, ChatView, Deps, Engine, LinkConfig, Progress, StartChat};
use usir_p2p::MatrixSignaling;
use usir_p2p::webrtc::{IceServer, StaticIceServers, WebRtcConnector};
use usir_security::provider::DeviceIdentity;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::platform::{ManualConnectivity, ManualLifecycle, MemorySecretStore};
use usir_types::archive::Window;
use usir_types::crypto::RecoverySecret;
use usir_types::identity::IdentityProvider;
use usir_types::matrix::DeviceTarget;
use usir_types::signaling::SignalingConfig;
use usir_types::{Archive, LifecycleState};

use super::*;

#[test]
fn two_open_apps_talk_past_both_servers() {
    usir_testkit::block_on(async { talk_past_both_servers(Path::Direct).await });
}

#[test]
fn two_open_apps_talk_through_the_relays_of_both_servers() {
    usir_testkit::block_on(async { talk_past_both_servers(Path::Relayed).await });
}

/// The path through relays comes of Bob, who hides his address from the
/// moment that he accepts.
async fn talk_past_both_servers(path: Path) {
    let world = World::new();
    let relays = path == Path::Relayed;
    let alice = App::new(&world, &world.first, relays).await;
    let bob = App::new(&world, &world.second, relays).await;
    let chat = start_chat(&alice, &bob, relays).await;

    // The apps are closed.
    for (app, body) in [(&alice, "1"), (&bob, "2")] {
        let id = app.send(&chat, body).await;
        assert_eq!(app.delivered(&chat, &id).await, BTreeSet::from([Path::Server]));
    }

    let choice = bob.engine.set_never_server(&chat, Some(true)).await;
    choice.expect("never through the server");
    let told = |view: &ChatView| view.settings.peer_never_server == Some(true);
    alice.until(&chat, "Bob's choice", told).await;
    let before = alice.events(&chat).await;

    // Alice's message waits for Bob to open his app.
    alice.lifecycle.set(LifecycleState::Foreground);
    let _shown = alice.engine.open(&chat).await.expect("open the chat");
    let waits = alice.send(&chat, "3").await;
    DevClock.sleep(Duration::from_secs(3)).await;
    assert_eq!(alice.outgoing(&chat, &waits).await.state, OutgoingState::Pending);
    bob.lifecycle.set(LifecycleState::Foreground);
    assert_eq!(alice.delivered(&chat, &waits).await, BTreeSet::from([path]));
    let answer = bob.send(&chat, "4").await;
    assert_eq!(bob.delivered(&chat, &answer).await, BTreeSet::from([path]));

    for app in [&alice, &bob] {
        assert_eq!(app.texts(&chat).await, ["1", "2", "3", "4"]);
    }
    assert_eq!(alice.events(&chat).await, before);
    bob.has_events(&chat, &before).await;
}

#[test]
fn what_the_user_allows_is_all_that_the_servers_get() {
    usir_testkit::block_on(async {
        let world = World::new();
        let alice = App::new(&world, &world.first, false).await;
        let bob = App::new(&world, &world.second, false).await;
        let chat = start_chat(&alice, &bob, false).await;
        let choice = alice.engine.set_never_server(&chat, Some(true)).await;
        choice.expect("never through the server");
        let before = alice.events(&chat).await;

        // Nobody has the app open.
        let asks = Progress::AsksForServer;
        let mut sent = Vec::new();
        for body in ["1", "2", "3"] {
            sent.push(alice.send(&chat, body).await);
        }
        alice.until_progress(&chat, &vec![asks.clone(); 3]).await;
        let allowed = alice.engine.answer_server_question(&chat, &sent[1], true).await;
        allowed.expect("the exception");
        assert_eq!(alice.delivered(&chat, &sent[1]).await, BTreeSet::from([Path::Server]));
        alice.until_progress(&chat, &[asks.clone(), asks]).await;
        assert_eq!(bob.texts(&chat).await, ["2"]);

        for app in [&alice, &bob] {
            app.lifecycle.set(LifecycleState::Foreground);
        }
        for id in [&sent[0], &sent[2]] {
            assert_eq!(alice.delivered(&chat, id).await, BTreeSet::from([Path::Direct]));
        }
        alice.until_progress(&chat, &[]).await;
        assert_eq!(bob.texts(&chat).await, ["1", "2", "3"]);
        let after = alice.events(&chat).await;
        let new = after.difference(&before);
        assert_eq!(new.count(), 1, "the one that Alice allowed");
        bob.has_events(&chat, &after).await;
    });
}

#[test]
fn both_conversations_tell_of_a_third_account() {
    let _turn = OPERATOR.lock().unwrap_or_else(PoisonError::into_inner);
    usir_testkit::block_on(async {
        let world = World::new();
        let alice = App::new(&world, &world.first, false).await;
        let bob = App::new(&world, &world.second, false).await;
        let carol = world.phone(&world.first).await;
        let chat = start_chat(&alice, &bob, false).await;
        let room = room_of(&chat);

        // The operator of Alice's server has Carol join in Alice's name.
        let operator = carol.token();
        set_two_person(&world.first, &operator, false).await;
        let operated = AssertUnwindSafe(async {
            let invited_by_alice = alice.phone.matrix.invite(&room, &carol.id).await;
            invited_by_alice.expect("the operator's invite in Alice's name");
            carol.until("the invite", |item| invited(item, &room)).await;
            carol.matrix.join(&room).await.expect("Carol joins");
        })
        .catch_unwind()
        .await;
        set_two_person(&world.first, &operator, true).await;
        if let Err(panic) = operated {
            resume_unwind(panic);
        }
        for app in [&alice, &bob] {
            let alerted = |view: &ChatView| view.alerts.contains(&ChatAlert::ExtraAccount);
            app.until(&chat, "the alert about the third account", alerted).await;
        }

        // The two go on without her, and she says something to each of them.
        for (app, peer) in [(&alice, &bob), (&bob, &alice)] {
            carol.register(&app.phone, &room).await;
            let mut content = text("from Carol");
            let id = MessageId::generate(DevClock.now(), &SeededRng::new(1));
            content.insert(
                DM_KEY.to_owned(),
                json!({ "v": 1, "id": id, "seq": 1, "epoch": 1, "clock": 1 }),
            );
            let said = carol.matrix.send_message(&room, MSG, Value::Object(content)).await;
            app.phone.wait_on_server(&room, &said.expect("Carol sends")).await;
            let id = peer.send(&chat, "still the two of us").await;
            peer.delivered(&chat, &id).await;
        }
        for app in [&alice, &bob] {
            assert_eq!(app.texts(&chat).await, ["still the two of us"; 2]);
        }
    });
}

/// The app on one phone, closed at first. It syncs for as long as it is
/// there.
struct App {
    phone: Arc<Phone>,
    archive: Arc<MemoryArchive>,
    lifecycle: Arc<ManualLifecycle>,
    engine: Engine,
    background: [JoinHandle<()>; 2],
}

impl Drop for App {
    fn drop(&mut self) {
        self.background.iter().for_each(JoinHandle::abort);
    }
}

impl App {
    /// The app of a new account on `server`, with its relays or with no
    /// servers for its channels at all.
    async fn new(world: &World, server: &DevServer, relays: bool) -> Self {
        let phone = Arc::new(world.phone(server).await);
        let (matrix, clock) = (phone.matrix.clone(), Arc::new(DevClock));
        let archive = Arc::new(MemoryArchive::new());
        let rng = Arc::new(SeededRng::new(world.next.fetch_add(1, Ordering::SeqCst)));
        let identity = Arc::new(DeviceIdentity::new(
            matrix.clone(),
            matrix.clone(),
            Arc::new(MemorySecretStore::new()),
            archive.clone(),
            clock.clone(),
            rng.clone(),
        ));
        // It seals what the account notes about its peers.
        let recovery = RecoverySecret::Key(matrix.generate_recovery_key().expect("a recovery key"));
        matrix.enable_recovery(&recovery).await.expect("secret storage");
        let record_key = identity.set_up_record_key(Some(&recovery)).await;
        record_key.expect("a record key");

        let signaling = MatrixSignaling::new(matrix.clone(), clock.clone(), SignalingConfig::default());
        let signaling = Arc::new(signaling);
        let relays = if relays { vec![phone.relay().await] } else { Vec::new() };
        let connector = WebRtcConnector::new(
            DeviceTarget {
                user_id: phone.id.clone(),
                device_id: matrix.session().expect("logged in").device_id,
            },
            signaling.clone(),
            Arc::new(StaticIceServers(relays)),
            clock.clone(),
            rng.clone(),
        );
        let lifecycle = Arc::new(ManualLifecycle::new(LifecycleState::Background));
        let (engine, runner) = Engine::new(Deps {
            matrix,
            identity: identity.clone(),
            archive: archive.clone(),
            clock,
            rng,
            connectivity: Arc::new(ManualConnectivity::default()),
            lifecycle: lifecycle.clone(),
            signaling,
            connector: Arc::new(connector),
            has_relay: Arc::new(|| true),
            delivery: DeliveryConfig::default(),
            link: LinkConfig::default(),
        })
        .expect("the phone is logged in");

        let (syncing, synced) = (phone.clone(), engine.clone());
        let syncs = tokio::spawn(async move {
            loop {
                let items = syncing.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
                for item in &items {
                    identity.handle(item).await.expect("the provider takes the item");
                }
                synced.synced();
            }
        });
        let runs = tokio::spawn(async move { runner.run().await.expect("the engine runs") });
        Self {
            phone,
            archive,
            lifecycle,
            engine,
            background: [syncs, runs],
        }
    }

    /// Waits until this phone shows `chat` as `done` wants it.
    async fn until(&self, chat: &ConversationId, what: &str, done: impl Fn(&ChatView) -> bool) {
        let mut changes = self.engine.chats();
        let shows = async {
            loop {
                let views = match changes.next().await.expect("the engine runs") {
                    ChatChange::Reset(views) => views,
                    ChatChange::Put(view) => vec![view],
                    ChatChange::Removed(_) => Vec::new(),
                };
                if views.iter().any(|view| view.id == *chat && done(view)) {
                    return;
                }
            }
        };
        if let Either::Right(_) = select(pin!(shows), DevClock.sleep(STEP)).await {
            panic!("{} waited {STEP:?} for {what}", self.phone.id);
        }
    }

    /// Waits until the messages of a chat that the peer has not confirmed
    /// are as far as `expected` says.
    async fn until_progress(&self, chat: &ConversationId, expected: &[Progress]) {
        let mut changes = self.engine.progress(chat);
        let gets_there = async {
            loop {
                let messages = changes.next().await.expect("the chat is there");
                if messages.iter().map(|message| &message.progress).eq(expected) {
                    return;
                }
            }
        };
        if let Either::Right(_) = select(pin!(gets_there), DevClock.sleep(STEP)).await {
            panic!("{} waited {STEP:?} for {expected:?}", self.phone.id);
        }
    }

    async fn send(&self, chat: &ConversationId, body: &str) -> MessageId {
        let sent = self.engine.send(chat, text(body), None).await;
        sent.expect("the engine takes the message")
    }

    /// How far a message of this phone is.
    async fn outgoing(&self, chat: &ConversationId, id: &MessageId) -> OutgoingStatus {
        let key = Delivery::outgoing_key(chat, id);
        let record = self.archive.record(RECORD_MODULE, &key).await.expect("the archive");
        serde_json::from_slice(&record.expect("the message was sent")).expect("a status")
    }

    /// Waits until the peer confirmed a message, and tells how it went.
    async fn delivered(&self, chat: &ConversationId, id: &MessageId) -> BTreeSet<Path> {
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let status = self.outgoing(chat, id).await;
            if status.state == OutgoingState::Delivered {
                return status.paths;
            }
            assert!(DevClock.now() < deadline, "{} still has {status:?}", self.phone.id);
            DevClock.sleep(Duration::from_millis(50)).await;
        }
    }

    /// The messages of the conversation.
    async fn texts(&self, chat: &ConversationId) -> Vec<String> {
        let latest = Window::Latest { limit: 100 };
        let messages = self.archive.messages(chat, latest).await.expect("the archive");
        let body = |content: &Value| content["body"].as_str().expect("a text message").to_owned();
        messages.iter().map(|message| body(&message.content)).collect()
    }

    /// Every event of the room on this side's server. One that joined the
    /// room later has the older events only after a while.
    async fn events(&self, chat: &ConversationId) -> BTreeSet<String> {
        let room = encode(room_of(chat).as_str());
        let path = format!("/_matrix/client/v3/rooms/{room}/messages?dir=b&limit=100");
        let page = self.phone.server.get_json(&path, &self.phone.token()).await;
        let page = page.expect("the events of the room");
        let events = page["chunk"].as_array().expect("events");
        assert!(events.len() < 100, "it was one page");
        let id = |event: &Value| event["event_id"].as_str().expect("an ID").to_owned();
        events.iter().map(id).collect()
    }

    /// Waits until this side's server has the events of the other one, and
    /// checks that it has no others.
    async fn has_events(&self, chat: &ConversationId, expected: &BTreeSet<String>) {
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let events = self.events(chat).await;
            let surplus: Vec<_> = events.difference(expected).collect();
            assert!(
                surplus.is_empty(),
                "the server of {} also has {surplus:?}",
                self.phone.id
            );
            if events == *expected {
                return;
            }
            assert!(
                DevClock.now() < deadline,
                "the server of {} lacks events",
                self.phone.id
            );
            DevClock.sleep(Duration::from_millis(200)).await;
        }
    }
}

impl Phone {
    /// The relay of the account's server (C3 `getRelayCredentials`).
    async fn relay(&self) -> IceServer {
        let path = "/_usir/client/v1/relay/credentials";
        let given = self.server.get_json(path, &self.token()).await;
        let given = given.expect("relay credentials");
        let text = |value: &Value| value.as_str().expect("a string").to_owned();
        IceServer {
            urls: given["uris"].as_array().expect("uris").iter().map(text).collect(),
            username: text(&given["username"]),
            credential: text(&given["password"]),
        }
    }
}

/// Alice asks, Bob accepts and may hide his address in the chat, and both
/// know how the other wants its messages.
async fn start_chat(alice: &App, bob: &App, hides: bool) -> ConversationId {
    let request = StartChat {
        peer: bob.phone.id.clone(),
        name: None,
        source: None,
        note: Some("It is Alice".to_owned()),
        note_via_server_confirmed: false,
    };
    let chat = alice.engine.start_chat(request).await.expect("ask");
    let asked = |view: &ChatView| {
        let note = view.request.as_ref().and_then(|request| request.note.as_deref());
        view.state == ChatState::Incoming && note == Some("It is Alice")
    };
    bob.until(&chat, "the request", asked).await;
    bob.engine.accept(&chat, hides).await.expect("accept");
    for app in [alice, bob] {
        let ready = |view: &ChatView| view.state == ChatState::Active && view.settings.peer_never_server == Some(false);
        app.until(&chat, "the other side's settings", ready).await;
    }
    chat
}

/// The room of a direct chat.
fn room_of(chat: &ConversationId) -> RoomId {
    RoomId::new(chat.as_str().strip_prefix("dm/").expect("a direct chat"))
}
