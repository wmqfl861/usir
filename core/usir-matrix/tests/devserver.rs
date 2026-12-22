// SPDX-License-Identifier: AGPL-3.0-only

//! The Matrix conformance suite against the local development server, with
//! the checks that the server keeps encrypted messages only as ciphertext
//! (G0 item 4), plus what only a real server can show.
//!
//! Needs the development environment: `tools/dev/env.sh up`, then
//! `cargo test --workspace --features usir-matrix/devserver --test devserver`. `USIR_DEV_HOMESERVER`
//! points the tests at another development server. Every test uses new
//! accounts with random names, because the server keeps its data.

#![cfg(feature = "devserver")]

use std::collections::HashMap;
use std::iter;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use matrix_sdk::ruma::api::client::keys::{claim_keys, get_keys};
use matrix_sdk::ruma::api::client::to_device::send_event_to_device;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{DeviceId as RumaDeviceId, OwnedDeviceId, OwnedRoomId, OwnedUserId, TransactionId};
use matrix_sdk_base::crypto::vodozemac::{Curve25519PublicKey, Curve25519SecretKey};
use matrix_sdk_base::crypto::{CollectStrategy, EncryptionSettings, OlmMachine};
use serde_json::{Value, json};
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_testkit::devlogin::{DevClock, DevLogin, DevServer, GoogleAccount};
use usir_testkit::matrix::conformance::{KeyBackupVersion, MatrixHarness, TestAccount, sync_until};
use usir_types::crypto::ReauthCredential;
use usir_types::matrix::SyncItem;
use usir_types::{CryptoGateway, EventId, MatrixGateway, RoomId, UserId};

struct SynapseHarness {
    server: DevServer,
    dir: tempfile::TempDir,
    next: AtomicU64,
    /// The accounts of `new_reauth_account`, for their second verifications.
    google: Mutex<HashMap<UserId, GoogleAccount>>,
}

impl SynapseHarness {
    fn new() -> Self {
        Self::on(DevServer::from_env())
    }

    fn on(server: DevServer) -> Self {
        Self {
            server,
            dir: tempfile::tempdir().expect("temporary directory"),
            next: AtomicU64::new(0),
            google: Mutex::new(HashMap::new()),
        }
    }

    /// A client whose stores live in a new directory, with a random key,
    /// on the real clock like the server.
    async fn client_in(&self, store_dir: &Path, store_key: &[u8; 32]) -> MatrixClient {
        let config = MatrixConfig::new(self.server.homeserver_url(), store_dir).with_clock(Arc::new(DevClock));
        MatrixClient::new(config, store_key).await.expect("open the client")
    }

    /// A client of a new device logged in with `login`.
    async fn logged_in(&self, login: &DevLogin) -> TestAccount {
        let (dir, key) = self.new_store();
        let client = self.client_in(&dir, &key).await;
        let session = client
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .expect("log in");
        assert_eq!(session.device_id, login.device_id, "the device of the login result");
        TestAccount::new(Arc::new(client))
    }

    fn new_store(&self) -> (std::path::PathBuf, [u8; 32]) {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).expect("random store key");
        (self.dir.path().join(format!("device{n}")), key)
    }
}

#[async_trait]
impl MatrixHarness for SynapseHarness {
    async fn new_account(&self) -> TestAccount {
        let login = self
            .server
            .login()
            .await
            .expect("development login; is the development server up (tools/dev/env.sh up)?");
        self.logged_in(&login).await
    }

    async fn new_reauth_account(&self) -> TestAccount {
        let (google, login) = self
            .server
            .google_login()
            .await
            .expect("registration with the Google stand-in of the development environment");
        let account = self.logged_in(&login).await;
        self.google
            .lock()
            .expect("the accounts")
            .insert(account.user_id.clone(), google);
        account
    }

    async fn reauth_credential(&self, account: &TestAccount, uia_session: &str) -> ReauthCredential {
        let google = self
            .google
            .lock()
            .expect("the accounts")
            .get(&account.user_id)
            .cloned()
            .expect("an account of new_reauth_account");
        let credential = self
            .server
            .google_reauth(&google, uia_session)
            .await
            .expect("a second verification by Google");
        ReauthCredential::new(credential)
    }

