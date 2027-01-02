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
//!   only new event of the room on both. A file goes the same ways, and goes
//!   on where it was when the other app is closed meanwhile (item 12). While
//!   the apps are closed, it is on the servers before its message, and for as
//!   long as that.
//! - What one side takes back is gone from both servers, and the other phone
//!   shows that it was taken back, also when it never went through a server
//!   and the phone was away then (item 15).
//! - A request that its sender takes back goes away on the other server, too.
//! - A nudge has the server wake the phone of a peer who wants that, and no
//!   other (item 16).
//! - A phone that logged in before the user picked the backup file gets what
//!   it passed over from its server once more (item 3).
//! - A new phone without a backup goes on with the chats, whose peers the
//!   account has noted on its server, and shows what was written before, with
//!   the keys from the key backup. The peer's phone finds it by itself (items
//!   3 and 18).
//! - When the operator of one side's server puts a third account into the
//!   room, both conversations say so and take in none of its messages (item
//!   18).

use std::collections::BTreeSet;
use std::pin::pin;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use futures::future::{Either, select};
use futures::{StreamExt, TryStreamExt};
use sha2::{Digest, Sha256};
use tokio::sync::OwnedMutexGuard;
use tokio::task::JoinHandle;
use usir_core::HttpServers;
use usir_dm::delivery::{DM_KEY, OutgoingState, OutgoingStatus, Path, RECORD_MODULE};
use usir_dm::engine::{
    ACCEPT_NUDGES, BackupImport, ChatAlert, ChatState, Deps, Engine, LinkConfig, Progress, StartChat,
};
use usir_dm::events::PEER_RECORD;
use usir_dm::view::{self, ChatView};
use usir_media::{Expected, Media, Parts};
use usir_p2p::MatrixSignaling;
use usir_p2p::webrtc::{OwnRelay, WebRtcConnector};
use usir_security::provider::DeviceIdentity;
use usir_testkit::archive::MemoryArchive;
use usir_testkit::platform::{ManualConnectivity, ManualLifecycle, MemorySecretStore};
use usir_types::archive::{
    ArchiveRow, FileOwner, FileRecord, FileRole, ImportSource, MessageRecord, ModuleImport, ModuleImported, Mutation,
    TimelineNote, Window,
};
use usir_types::crypto::RecoverySecret;
use usir_types::identity::IdentityProvider;
use usir_types::matrix::{DeviceTarget, NUDGE};
use usir_types::push::PushRuleKind;
use usir_types::server_api::ServerAddress;
use usir_types::signaling::SignalingConfig;
use usir_types::{Archive, FileId, LifecycleState, PushRules, Servers};

use super::*;

/// The note of every request: once accepted, the first message.
const NOTE: &str = "It is Alice";

/// What a conversation shows of a message that was taken back.
const RECALLED: &str = "(taken back)";

/// Runs a scenario. What its phones have open then they close in the
/// background, which gives the relays the ports back: they have few, and keep
/// those of a phone that just goes away for ten minutes.
fn run(scenario: impl Future<Output = ()>) {
    usir_testkit::block_on(async {
        scenario.await;
        DevClock.sleep(Duration::from_millis(500)).await;
    });
}

#[test]
fn two_open_apps_talk_past_both_servers() {
    run(async { talk_past_both_servers(Path::Direct).await });
}

#[test]
fn two_open_apps_talk_through_the_relays_of_both_servers() {
    run(async { talk_past_both_servers(Path::Relayed).await });
}

/// The path through relays comes of Bob, who hides his address from the
/// moment that he accepts.
async fn talk_past_both_servers(path: Path) {
    let world = World::new();
    let alice = App::new(&world, &world.first).await;
    let bob = App::new(&world, &world.second).await;
    let chat = start_chat(&alice, &bob, path == Path::Relayed).await;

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

    // Bob closes his app while a file is on its way to him.
    let bytes: Vec<u8> = (0..4u32 << 20).flat_map(u32::to_be_bytes).collect();
    let file = alice.send_file(&chat, "5", &bytes).await;
    let begun = bob.has_begun(&chat, &file).await;
    bob.lifecycle.set(LifecycleState::Background);
    DevClock.sleep(Duration::from_secs(1)).await;
    let part = bob.file_of(&chat, &file).await.expect("the part that came");
    assert_eq!((&part.id, part.size), (&begun, None), "all of it was there before");
    assert_eq!(alice.outgoing(&chat, &file).await.state, OutgoingState::Pending);
    bob.lifecycle.set(LifecycleState::Foreground);
    assert_eq!(alice.delivered(&chat, &file).await, BTreeSet::from([path]));
    let whole = bob.file_of(&chat, &file).await.expect("the file");
    assert_eq!(whole.id, begun, "it began anew");
    assert!(bob.has_whole(&chat, &file).await == bytes, "something else came");

    for app in [&alice, &bob] {
        assert_eq!(app.texts(&chat).await, [NOTE, "1", "2", "3", "4", "5"]);
    }
    assert_eq!(alice.events(&chat).await, before);
    bob.has_events(&chat, &before).await;
}

