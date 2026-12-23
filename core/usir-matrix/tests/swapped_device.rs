// SPDX-License-Identifier: AGPL-3.0-only

//! Who gets what this device sends to a peer when the server swaps the peer's
//! phone or identity for its own one, after this device looked at the peer
//! and before it sends: an encrypted to-device message, and the history that
//! comes with an invite.
//!
//! The SDK never lets a known device change its keys, but it forgets a
//! device that the server leaves out of a `/keys/query` answer, and then
//! takes the same ID with other keys as a new device. So for the to-device
//! message the server here tells the truth, says that bob has no phone, and
//! then shows an impostor's. During an invite it shows the impostor at each
//! of the SDK's questions about bob, and through a sync that runs meanwhile.
//! The phones are real `OlmMachine`s, so what each of them can read is what
//! a phone could.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread;
use std::time::Duration;

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use matrix_sdk::ruma::api::client::sync::sync_events::DeviceLists;
use matrix_sdk::ruma::events::AnyToDeviceEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{DeviceId as RumaDeviceId, OwnedUserId};
use matrix_sdk_base::crypto::types::requests::AnyOutgoingRequest;
use matrix_sdk_base::crypto::{DecryptionSettings, EncryptionSyncChanges, OlmMachine, TrustRequirement};
use serde_json::{Map, Value, json};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_testkit::clock::ManualClock;
use usir_types::matrix::{DeviceTarget, KeyRule, Session, codes};
use usir_types::room_creation::created_room_id;
use usir_types::{CryptoGateway, DeviceId, MasterKey, MatrixGateway, RoomId, Timestamp, UserId};

const ALICE: &str = "@alice:example.org";
const ALICES_DEVICE: &str = "ALICEDEVICE";
const BOB: &str = "@bob:example.org";
/// The device ID of bob's phone.
const PHONE: &str = "BOBPHONE";
const PING: &str = "org.usir.test.ping";
/// The account that made the community that alice is in and bob is not.
const SERVICE: &str = "@service:example.org";

/// The channel of the community, whose space it is as well.
fn channel() -> RoomId {
    let created = Timestamp::from_millis(1);
    created_room_id(&UserId::new(SERVICE), created, &channel_creation()).expect("canonical JSON")
}

/// What [`SERVICE`] created the channel with.
fn channel_creation() -> Value {
    json!({ "room_version": "12" })
}

/// What `/keys/query` shows of one account.
#[derive(Clone, Default)]
struct Keys {
    devices: Map<String, Value>,
    /// `master_key`, `self_signing_key` and, for alice, `user_signing_key`.
    cross_signing: Map<String, Value>,
}

/// A phone of bob's account with cross-signing keys of its own.
struct Phone {
    id: &'static str,
    machine: OlmMachine,
    keys: Keys,
    one_time_keys: Map<String, Value>,
    master_key: MasterKey,
}

impl Phone {
    async fn new(id: &'static str) -> Self {
        let user: OwnedUserId = BOB.try_into().expect("a user ID");
        let device: &RumaDeviceId = id.into();
        let machine = OlmMachine::new(&user, device).await;
        let requests = machine.outgoing_requests().await.expect("outgoing requests");
        let upload = requests
            .iter()
            .find_map(|request| match request.request() {
                AnyOutgoingRequest::KeysUpload(upload) => Some(upload),
                _ => None,
            })
            .expect("a new device uploads its keys");
        let mut device_keys = json!(upload.device_keys);
        let one_time_keys = object(json!(upload.one_time_keys));
        let boot = machine.bootstrap_cross_signing(false).await.expect("cross-signing");
        let signed = json!(boot.upload_signatures_req.signed_keys);
        add_signatures(&mut device_keys, &signed[BOB][id]);
        let master_key = json!(boot.upload_signing_keys_req.master_key);
        let public_key = object(master_key["keys"].clone())
            .into_iter()
            .next()
            .expect("a public key");
        Self {
            id,
            master_key: MasterKey::new(public_key.1.as_str().expect("a key in base64")),
            keys: Keys {
                devices: Map::from_iter([(id.to_owned(), device_keys)]),
                cross_signing: Map::from_iter([
                    ("master_key".to_owned(), master_key),
                    (
                        "self_signing_key".to_owned(),
                        json!(boot.upload_signing_keys_req.self_signing_key),
                    ),
                ]),
            },
            one_time_keys,
            machine,
        }
    }