    async fn new_device(&self, account: &TestAccount) -> TestAccount {
        let localpart = account
            .user_id
            .as_str()
            .strip_prefix('@')
            .and_then(|rest| rest.split(':').next())
            .expect("a user ID");
        let login = self
            .server
            .login_as(localpart)
            .await
            .expect("development login of another device");
        assert!(!login.new_account, "the account exists");
        let (dir, key) = self.new_store();
        let client = self.client_in(&dir, &key).await;
        client
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .expect("log in");
        TestAccount::new(Arc::new(client))
    }

    async fn account_data(&self, account: &TestAccount, event_type: &str) -> Option<Value> {
        let token = account.matrix.session().expect("session").access_token;
        match self
            .server
            .get_json(&account_data_path(account, event_type), &token)
            .await
        {
            Ok(content) => Some(content),
            Err(e) if e.code == "M_NOT_FOUND" => None,
            Err(e) => panic!("read account data: {e:?}"),
        }
    }

    async fn put_account_data(&self, account: &TestAccount, event_type: &str, content: Value) {
        let token = account.matrix.session().expect("session").access_token;
        self.server
            .put_json(&account_data_path(account, event_type), &token, &content)
            .await
            .expect("write account data");
    }

    async fn key_backup(&self, account: &TestAccount, version: Option<&str>) -> Option<KeyBackupVersion> {
        let token = account.matrix.session().expect("session").access_token;
        let path = match version {
            None => "/_matrix/client/v3/room_keys/version".to_owned(),
            Some(version) => format!("/_matrix/client/v3/room_keys/version/{}", encode(version)),
        };
        match self.server.get_json(&path, &token).await {
            Ok(info) => Some(KeyBackupVersion {
                version: info["version"].as_str().expect("the version").to_owned(),
                count: info["count"].as_u64().expect("the number of room keys"),
            }),
            Err(e) if e.code == "M_NOT_FOUND" => None,
            Err(e) => panic!("read the key backup version: {e:?}"),
        }
    }

    async fn add_key_backup(&self, account: &TestAccount) -> String {
        let token = account.matrix.session().expect("session").access_token;
        // A key that the device which made it lost, as with a lost answer.
        let lost = Curve25519SecretKey::new();
        let body = serde_json::json!({
            "algorithm": "m.megolm_backup.v1.curve25519-aes-sha2",
            "auth_data": { "public_key": Curve25519PublicKey::from(&lost).to_base64() },
        });
        let created = self
            .server
            .post_json("/_matrix/client/v3/room_keys/version", &token, &body)
            .await
            .expect("create a key backup version");
        created["version"].as_str().expect("the version").to_owned()
    }

    async fn delete_key_backup(&self, account: &TestAccount, version: &str) {
        let token = account.matrix.session().expect("session").access_token;
        let path = format!("/_matrix/client/v3/room_keys/version/{}", encode(version));
        self.server
            .delete_json(&path, &token)
            .await
            .expect("delete the key backup version");
    }

    async fn send_plain_to_device(
        &self,
        sender: &TestAccount,
        receiver: &TestAccount,
        event_type: &str,
        content: Value,
    ) {
        let token = sender.matrix.session().expect("session").access_token;
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let mut txn = [0u8; 8];
        getrandom::fill(&mut txn).expect("random transaction ID");
        let path = format!(
            "/_matrix/client/v3/sendToDevice/{}/plain{n}x{}",
            encode(event_type),
            u64::from_le_bytes(txn)
        );
        let body = serde_json::json!({ "messages": { receiver.user_id.as_str(): { "*": content } } });
        self.server
            .put_json(&path, &token, &body)
            .await
            .expect("send an unencrypted to-device message");
    }

    async fn forge_to_device(&self, claimed: &TestAccount, receiver: &TestAccount, event_type: &str, content: Value) {
        let device = MadeUpDevice::new(&self.server, claimed, receiver).await;
        device.send_to_device(event_type, &content).await;
    }

