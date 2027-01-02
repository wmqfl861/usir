// SPDX-License-Identifier: AGPL-3.0-only

//! Verifying a new phone with an old one where the server or somebody else
//! gets in between, and where the connection breaks.
//!
//! The server is in the test and speaks HTTP: it keeps what the phones upload
//! and passes on what they send, tells either of them something else when it
//! is told to, and does not answer the requests that the test picks. Both
//! phones are this crate's client. What they do with an honest server is in
//! the conformance suite (`usir_testkit::matrix::conformance`), what they do
//! with messages that are late, lost or somebody else's in [`rules`], and what
//! becomes of messages that a phone cannot store in [`storing`]. What a phone
//! does that begins with a new identity and does not hear whether the server
//! has it is in [`resetting`].

mod resetting;
mod rules;
mod storing;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use futures::StreamExt;
use matrix_sdk::ruma::{DeviceId as RumaDeviceId, OwnedUserId};
use matrix_sdk_base::crypto::OlmMachine;
use matrix_sdk_base::crypto::types::requests::AnyOutgoingRequest;
use matrix_sdk_base::crypto::vodozemac::Ed25519SecretKey;
use serde_json::{Map, Value, json};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_testkit::clock::ManualClock;
use usir_types::crypto::RecoverySecret;
use usir_types::matrix::Session;
use usir_types::verification::{DeviceVerification, VerificationRequest, VerificationState};
use usir_types::{CryptoGateway, DeviceId, MatrixGateway, Timestamp, UserId, UsirError, canonical_json};

const ALICE: &str = "@alice:example.org";
const OLD: &str = "OLDPHONE";
const NEW: &str = "NEWPHONE";

const WAITS: VerificationState = VerificationState::WaitingForOther;
const DONE: VerificationState = VerificationState::Done;
const ENDED: VerificationState = VerificationState::Ended { differed: false };
const DIFFERED: VerificationState = VerificationState::Ended { differed: true };

/// The type of what a phone sends another one encrypted: here only private
/// keys.
const ENCRYPTED: &str = "m.room.encrypted";

/// What `/keys/query` says about the account.
#[derive(Clone, Default)]
struct Keys {
    /// The device keys by device ID, with every signature uploaded for them.
    devices: Map<String, Value>,
    /// `master_key`, `self_signing_key` and `user_signing_key`.
    cross_signing: Map<String, Value>,
}

/// What the server makes of the keys before it shows them to a phone.
type Shows = Box<dyn Fn(&mut Keys) + Send>;

/// A to-device message of a phone.
#[derive(Clone)]
struct Sent {
    from: String,
    to: String,
    event_type: String,
    content: Value,
}

/// A request as the test counts them.
#[derive(Debug)]
struct Asked {
    by: String,
    /// What it is about, without anything that is another one each time.
    what: String,
    /// It got no answer.
    broken: bool,
}

#[derive(Default)]
struct State {
    keys: Keys,
    shows: HashMap<String, Shows>,
    one_time_keys: HashMap<String, BTreeMap<String, Value>>,
    account_data: HashMap<String, Value>,
    backup: Option<Value>,
    /// Counts the changes that a sync tells of.
    position: u64,
    /// When the account's keys changed last.
    keys_changed: u64,
    /// The messages that wait for a phone, by when they came.
    inbox: Vec<(u64, Sent)>,
    /// The transactions that were taken: the same one again does nothing.
    taken: HashSet<(String, String)>,
    sent: Vec<Sent>,
    /// Messages of this type do not go on.
    held: Option<&'static str>,
    asked: Vec<Asked>,
    /// How often a phone has asked the same before when it gets no answer, and
    /// whether the server heard it then.
    breaks: Option<(usize, bool)>,
    /// Requests about this get no answer.
    lost: Option<&'static str>,
    /// Requests about this are refused.
    refused: Option<&'static str>,
    /// Whoever asks for this waits for as long as it likes.
    stuck: Option<&'static str>,
    /// Syncs do not tell that the keys of the account have changed.
    quiet: bool,
}

/// A homeserver on a local port with one account, which has no rooms.
#[derive(Clone, Default)]
struct Server {
    state: Arc<Mutex<State>>,
    url: String,
}

struct Request {
    /// The access token, which is the ID of the phone.
    phone: String,
    method: String,
    path: Vec<String>,
    since: u64,
    body: Value,
}

