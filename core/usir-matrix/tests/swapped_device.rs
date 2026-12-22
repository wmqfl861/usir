// SPDX-License-Identifier: AGPL-3.0-only

//! To whom an encrypted to-device message goes when the server swaps the
//! peer's phone for its own one under the same device ID, after this device
//! looked at the peer's devices and before it sends.
//!
//! The SDK never lets a known device change its keys, but it forgets a
//! device that the server leaves out of a `/keys/query` answer, and then
//! takes the same ID with other keys as a new device. So the server here
//! tells the truth, says that bob has no phone, and then shows an
//! impostor's. The phones are real `OlmMachine`s, so what each of them can
//! read is what a phone could.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use matrix_sdk::ruma::api::client::sync::sync_events::DeviceLists;
use matrix_sdk::ruma::events::AnyToDeviceEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{DeviceId as RumaDeviceId, OwnedUserId};
use matrix_sdk_base::crypto::types::requests::AnyOutgoingRequest;
use matrix_sdk_base::crypto::{DecryptionSettings, EncryptionSyncChanges, OlmMachine, TrustRequirement};
use serde_json::{Map, Value, json};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_types::matrix::{DeviceTarget, Session};
use usir_types::{CryptoGateway, DeviceId, MasterKey, MatrixGateway, UserId};

const ALICE: &str = "@alice:example.org";
const ALICES_DEVICE: &str = "ALICEDEVICE";
const BOB: &str = "@bob:example.org";
/// The device ID of bob's phone, and of the impostor's.
const PHONE: &str = "BOBPHONE";
const PING: &str = "org.usir.test.ping";

/// What `/keys/query` shows of one account.
#[derive(Clone, Default)]
struct Keys {
    devices: Map<String, Value>,
    /// `master_key`, `self_signing_key` and, for alice, `user_signing_key`.
    cross_signing: Map<String, Value>,
}

/// A phone of bob's account with cross-signing keys of its own.
struct Phone {
    machine: OlmMachine,
    keys: Keys,
    one_time_keys: Map<String, Value>,
    master_key: MasterKey,
}

impl Phone {
    async fn new() -> Self {
        let user: OwnedUserId = BOB.try_into().expect("a user ID");
        let device: &RumaDeviceId = PHONE.into();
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
        add_signatures(&mut device_keys, &signed[BOB][PHONE]);
        let master_key = json!(boot.upload_signing_keys_req.master_key);
        let public_key = object(master_key["keys"].clone())
            .into_iter()
            .next()
            .expect("a public key");
        Self {
            master_key: MasterKey::new(public_key.1.as_str().expect("a key in base64")),
            keys: Keys {
                devices: Map::from_iter([(PHONE.to_owned(), device_keys)]),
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

    /// What this phone reads of the to-device request `body`; `None` when it
    /// cannot decrypt it.
    async fn read(&self, body: &Value) -> Option<Value> {
        let event = json!({
            "type": "m.room.encrypted",
            "sender": ALICE,
            "content": body["messages"][BOB][PHONE],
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

/// The server's state.
#[derive(Default)]
struct State {
    alice: Keys,
    /// What it says about bob.
    bob: Keys,
    /// One-time keys of the phone that it shows as bob's.
    one_time_keys: Map<String, Value>,
    syncs: usize,
    /// The bodies of the to-device requests.
    sent: Vec<Value>,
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
        let mut state = self.state();
        state.bob = keys;
        state.one_time_keys = phone.one_time_keys.clone();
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
            let mut answer = json!({
                "failures": {}, "device_keys": {}, "master_keys": {},
                "self_signing_keys": {}, "user_signing_keys": {},
            });
            for (user, keys) in [(ALICE, &state.alice), (BOB, &state.bob)] {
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
                let mut keys = std::mem::take(&mut state.one_time_keys).into_iter();
                let first = keys.next().expect("a one-time key is left");
                state.one_time_keys = keys.collect();
                first
            };
            let claimed = json!({ BOB: { PHONE: { name: key } } });
            (200, json!({ "failures": {}, "one_time_keys": claimed }))
        } else if path.contains("/sendToDevice/") {
            state.sent.push(body.clone());
            (200, json!({}))
        } else if path.ends_with("/sync") {
            state.syncs += 1;
            // Bob is in an encrypted room with alice, for example a channel
            // of a community, and the server may say in every sync that his
            // keys changed.
            let member = |user: &str, event: &str| {
                json!({
                    "type": "m.room.member", "state_key": user, "sender": user, "event_id": event,
                    "origin_server_ts": 1, "content": { "membership": "join" },
                })
            };
            let encryption = json!({
                "type": "m.room.encryption", "state_key": "", "sender": ALICE, "event_id": "$enc",
                "origin_server_ts": 1, "content": { "algorithm": "m.megolm.v1.aes-sha2" },
            });
            let events = [encryption, member(ALICE, "$alice"), member(BOB, "$bob")];
            let room = json!({
                "state": { "events": events },
                "timeline": { "events": [], "limited": false, "prev_batch": "p" },
            });
            let answer = json!({
                "next_batch": format!("s{}", state.syncs),
                "device_lists": { "changed": [BOB] },
                "rooms": { "join": { "!room:example.org": room } },
                "device_one_time_keys_count": { "signed_curve25519": 50 },
            });
            (200, answer)
        } else {
            (404, json!({ "errcode": "M_NOT_FOUND", "error": "Not found" }))
        }
    }
}

/// Alice's client on `url`, with the app's settings and cross-signing.
async fn alice(url: &str, dir: &tempfile::TempDir) -> MatrixClient {
    let mut key = [0_u8; 32];
    getrandom::fill(&mut key).expect("random store key");
    let config = MatrixConfig::new(url, dir.path());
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

/// Sends `text` to bob's phone, which `signed_by` is to have signed: whether
/// it went out, and the request.
async fn send(client: &MatrixClient, server: &Server, signed_by: &MasterKey, text: &str) -> Option<Value> {
    let phone = DeviceTarget {
        user_id: UserId::new(BOB),
        device_id: DeviceId::new(PHONE),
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
        let (bob, impostor) = (Phone::new().await, Phone::new().await);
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
        let first = send(&client, &server, &bob.master_key, "first").await.expect("sent");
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
            let sent = send(&client, &server, &bob.master_key, "for bob only").await;
            assert_eq!(sent, None);
            sync(&client).await;
            let sent = send(&client, &server, &bob.master_key, "for bob only").await;
            assert_eq!(sent, None);
        }

        // Only whoever takes the impostor's identity for bob's writes to it.
        let sent = send(&client, &server, &impostor.master_key, "accepted")
            .await
            .expect("sent");
        assert_eq!(impostor.read(&sent).await, Some(json!({ "text": "accepted" })));
        assert_eq!(bob.read(&sent).await, None);
    });
}
