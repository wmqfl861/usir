// SPDX-License-Identifier: AGPL-3.0-only

//! Two whole direct-chat engines in the lab: how long a message takes from
//! one phone to the other while the networks of the phones are bad, or while
//! one of them changes to another network.
//!
//! The engines, the delivery and the WebRTC channels are the app's. Each
//! phone has its threads in a network namespace, so its channels go over the
//! networks of `lab.sh`. The homeserver is the fake one, in this process: what
//! goes through it does not touch the lab's networks. A phone asks it for news
//! every `server_ms`, which is how long a message takes that way at most, and
//! it cannot be reached while a step says so. Only the bytes of files go over
//! the lab's networks on that way, too (`files.rs`).
//!
//! ```text
//! natlab chats CASE PLAN_JSON OUT_FILE
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::net::SocketAddr;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD_NO_PAD;
use nix::sched::{CloneFlags, setns};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tokio::runtime::{Builder, Runtime};
use usir_dm::delivery::{Delivery, DeliveryConfig, OutgoingState, OutgoingStatus, Path, RECORD_MODULE};
use usir_dm::engine::{ChatState, Deps, Engine, LinkConfig, StartChat};
use usir_media::{Expected, Media, Parts};
use usir_p2p::MatrixSignaling;
use usir_p2p::webrtc::{StaticIceServers, WebRtcConnector};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::identity::{FakeIdentity, FakeIdentityNetwork};
use usir_testkit::matrix::FakeMatrix;
use usir_testkit::platform::{ManualConnectivity, ManualLifecycle, SeededRng};
use usir_testkit::server_api::FakeServer;
use usir_types::archive::{FileOwner, FileRole, Mutation, Window};
use usir_types::crypto::RecoverySecret;
use usir_types::identity::IdentityProvider;
use usir_types::lifecycle::LifecycleState;
use usir_types::matrix::{DeviceTarget, MatrixGateway, SyncItem};
use usir_types::signaling::SignalingConfig;
use usir_types::{Archive, ConversationId, CryptoGateway, MessageId, NetworkState, UserId};

use crate::files::{ThroughServer, Way, serve};
use crate::{RealClock, ice_servers};

/// How long the last messages may take, and the files.
const LAST_WAIT: Duration = Duration::from_secs(120);
const FILE_WAIT: Duration = Duration::from_secs(900);

/// What a run does.
#[derive(Deserialize)]
pub struct Plan {
    /// Both phones; the steps are about the network of the first.
    phones: [Place; 2],
    /// How long they write, and how often each of them does.
    seconds: u64,
    every_ms: u64,
    /// How often a phone asks the server for news.
    server_ms: u64,
    /// Where the bytes of the files go on the way through the server.
    file_server: FileServer,
    /// The sizes of the files that the first phone sends as it begins to
    /// write.
    files_kb: Vec<usize>,
    steps: Vec<Step>,
}

#[derive(Clone, Deserialize)]
struct FileServer {
    namespace: String,
    address: SocketAddr,
}

/// Where a phone is.
#[derive(Clone, Deserialize)]
struct Place {
    namespace: String,
    ice: Value,
}

/// Something that happens to the networks.
#[derive(Clone, Deserialize)]
struct Step {
    at_ms: u64,
    /// A shell command that does it.
    #[serde(default)]
    run: Option<String>,
    /// Whether the phones reach the server from now on.
    #[serde(default)]
    server: Option<bool>,
    /// What the system tells the first phone about its network: `wifi`,
    /// `cellular` or `none`.
    #[serde(default)]
    tell: Option<String>,
}

/// A runtime whose threads are all in `namespace`.
fn runtime_in(namespace: &str) -> Runtime {
    let file = File::open(format!("/run/netns/{namespace}")).expect("the namespace");
    Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .on_thread_start(move || setns(&file, CloneFlags::CLONE_NEWNET).expect("enter the namespace"))
        .build()
        .expect("a runtime")
}

/// The app on one phone, open, with the chat on the screen.
struct Phone {
    user: UserId,
    engine: Engine,
    archive: Arc<MemoryArchive>,
    files: Arc<ThroughServer>,
    connectivity: Arc<ManualConnectivity>,
}

/// What both phones use.
#[derive(Clone)]
struct Servers {
    matrix: FakeMatrix,
    modules: FakeServer,
    identities: FakeIdentityNetwork,
    files: SocketAddr,
}