impl Request {
    fn read(mut reader: impl BufRead) -> Option<Self> {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let mut words = line.split_whitespace();
        let (method, target) = (words.next()?.to_owned(), words.next()?);
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let since = query.split('&').find_map(|field| field.strip_prefix("since=s"));
        let (mut length, mut phone) = (0, String::new());
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).ok()?;
            let header = header.trim();
            if header.is_empty() {
                break;
            }
            let (name, value) = header.split_once(": ")?;
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.parse().ok()?,
                "authorization" => phone = value.strip_prefix("Bearer ")?.to_owned(),
                _ => {}
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).ok()?;
        Some(Self {
            phone,
            method,
            path: path.split('/').map(str::to_owned).collect(),
            since: since.map_or(0, |since| since.parse().expect("a token of this server")),
            body: serde_json::from_slice(&body).unwrap_or_default(),
        })
    }

    /// The last parts of the path, of which the test makes sense.
    fn ends(&self) -> [&str; 3] {
        let part = |back: usize| self.path.len().checked_sub(back).map_or("", |at| &self.path[at]);
        [part(3), part(2), part(1)]
    }
}

impl State {
    fn moved(&mut self) -> u64 {
        self.position += 1;
        self.position
    }

    /// `/keys/query` as `phone` gets it.
    fn shown(&self, phone: &str) -> Keys {
        let mut keys = self.keys.clone();
        if let Some(shows) = self.shows.get(phone) {
            shows(&mut keys);
        }
        keys
    }

    fn deliver(&mut self, sent: Sent) {
        self.sent.push(sent.clone());
        if self.held != Some(&sent.event_type) {
            let position = self.moved();
            self.inbox.push((position, sent));
        }
    }

    fn answer(&mut self, request: &Request) -> Option<Value> {
        let body = &request.body;
        let answer = match request.ends() {
            [.., "versions"] => json!({ "versions": ["v1.1", "v1.6", "v1.11"] }),
            [.., "joined_rooms"] => json!({ "joined_rooms": [] }),
            [_, "keys", "upload"] => {
                if body["device_keys"].is_object() {
                    self.keys
                        .devices
                        .insert(request.phone.clone(), body["device_keys"].clone());
                    self.keys_changed = self.moved();
                }
                let kept = self.one_time_keys.entry(request.phone.clone()).or_default();
                kept.extend(object(&body["one_time_keys"]));
                json!({ "one_time_key_counts": { "signed_curve25519": kept.len() } })
            }
            [_, "device_signing", "upload"] => {
                for name in ["master_key", "self_signing_key", "user_signing_key"] {
                    self.keys.cross_signing.insert(name.to_owned(), body[name].clone());
                }
                self.keys_changed = self.moved();
                json!({})
            }
            [_, "signatures", "upload"] => {
                for (id, signed) in object(&body[ALICE]) {
                    let kept = match self.keys.devices.get_mut(&id) {
                        Some(device) => device,
                        None => &mut self.keys.cross_signing["master_key"],
                    };
                    let kept = kept["signatures"][ALICE].as_object_mut().expect("signatures");
                    kept.extend(object(&signed["signatures"][ALICE]));
                }
                self.keys_changed = self.moved();
                json!({ "failures": {} })
            }
            [_, "keys", "query"] => {
                let shown = self.shown(&request.phone);
                let mut answer = json!({ "failures": {}, "device_keys": { ALICE: shown.devices } });
                for (name, key) in shown.cross_signing {
                    answer[format!("{name}s")] = json!({ ALICE: key });
                }
                answer
            }
            [_, "keys", "claim"] => {
                let mut claimed = json!({});
                for phone in object(&body["one_time_keys"][ALICE]).keys() {
                    let kept = self.one_time_keys.get_mut(phone).and_then(BTreeMap::pop_first);
                    let (name, key) = kept.expect("a one-time key is left");
                    claimed[phone] = json!({ name: key });
                }
                json!({ "failures": {}, "one_time_keys": { ALICE: claimed } })
            }
            ["sendToDevice", event_type, transaction] => {
                if self.taken.insert((request.phone.clone(), transaction.to_owned())) {
                    for (to, content) in object(&body["messages"][ALICE]) {
                        let phones = match to.as_str() {
                            "*" => self.keys.devices.keys().cloned().collect(),
                            _ => vec![to],
                        };
                        for to in phones {
                            self.deliver(Sent {
                                from: ALICE.to_owned(),
                                to,
                                event_type: event_type.to_owned(),
                                content: content.clone(),
                            });
                        }
                    }
                }
                json!({})
            }
            [.., "sync"] => {
                let is_for = |sent: &Sent| sent.to == request.phone;
                self.inbox.retain(|(at, sent)| !is_for(sent) || *at > request.since);
                let events =
                    self.inbox.iter().filter(|(_, sent)| is_for(sent)).map(
                        |(_, sent)| json!({ "type": sent.event_type, "sender": sent.from, "content": sent.content }),
                    );
                let changed: &[&str] = if self.keys_changed > request.since && !self.quiet {
                    &[ALICE]
                } else {
                    &[]
                };
                let kept = self.one_time_keys.get(&request.phone).map_or(0, BTreeMap::len);
                json!({
                    "next_batch": format!("s{}", self.position),
                    "to_device": { "events": events.collect::<Vec<_>>() },
                    "device_lists": { "changed": changed },
                    "device_one_time_keys_count": { "signed_curve25519": kept },
                })
            }
            [_, "account_data", name] if request.method == "PUT" => {
                self.account_data.insert(name.to_owned(), body.clone());
                json!({})
            }
            [_, "account_data", name] => self.account_data.get(name)?.clone(),
            [_, "room_keys", "version"] if request.method == "POST" => {
                self.backup = Some(json!({
                    "version": "1", "etag": "0", "count": 0,
                    "algorithm": body["algorithm"], "auth_data": body["auth_data"],
                }));
                json!({ "version": "1" })
            }
            [_, "room_keys", "version"] => self.backup.clone()?,
            _ => return None,
        };
        Some(answer)
    }
}