#[test]
fn a_file_is_on_both_servers_for_as_long_as_its_message() {
    run(async {
        let world = World::new();
        let alice = App::new(&world, &world.first).await;
        let bob = App::new(&world, &world.second).await;
        let chat = start_chat(&alice, &bob, false).await;
        assert_eq!(alice.space_taken().await, 0);

        let bytes: Vec<u8> = (0..1u32 << 18).flat_map(u32::to_be_bytes).collect();
        let file = alice.send_file(&chat, "a file", &bytes).await;
        // What Alice writes next need not wait for it.
        let text = alice.send(&chat, "Look!").await;
        for id in [&file, &text] {
            assert_eq!(alice.delivered(&chat, id).await, BTreeSet::from([Path::Server]));
        }
        assert_eq!(alice.space_taken().await, bytes.len() as u64);

        // Bob sees that there is a file, and gets it when he wants it.
        assert!(bob.file_of(&chat, &file).await.is_none());
        bob.media.fetch(&chat, &file).await.expect("Bob's phone gets the file");
        assert!(bob.has_whole(&chat, &file).await == bytes, "something else came");

        // Alice's phone knows its message when a sync brings it, and it has
        // told the server that this one shows the file.
        let [copy] = &alice.outgoing(&chat, &file).await.events[..] else {
            panic!("one post");
        };
        let copy = alice.phone.matrix.event(&room_of(&chat), copy).await.expect("the copy");
        let own = alice.archive.message(&chat, &file).await.expect("the archive");
        let says = |content: &Value| {
            let mut content = content.as_object().expect("an object").clone();
            content.remove(DM_KEY);
            content
        };
        assert_eq!(says(&copy.content), says(&own.expect("the message").content));
        alice.has_no_more_to_do_with_files().await;

        alice.takes_back(&chat, &file).await;
        alice.every_recall_arrived(&chat).await;
        bob.shows(&chat, &[NOTE, RECALLED, "Look!"]).await;
        assert!(bob.file_of(&chat, &file).await.is_none());
        alice.deleted(&chat, copy.event_id.as_str()).await;
        alice.has_its_space_back().await;
    });
}

#[test]
fn what_the_user_allows_is_all_that_the_servers_get() {
    run(async {
        let world = World::new();
        let alice = App::new(&world, &world.first).await;
        let bob = App::new(&world, &world.second).await;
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
        assert_eq!(bob.texts(&chat).await, [NOTE, "2"]);

        for app in [&alice, &bob] {
            app.lifecycle.set(LifecycleState::Foreground);
        }
        for id in [&sent[0], &sent[2]] {
            assert_eq!(alice.delivered(&chat, id).await, BTreeSet::from([Path::Direct]));
        }
        alice.until_progress(&chat, &[]).await;
        assert_eq!(bob.texts(&chat).await, [NOTE, "1", "2", "3"]);
        // The one that Alice allowed.
        let after = alice.events_since(&chat, &before, 1).await;
        bob.has_events(&chat, &after).await;
    });
}