    async fn forge_message(
        &self,
        claimed: &TestAccount,
        receiver: &TestAccount,
        room: &RoomId,
        content: Value,
    ) -> EventId {
        let device = MadeUpDevice::new(&self.server, claimed, receiver).await;
        device.send_message(room, &content).await
    }

    fn sync_timeout(&self) -> Duration {
        Duration::from_millis(500)
    }

    fn max_syncs(&self) -> usize {
        20
    }

    async fn check_room_event_encrypted(&self, reader: &TestAccount, room: &RoomId, event: &EventId, plaintext: &str) {
        let token = reader.matrix.session().expect("session").access_token;
        let path = format!(
            "/_matrix/client/v3/rooms/{}/event/{}",
            encode(room.as_str()),
            encode(event.as_str())
        );
        let stored = self
            .server
            .get_json(&path, &token)
            .await
            .expect("fetch the event from the server");
        assert_eq!(
            stored["type"], "m.room.encrypted",
            "the server stores the event in the clear"
        );
        assert_eq!(stored["content"]["algorithm"], "m.megolm.v1.aes-sha2");
        assert!(stored["content"]["ciphertext"].is_string());
        assert!(!stored.to_string().contains(plaintext), "the server has the plaintext");
    }

    async fn check_to_device_encrypted(&self, receiver: &TestAccount, event_type: &str, plaintext: &str) {
        let token = receiver.matrix.session().expect("session").access_token;
        // A sync without `since` acknowledges nothing, so the messages stay
        // for the receiver's own sync. The filter leaves out the rooms.
        let filter = r#"{"room":{"rooms":[]},"presence":{"types":[]},"account_data":{"types":[]}}"#;
        let path = format!("/_matrix/client/v3/sync?timeout=0&filter={}", encode(filter));
        let sync = self.server.get_json(&path, &token).await.expect("raw sync");
        let events = sync["to_device"]["events"].as_array().cloned().unwrap_or_default();
        assert!(!events.is_empty(), "no to-device message is waiting for the receiver");
        for event in &events {
            assert_eq!(event["type"], "m.room.encrypted", "a to-device message in the clear");
        }
        let waiting = sync["to_device"].to_string();
        assert!(!waiting.contains(event_type), "the server sees the event type");
        assert!(!waiting.contains(plaintext), "the server has the plaintext");
    }

    async fn check_no_to_device_from(&self, receiver: &TestAccount, senders: &[&TestAccount]) {
        let token = receiver.matrix.session().expect("session").access_token;
        let filter = r#"{"room":{"rooms":[]},"presence":{"types":[]},"account_data":{"types":[]}}"#;
        let path = format!("/_matrix/client/v3/sync?timeout=0&filter={}", encode(filter));
        let sync = self.server.get_json(&path, &token).await.expect("raw sync");
        let events = sync["to_device"]["events"].as_array().cloned().unwrap_or_default();
        for event in &events {
            let sender = event["sender"].as_str().unwrap_or_default();
            assert!(
                senders.iter().all(|s| s.user_id.as_str() != sender),
                "{sender} sent {} a to-device message of type {}",
                receiver.user_id,
                event["type"]
            );
        }
    }
}

/// A device that a dishonest homeserver makes up under the account and the
/// device ID of a real one, with keys of its own. The development server is
/// honest, so the test sends with the access token of the real device; the
/// server needs none.
struct MadeUpDevice<'a> {
    server: &'a DevServer,
    token: String,
    machine: OlmMachine,
    receiver: OwnedUserId,
    receiving_device: OwnedDeviceId,
}