impl Server {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let server = Self {
            url: format!("http://{}", listener.local_addr().expect("address")),
            ..Self::default()
        };
        let running = server.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let server = running.clone();
                thread::spawn(move || server.serve(stream));
            }
        });
        server
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("the server's state")
    }

    /// Answers one request, each on a connection of its own.
    fn serve(&self, mut stream: TcpStream) {
        let Some(request) = stream
            .try_clone()
            .ok()
            .and_then(|stream| Request::read(BufReader::new(stream)))
        else {
            return;
        };
        let answer = {
            let mut state = self.state();
            let what = match request.ends() {
                ["sendToDevice", event_type, _] => event_type.to_owned(),
                [_, before, last] => format!("{before}/{last}"),
            };
            let same = |asked: &&Asked| asked.by == request.phone && asked.what == what;
            let before = state.asked.iter().filter(same).count();
            let is_refused = state.refused == Some(&*what);
            let is_stuck = state.stuck == Some(&*what);
            let breaks = match state.lost == Some(&*what) {
                true => Some((before, false)),
                false => state.breaks.filter(|(at, _)| *at == before),
            };
            state.asked.push(Asked {
                by: request.phone.clone(),
                what,
                broken: breaks.is_some(),
            });
            match breaks {
                _ if is_stuck => {
                    drop(state);
                    // It has gone away.
                    let _ = stream.read(&mut [0]);
                    return;
                }
                Some((_, heard)) => {
                    if heard {
                        state.answer(&request);
                    }
                    return;
                }
                None if is_refused => Err((403, "M_FORBIDDEN")),
                None => state.answer(&request).ok_or((404, "M_NOT_FOUND")),
            }
        };
        let (status, answer) = match answer {
            Ok(answer) => (200, answer),
            Err((status, code)) => (status, json!({ "errcode": code, "error": "No" })),
        };
        let answer = answer.to_string();
        let length = answer.len();
        let response = format!(
            "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{answer}"
        );
        // The phone may be gone.
        let _ = stream.write_all(response.as_bytes());
    }

    /// Shows `phone` from now on what `shows` makes of the account's keys.
    fn show(&self, phone: &str, shows: impl Fn(&mut Keys) + Send + 'static) {
        let mut state = self.state();
        state.shows.insert(phone.to_owned(), Box::new(shows));
        state.keys_changed = state.moved();
    }

    /// Passes a message on to `to` that no phone sent.
    fn make_up(&self, to: &str, event_type: &str, content: Value) {
        self.pass_on(ALICE, to, event_type, content);
    }

    /// Passes a message of the account `from` on to `to`.
    fn pass_on(&self, from: &str, to: &str, event_type: &str, content: Value) {
        self.state().deliver(Sent {
            from: from.to_owned(),
            to: to.to_owned(),
            event_type: event_type.to_owned(),
            content,
        });
    }

    /// Does not let messages with private keys through.
    fn hold_the_keys_back(&self) {
        self.state().held = Some(ENCRYPTED);
    }

    /// Lets everything through, and what was held back first.
    fn let_go(&self) {
        let held = self.state().held.take();
        self.deliver_again(held.expect("something is held back"));
    }

    /// Every message of this type that was sent comes, once more if it has
    /// come already.
    fn deliver_again(&self, event_type: &str) {
        let mut state = self.state();
        let of_type = |sent: &&Sent| sent.event_type == event_type;
        let again: Vec<Sent> = state.sent.iter().filter(of_type).cloned().collect();
        for sent in again {
            state.deliver(sent);
        }
    }

    /// How many requests about `what` there were.
    fn asked(&self, what: &str) -> usize {
        self.state().asked.iter().filter(|asked| asked.what == what).count()
    }

    /// For each message that a phone has sent encrypted, the key of the phone
    /// that can read it.
    fn readers(&self) -> Vec<String> {
        let state = self.state();
        let encrypted = state.sent.iter().filter(|sent| sent.event_type == ENCRYPTED);
        let readers = encrypted.flat_map(|sent| object(&sent.content["ciphertext"]));
        readers.map(|(key, _)| key).collect()
    }

    /// Whether the account's identity signed what the server has under the
    /// device ID `phone`.
    fn signed(&self, phone: &str) -> bool {
        let state = self.state();
        let key = object(&state.keys.cross_signing["self_signing_key"]["keys"]);
        let name = key.keys().next().expect("a key");
        !state.keys.devices[phone]["signatures"][ALICE][name].is_null()
    }
}