    /// What this phone reads of the to-device request `body`; `None` when
    /// there is nothing for it or it cannot decrypt it.
    async fn read(&self, body: &Value) -> Option<Value> {
        let content = body["messages"][BOB].get(self.id)?;
        let event = json!({
            "type": "m.room.encrypted",
            "sender": ALICE,
            "content": content,
        });
        let event: Raw<AnyToDeviceEvent> = serde_json::from_value(event).expect("an event");
        let changes = EncryptionSyncChanges {
            to_device_events: vec![event],
            changed_devices: &DeviceLists::new(),
            one_time_keys_counts: &[].into(),
            unused_fallback_keys: None,
            next_batch_token: None,
        };
        let settings = DecryptionSettings {
            sender_device_trust_requirement: TrustRequirement::Untrusted,
        };
        let (events, _) = self
            .machine
            .receive_sync_changes(changes, &settings)
            .await
            .expect("take the event");
        let event: Value = events[0].to_raw().deserialize_as_unchecked().expect("an event");
        (event["type"] != "m.room.encrypted").then(|| event["content"].clone())
    }
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(fields) => fields,
        other => panic!("not an object: {other}"),
    }
}

/// Adds the signatures of `signed` to those of `keys`.
fn add_signatures(keys: &mut Value, signed: &Value) {
    for (user, new) in object(signed["signatures"].clone()) {
        let of_user = &mut keys["signatures"][user.as_str()];
        if of_user.is_null() {
            *of_user = json!({});
        }
        of_user.as_object_mut().expect("signatures").extend(object(new));
    }
}

/// What the server says about bob, with the one-time keys of the phone that
/// it shows as his.
#[derive(Clone, Default)]
struct Shown {
    keys: Keys,
    one_time_keys: Map<String, Value>,
}

impl Shown {
    fn new(keys: &Keys, phone: &Phone) -> Self {
        Self {
            keys: keys.clone(),
            one_time_keys: phone.one_time_keys.clone(),
        }
    }
}

/// A request about bob that came and waits for the test to answer it.
struct Held {
    path: String,
    go: mpsc::Sender<()>,
}

impl Held {
    /// The next request, which must be one for `path`.
    async fn next(requests: &mut UnboundedReceiver<Self>, path: &str) -> Self {
        let held = requests.next().await.expect("the server runs");
        assert!(held.path.ends_with(path), "{path} expected, not {}", held.path);
        held
    }

    fn answer(self) {
        self.go.send(()).expect("the request waits");
    }
}

/// The server's state.
#[derive(Default)]
struct State {
    alice: Keys,
    bob: Shown,
    /// What it says about bob from the next questions about him on, one
    /// for each question.
    next: VecDeque<Shown>,
    syncs: usize,
    /// Where every request about bob waits before it is answered.
    held: Option<UnboundedSender<Held>>,
    /// The bodies of the to-device requests.
    sent: Vec<Value>,
    invites: usize,
}

/// A homeserver on a local port.
#[derive(Clone)]
struct Server(Arc<Mutex<State>>);