async fn open(servers: Servers, name: &'static str, ice: Value, server_ms: u64) -> Phone {
    let client = Arc::new(servers.matrix.logged_in_client(name).await);
    client.bootstrap_cross_signing().await.expect("an identity");
    let recovery = RecoverySecret::Key(client.generate_recovery_key().expect("a recovery key"));
    client.enable_recovery(&recovery).await.expect("secret storage");
    let session = client.session().expect("logged in");
    let (clock, user) = (Arc::new(RealClock), session.user_id.clone());
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let rng = Arc::new(SeededRng::new(since_epoch.as_nanos() as u64));
    let identity = FakeIdentity::new(&servers.identities, client.clone(), clock.clone(), rng.clone());
    let identity = Arc::new(identity);
    identity.set_up_record_key(Some(&recovery)).await.expect("a record key");

    let signaling = MatrixSignaling::new(client.clone(), clock.clone(), SignalingConfig::default());
    let signaling = Arc::new(signaling);
    let me = DeviceTarget {
        user_id: user.clone(),
        device_id: session.device_id.clone(),
    };
    let connector = WebRtcConnector::new(
        me,
        signaling.clone(),
        Arc::new(StaticIceServers(ice_servers(&ice.to_string()))),
        clock.clone(),
        rng.clone(),
    );
    let archive = Arc::new(MemoryArchive::new());
    let connectivity = Arc::new(ManualConnectivity::new(NetworkState::Wifi));
    let media = Media::new(
        Parts {
            matrix: client.clone(),
            server: Arc::new(servers.modules.api(Some(&session.access_token))),
            archive: archive.clone(),
            clock: clock.clone(),
            rng: rng.clone(),
            connectivity: connectivity.clone(),
        },
        Expected::default(),
    );
    let files = Arc::new(ThroughServer::new(media.clone(), archive.clone(), servers.files));
    let (engine, runner) = Engine::new(Deps {
        matrix: client.clone(),
        push_rules: client.clone(),
        identity: identity.clone(),
        archive: archive.clone(),
        uploads: files.clone(),
        downloads: files.clone(),
        clock,
        server_time: Arc::new(|| None),
        rng,
        connectivity: connectivity.clone(),
        lifecycle: Arc::new(ManualLifecycle::new(LifecycleState::Foreground)),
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
    tokio::spawn(async move { runner.run().await.expect("the engine runs") });
    tokio::spawn(media.run());
    let synced = engine.clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(server_ms)).await;
            let Ok(items) = client.sync_once(Duration::ZERO).await else {
                continue;
            };
            let position = client.position();
            for item in &items {
                if let SyncItem::ToDevice(event) = item {
                    identity.hear(event).await.expect("the provider takes the item");
                }
            }
            if synced.synced().await {
                let _ = client.taken(position).await;
            }
        }
    });
    Phone {
        user,
        engine,
        archive,
        files,
        connectivity,
    }
}

fn text(body: &str) -> Map<String, Value> {
    let content = [("msgtype", "m.text"), ("body", body)];
    let content = content.map(|(key, value)| (key.to_owned(), value.into()));
    content.into_iter().collect()
}

impl Phone {
    async fn until(&self, chat: &ConversationId, state: ChatState) {
        let mut lists = usir_dm::view::chats(self.archive.clone(), Arc::new(RealClock));
        while let Some(list) = futures::StreamExt::next(&mut lists).await {
            if list.iter().any(|row| row.chat.id == *chat && row.chat.state == state) {
                return;
            }
        }
    }

    async fn status(&self, chat: &ConversationId, id: &MessageId) -> Option<OutgoingStatus> {
        let key = Delivery::outgoing_key(chat, id);
        let record = self.archive.record(RECORD_MODULE, &key).await.ok()??;
        serde_json::from_slice(&record).ok()
    }

    /// Sends a file with `kb` kilobytes of nothing.
    async fn send_file(&self, chat: &ConversationId, kb: usize) -> MessageId {
        let bytes = vec![0; kb << 10];
        let mut writer = self.archive.create_file(None).await.expect("a file");
        writer.write(&bytes).await.expect("the archive takes it");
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
        let hash = BASE64_STANDARD_NO_PAD.encode(Sha256::digest(&bytes));
        let content = json!({
            "msgtype": "m.file",
            "body": "nothing",
            "info": { "size": bytes.len(), "org.usir.sha256": hash },
        });
        let content = content.as_object().expect("an object").clone();
        let sent = self.engine.send_files(chat, content, None, belongs).await;
        sent.expect("the engine takes the file")
    }