impl<'a> MadeUpDevice<'a> {
    /// The device, with a session to send to the device of `receiver`.
    async fn new(server: &'a DevServer, claimed: &TestAccount, receiver: &TestAccount) -> Self {
        let user: OwnedUserId = claimed.user_id.as_str().try_into().expect("a user ID");
        let device = claimed.device_id();
        let made_up = Self {
            server,
            token: claimed.matrix.session().expect("session").access_token,
            machine: OlmMachine::new(&user, <&RumaDeviceId>::from(device.as_str())).await,
            receiver: receiver.user_id.as_str().try_into().expect("a user ID"),
            receiving_device: receiver.device_id().as_str().into(),
        };

        let to = made_up.receiver.as_str();
        let query = json!({ "device_keys": { to: [] } });
        let shown = made_up.post("/_matrix/client/v3/keys/query", &query).await;
        let mut response = get_keys::v3::Response::new();
        response.device_keys = serde_json::from_value(shown["device_keys"].clone()).expect("device keys");
        let (request, _) = made_up.machine.query_keys_for_users([&*made_up.receiver]);
        let taken = made_up.machine.mark_request_as_sent(&request, &response).await;
        taken.expect("take the keys of the receiver");

        let missing = made_up
            .machine
            .get_missing_sessions(iter::once(&*made_up.receiver))
            .await;
        let (request, claim) = missing.expect("look for a session").expect("no session yet");
        let claim = json!({ "one_time_keys": claim.one_time_keys });
        let claimed = made_up.post("/_matrix/client/v3/keys/claim", &claim).await;
        let keys = serde_json::from_value(claimed["one_time_keys"].clone()).expect("one-time keys");
        let response = claim_keys::v3::Response::new(keys);
        let taken = made_up.machine.mark_request_as_sent(&request, &response).await;
        taken.expect("start a session");
        made_up
    }

    async fn post(&self, path: &str, body: &Value) -> Value {
        self.server
            .post_json(path, &self.token, body)
            .await
            .expect("ask the server")
    }

    async fn put_to_device(&self, txn: &TransactionId, messages: Value) {
        let path = format!("/_matrix/client/v3/sendToDevice/m.room.encrypted/{txn}");
        let sent = self
            .server
            .put_json(&path, &self.token, &json!({ "messages": messages }))
            .await;
        sent.expect("send an encrypted to-device message");
    }

    async fn send_to_device(&self, event_type: &str, content: &Value) {
        let device = self
            .machine
            .get_device(&self.receiver, &self.receiving_device, None)
            .await;
        let device = device.expect("read the device").expect("the receiving device");
        let encrypted = device
            .encrypt_event_raw(event_type, content, CollectStrategy::AllDevices)
            .await
            .expect("encrypt");
        let messages = json!({ self.receiver.as_str(): { self.receiving_device.as_str(): encrypted } });
        self.put_to_device(&TransactionId::new(), messages).await;
    }

    async fn send_message(&self, room: &RoomId, content: &Value) -> EventId {
        let room_id: OwnedRoomId = room.as_str().try_into().expect("a room ID");
        let settings = EncryptionSettings {
            sharing_strategy: CollectStrategy::AllDevices,
            ..Default::default()
        };
        let shared = self
            .machine
            .share_room_key(&room_id, iter::once(&*self.receiver), settings)
            .await
            .expect("share a room key");
        for request in shared {
            let messages = serde_json::to_value(&request.messages).expect("messages");
            self.put_to_device(&request.txn_id, messages).await;
            let response = send_event_to_device::v3::Response::new();
            let sent = self.machine.mark_request_as_sent(&request.txn_id, &response).await;
            sent.expect("the room key is out");
        }
        let content = Raw::new(content).expect("content").cast_unchecked();
        let encrypted = self
            .machine
            .encrypt_room_event_raw(&room_id, "m.room.message", &content)
            .await
            .expect("encrypt");
        let path = format!(
            "/_matrix/client/v3/rooms/{}/send/m.room.encrypted/{}",
            encode(room.as_str()),
            TransactionId::new()
        );
        let body = serde_json::to_value(&encrypted.content).expect("content");
        let sent = self.server.put_json(&path, &self.token, &body).await;
        let sent = sent.expect("send an encrypted message");
        EventId::new(sent["event_id"].as_str().expect("the event ID"))
    }
}