impl Server {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("the server's state")
    }

    /// Shows `keys` as bob's from now on, with the one-time keys of `phone`.
    fn show(&self, keys: Keys, phone: &Phone) {
        self.state().bob = Shown::new(&keys, phone);
    }

    /// Listens and returns the address.
    fn start(&self) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let server = self.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let server = server.clone();
                thread::spawn(move || server.serve(stream));
            }
        });
        url
    }

    /// Answers the requests of one connection until the client closes it.
    fn serve(&self, stream: TcpStream) {
        let Ok(mut writer) = stream.try_clone() else {
            return;
        };
        let mut reader = BufReader::new(stream);
        loop {
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
                return;
            }
            let mut length = 0;
            loop {
                let mut header = String::new();
                if reader.read_line(&mut header).unwrap_or(0) == 0 {
                    return;
                }
                if header == "\r\n" {
                    break;
                }
                if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            if reader.read_exact(&mut body).is_err() {
                return;
            }
            let path = request_line.split(['?', ' ']).nth(1).unwrap_or_default();
            let (status, answer) = self.answer(path, &serde_json::from_slice(&body).unwrap_or_default());
            let answer = answer.to_string();
            let response = format!(
                "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}",
                answer.len()
            );
            if writer.write_all(response.as_bytes()).is_err() {
                return;
            }
        }
    }

    fn answer(&self, path: &str, body: &Value) -> (u16, Value) {
        let about_bob = ["device_keys", "one_time_keys"].map(|field| body[field].get(BOB));
        let held = self.state().held.clone();
        if let ([Some(_), _] | [_, Some(_)], Some(held)) = (about_bob, held) {
            let (go, answered) = mpsc::channel();
            let path = path.to_owned();
            held.unbounded_send(Held { path, go }).expect("the test goes on");
            answered.recv_timeout(Duration::from_secs(30)).expect("an answer");
        }
        let mut state = self.state();
        if path.ends_with("/versions") {
            (200, json!({ "versions": ["v1.1", "v1.6", "v1.11"] }))
        } else if path.ends_with("/keys/upload") {
            if let Some(keys) = body.get("device_keys").filter(|keys| keys.is_object()) {
                state.alice.devices.insert(ALICES_DEVICE.to_owned(), keys.clone());
            }
            (200, json!({ "one_time_key_counts": { "signed_curve25519": 50 } }))
        } else if path.ends_with("/keys/device_signing/upload") {
            for name in ["master_key", "self_signing_key", "user_signing_key"] {
                state.alice.cross_signing.insert(name.to_owned(), body[name].clone());
            }
            (200, json!({}))
        } else if path.ends_with("/keys/signatures/upload") {
            if let Some(signed) = body[ALICE].get(ALICES_DEVICE) {
                let device = state.alice.devices.get_mut(ALICES_DEVICE).expect("alice's device");
                add_signatures(device, signed);
            }
            (200, json!({ "failures": {} }))
        } else if path.ends_with("/keys/query") {
            if body["device_keys"].get(BOB).is_some()
                && let Some(next) = state.next.pop_front()
            {
                state.bob = next;
            }
            let mut answer = json!({
                "failures": {}, "device_keys": {}, "master_keys": {},
                "self_signing_keys": {}, "user_signing_keys": {},
            });
            for (user, keys) in [(ALICE, &state.alice), (BOB, &state.bob.keys)] {
                if body["device_keys"].get(user).is_none() {
                    continue;
                }
                answer["device_keys"][user] = json!(keys.devices);
                for (name, key) in &keys.cross_signing {
                    answer[format!("{name}s")][user] = key.clone();
                }
            }
            (200, answer)
        } else if path.ends_with("/keys/claim") {
            let (name, key) = {
                let mut keys = std::mem::take(&mut state.bob.one_time_keys).into_iter();
                let first = keys.next().expect("a one-time key is left");
                state.bob.one_time_keys = keys.collect();
                first
            };
            let asked = body["one_time_keys"][BOB].as_object().expect("bob's phone");
            let phone = asked.keys().next().expect("one phone");
            let claimed = json!({ BOB: { phone: { name: key } } });
            (200, json!({ "failures": {}, "one_time_keys": claimed }))
        } else if path.contains("/sendToDevice/") {
            state.sent.push(body.clone());
            (200, json!({}))
        } else if path.contains("/send/m.room.encrypted/") {
            (200, json!({ "event_id": "$sent" }))
        } else if path.ends_with("/members") {
            let members = [ALICE, SERVICE].map(|user| state_event("m.room.member", user, user, join()));
            (200, json!({ "chunk": members }))
        } else if path.ends_with("/config") {
            (200, json!({ "m.upload.size": 100_000_000 }))
        } else if path.ends_with("/upload") {
            (200, json!({ "content_uri": "mxc://example.org/bundle" }))
        } else if path.ends_with("/invite") {
            state.invites += 1;
            (200, json!({}))
        } else if path.ends_with("/sync") {
            state.syncs += 1;
            // Bob is in an encrypted room with alice, for example another
            // channel of the community, and the server may say in every sync
            // that his keys changed.
            let algorithm = json!({ "algorithm": "m.megolm.v1.aes-sha2" });
            let room = |more: Vec<Value>| {
                let encryption = state_event("m.room.encryption", "", SERVICE, algorithm.clone());
                let mut events = vec![encryption, state_event("m.room.member", ALICE, ALICE, join())];
                events.extend(more);
                json!({
                    "state": { "events": events },
                    "timeline": { "events": [], "limited": false, "prev_batch": "p" },
                })
            };
            let shared = json!({ "history_visibility": "shared" });
            let rooms = json!({
                "!room:example.org": room(vec![state_event("m.room.member", BOB, BOB, join())]),
                channel().as_str(): room(vec![
                    state_event("m.room.create", "", SERVICE, channel_creation()),
                    state_event("m.room.history_visibility", "", SERVICE, shared),
                    state_event("m.room.member", SERVICE, SERVICE, join()),
                ]),
            });
            let answer = json!({
                "next_batch": format!("s{}", state.syncs),
                "device_lists": { "changed": [BOB] },
                "rooms": { "join": rooms },
                "device_one_time_keys_count": { "signed_curve25519": 50 },
            });
            (200, answer)
        } else {
            (404, json!({ "errcode": "M_NOT_FOUND", "error": "Not found" }))
        }
    }
}