fn object(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// A phone of alice.
struct Phone {
    id: String,
    client: MatrixClient,
    dir: tempfile::TempDir,
    key: [u8; 32],
    clock: Arc<ManualClock>,
}

impl Phone {
    /// One that has just logged in.
    async fn new(server: &Server, id: &str) -> Self {
        let mut key = [0; 32];
        getrandom::fill(&mut key).expect("random store key");
        let dir = tempfile::tempdir().expect("temporary directory");
        let clock = Arc::new(ManualClock::new(Timestamp::from_millis(1_767_225_600_000)));
        let client = Self::open(server, id, &dir, &key, &clock).await;
        let phone = Self {
            id: id.to_owned(),
            client,
            dir,
            key,
            clock,
        };
        phone.sync().await;
        phone
    }

    /// The first one of the account, with an identity and a key backup.
    async fn first(server: &Server) -> Self {
        let phone = Self::new(server, OLD).await;
        let client = &phone.client;
        client.bootstrap_cross_signing().await.expect("an identity");
        let recovery = RecoverySecret::Key(client.generate_recovery_key().expect("a recovery key"));
        client.enable_recovery(&recovery).await.expect("secret storage");
        client.reset_key_backup(&recovery).await.expect("a key backup");
        phone.sync().await;
        phone
    }

    async fn open(
        server: &Server,
        id: &str,
        dir: &tempfile::TempDir,
        key: &[u8; 32],
        clock: &Arc<ManualClock>,
    ) -> MatrixClient {
        let config = MatrixConfig::new(&server.url, dir.path()).with_clock(Arc::clone(clock) as _);
        let client = MatrixClient::new(config, key).await.expect("open the client");
        let session = Session {
            user_id: UserId::new(ALICE),
            device_id: DeviceId::new(id),
            access_token: id.to_owned(),
            refresh_token: None,
        };
        client.restore_session(session).await.expect("restore the session");
        client
    }

    /// Its app stops, and starts again.
    async fn restarted(self, server: &Server) -> Self {
        let Self {
            id,
            client,
            dir,
            key,
            clock,
        } = self;
        drop(client);
        let client = Self::open(server, &id, &dir, &key, &clock).await;
        Self {
            id,
            client,
            dir,
            key,
            clock,
        }
    }

    async fn sync(&self) {
        self.client.sync_once(Duration::ZERO).await.expect("sync");
    }

    async fn requests(&self) -> Vec<VerificationRequest> {
        self.client.verification_requests().next().await.expect("the list")
    }

    /// The only one that it lists.
    async fn request(&self) -> VerificationRequest {
        let mut requests = self.requests().await;
        assert_eq!(requests.len(), 1);
        requests.remove(0)
    }

    async fn holds_the_identity(&self) -> bool {
        let own = self.client.own_cross_signing().await.expect("the identity");
        own.has_private_keys && own.device_signed
    }

    async fn holds_private_keys(&self) -> bool {
        let keys = self.client.export_private_keys().await.expect("private keys");
        keys.cross_signing.is_some() || keys.key_backup.is_some()
    }
}

/// A verification as each of the two phones has it.
struct Both {
    id: String,
    old: Arc<dyn DeviceVerification>,
    new: Arc<dyn DeviceVerification>,
}

impl Both {
    fn states(&self) -> (VerificationState, VerificationState) {
        (self.old.state(), self.new.state())
    }

    async fn confirm(&self) {
        for verification in [&self.new, &self.old] {
            verification.confirm(true).await.expect("the same");
        }
    }
}

/// Both sync in turn until `so`.
async fn sync_until(phones: [&Phone; 2], what: &str, so: impl Fn() -> bool) {
    for _ in 0..20 {
        if so() {
            return;
        }
        for phone in phones {
            phone.sync().await;
        }
    }
    panic!("gave up waiting for {what}");
}

/// The new phone asks, and the old one accepts, of which the new one has not
/// heard yet.
async fn accept(old: &Phone, new: &Phone) -> Both {
    let asking = new.client.request_verification().await.expect("ask");
    old.sync().await;
    let request = old.request().await;
    assert_eq!(request.device_id.as_str(), new.id);
    let giving = old.client.accept_verification(&request.id).await.expect("accept");
    Both {
        id: request.id,
        old: giving,
        new: asking,
    }
}

/// The new phone asks, the old one accepts, and both show the same emoji.
async fn compare(old: &Phone, new: &Phone) -> Both {
    let both = accept(old, new).await;
    let is_shown =
        |verification: &dyn DeviceVerification| matches!(verification.state(), VerificationState::Compare(_));
    sync_until([new, old], "the emoji", || is_shown(&*both.old) && is_shown(&*both.new)).await;
    let (theirs, ours) = both.states();
    assert_eq!(theirs, ours, "nobody is between the phones");
    both
}

/// The old phone, which the new one does not know yet, and the new one.
async fn phones(server: &Server) -> (Phone, Phone) {
    let old = Phone::first(server).await;
    let new = Phone::new(server, NEW).await;
    old.sync().await;
    (old, new)
}

/// The key in `device` to which messages for that phone are encrypted.
fn reads_with(id: &str, device: &Value) -> String {
    let key = &device["keys"][format!("curve25519:{id}")];
    key.as_str().expect("a key").to_owned()
}

/// The device keys that somebody else's phone uploads under the ID `id`.
async fn keys_of_another_phone(id: &str) -> Value {
    let user: OwnedUserId = ALICE.try_into().expect("a user ID");
    let machine = OlmMachine::new(&user, <&RumaDeviceId>::from(id)).await;
    let requests = machine.outgoing_requests().await.expect("outgoing requests");
    let upload = requests.iter().find_map(|request| match request.request() {
        AnyOutgoingRequest::KeysUpload(upload) => Some(json!(upload.device_keys)),
        _ => None,
    });
    upload.expect("a new device uploads its keys")
}

/// A cross-signing identity of the account that the server made up.
struct Impostor {
    self_signing: Ed25519SecretKey,
    keys: Map<String, Value>,
}

impl Impostor {
    fn new() -> Self {
        let [master, self_signing, user_signing] = [(); 3].map(|()| Ed25519SecretKey::new());
        let signed = |usage: &str, key: &Ed25519SecretKey| {
            let public = key.public_key().to_base64();
            let mut key = json!({
                "user_id": ALICE, "usage": [usage], "keys": { format!("ed25519:{public}"): public },
            });
            sign(&mut key, &master);
            (format!("{usage}_key"), key)
        };
        let keys = [
            signed("master", &master),
            signed("self_signing", &self_signing),
            signed("user_signing", &user_signing),
        ];
        Self {
            keys: keys.into_iter().collect(),
            self_signing,
        }
    }
}

/// Signs `object` with `key`, as the Matrix specification says.
fn sign(object: &mut Value, key: &Ed25519SecretKey) {
    let mut signed = object.clone();
    let fields = signed.as_object_mut().expect("an object");
    fields.remove("signatures");
    fields.remove("unsigned");
    let text = canonical_json::Value::from_json(&signed).expect("canonical JSON");
    let signature = key.sign(text.to_canonical().expect("canonical JSON").as_bytes());
    let public = key.public_key().to_base64();
    object["signatures"][ALICE][format!("ed25519:{public}")] = json!(signature.to_base64());
}

/// The server shows the new phone an identity of its own making, which signed
/// the old phone, and passes on everything else as it is. So the emoji are
/// the same, and yet the old phone does not vouch for that identity.
#[test]
fn an_identity_that_the_server_made_up_is_found_out() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let old = Phone::first(&server).await;
        let impostor = Impostor::new();
        server.show(NEW, move |keys| {
            keys.cross_signing = impostor.keys.clone();
            sign(&mut keys.devices[OLD], &impostor.self_signing);
        });
        let new = Phone::new(&server, NEW).await;
        old.sync().await;
        let both = compare(&old, &new).await;
        both.confirm().await;
        sync_until([&new, &old], "the end", || both.states() == (DIFFERED, DIFFERED)).await;
        assert!(!new.holds_private_keys().await);
        assert_eq!(server.readers(), [""; 0]);
    });
}