#[test]
fn what_is_taken_back_is_gone_from_both_servers_and_the_other_phone() {
    run(async {
        let world = World::new();
        let alice = App::new(&world, &world.first).await;
        let bob = App::new(&world, &world.second).await;
        let chat = start_chat(&alice, &bob, false).await;

        // The apps are closed, so this one goes through the servers.
        let before = alice.events(&chat).await;
        let first = alice.send(&chat, "1").await;
        assert_eq!(alice.delivered(&chat, &first).await, BTreeSet::from([Path::Server]));
        let after = alice.events_since(&chat, &before, 1).await;
        alice.takes_back(&chat, &first).await;
        for app in [&alice, &bob] {
            app.shows(&chat, &[NOTE, RECALLED]).await;
            for event in after.difference(&before) {
                app.deleted(&chat, event).await;
            }
        }

        // This one waits for a channel past them, however long that takes.
        let choice = alice.engine.set_never_server(&chat, Some(true)).await;
        choice.expect("never through the server");
        for app in [&alice, &bob] {
            app.lifecycle.set(LifecycleState::Foreground);
        }
        let second = alice.send(&chat, "2").await;
        assert_eq!(alice.delivered(&chat, &second).await, BTreeSet::from([Path::Direct]));
        let choice = alice.engine.set_never_server(&chat, None).await;
        choice.expect("as before");

        // Bob is away, and the third waits for him on his server.
        let away = bob.goes_away().await;
        let before = alice.events(&chat).await;
        let third = alice.send(&chat, "3").await;
        alice.until_progress(&chat, &[Progress::Sent]).await;
        let with_third = alice.events_since(&chat, &before, 1).await;
        for id in [&second, &third] {
            alice.takes_back(&chat, id).await;
        }
        for event in with_third.difference(&before) {
            alice.deleted(&chat, event).await;
            bob.deleted(&chat, event).await;
        }
        alice.shows(&chat, &[NOTE, RECALLED, RECALLED, RECALLED]).await;
        assert_eq!(bob.texts(&chat).await, [NOTE, RECALLED, "2"]);
        // The third message and its deletion.
        let after = alice.events_since(&chat, &before, 2).await;

        // He is back.
        drop(away);
        bob.lifecycle.set(LifecycleState::Foreground);
        bob.shows(&chat, &[NOTE, RECALLED, RECALLED, RECALLED]).await;
        alice.every_recall_arrived(&chat).await;
        let answer = bob.send(&chat, "4").await;
        bob.delivered(&chat, &answer).await;
        for app in [&alice, &bob] {
            assert_eq!(app.texts(&chat).await, [NOTE, RECALLED, RECALLED, RECALLED, "4"]);
        }
        assert_eq!(alice.events(&chat).await, after);
        bob.has_events(&chat, &after).await;
    });
}

#[test]
fn a_request_that_is_taken_back_goes_away_on_the_other_server() {
    run(async {
        let world = World::new();
        let alice = App::new(&world, &world.first).await;
        let bob = App::new(&world, &world.second).await;
        let request = StartChat {
            peer: bob.phone.id.clone(),
            name: None,
            source: None,
            note: None,
            note_via_server_confirmed: false,
        };
        let chat = alice.engine.start_chat(request).await.expect("ask");
        let asked = |view: &ChatView| view.state == ChatState::Incoming;
        bob.until(&chat, "the request", asked).await;

        alice.engine.delete(&chat).await.expect("take the request back");
        for app in [&alice, &bob] {
            app.until_gone(&chat).await;
        }
    });
}

#[test]
fn a_nudge_wakes_only_who_wants_it() {
    run(async {
        let world = World::new();
        let alice = App::new(&world, &world.first).await;
        let bob = App::new(&world, &world.second).await;
        let chat = start_chat(&alice, &bob, false).await;
        alice.wants_nudges(true).await;
        bob.wants_nudges(false).await;

        for (app, peer) in [(&alice, &bob), (&bob, &alice)] {
            let before = app.events(&chat).await;
            app.engine.nudge(&chat).await.expect("the server takes the nudge");
            let after = app.events_since(&chat, &before, 1).await;
            peer.has_events(&chat, &after).await;
        }
        let sound = json!({ "set_tweak": "sound", "value": "default" });
        assert_eq!(alice.woken_by(NUDGE).await, [json!(["notify", sound])]);
        assert_eq!(bob.woken_by(NUDGE).await, Vec::<Value>::new());
    });
}

#[test]
fn both_conversations_tell_of_a_third_account() {
    run(async {
        let world = World::new();
        let alice = App::new(&world, &world.first).await;
        let bob = App::new(&world, &world.second).await;
        let carol = world.phone(&world.first).await;
        let chat = start_chat(&alice, &bob, false).await;
        let room = room_of(&chat);

        // The operator of Alice's server has Carol join in Alice's name.
        let operator = carol.token();
        let operated = async {
            let invited_by_alice = alice.phone.matrix.invite(&room, &carol.id).await;
            invited_by_alice.expect("the operator's invite in Alice's name");
            carol.until("the invite", |item| invited(item, &room)).await;
            carol.matrix.join(&room).await.expect("Carol joins");
        };
        world.first.dm_rule(&operator).off(operated).await;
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
            assert_eq!(
                app.texts(&chat).await,
                [NOTE, "still the two of us", "still the two of us"]
            );
        }
    });
}