fn state_event(event_type: &str, state_key: &str, sender: &str, content: Value) -> Value {
    json!({
        "type": event_type, "state_key": state_key, "sender": sender, "content": content,
        "event_id": format!("${event_type}{state_key}"), "origin_server_ts": 1, "room_id": channel(),
    })
}

fn join() -> Value {
    json!({ "membership": "join" })
}

/// Alice's client on `url`, with the app's settings and cross-signing.
async fn alice(url: &str, dir: &tempfile::TempDir) -> MatrixClient {
    let mut key = [0_u8; 32];
    getrandom::fill(&mut key).expect("random store key");
    let clock = Arc::new(ManualClock::new(Timestamp::from_millis(1_767_225_600_000)));
    let config = MatrixConfig::new(url, dir.path()).with_clock(clock);
    let client = MatrixClient::new(config, &key).await.expect("open the client");
    let session = Session {
        user_id: UserId::new(ALICE),
        device_id: DeviceId::new(ALICES_DEVICE),
        access_token: "token".to_owned(),
        refresh_token: None,
    };
    client.restore_session(session).await.expect("restore the session");
    sync(&client).await;
    client.bootstrap_cross_signing().await.expect("cross-signing");
    sync(&client).await;
    client
}

async fn sync(client: &MatrixClient) {
    client.sync_once(Duration::ZERO).await.expect("sync");
}

/// Sends `text` to `phone`, which `signed_by` is to have signed: whether it
/// went out, and the request.
async fn send_to(
    client: &MatrixClient,
    server: &Server,
    phone: &Phone,
    signed_by: &MasterKey,
    text: &str,
) -> Option<Value> {
    let phone = DeviceTarget {
        user_id: UserId::new(BOB),
        device_id: DeviceId::new(phone.id),
    };
    let report = client
        .send_to_device(PING, std::slice::from_ref(&phone), signed_by, json!({ "text": text }))
        .await
        .expect("send to bob's phone");
    let sent = std::mem::take(&mut server.state().sent);
    if report.failed.is_empty() {
        assert_eq!(sent.len(), 1, "one request for one phone");
    } else {
        assert_eq!(report.failed, [phone]);
        assert!(sent.is_empty(), "reported as failed, and sent: {sent:?}");
    }
    sent.into_iter().next()
}