/// The server shows the old phone another one under the ID of the new one,
/// and passes on everything else as it is.
#[test]
fn another_phone_under_the_same_id_is_found_out() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let another = keys_of_another_phone(NEW).await;
        let old = Phone::first(&server).await;
        server.show(OLD, move |keys| {
            keys.devices.insert(NEW.to_owned(), another.clone());
        });
        let new = Phone::new(&server, NEW).await;
        old.sync().await;
        let both = compare(&old, &new).await;
        both.confirm().await;
        sync_until([&new, &old], "the end", || both.states() == (DIFFERED, DIFFERED)).await;
        assert!(!server.signed(NEW));
        assert!(!new.holds_private_keys().await);
        assert_eq!(server.readers(), [""; 0]);
    });
}

/// The old phone has said what key it will come up with, and the server passes
/// on another one: that is noticed before anybody compares anything.
#[test]
fn a_key_swapped_on_its_way_is_found_out() {
    const KEY: &str = "m.key.verification.key";
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = accept(&old, &new).await;
        // The new phone shows its key first.
        sync_until([&old, &new], "the key", || server.asked(KEY) == 1).await;
        server.state().held = Some(KEY);
        old.sync().await;
        {
            let mut state = server.state();
            state.held = None;
            let mut key = state.sent.last().expect("a key").clone();
            assert_eq!((&*key.event_type, &*key.to), (KEY, NEW));
            key.content["key"] = json!(Ed25519SecretKey::new().public_key().to_base64());
            state.deliver(key);
        }
        sync_until([&new, &old], "the end", || both.states() == (DIFFERED, DIFFERED)).await;
        assert!(!new.holds_private_keys().await);
    });
}