/// The user logs in on a new phone, and only then picks the file with what
/// the old one had. What the new phone passed over in between comes from its
/// server again.
#[test]
fn what_came_before_an_import_comes_from_the_server_again() {
    run(async {
        let world = World::new();
        let alice = App::new(&world, &world.first).await;
        let bob = App::new(&world, &world.second).await;
        let chat = start_chat(&alice, &bob, false).await;
        let id = alice.send(&chat, "from the old phone").await;
        alice.delivered(&chat, &id).await;
        let rows = alice.archive.export(None, 1_000).await.expect("the backup");
        let room_keys = alice.phone.matrix.export_room_keys().await.expect("the room keys");
        let room_keys = room_keys.try_collect().await.expect("all of them");

        let (new, recovery) = alice.moves(&world).await;
        bob.knows(&new).await;
        let id = bob.send(&chat, "to the new phone").await;
        bob.until_progress(&chat, &[Progress::Sent]).await;
        let event = bob.outgoing(&chat, &id).await.events.remove(0);
        let comes = |item: &SyncItem| matches!(item, SyncItem::Timeline(it) if it.event_id == event).then_some(());
        new.until("the message", comes).await;
        new.reads(&room_of(&chat), &event, "to the new phone").await;

        // It would send the message again once it heard of the new phone.
        let away = bob.goes_away().await;
        new.matrix.import_room_keys(room_keys).await.expect("the room keys");
        let archive = imported(rows).await;
        let alice = App::open(&world, new, recovery, archive).await;
        alice
            .shows(&chat, &[NOTE, "from the old phone", "to the new phone"])
            .await;
        drop(away);
        assert_eq!(bob.delivered(&chat, &id).await, BTreeSet::from([Path::Server]));
        let id = alice.send(&chat, "from the new phone").await;
        assert_eq!(alice.delivered(&chat, &id).await, BTreeSet::from([Path::Server]));
    });
}

/// Bob lost his phone, and has no file. With what opens his account the new
/// one learns from the server which chats there are and who the others are,
/// and from the key backup what they wrote. Alice's phone hears of it without
/// being asked.
#[test]
fn a_new_phone_goes_on_with_nothing_but_what_the_server_has() {
    run(async {
        let world = World::new();
        let alice = App::new(&world, &world.first).await;
        let bob = App::new(&world, &world.second).await;
        bob.gets_a_key_backup().await;
        let chat = start_chat(&alice, &bob, false).await;
        let id = alice.send(&chat, "to the old phone").await;
        alice.delivered(&chat, &id).await;
        let id = bob.send(&chat, "from the old phone").await;
        bob.delivered(&chat, &id).await;
        bob.has_noted_the_peer(&chat).await;
        bob.has_backed_up_both_keys().await;

        let (new, recovery) = bob.moves(&world).await;
        alice.knows(&new).await;
        let bob = App::open(&world, new, recovery, MemoryArchive::new()).await;
        let is_with_alice = |view: &ChatView| {
            view.state == ChatState::Active && view.peer.as_ref() == Some(&alice.phone.id) && view.alerts.is_empty()
        };
        bob.until(&chat, "the chat with Alice", is_with_alice).await;
        let got = bob.phone.matrix.restore_room_keys_from_backup().await;
        assert!(got.expect("the keys") >= 2);
        let all = [
            NOTE,
            "to the old phone",
            "from the old phone",
            "to the new phone",
            "from the new phone",
        ];
        bob.shows(&chat, &all[1..3]).await;
        assert_eq!(bob.archive.unread(&chat).await.expect("the archive"), 0);

        let id = alice.send(&chat, "to the new phone").await;
        assert_eq!(alice.delivered(&chat, &id).await, BTreeSet::from([Path::Server]));
        bob.shows(&chat, &all[1..4]).await;
        assert_eq!(bob.archive.unread(&chat).await.expect("the archive"), 1);
        let id = bob.send(&chat, "from the new phone").await;
        assert_eq!(bob.delivered(&chat, &id).await, BTreeSet::from([Path::Server]));
        assert_eq!(bob.texts(&chat).await, all[1..]);
        assert_eq!(alice.texts(&chat).await, all);
        // The key backup does not say who wrote those from before.
        let messages = bob.archive.messages(&chat, Window::Latest { limit: 100 }).await;
        let messages = messages.expect("the archive");
        let proven = messages.iter().filter(|message| !message.is_note());
        let proven: Vec<_> = proven.map(|message| !message.is_unproven()).collect();
        assert_eq!(proven, [false, false, true, true]);
    });
}

/// The archive of a new phone that took in the `rows` of a file.
async fn imported(rows: Vec<ArchiveRow>) -> MemoryArchive {
    let archive = Arc::new(MemoryArchive::new());
    let (chats, others) = rows.into_iter().partition(|row| match row {
        ArchiveRow::Record { module, .. } => module == RECORD_MODULE,
        ArchiveRow::Conversation(_) => true,
        _ => false,
    });
    let import = BackupImport::new(archive.clone(), Arc::new(DevClock), Arc::new(|| None));
    let taken = import.import(chats, ImportSource::File).await.expect("the chats");
    assert_eq!(taken, ModuleImported::default());
    archive.import(others).await.expect("the messages");
    drop(import);
    Arc::into_inner(archive).expect("nothing else has it")
}