#[test]
fn a_phone_swapped_under_the_same_id_gets_nothing() {
    usir_testkit::block_on(async {
        let (bob, impostor) = (Phone::new(PHONE).await, Phone::new(PHONE).await);
        let server = Server(Arc::default());
        server.show(bob.keys.clone(), &bob);
        let dir = tempfile::tempdir().expect("temporary directory");
        let client = alice(&server.start(), &dir).await;

        // Alice knows bob by his master key, and his phone is signed.
        let user = UserId::new(BOB);
        let seen = client.peer_cross_signing(&user).await.expect("bob's identity");
        assert_eq!(seen.master_key.as_ref(), Some(&bob.master_key));
        let devices = client.devices(&user).await.expect("bob's devices");
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].signed_by.as_ref(), Some(&bob.master_key));
        let first = send_to(&client, &server, &bob, &bob.master_key, "first")
            .await
            .expect("sent");
        assert_eq!(bob.read(&first).await, Some(json!({ "text": "first" })));

        // The server says that bob has no phone, and then shows the
        // impostor's under the same ID, first with bob's identity, which
        // did not sign it, and then with an identity of its own.
        let gone = Keys {
            devices: Map::new(),
            ..bob.keys.clone()
        };
        let unsigned = Keys {
            devices: impostor.keys.devices.clone(),
            ..bob.keys.clone()
        };
        for swapped in [unsigned, impostor.keys.clone()] {
            server.show(gone.clone(), &bob);
            sync(&client).await;
            assert_eq!(client.devices(&user).await.expect("bob's devices"), []);
            server.show(swapped, &impostor);
            let sent = send_to(&client, &server, &bob, &bob.master_key, "for bob only").await;
            assert_eq!(sent, None);
            sync(&client).await;
            let sent = send_to(&client, &server, &bob, &bob.master_key, "for bob only").await;
            assert_eq!(sent, None);
        }

        // Only whoever takes the impostor's identity for bob's writes to it.
        let sent = send_to(&client, &server, &impostor, &impostor.master_key, "accepted")
            .await
            .expect("sent");
        assert_eq!(impostor.read(&sent).await, Some(json!({ "text": "accepted" })));
        assert_eq!(bob.read(&sent).await, None);
    });
}

/// Alice in the channel with a message of hers there, so that an invite has
/// history to hand over.
async fn alice_with_history(server: &Server, dir: &tempfile::TempDir) -> MatrixClient {
    let client = alice(&server.start(), dir).await;
    let channel = channel();
    let space = channel.clone();
    client
        .set_key_rule(&channel, KeyRule::Community { space })
        .await
        .expect("set the key rule");
    let text = json!({ "msgtype": "m.text", "body": "earlier" });
    client
        .send_message(&channel, "m.room.message", text)
        .await
        .expect("send a message");
    assert_eq!(server.state().sent, [] as [Value; 0], "nobody else has a device there");
    client
}

/// Alice invites bob, whose devices `signed_by` is to have signed.
async fn invite(client: &MatrixClient, signed_by: Option<&MasterKey>) -> usir_types::Result<()> {
    let bob = UserId::new(BOB);
    client
        .invite_with_history(&channel(), &bob, Timestamp::default(), signed_by)
        .await
}

/// Whether `phone` got the key of the history from what was sent.
async fn gets_history(phone: &Phone, server: &Server) -> bool {
    let sent = server.state().sent.clone();
    for body in &sent {
        if phone
            .read(body)
            .await
            .is_some_and(|content| content["file"].is_object())
        {
            return true;
        }
    }
    false
}