    /// Waits for the whole file of a message.
    async fn has_file(&self, chat: &ConversationId, message: &MessageId) {
        loop {
            let files = self.archive.files_of(chat, std::slice::from_ref(message)).await;
            if files.is_ok_and(|files| files.iter().any(|file| file.size.is_some())) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// The messages of one phone: when each was written, and when it showed on
/// the other.
#[derive(Clone, Default)]
struct Messages {
    written: Arc<Mutex<BTreeMap<MessageId, Instant>>>,
    shown: Arc<Mutex<BTreeMap<MessageId, Instant>>>,
}

impl Messages {
    /// `from` writes one every `every` until `end`.
    async fn write(self, from: Arc<Phone>, chat: ConversationId, every: Duration, end: Instant) {
        let mut next = tokio::time::interval(every);
        for n in 1.. {
            next.tick().await;
            let now = Instant::now();
            if now >= end {
                return;
            }
            let sent = from.engine.send(&chat, text(&format!("message {n}")), None).await;
            let id = sent.expect("the engine takes the message");
            self.written.lock().unwrap().insert(id, now);
        }
    }

    /// Notes when they show on `to`.
    async fn watch(self, to: Arc<Phone>, chat: ConversationId) {
        loop {
            let messages = to.archive.messages(&chat, Window::Latest { limit: 200 }).await;
            let now = Instant::now();
            {
                let mut shown = self.shown.lock().unwrap();
                for message in messages.unwrap_or_default() {
                    if message.sender != to.user {
                        shown.entry(message.id).or_insert(now);
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    fn are_all_shown(&self) -> bool {
        let shown = self.shown.lock().unwrap();
        self.written.lock().unwrap().keys().all(|id| shown.contains_key(id))
    }
}

/// What the system tells the app about the network.
fn network(name: &str) -> NetworkState {
    match name {
        "wifi" => NetworkState::Wifi,
        "cellular" => NetworkState::Cellular,
        "none" => NetworkState::Offline,
        other => panic!("unknown network {other}"),
    }
}

/// How the delays are spread, in milliseconds.
fn spread(mut delays: Vec<u64>) -> Value {
    delays.sort_unstable();
    let at = |share: usize| delays.get((delays.len() * share / 100).min(delays.len().saturating_sub(1)));
    json!({
        "count": delays.len(),
        "median": at(50),
        "p90": at(90),
        "longest": delays.last(),
        "over_3_s": delays.iter().filter(|delay| **delay > 3_000).count(),
    })
}

/// Runs `plan` and writes a line for each message and each step to `out`.
pub async fn run(case: &str, plan: &str, out: &str) {
    let plan: Plan = serde_json::from_str(plan).expect("a plan");
    let matrix = FakeMatrix::with_clock("lab.usir.test", Arc::new(RealClock));
    let servers = Servers {
        modules: FakeServer::new(&matrix),
        matrix,
        identities: FakeIdentityNetwork::new(),
        files: plan.file_server.address,
    };
    let internet = runtime_in(&plan.file_server.namespace);
    internet.spawn(serve(servers.files));
    let runtimes = plan.phones.clone().map(|place| runtime_in(&place.namespace));
    let mut phones = Vec::new();
    for (i, name) in ["alice", "bob"].into_iter().enumerate() {
        let opening = open(servers.clone(), name, plan.phones[i].ice.clone(), plan.server_ms);
        phones.push(Arc::new(runtimes[i].spawn(opening).await.expect("the phone opens")));
    }
    let (alice, bob) = (phones[0].clone(), phones[1].clone());
    let request = StartChat {
        peer: bob.user.clone(),
        name: None,
        source: None,
        note: None,
        note_via_server_confirmed: false,
    };
    let chat = alice.engine.start_chat(request).await.expect("a request");
    bob.until(&chat, ChatState::Incoming).await;
    bob.engine.accept(&chat, false).await.expect("accept it");
    alice.until(&chat, ChatState::Active).await;
    let screens = (alice.engine.open(&chat).await, bob.engine.open(&chat).await);
    // The channel is there by then.
    tokio::time::sleep(Duration::from_secs(5)).await;

    let begun = Instant::now();
    let end = begun + Duration::from_secs(plan.seconds);
    let every = Duration::from_millis(plan.every_ms);
    let both = [(alice.clone(), bob.clone()), (bob, alice.clone())].map(|(from, to)| {
        let messages = Messages::default();
        tokio::spawn(messages.clone().watch(to, chat.clone()));
        let writes = tokio::spawn(messages.clone().write(from.clone(), chat.clone(), every, end));
        (from, messages, writes)
    });
    let mut files = Vec::new();
    for kb in &plan.files_kb {
        let at = Instant::now();
        let id = alice.send_file(&chat, *kb).await;
        let (to, chat, message) = (phones[1].clone(), chat.clone(), id.clone());
        let comes = async move {
            let came = tokio::time::timeout(FILE_WAIT, to.has_file(&chat, &message)).await;
            came.is_ok().then(|| at.elapsed().as_millis() as u64)
        };
        files.push((id, kb, at, tokio::spawn(comes)));
    }
    let mut lines = Vec::new();
    for step in &plan.steps {
        tokio::time::sleep_until((begun + Duration::from_millis(step.at_ms)).into()).await;
        if let Some(command) = step.run.clone() {
            let ran = tokio::task::spawn_blocking(move || Command::new("bash").args(["-ec", &command]).status()).await;
            assert!(
                ran.expect("it runs").is_ok_and(|status| status.success()),
                "{:?}",
                step.run
            );
        }
        if let Some(reachable) = step.server {
            servers.modules.set_reachable(reachable);
        }
        if let Some(name) = &step.tell {
            alice.connectivity.set(network(name));
        }
        let at = begun.elapsed().as_millis() as u64;
        lines.push(json!({ "case": case, "step": step.run, "server": step.server, "tell": step.tell, "at_ms": at }));
    }
    let mut results = Vec::new();
    for (from, messages, writes) in both {
        writes.await.expect("everything is written");
        let waited = Instant::now();
        while !messages.are_all_shown() && waited.elapsed() < LAST_WAIT {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        // The last receipts are on their way.
        tokio::time::sleep(Duration::from_secs(1)).await;
        let written = messages.written.lock().unwrap().clone();
        let mut delays = Vec::new();
        let mut ways: BTreeMap<BTreeSet<Path>, usize> = BTreeMap::new();
        let mut unconfirmed = 0;
        for (id, at) in &written {
            let took = messages
                .shown
                .lock()
                .unwrap()
                .get(id)
                .map(|shown| (*shown - *at).as_millis() as u64);
            let status = from.status(&chat, id).await;
            let paths = status.as_ref().map(|status| status.paths.clone()).unwrap_or_default();
            unconfirmed += usize::from(!status.is_some_and(|status| status.state == OutgoingState::Delivered));
            lines.push(json!({
                "case": case,
                "from": from.user,
                "at_ms": (*at - begun).as_millis() as u64,
                "took_ms": took,
                "paths": paths,
            }));
            delays.extend(took);
            *ways.entry(paths).or_default() += 1;
        }
        let ways: Vec<_> = ways.iter().map(|(paths, count)| json!([paths, count])).collect();
        results.push(json!({
            "case": case,
            "from": from.user,
            "written": written.len(),
            "unconfirmed": unconfirmed,
            "took": spread(delays),
            "ways": ways,
        }));
    }
    for (id, kb, at, comes) in files {
        let took = comes.await.expect("somebody waits for it");
        let status = alice.status(&chat, &id).await;
        let way = if phones[1].files.brought(&id) { "server" } else { "channel" };
        lines.push(json!({
            "case": case,
            "from": alice.user,
            "at_ms": (at - begun).as_millis() as u64,
            "file_kb": kb,
            "file_ms": took,
            "came_from": took.map(|_| way),
            "up_kb": alice.files.bytes(Way::Up, &id) >> 10,
            "down_kb": phones[1].files.bytes(Way::Down, &id) >> 10,
            "paths": status.map(|status| status.paths),
        }));
    }
    drop(screens);
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(out)
        .expect("open the results file");
    for line in lines.iter().chain(&results) {
        writeln!(file, "{line}").expect("write the result");
    }
    for result in &results {
        println!("{result}");
    }
    runtimes.into_iter().chain([internet]).for_each(Runtime::shutdown_background);
}