/// Once the old phone has verified the new one the server says that it is
/// gone, and then shows another one under the same ID, which asks for the
/// keys.
#[test]
fn a_phone_swapped_after_the_comparison_gets_nothing() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let another = keys_of_another_phone(NEW).await;
        let (old, new) = phones(&server).await;
        let both = compare(&old, &new).await;
        both.confirm().await;
        // The new phone does not know yet that it is signed.
        sync_until([&new, &old], "the signature", || server.signed(NEW)).await;
        assert_eq!(both.old.state(), WAITS);
        let asks = || {
            for name in ["master", "self_signing", "user_signing"] {
                let content = json!({
                    "action": "request", "name": format!("m.cross_signing.{name}"),
                    "requesting_device_id": NEW, "request_id": format!("made up for {name}"),
                });
                server.make_up(OLD, "m.secret.request", content);
            }
        };
        // Whoever asks, the one that was verified gets the keys.
        asks();
        server.show(OLD, |keys| drop(keys.devices.remove(NEW)));
        old.sync().await;
        assert_eq!(both.old.state(), ENDED);
        let reader = reads_with(NEW, &server.state().keys.devices[NEW]);
        assert_eq!(server.readers(), [&*reader; 3]);
        server.show(OLD, move |keys| {
            keys.devices.insert(NEW.to_owned(), another.clone());
        });
        for _ in 0..3 {
            asks();
            old.sync().await;
        }
        assert_eq!(server.readers().len(), 3);
        // It did not ask for these, and hears that the old one has given up.
        new.sync().await;
        assert_eq!(both.new.state(), ENDED);
        assert!(!new.holds_private_keys().await);
    });
}