/// The app on one phone, closed at first. It syncs for as long as it is
/// there.
struct App {
    phone: Arc<Phone>,
    recovery: RecoverySecret,
    archive: Arc<MemoryArchive>,
    lifecycle: Arc<ManualLifecycle>,
    engine: Engine,
    /// Takes the files of messages to the server, and brings them from there.
    media: Media,
    /// Taken for each sync.
    online: Arc<tokio::sync::Mutex<()>>,
    background: [JoinHandle<()>; 3],
}

impl Drop for App {
    fn drop(&mut self) {
        self.background.iter().for_each(JoinHandle::abort);
    }
}

impl App {
    /// The app of a new account on `server`, whose relay its channels use.
    async fn new(world: &World, server: &DevServer) -> Self {
        let phone = world.phone(server).await;
        let recovery = RecoverySecret::Key(phone.matrix.generate_recovery_key().expect("a recovery key"));
        phone.matrix.enable_recovery(&recovery).await.expect("secret storage");
        Self::open(world, phone, recovery, MemoryArchive::new()).await
    }

    /// The app on `phone`, with what is in `archive`.
    async fn open(world: &World, phone: Phone, recovery: RecoverySecret, archive: MemoryArchive) -> Self {
        let (phone, archive) = (Arc::new(phone), Arc::new(archive));
        let (matrix, clock) = (phone.matrix.clone(), Arc::new(DevClock));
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
        let record_key = identity.set_up_record_key(Some(&recovery)).await;
        record_key.expect("a record key");

        let signaling = MatrixSignaling::new(matrix.clone(), clock.clone(), SignalingConfig::default());
        let signaling = Arc::new(signaling);
        let connectivity = Arc::new(ManualConnectivity::default());
        let own_server = ServerAddress {
            name: phone.id.server_name().expect("a server name").to_owned(),
            url: phone.server.homeserver_url().to_owned(),
        };
        let servers = HttpServers::new(clock.clone()).expect("a client for the servers");
        let own_server = servers.open(&own_server, Some(&phone.token()));
        let media = Media::new(
            Parts {
                matrix: matrix.clone(),
                server: own_server.clone(),
                archive: archive.clone(),
                clock: clock.clone(),
                rng: rng.clone(),
                connectivity: connectivity.clone(),
            },
            Expected::default(),
        );
        let relay = OwnRelay::new(own_server, &*connectivity, clock.clone(), rng.clone());
        let connector = WebRtcConnector::new(
            DeviceTarget {
                user_id: phone.id.clone(),
                device_id: matrix.session().expect("logged in").device_id,
            },
            signaling.clone(),
            Arc::new(relay),
            clock.clone(),
            rng.clone(),
        );
        let lifecycle = Arc::new(ManualLifecycle::new(LifecycleState::Background));
        let (engine, runner) = Engine::new(Deps {
            push_rules: matrix.clone(),
            matrix,
            identity: identity.clone(),
            archive: archive.clone(),
            uploads: Arc::new(media.clone()),
            downloads: Arc::new(media.clone()),
            clock,
            server_time: Arc::new(|| None),
            rng,
            connectivity,
            lifecycle: lifecycle.clone(),
            signaling,
            connector: Arc::new(connector),
            relay_file_limit: Arc::new(|| Some(200 << 20)),
            server_file_limit: Arc::new(|| Some(100 << 20)),
            delivery: DeliveryConfig::default(),
            link: LinkConfig::default(),
            suspended: false,
            on_suspended: Arc::new(|| ()),
        })
        .expect("the phone is logged in");

        let online = Arc::new(tokio::sync::Mutex::new(()));
        let (syncing, synced, turn) = (phone.clone(), engine.clone(), online.clone());
        let syncs = tokio::spawn(async move {
            loop {
                let _turn = turn.lock().await;
                let items = syncing.matrix.sync_once(SYNC_TIMEOUT).await.expect("sync");
                for item in &items {
                    identity.handle(item).await.expect("the provider takes the item");
                }
                drop(synced.synced());
            }
        });
        let runs = tokio::spawn(async move { runner.run().await.expect("the engine runs") });
        let carries = tokio::spawn(media.clone().run());
        Self {
            phone,
            recovery,
            archive,
            lifecycle,
            engine,
            media,
            online,
            background: [syncs, runs, carries],
        }
    }