/// What the server can show as bob: the impostor's own identity, or bob's
/// with a phone that it did not sign.
fn swapped(bob: &Phone, impostor: &Phone) -> [Shown; 2] {
    let unsigned = Keys {
        devices: impostor.keys.devices.clone(),
        ..bob.keys.clone()
    };
    [&impostor.keys, &unsigned].map(|keys| Shown::new(keys, impostor))
}

#[test]
fn history_goes_only_to_the_expected_identity_whenever_the_server_swaps_it() {
    usir_testkit::block_on(async {
        // The swap shows from the first, second, third or fourth question
        // about bob on. An invite asks twice, so the last two never show.
        for (kind, before) in (0..2).flat_map(|kind| (0..4).map(move |before| (kind, before))) {
            let (bob, impostor) = (Phone::new(PHONE).await, Phone::new("IMPOSTOR").await);
            let server = Server(Arc::default());
            server.show(bob.keys.clone(), &bob);
            let dir = tempfile::tempdir().expect("temporary directory");
            let client = alice_with_history(&server, &dir).await;
            {
                let mut state = server.state();
                state.next = vec![Shown::new(&bob.keys, &bob); before].into();
                state.next.push_back(swapped(&bob, &impostor)[kind].clone());
            }

            let answer = invite(&client, Some(&bob.master_key)).await;
            let what = format!("swap {kind} after {before} questions: {answer:?}");
            let shown = server.state().next.is_empty();
            assert_eq!(shown, before < 2, "{what}");
            assert!(!gets_history(&impostor, &server).await, "{what}");
            assert_eq!(gets_history(&bob, &server).await, !shown, "{what}");
            if shown && kind == 0 {
                assert_eq!(answer.map_err(|err| err.code), Err(codes::PEER_KEY_CHANGED.into()));
                assert_eq!(server.state().invites, 0);
            } else {
                assert_eq!(answer, Ok(()));
                assert_eq!(server.state().invites, 1);
            }
        }
    });
}

#[test]
fn history_goes_only_to_the_expected_identity_while_a_sync_swaps_it() {
    usir_testkit::block_on(async {
        for expected in [true, false] {
            let (bob, impostor) = (Phone::new(PHONE).await, Phone::new("IMPOSTOR").await);
            let server = Server(Arc::default());
            // Alice has an Olm session with the impostor's phone, from when
            // the server showed it before. The invite needs no more to send
            // to it.
            server.show(impostor.keys.clone(), &impostor);
            let dir = tempfile::tempdir().expect("temporary directory");
            let client = alice_with_history(&server, &dir).await;
            send_to(&client, &server, &impostor, &impostor.master_key, "hello")
                .await
                .expect("sent");
            server.show(bob.keys.clone(), &bob);
            sync(&client).await;

            // The SDK's invite asks who bob is, asks for one-time keys of his
            // phone and then picks the devices. A sync brings the
            // impostor in after the first answer and before the second.
            let (held, mut requests) = unbounded();
            server.state().held = Some(held);
            let signed_by = expected.then_some(&bob.master_key);
            let (answer, ()) = futures::join!(invite(&client, signed_by), async {
                if expected {
                    // The check ahead of the SDK's invite.
                    Held::next(&mut requests, "/keys/query").await.answer();
                }
                let of_invite = Held::next(&mut requests, "/keys/query").await;
                let ((), claim) = futures::join!(sync(&client), async {
                    let of_sync = Held::next(&mut requests, "/keys/query").await;
                    of_invite.answer();
                    let claim = Held::next(&mut requests, "/keys/claim").await;
                    server.show(impostor.keys.clone(), &impostor);
                    of_sync.answer();
                    claim
                });
                claim.answer();
            });
            server.state().held = None;
            if expected {
                assert_eq!(answer.map_err(|err| err.code), Err(codes::PEER_KEY_CHANGED.into()));
                let state = server.state();
                assert_eq!((state.sent.len(), state.invites), (0, 0));
            } else {
                // Nobody to compare with: whoever the server shows gets it.
                assert_eq!(answer, Ok(()));
                assert!(gets_history(&impostor, &server).await);
            }
        }
    });
}