/// Somebody who stole a login of the account has a device of it, which nobody
/// signed. It cannot answer the new phone, and that one says so.
#[test]
fn a_stolen_login_does_not_answer() {
    usir_testkit::block_on(async {
        const STOLEN: &str = "STOLENLOGIN";
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let stolen = keys_of_another_phone(STOLEN).await;
        server.show(NEW, move |keys| {
            keys.devices.insert(STOLEN.to_owned(), stolen.clone());
        });
        new.sync().await;
        let asking = new.client.request_verification().await.expect("ask");
        old.sync().await;
        let request = old.request().await;
        let ready = json!({ "from_device": STOLEN, "methods": ["m.sas.v1"], "transaction_id": request.id });
        server.make_up(NEW, "m.key.verification.ready", ready);
        new.sync().await;
        assert_eq!(asking.state(), DIFFERED);
        old.sync().await;
        assert_eq!(old.requests().await, []);
        assert!(!new.holds_private_keys().await);

        // The next one works.
        let both = compare(&old, &new).await;
        both.confirm().await;
        sync_until([&new, &old], "the end", || both.states() == (DONE, DONE)).await;
    });
}

/// Both users have confirmed, and one of them gives up before the keys are
/// there: the other phone hears of it, and what still comes is not taken.
#[test]
fn whoever_gives_up_before_the_keys_come_tells_the_other() {
    usir_testkit::block_on(async {
        for new_phone_gives_up in [true, false] {
            let server = Server::start();
            let (old, new) = phones(&server).await;
            let both = compare(&old, &new).await;
            server.hold_the_keys_back();
            both.confirm().await;
            sync_until([&new, &old], "the keys", || server.readers().len() == 4).await;
            assert_eq!(both.states(), (WAITS, WAITS));
            let (gives_up, other) = match new_phone_gives_up {
                true => (&both.new, &old),
                false => (&both.old, &new),
            };
            gives_up.cancel().await.expect("give up");
            assert_eq!(gives_up.state(), ENDED);
            other.sync().await;
            assert_eq!(both.states(), (ENDED, ENDED));
            server.let_go();
            for phone in [&new, &old, &new, &old] {
                phone.sync().await;
            }
            assert!(!new.holds_private_keys().await);
            assert_eq!(new.client.last_held_master_key().await.expect("a list"), None);

            // The next one works.
            let both = compare(&old, &new).await;
            both.confirm().await;
            sync_until([&new, &old], "the end", || both.states() == (DONE, DONE)).await;
            assert!(new.holds_the_identity().await);
        }
    });
}

/// The keys come while the app of the new phone is closed. It takes them when
/// it starts again, and knows the identity that it holds since then.
#[test]
fn keys_that_come_after_a_restart_are_taken() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        let both = compare(&old, &new).await;
        server.hold_the_keys_back();
        both.confirm().await;
        sync_until([&new, &old], "the keys", || server.readers().len() == 4).await;
        let new = new.restarted(&server).await;
        assert_eq!(both.new.state(), ENDED, "it is lost with the app");
        server.let_go();
        new.sync().await;
        assert!(new.holds_the_identity().await);
        let master_key = old.client.held_master_key().await.expect("the identity");
        assert!(master_key.is_some());
        let held = new.client.last_held_master_key().await.expect("a list");
        assert_eq!(held, master_key);
    });
}

/// Somebody has begun another key backup, and the old phone does not have its
/// key.
fn begin_another_backup(server: &Server) {
    server.state().backup = Some(json!({
        "version": "2", "etag": "0", "count": 0,
        "algorithm": "m.megolm_backup.v1.curve25519-aes-sha2",
        "auth_data": { "public_key": Ed25519SecretKey::new().public_key().to_base64(), "signatures": {} },
    }));
}

/// The old phone does not have the key of the key backup, and cannot say so:
/// the new one waits for it a moment longer than for the others.
#[test]
fn a_backup_key_that_nobody_has_is_not_waited_for() {
    usir_testkit::block_on(async {
        let server = Server::start();
        let (old, new) = phones(&server).await;
        begin_another_backup(&server);
        let both = compare(&old, &new).await;
        both.confirm().await;
        sync_until([&new, &old], "the other keys", || both.old.state().is_final()).await;
        assert_eq!(both.old.state(), DONE);
        assert!(new.holds_the_identity().await);
        for (seconds, state) in [(0, WAITS), (10, DONE)] {
            new.clock.advance(Duration::from_secs(seconds));
            new.sync().await;
            assert_eq!(both.new.state(), state);
        }
    });
}