fn account_data_path(account: &TestAccount, event_type: &str) -> String {
    format!(
        "/_matrix/client/v3/user/{}/account_data/{}",
        encode(account.user_id.as_str()),
        encode(event_type)
    )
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

usir_testkit::matrix_conformance_tests!(SynapseHarness::new());

/// A restart: the saved session and the same store key bring back the same
/// device, with its keys and its cross-signing, without a new login.
#[test]
fn restored_session_keeps_the_device() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let login = harness.server.login().await.expect("development login");
        let (dir, key) = harness.new_store();
        let session = {
            let client = harness.client_in(&dir, &key).await;
            let session = client
                .login_with_token(&login.login_token, &login.device_id)
                .await
                .expect("log in");
            client.sync_once(Duration::ZERO).await.expect("first sync");
            client.bootstrap_cross_signing().await.expect("set up cross-signing");
            session
        };

        let client = harness.client_in(&dir, &key).await;
        assert_eq!(client.session(), None);
        client.restore_session(session.clone()).await.expect("restore");
        assert_eq!(client.session(), Some(session));
        client.sync_once(Duration::ZERO).await.expect("sync after restore");
        let own = client.own_cross_signing().await.expect("cross-signing state");
        assert!(own.master_key.is_some());
        assert!(own.has_private_keys, "the private keys stayed in the store");
        assert!(own.device_signed);
    });
}

/// The store key is checked: another key cannot open the stores.
#[test]
fn stores_need_their_key() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let login = harness.server.login().await.expect("development login");
        let (dir, key) = harness.new_store();
        {
            let client = harness.client_in(&dir, &key).await;
            client
                .login_with_token(&login.login_token, &login.device_id)
                .await
                .expect("log in");
            client.sync_once(Duration::ZERO).await.expect("sync");
        }
        let config = MatrixConfig::new(harness.server.homeserver_url(), &dir);
        assert!(MatrixClient::new(config, &[7u8; 32]).await.is_err());
    });
}

/// Declining an invite: the room shows up as invited, and leaving it is
/// the account's own last event there.
#[test]
fn declining_an_invite() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let alice = harness.new_account().await;
        let bob = harness.new_account().await;
        let request = usir_types::matrix::CreateRoom {
            invite: vec![bob.user_id.clone()],
            ..Default::default()
        };
        let room = alice.matrix.create_room(request).await.expect("create room");
        let inviter = sync_until(&harness, &bob, "the invite", |item| match item {
            SyncItem::Invited { room_id, inviter } if *room_id == room => Some(inviter.clone()),
            _ => None,
        })
        .await;
        assert_eq!(inviter, Some(alice.user_id.clone()));
        bob.matrix.leave(&room).await.expect("decline");
        sync_until(&harness, &bob, "the own leave", |item| match item {
            SyncItem::Timeline(event)
                if event.room_id == room
                    && event.event_type == "m.room.member"
                    && event.state_key.as_deref() == Some(bob.user_id.as_str())
                    && event.content["membership"] == "leave" =>
            {
                Some(())
            }
            _ => None,
        })
        .await;
    });
}

/// Profile fields of an account on another server: `hs2.usir.test` asks
/// the account's own server over federation.
#[test]
fn profile_fields_across_servers() {
    usir_testkit::block_on(async {
        let first = SynapseHarness::new();
        let second = SynapseHarness::on(DevServer::second_from_env());
        let alice = first.new_account().await;
        let bob = second.new_account().await;
        let field = "org.usir.test.profile";
        let value = serde_json::json!({ "v": 1, "text": "跨服务器" });
        alice
            .matrix
            .set_profile_field(field, Some(value.clone()))
            .await
            .expect("write a profile field");
        let read = bob
            .matrix
            .profile_field(&alice.user_id, field)
            .await
            .expect("read it from the other server");
        assert_eq!(read, Some(value));
        let unset = bob
            .matrix
            .profile_field(&alice.user_id, "org.usir.test.unset")
            .await
            .expect("read a field that is not set");
        assert_eq!(unset, None);
    });
}