    /// The user logs in on a new phone, with what opens the account, and the
    /// old one is logged out.
    async fn moves(self, world: &World) -> (Phone, RecoverySecret) {
        let (old, recovery) = (self.phone.clone(), self.recovery.clone());
        drop(self);
        let login = old.server.login_as(old.id.localpart().expect("a name")).await;
        let new = world.device(&old.server, login.expect("log in again")).await;
        new.matrix
            .recover(&recovery)
            .await
            .expect("the identity of the account");
        old.matrix.log_out().await.expect("log the old phone out");
        (new, recovery)
    }

    /// The account of this phone gets a key backup on its server.
    async fn gets_a_key_backup(&self) {
        let made = self.phone.matrix.reset_key_backup(&self.recovery).await;
        made.expect("a key backup");
    }

    /// Waits until the key backup has what opens the messages of both sides
    /// of the only chat.
    async fn has_backed_up_both_keys(&self) {
        let path = "/_matrix/client/v3/room_keys/version";
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let backup = self.phone.server.get_json(path, &self.phone.token()).await;
            let count = backup.expect("the key backup")["count"].as_u64();
            if count >= Some(2) {
                return;
            }
            assert!(DevClock.now() < deadline, "{} has {count:?}", self.phone.id);
            DevClock.sleep(Duration::from_millis(200)).await;
        }
    }

    /// Waits until this side's server has what the phone notes about the peer
    /// of a chat.
    async fn has_noted_the_peer(&self, chat: &ConversationId) {
        let (matrix, room) = (&self.phone.matrix, room_of(chat));
        let deadline = DevClock.now().saturating_add(STEP);
        while matrix
            .room_account_data(&room, PEER_RECORD)
            .await
            .expect("the account data")
            .is_none()
        {
            assert!(DevClock.now() < deadline, "{} waited {STEP:?}", self.phone.id);
            DevClock.sleep(Duration::from_millis(50)).await;
        }
    }

    /// The user closes the app, and the phone gets nothing from its server
    /// for as long as the caller keeps what this returns.
    async fn goes_away(&self) -> OwnedMutexGuard<()> {
        self.lifecycle.set(LifecycleState::Background);
        self.online.clone().lock_owned().await
    }

    /// Waits until this phone shows `chat` as `done` wants it.
    async fn until(&self, chat: &ConversationId, what: &str, done: impl Fn(&ChatView) -> bool) {
        let mut lists = view::chats(self.archive.clone(), Arc::new(DevClock));
        let shows = async {
            loop {
                let list = lists.next().await.expect("the archive is there");
                if list.iter().any(|row| row.chat.id == *chat && done(&row.chat)) {
                    return;
                }
            }
        };
        if let Either::Right(_) = select(pin!(shows), DevClock.sleep(STEP)).await {
            panic!("{} waited {STEP:?} for {what}", self.phone.id);
        }
    }

    /// Waits until this phone does not have `chat` any more.
    async fn until_gone(&self, chat: &ConversationId) {
        let deadline = DevClock.now().saturating_add(STEP);
        while self.archive.conversation(chat).await.expect("the archive").is_some() {
            assert!(DevClock.now() < deadline, "{} still has {chat}", self.phone.id);
            DevClock.sleep(Duration::from_millis(50)).await;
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

    /// Waits until this phone knows `device`, and that the identity of its
    /// account vouches for it. Nothing that is sent before can be read there.
    async fn knows(&self, device: &Phone) {
        let device_id = device.matrix.session().expect("logged in").device_id;
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let known = self.phone.matrix.devices(&device.id).await.expect("the devices");
            let mut known = known.iter().filter(|known| known.device_id == device_id);
            if known.any(|known| known.signed_by.is_some()) {
                return;
            }
            assert!(
                DevClock.now() < deadline,
                "{} waited {STEP:?} for {device_id}",
                self.phone.id
            );
            DevClock.sleep(Duration::from_millis(50)).await;
        }
    }

    async fn send(&self, chat: &ConversationId, body: &str) -> MessageId {
        let sent = self.engine.send(chat, text(body), None).await;
        sent.expect("the engine takes the message")
    }

    /// Sends a document of the given bytes.
    async fn send_file(&self, chat: &ConversationId, name: &str, bytes: &[u8]) -> MessageId {
        let content = json!({
            "msgtype": "m.file",
            "body": name,
            "info": {
                "size": bytes.len(),
                "org.usir.sha256": STANDARD_NO_PAD.encode(Sha256::digest(bytes)),
            },
        });
        let mut writer = self
            .archive
            .create_file(Some(bytes.len() as u64))
            .await
            .expect("a file");
        writer.write(bytes).await.expect("the archive takes it");
        writer.finish().await.expect("the archive has it");
        let id = writer.id().clone();
        let belongs = |conversation: &ConversationId, message: &MessageId| {
            let owner = FileOwner::Message {
                conversation: conversation.clone(),
                id: message.clone(),
                role: FileRole::Document,
            };
            vec![Mutation::PutFile { id, owner }]
        };
        let content = content.as_object().expect("an object").clone();
        let sent = self.engine.send_files(chat, content, None, belongs).await;
        sent.expect("the engine takes the file")
    }

    /// The file of a message, also when only a part of it is there.
    async fn file_of(&self, chat: &ConversationId, id: &MessageId) -> Option<FileRecord> {
        let files = self.archive.files_of(chat, std::slice::from_ref(id)).await;
        files.expect("the archive").pop()
    }

    /// Waits until a part of the file of a message is there.
    async fn has_begun(&self, chat: &ConversationId, id: &MessageId) -> FileId {
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            if let Some(file) = self.file_of(chat, id).await {
                let part = self.archive.open_file(&file.id).await.expect("the file");
                if part.size() > 0 {
                    return file.id;
                }
            }
            assert!(DevClock.now() < deadline, "{} waited {STEP:?}", self.phone.id);
            DevClock.sleep(Duration::from_millis(5)).await;
        }
    }

    /// Waits until the whole file of a message is there.
    async fn has_whole(&self, chat: &ConversationId, id: &MessageId) -> Vec<u8> {
        let deadline = DevClock.now().saturating_add(STEP);
        let file = loop {
            match self.file_of(chat, id).await {
                Some(file) if file.size.is_some() => break file.id,
                file => assert!(DevClock.now() < deadline, "{} has {file:?}", self.phone.id),
            }
            DevClock.sleep(Duration::from_millis(50)).await;
        };
        let file = self.archive.open_file(&file).await.expect("the file");
        file.read_at(0, usize::MAX).await.expect("what is in it")
    }

    /// How much space the files of this account take on its server.
    async fn space_taken(&self) -> u64 {
        let path = "/_usir/client/v1/media/usage";
        let usage = self.phone.server.get_json(path, &self.phone.token()).await;
        let usage = usage.expect("the space that files take");
        usage["account"]["used_bytes"].as_u64().expect("bytes")
    }

    /// Waits until this side's server has no file of the account any more. It
    /// deletes one shortly after the last event that shows it.
    async fn has_its_space_back(&self) {
        let deadline = DevClock.now().saturating_add(STEP);
        while self.space_taken().await > 0 {
            assert!(
                DevClock.now() < deadline,
                "the server of {} still has a file",
                self.phone.id
            );
            DevClock.sleep(Duration::from_millis(200)).await;
        }
    }

    /// Waits until the server knows of every file that this phone took there
    /// what is to become of it, and the peer has all that it is to have.
    async fn has_no_more_to_do_with_files(&self) {
        let deadline = DevClock.now().saturating_add(STEP);
        for module in [RECORD_MODULE, "media"] {
            loop {
                let noted = self.archive.noted_files(module).await.expect("the archive");
                if noted.is_empty() {
                    break;
                }
                assert!(DevClock.now() < deadline, "{} has {noted:?}", self.phone.id);
                DevClock.sleep(Duration::from_millis(50)).await;
            }
        }
    }

    async fn takes_back(&self, chat: &ConversationId, id: &MessageId) {
        let taken_back = self.engine.recall(chat, id).await;
        taken_back.expect("the engine takes the message back");
    }

    /// The user says whether peers may ask for this phone, and its server
    /// hears of it.
    async fn wants_nudges(&self, wanted: bool) {
        let setting = Mutation::SetSetting {
            key: ACCEPT_NUDGES.to_owned(),
            value: Some(json!(wanted)),
        };
        self.archive.commit(vec![setting]).await.expect("the archive");
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let rule = self.phone.matrix.push_rule(PushRuleKind::Underride, NUDGE).await;
            if rule.expect("the push rules").is_some() == wanted {
                return;
            }
            assert!(DevClock.now() < deadline, "{} waited {STEP:?}", self.phone.id);
            DevClock.sleep(Duration::from_millis(50)).await;
        }
    }

    /// For each event of a type that this side's server wakes the phone for,
    /// what the phone does then.
    async fn woken_by(&self, event_type: &str) -> Vec<Value> {
        let path = "/_matrix/client/v3/notifications?limit=100";
        let list = self.phone.server.get_json(path, &self.phone.token()).await;
        let list = list.expect("the notifications");
        let events = list["notifications"].as_array().expect("a list");
        let of_type = events.iter().filter(|entry| entry["event"]["type"] == event_type);
        of_type.map(|entry| entry["actions"].clone()).collect()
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

    /// Waits until the peer's phone confirmed every recall.
    async fn every_recall_arrived(&self, chat: &ConversationId) {
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let record = self.archive.record(RECORD_MODULE, &Delivery::record_key(chat)).await;
            let record = record.expect("the archive").expect("the chat has messages");
            let record: Value = serde_json::from_slice(&record).expect("a record");
            let outgoing = record["outgoing"].as_array().expect("what is not confirmed");
            if outgoing.is_empty() {
                return;
            }
            assert!(DevClock.now() < deadline, "{} still has {outgoing:?}", self.phone.id);
            DevClock.sleep(Duration::from_millis(50)).await;
        }
    }

    /// The messages of the conversation, [`RECALLED`] for one that was taken
    /// back.
    async fn texts(&self, chat: &ConversationId) -> Vec<String> {
        let latest = Window::Latest { limit: 100 };
        let messages = self.archive.messages(chat, latest).await.expect("the archive");
        let body = |message: &MessageRecord| match message.recalled_by() {
            Some(_) => RECALLED.to_owned(),
            None => message.content["body"].as_str().expect("a text message").to_owned(),
        };
        let messages = messages.iter().filter(|message| !message.is_note());
        messages.map(body).collect()
    }

    /// Waits until the conversation is as `expected` says.
    async fn shows(&self, chat: &ConversationId, expected: &[&str]) {
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let texts = self.texts(chat).await;
            if texts == expected {
                return;
            }
            assert!(DevClock.now() < deadline, "{} shows {texts:?}", self.phone.id);
            DevClock.sleep(Duration::from_millis(50)).await;
        }
    }

    /// Waits until this side's server has the event, and nothing left of what
    /// it says.
    async fn deleted(&self, chat: &ConversationId, event: &str) {
        let room = encode(room_of(chat).as_str());
        let path = format!("/_matrix/client/v3/rooms/{room}/event/{}", encode(event));
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            match self.phone.server.get_json(&path, &self.phone.token()).await {
                Ok(event) if event["content"] == json!({}) => return,
                Ok(_) => {}
                // The other server has not passed it on yet.
                Err(error) => assert_eq!(error.kind, ErrorKind::NotFound, "{path}: {error:?}"),
            }
            assert!(
                DevClock.now() < deadline,
                "the server of {} still has {path}, or never got it",
                self.phone.id
            );
            DevClock.sleep(Duration::from_millis(200)).await;
        }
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

    /// Waits until the room has `new` events more than `before` on this
    /// side's server, and gives them all. A busy server has taken an event
    /// before it lists it.
    async fn events_since(&self, chat: &ConversationId, before: &BTreeSet<String>, new: usize) -> BTreeSet<String> {
        let deadline = DevClock.now().saturating_add(STEP);
        loop {
            let events = self.events(chat).await;
            let count = events.difference(before).count();
            if count == new {
                return events;
            }
            assert!(
                count < new && DevClock.now() < deadline,
                "the server of {} has {count} new events, not {new}",
                self.phone.id
            );
            DevClock.sleep(Duration::from_millis(200)).await;
        }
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

/// Alice asks, Bob accepts and may hide his address in the chat, and both
/// know how the other wants its messages.
async fn start_chat(alice: &App, bob: &App, hides: bool) -> ConversationId {
    let request = StartChat {
        peer: bob.phone.id.clone(),
        name: None,
        source: None,
        note: Some(NOTE.to_owned()),
        note_via_server_confirmed: false,
    };
    let chat = alice.engine.start_chat(request).await.expect("ask");
    let asked = |view: &ChatView| {
        let note = view.request.as_ref().and_then(|request| request.note.as_ref());
        view.state == ChatState::Incoming && note.is_some_and(|note| note.text == NOTE)
    };
    bob.until(&chat, "the request", asked).await;
    bob.engine.accept(&chat, hides).await.expect("accept");
    for app in [alice, bob] {
        let ready = |view: &ChatView| view.state == ChatState::Active && view.settings.peer_never_server == Some(false);
        app.until(&chat, "the other side's settings", ready).await;
        let latest = Window::Latest { limit: 100 };
        let shown = app.archive.messages(&chat, latest).await.expect("the archive");
        let lines: Vec<_> = shown.iter().map(MessageRecord::note).collect();
        assert_eq!(lines, [None, Some(TimelineNote::ChatStarted)], "the note comes first");
        assert_eq!(shown[1].sender, bob.phone.id);
    }
    chat
}

/// The room of a direct chat.
fn room_of(chat: &ConversationId) -> RoomId {
    RoomId::new(chat.as_str().strip_prefix("dm/").expect("a direct chat"))
}