/// The new phone cannot ask the server which key backup there is just when
/// the key of it arrives. It takes the key afterwards, and says only then that
/// it is done; and it takes it when its app has started again in between.
#[test]
fn a_backup_key_is_not_forgotten_when_the_connection_breaks() {
    usir_testkit::block_on(async {
        for restarts in [false, true] {
            let server = Server::start();
            let (old, mut new) = phones(&server).await;
            let both = compare(&old, &new).await;
            server.hold_the_keys_back();
            both.confirm().await;
            sync_until([&new, &old], "the keys", || server.readers().len() == 4).await;
            if restarts {
                new = new.restarted(&server).await;
            }
            server.let_go();
            server.state().lost = Some("room_keys/version");
            new.sync().await;
            assert!(new.holds_the_identity().await);
            let keys = new.client.export_private_keys().await.expect("keys");
            assert!(keys.key_backup.is_none());
            if !restarts {
                assert_eq!(both.new.state(), WAITS);
            }
            server.state().lost = None;
            new.sync().await;
            if !restarts {
                assert_eq!(both.new.state(), DONE);
            }
            let [ours, theirs] = [&new, &old].map(|phone| phone.client.export_private_keys());
            let ours = ours.await.expect("keys");
            assert!(ours.key_backup.is_some());
            assert_eq!(ours, theirs.await.expect("keys"));
        }
    });
}

/// A connection that breaks, whether or not the server still heard the
/// request, holds a verification up and does not end it: both phones go on
/// with the next sync. It breaks when either of them asks something for the
/// first time, for each thing that they ask; then the second time, and so on,
/// until it has broken at everything.
fn goes_on_wherever_the_connection_breaks(heard: bool) {
    usir_testkit::block_on(async {
        let server = Server::start();
        let old = Phone::first(&server).await;
        for time in 0.. {
            let new = Phone::new(&server, &format!("{NEW}{time}")).await;
            old.sync().await;
            {
                let mut state = server.state();
                state.asked.clear();
                state.breaks = Some((time, heard));
            }
            let is_a_break = |error: &UsirError| assert!(error.is_retryable(), "time {time}: {error:?}");
            let sync = async |phone: &Phone| {
                let _ = phone.client.sync_once(Duration::ZERO).await.inspect_err(is_a_break);
            };
            let (mut asking, mut giving) = (None, None);
            let mut shown = Vec::new();
            for _ in 0..40 {
                if asking.is_none() {
                    asking = new.client.request_verification().await.inspect_err(is_a_break).ok();
                }
                sync(&old).await;
                sync(&new).await;
                if let (None, [request]) = (&giving, &old.requests().await[..]) {
                    giving = Some(old.client.accept_verification(&request.id).await.expect("accept"));
                }
                let both: [Option<&Arc<dyn DeviceVerification>>; 2] = [asking.as_ref(), giving.as_ref()];
                if both.iter().all(|of| of.is_some_and(|of| of.state().is_final())) {
                    break;
                }
                for verification in both.into_iter().flatten() {
                    if let VerificationState::Compare(emoji) = verification.state() {
                        shown.push(emoji);
                        verification.confirm(true).await.expect("the same");
                    }
                }
            }
            let asked = {
                let mut state = server.state();
                state.breaks = None;
                std::mem::take(&mut state.asked)
            };
            let states = [&giving, &asking].map(|of| of.as_ref().map(|of| of.state()));
            assert_eq!(states, [Some(DONE); 2], "time {time}: {asked:?}");
            assert_eq!(shown.len(), 2, "time {time}");
            assert_eq!(shown[0], shown[1], "time {time}");
            assert!(new.holds_the_identity().await, "time {time}");
            let [ours, theirs] = [&new, &old].map(|phone| phone.client.export_private_keys());
            assert_eq!(ours.await.expect("keys"), theirs.await.expect("keys"), "time {time}");

            // Nobody asks for private keys before the server has the
            // signature: whom the old phone has not verified it ignores.
            let first = |what: &str| {
                let is_heard = |asked: &Asked| asked.what == what && (heard || !asked.broken);
                asked.iter().position(is_heard).expect("somebody asks")
            };
            assert!(
                first("signatures/upload") < first("m.secret.request"),
                "time {time}: {asked:?}"
            );
            if !asked.iter().any(|asked| asked.broken) {
                break;
            }
            let mut state = server.state();
            state.keys.devices.remove(&new.id);
            state.keys_changed = state.moved();
        }
    });
}

#[test]
fn it_goes_on_when_requests_do_not_reach_the_server() {
    goes_on_wherever_the_connection_breaks(false);
}

#[test]
fn it_goes_on_when_answers_do_not_reach_the_phones() {
    goes_on_wherever_the_connection_breaks(true);
}
