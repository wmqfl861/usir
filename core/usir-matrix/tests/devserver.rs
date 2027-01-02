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

use std::cell::Cell;
use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::iter;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use futures::{FutureExt, StreamExt};
use hkdf::Hkdf;
use hkdf::hmac::{Hmac, KeyInit, Mac};
use matrix_sdk::ruma::api::client::keys::{claim_keys, get_keys};
use matrix_sdk::ruma::api::client::to_device::send_event_to_device;
use matrix_sdk::ruma::events::EventContentFromType;
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::events::secret_storage::key::SecretStorageKeyEventContent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{DeviceId as RumaDeviceId, OwnedDeviceId, OwnedRoomId, OwnedUserId, TransactionId};
use matrix_sdk::{SqliteCryptoStore, SqliteStoreConfig};
use matrix_sdk_base::crypto::secret_storage::SecretStorageKey;
use matrix_sdk_base::crypto::store::types::{BackupDecryptionKey, Changes, SecretsInboxItem};
use matrix_sdk_base::crypto::store::{DynCryptoStore, IntoCryptoStore};
use matrix_sdk_base::crypto::vodozemac::{Curve25519PublicKey, Curve25519SecretKey};
use matrix_sdk_base::crypto::{CollectStrategy, EncryptionSettings, LocalTrust, OlmMachine, OlmMachineBuilder};
use serde_json::{Value, json};
use sha2::Sha256;
use usir_matrix::{MatrixClient, MatrixConfig};
use usir_testkit::clock::ManualClock;
use usir_testkit::devlogin::{DevClock, DevLogin, DevServer, GoogleAccount};
use usir_testkit::matrix::TIMELINE_LIMIT;
use usir_testkit::matrix::conformance::{
    KeyBackupVersion, MatrixHarness, TestAccount, shared_encrypted_room, sync_until,
};
use usir_types::clock::timeout;
use usir_types::crypto::{CrossSigningReset, OldKeyBackups, ReauthCredential, RecoveryOutcome, RecoverySecret};
use usir_types::matrix::{
    CreateRoom, DeviceInfo, EventEncryption, KeyRule, RoomEvent, Session, StateEvent, SyncItem, TimelineGap, codes,
};
use usir_types::push::PushRuleKind;
use usir_types::{
    Clock, CryptoGateway, DeviceId, ErrorKind, EventId, MatrixGateway, RoomId, SecretBytes, Timestamp, UserId,
    UsirError, canonical_json,
};

#[path = "devserver/push.rs"]
mod push;
#[path = "devserver/reader.rs"]
mod reader;
#[path = "devserver/watch.rs"]
mod watch;

/// The directory and the key of a client's stores.
type Store = (PathBuf, [u8; 32]);

/// The rule for a room of a community in the tests that are not about its
/// space: the room is its own.
fn its_own_space(room: &RoomId) -> KeyRule {
    KeyRule::Community { space: room.clone() }
}

/// The clock of the devices: the real one, on which the server is, and the
/// time that a test let pass on top.
#[derive(Default)]
struct PassingClock {
    /// In milliseconds.
    passed: AtomicU64,
}

#[async_trait]
impl Clock for PassingClock {
    fn now(&self) -> Timestamp {
        DevClock.now() + Duration::from_millis(self.passed.load(Ordering::SeqCst))
    }

    async fn sleep(&self, duration: Duration) {
        DevClock.sleep(duration).await;
    }
}

struct SynapseHarness {
    server: DevServer,
    clock: Arc<PassingClock>,
    dir: tempfile::TempDir,
    next: AtomicU64,
    /// Where each device keeps its stores, for a restart.
    stores: Mutex<HashMap<DeviceId, Store>>,
    /// The accounts of `new_reauth_account`, for their second verifications.
    google: Mutex<HashMap<UserId, GoogleAccount>>,
    /// The ways to the server of the accounts of `new_deceivable_account`.
    gateways: Mutex<HashMap<UserId, Gateway>>,
}

impl SynapseHarness {
    fn new() -> Self {
        Self::on(DevServer::from_env())
    }

    fn on(server: DevServer) -> Self {
        Self {
            server,
            clock: Arc::default(),
            dir: tempfile::tempdir().expect("temporary directory"),
            next: AtomicU64::new(0),
            stores: Mutex::default(),
            google: Mutex::default(),
            gateways: Mutex::default(),
        }
    }

    /// A client of the server at `homeserver_url` whose stores live in
    /// `store_dir`, on the clock of this run. A sync brings as much of a room
    /// as in the fake.
    async fn open_client(&self, homeserver_url: &str, store_dir: &Path, store_key: &[u8; 32]) -> MatrixClient {
        let mut config = MatrixConfig::new(homeserver_url, store_dir).with_clock(self.clock.clone());
        config.timeline_limit = u16::try_from(TIMELINE_LIMIT).expect("a few events");
        MatrixClient::new(config, store_key).await.expect("open the client")
    }

    /// Such a client that goes to the server itself.
    async fn client_in(&self, store_dir: &Path, store_key: &[u8; 32]) -> MatrixClient {
        self.open_client(self.server.homeserver_url(), store_dir, store_key)
            .await
    }

    /// Where the devices of `user` reach the server: at the account's
    /// [`Gateway`], if it has one.
    fn homeserver_of(&self, user: &UserId) -> String {
        let gateways = self.gateways.lock().expect("the gateways");
        let gateway = gateways.get(user).map(|gateway| gateway.url.clone());
        gateway.unwrap_or_else(|| self.server.homeserver_url().to_owned())
    }

    /// The server behind the [`Gateway`] of `account`, one of
    /// `new_deceivable_account`, tells these `lies` from now on.
    fn tell_lies(&self, account: &TestAccount, lies: Lies) {
        let gateways = self.gateways.lock().expect("the gateways");
        let gateway = gateways.get(&account.user_id).expect("an account to lie to");
        *gateway.state.lies.lock().expect("the lies") = lies;
    }

    /// A client of a new device logged in with `login`.
    async fn logged_in(&self, login: &DevLogin) -> TestAccount {
        let (dir, key) = self.new_store();
        let homeserver = self.homeserver_of(&login.user_id);
        let client = self.open_client(&homeserver, &dir, &key).await;
        let session = client
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .expect("log in");
        assert_eq!(session.device_id, login.device_id, "the device of the login result");
        self.stores
            .lock()
            .expect("the stores")
            .insert(session.device_id, (dir, key));
        TestAccount::new(Arc::new(client))
    }

    /// The first login of a new account that can pass second verifications.
    async fn google_login(&self) -> DevLogin {
        let (google, login) = self
            .server
            .google_login()
            .await
            .expect("registration with the Google stand-in of the development environment");
        let mut accounts = self.google.lock().expect("the accounts");
        accounts.insert(login.user_id.clone(), google);
        login
    }

    /// A new account behind a [`Gateway`], which does `uploads` with the
    /// requests whose first line has `upload`.
    async fn new_account_behind(&self, upload: &'static str, uploads: Uploads) -> TestAccount {
        let login = self.google_login().await;
        self.put_behind(&login.user_id, upload, uploads);
        self.logged_in(&login).await
    }

    /// The devices of `user` that log in from now on are behind such a
    /// [`Gateway`].
    fn put_behind(&self, user: &UserId, upload: &'static str, uploads: Uploads) {
        let gateway = Gateway::to(self.server.homeserver_url(), upload, uploads);
        let mut gateways = self.gateways.lock().expect("the gateways");
        gateways.insert(user.clone(), gateway);
    }

    /// The [`Gateway`] of `account` does `uploads` from now on.
    fn tell(&self, account: &TestAccount, uploads: Uploads) {
        let gateways = self.gateways.lock().expect("the gateways");
        gateways.get(&account.user_id).expect("its gateway").tell(uploads);
    }

    /// What `account`, one of [`Self::google_login`], verifies with.
    fn google_account(&self, account: &TestAccount) -> GoogleAccount {
        let accounts = self.google.lock().expect("the accounts");
        let google = accounts.get(&account.user_id).cloned();
        google.expect("an account of new_reauth_account")
    }

    fn store_of(&self, account: &TestAccount) -> Store {
        let stores = self.stores.lock().expect("the stores");
        stores.get(&account.device_id()).cloned().expect("a device of this run")
    }

    /// The device of `session`, whose stores are `store`.
    async fn open_again(&self, (dir, key): Store, session: Session) -> TestAccount {
        let homeserver = self.homeserver_of(&session.user_id);
        let client = self.open_client(&homeserver, &dir, &key).await;
        client.restore_session(session).await.expect("restore the session");
        TestAccount::new(Arc::new(client))
    }

    /// A second look at the crypto store that the device of `account` has
    /// open, by itself and as a crypto machine.
    async fn crypto_store(&self, account: &TestAccount) -> (Arc<DynCryptoStore>, OlmMachine) {
        let (dir, key) = self.store_of(account);
        let config = SqliteStoreConfig::new(&dir).key(Some(&key));
        let store = SqliteCryptoStore::open_with_config(&config).await;
        let store = store.expect("open the crypto store").into_crypto_store();
        let user: OwnedUserId = account.user_id.as_str().try_into().expect("a user ID");
        let machine = OlmMachineBuilder::new(&user, account.device_id().as_str().into())
            .with_crypto_store(Arc::clone(&store))
            .build()
            .await;
        (store, machine.expect("open the crypto machine"))
    }

    /// The to-device messages that wait for `receiver` on the server.
    async fn waiting_to_device(&self, receiver: &TestAccount) -> Vec<Value> {
        let token = receiver.matrix.session().expect("session").access_token;
        // A sync without `since` acknowledges nothing, so the messages stay
        // for the receiver's own sync. The filter leaves out the rooms.
        let filter = r#"{"room":{"rooms":[]},"presence":{"types":[]},"account_data":{"types":[]}}"#;
        let path = format!("/_matrix/client/v3/sync?timeout=0&filter={}", encode(filter));
        let sync = self.server.get_json(&path, &token).await.expect("raw sync");
        sync["to_device"]["events"].as_array().cloned().unwrap_or_default()
    }

    /// The server's copy of `event` in `room`, as `reader` fetches it.
    async fn stored_event(&self, reader: &TestAccount, room: &RoomId, event: &EventId) -> Value {
        let token = reader.matrix.session().expect("session").access_token;
        let path = format!(
            "/_matrix/client/v3/rooms/{}/event/{}",
            encode(room.as_str()),
            encode(event.as_str())
        );
        let stored = self.server.get_json(&path, &token).await;
        stored.expect("fetch the event from the server")
    }

    fn new_store(&self) -> Store {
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
        let login = self.google_login().await;
        self.logged_in(&login).await
    }

    // The answer to the login names the address of the server itself, to
    // which the client must not go.
    async fn new_deceivable_account(&self) -> TestAccount {
        self.new_account_behind("/room_keys/keys", Uploads::PassOn).await
    }

    async fn reauth_credential(&self, account: &TestAccount, uia_session: &str) -> ReauthCredential {
        let credential = self
            .server
            .google_reauth(&self.google_account(account), uia_session)
            .await
            .expect("a second verification by Google");
        ReauthCredential::new(credential)
    }

    async fn shown_identity(&self, account: &TestAccount) -> Value {
        let token = account.matrix.session().expect("session").access_token;
        let user = account.user_id.as_str();
        let asked = json!({ "device_keys": { user: [] } });
        let shown = DevServer::new(self.homeserver_of(&account.user_id))
            .post_json("/_matrix/client/v3/keys/query", &token, &asked)
            .await
            .expect("ask for the keys of the account");
        let mut identity = json!({});
        for list in IDENTITY_KEYS {
            let key = &shown[list][user];
            assert!(key.is_object(), "the account has cross-signing: {list}");
            identity[list] = key.clone();
        }
        identity
    }

    async fn show_identity(&self, account: &TestAccount, identity: &Value) {
        let identity = Some((account.user_id.clone(), identity.clone()));
        let lies = Lies {
            identity,
            ..Lies::default()
        };
        self.tell_lies(account, lies);
    }

    async fn show_creation(&self, account: &TestAccount, room: &RoomId, creator: &UserId) {
        let creation = Some((room.clone(), creator.clone()));
        let lies = Lies {
            creation,
            ..Lies::default()
        };
        self.tell_lies(account, lies);
    }

    fn pass(&self, duration: Duration) {
        let millis = u64::try_from(duration.as_millis()).expect("a short time");
        self.clock.passed.fetch_add(millis, Ordering::SeqCst);
    }

    async fn delete_room(&self, member: &TestAccount, room: &RoomId) {
        let token = member.matrix.session().expect("session").access_token;
        self.server.delete_room(room, &token).await.expect("delete the room");
    }

    async fn refused_gap(&self) -> TimelineGap {
        TimelineGap::new(r#"{"from":"nonsense","to":null}"#)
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
        self.logged_in(&login).await
    }

    async fn reopen(&self, account: TestAccount) -> TestAccount {
        let store = self.store_of(&account);
        let session = account.matrix.session().expect("session");
        drop(account);
        self.open_again(store, session).await
    }

    async fn mend(&self, account: TestAccount) -> TestAccount {
        let store = self.store_of(&account);
        let session = account.matrix.session().expect("session");
        drop(account);
        usir_matrix::mend(&store.0).expect("its keys are there");
        self.open_again(store, session).await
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

    async fn switch_push_rule_off(&self, account: &TestAccount, kind: PushRuleKind, id: &str) {
        let token = account.matrix.session().expect("session").access_token;
        let kind = match kind {
            PushRuleKind::Override => "override",
            PushRuleKind::Room => "room",
            PushRuleKind::Underride => "underride",
        };
        let path = format!("/_matrix/client/v3/pushrules/global/{kind}/{}/enabled", encode(id));
        self.server
            .put_json(&path, &token, &json!({ "enabled": false }))
            .await
            .expect("switch the push rule off");
    }

    async fn write_secret(
        &self,
        account: &TestAccount,
        key_id: &str,
        recovery: &RecoverySecret,
        name: &str,
        text: &str,
    ) {
        let RecoverySecret::Key(recovery) = recovery else {
            panic!("the cases write secrets under recovery keys only");
        };
        let event_type = format!("m.secret_storage.key.{key_id}");
        let description = self.account_data(account, &event_type).await.expect("the key");
        let description = serde_json::value::to_raw_value(&description).expect("JSON");
        let description = SecretStorageKeyEventContent::from_parts(&event_type, &description);
        let description = description.expect("a description of a key");
        let key = SecretStorageKey::from_account_data(recovery.expose(), description).expect("open the key");
        let copy = key.encrypt(text.as_bytes().to_vec(), &SecretName::from(name));
        let mut content = self
            .account_data(account, name)
            .await
            .unwrap_or_else(|| json!({ "encrypted": {} }));
        content["encrypted"][key_id] = serde_json::to_value(copy).expect("an encrypted secret");
        self.put_account_data(account, name, content).await;
    }

    async fn key_backup(&self, account: &TestAccount, version: Option<&str>) -> Option<KeyBackupVersion> {
        let token = account.matrix.session().expect("session").access_token;
        let path = match version {
            None => "/_matrix/client/v3/room_keys/version".to_owned(),
            Some(version) => key_backup_path(version),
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
        self.server
            .delete_json(&key_backup_path(version), &token)
            .await
            .expect("delete the key backup version");
    }

    async fn swap_backup_key(&self, account: &TestAccount, version: &str) {
        let token = account.matrix.session().expect("session").access_token;
        let path = key_backup_path(version);
        let mut info = self.server.get_json(&path, &token).await.expect("read the version");
        let other = Curve25519PublicKey::from(&Curve25519SecretKey::new());
        info["auth_data"]["public_key"] = json!(other.to_base64());
        let body = json!({ "algorithm": info["algorithm"], "auth_data": info["auth_data"] });
        self.server
            .put_json(&path, &token, &body)
            .await
            .expect("change the version");
    }

    async fn session_of(&self, account: &TestAccount, room: &RoomId, event: &EventId) -> String {
        let stored = self.stored_event(account, room, event).await;
        let session = stored["content"]["session_id"].as_str();
        session.expect("an encrypted event").to_owned()
    }

    async fn opens(&self, account: &TestAccount, room: &RoomId, event: &EventId, key: &SecretBytes) -> bool {
        let stored = self.stored_event(account, room, event).await;
        let ciphertext = stored["content"]["ciphertext"].as_str().expect("an encrypted event");
        opens(ciphertext, key.expose())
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

    async fn replay_message(&self, sender: &TestAccount, room: &RoomId, event: &EventId) -> EventId {
        let stored = self.stored_event(sender, room, event).await;
        assert_eq!(stored["type"], "m.room.encrypted");
        let token = sender.matrix.session().expect("session").access_token;
        send_encrypted(&self.server, &token, room, &stored["content"]).await
    }

    fn sync_timeout(&self) -> Duration {
        Duration::from_millis(500)
    }

    fn max_syncs(&self) -> usize {
        20
    }

    async fn check_room_event_encrypted(&self, reader: &TestAccount, room: &RoomId, event: &EventId, plaintext: &str) {
        let stored = self.stored_event(reader, room, event).await;
        assert_eq!(
            stored["type"], "m.room.encrypted",
            "the server stores the event in the clear"
        );
        assert_eq!(stored["content"]["algorithm"], "m.megolm.v1.aes-sha2");
        assert!(stored["content"]["ciphertext"].is_string());
        assert!(!stored.to_string().contains(plaintext), "the server has the plaintext");
    }

    async fn check_to_device_encrypted(&self, receiver: &TestAccount, event_type: &str, plaintext: &str) {
        let events = self.waiting_to_device(receiver).await;
        assert!(!events.is_empty(), "no to-device message is waiting for the receiver");
        for event in &events {
            assert_eq!(event["type"], "m.room.encrypted", "a to-device message in the clear");
        }
        let waiting = Value::from(events).to_string();
        assert!(!waiting.contains(event_type), "the server sees the event type");
        assert!(!waiting.contains(plaintext), "the server has the plaintext");
    }

    async fn check_no_to_device_from(&self, receiver: &TestAccount, senders: &[&TestAccount]) {
        for event in &self.waiting_to_device(receiver).await {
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

/// Whether `key` opens the Megolm message `ciphertext`, as the server tries
/// the key of a reported one (C3 `MegolmMessageKey`): Megolm's HKDF expands it
/// to the key of the message's MAC, among others. The MAC is the 8 bytes
/// before the signature of 64, over all that comes before it.
fn opens(ciphertext: &str, key: &[u8]) -> bool {
    let message = STANDARD_NO_PAD.decode(ciphertext).expect("unpadded base64");
    let (signed, _) = message.split_at(message.len() - 64);
    let (body, tag) = signed.split_at(signed.len() - 8);
    let mut keys = [0; 80];
    Hkdf::<Sha256>::from_prk(key)
        .expect("a key of 32 bytes")
        .expand(b"MEGOLM_KEYS", &mut keys)
        .expect("80 bytes");
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&keys[32..64]).expect("a key");
    mac.update(body);
    mac.finalize().as_bytes()[..8] == *tag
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
        let body = serde_json::to_value(&encrypted.content).expect("content");
        send_encrypted(self.server, &self.token, room, &body).await
    }
}

/// Has the server take the encrypted message `content` for `room`.
async fn send_encrypted(server: &DevServer, token: &str, room: &RoomId, content: &Value) -> EventId {
    let path = format!(
        "/_matrix/client/v3/rooms/{}/send/m.room.encrypted/{}",
        encode(room.as_str()),
        TransactionId::new()
    );
    let sent = server.put_json(&path, token, content).await;
    let sent = sent.expect("send an encrypted message");
    EventId::new(sent["event_id"].as_str().expect("the event ID"))
}

fn account_data_path(account: &TestAccount, event_type: &str) -> String {
    format!(
        "/_matrix/client/v3/user/{}/account_data/{}",
        encode(account.user_id.as_str()),
        encode(event_type)
    )
}

/// Where the server has version `version` of the key backup.
fn key_backup_path(version: &str) -> String {
    format!("/_matrix/client/v3/room_keys/version/{}", encode(version))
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
        let request = CreateRoom {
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

/// What the messages of `room` say that `account` gets once it is there:
/// those of its syncs, and all that they left out.
async fn messages_there(harness: &SynapseHarness, account: &TestAccount, room: &RoomId) -> Vec<Value> {
    let mut items = Vec::new();
    let of_room = |item: &SyncItem| matches!(item, SyncItem::Timeline(event) if event.room_id == *room);
    while !items.iter().any(of_room) {
        items = account.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
    }
    let (mut gap, mut events) = (None, Vec::new());
    for item in items {
        match item {
            SyncItem::Gap { room_id, gap: missing } if room_id == *room => gap = Some(missing),
            SyncItem::Timeline(event) if event.room_id == *room => events.push(event),
            _ => {}
        }
    }
    while let Some(missing) = gap {
        let page = account.matrix.fill_gap(room, &missing, 20).await.expect("fill the gap");
        events.splice(0..0, page.events);
        gap = page.left;
    }
    let messages = events.into_iter().filter(|event| event.event_type == "m.room.message");
    messages.map(|event| event.content["n"].clone()).collect()
}

/// A server that came into a room by way of another one asks that for what was
/// there before, once somebody wants to see it. Whoever joins there after that
/// can go back through all of it as well (#1135).
#[test]
fn nothing_is_left_out_that_the_server_fetched_from_another_one() {
    usir_testkit::block_on(async {
        let there = SynapseHarness::new();
        let here = SynapseHarness::on(DevServer::second_from_env());
        let alice = there.new_account().await;
        let request = CreateRoom {
            encrypted: false,
            initial_state: vec![StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }))],
            ..Default::default()
        };
        let room = alice.matrix.create_room(request).await.expect("create room");
        let rule = alice.matrix.set_key_rule(&room, KeyRule::Unencrypted).await;
        rule.expect("set the rule");
        let all: Vec<Value> = (0..30).map(Value::from).collect();
        for n in &all {
            let content = json!({ "msgtype": "m.text", "body": "message", "n": n });
            let message = alice.matrix.send_message(&room, "m.room.message", content);
            message.await.expect("send a message");
        }

        let via = [there.server.server_name().await.expect("its name")];
        let accounts = [
            here.new_account().await,
            here.new_account().await,
            here.new_account().await,
        ];
        // For the last one the room is new, and its device is not.
        accounts[2].matrix.sync_once(Duration::ZERO).await.expect("sync");
        for (n, account) in accounts.iter().enumerate() {
            account.matrix.join_via(&room, &via).await.expect("join");
            assert_eq!(messages_there(&here, account, &room).await, all, "account {n}");
        }
    });
}

/// Somebody joins while the members are writing, and nobody else of their
/// server is in the room. What was changed there before, that server may hear
/// of only after the join, one change after the other. The device keeps to what
/// is in effect.
#[test]
fn a_join_among_messages_brings_no_outdated_state() {
    usir_testkit::block_on(async {
        let there = SynapseHarness::new();
        let here = SynapseHarness::on(DevServer::second_from_env());
        let (alice, bob) = (there.new_account().await, here.new_account().await);
        let request = CreateRoom {
            encrypted: false,
            initial_state: vec![StateEvent::new("m.room.join_rules", json!({ "join_rule": "public" }))],
            ..Default::default()
        };
        let room = alice.matrix.create_room(request).await.expect("create room");
        let rule = alice.matrix.set_key_rule(&room, KeyRule::Unencrypted).await;
        rule.expect("set the rule");
        let setting = "org.usir.test.setting";
        for n in 1..=3 {
            let change = StateEvent::new(setting, json!({ "v": 1, "n": n }));
            alice.matrix.send_state(&room, change).await.expect("change it");
        }

        // Until he is there, and one more.
        let is_there = Cell::new(false);
        let writes = async {
            let mut is_last = false;
            while !is_last {
                is_last = is_there.get();
                let content = json!({ "msgtype": "m.text", "body": "message", "is_last": is_last });
                let message = alice.matrix.send_message(&room, "m.room.message", content);
                message.await.expect("send a message");
            }
        };
        let reads = async {
            let via = [there.server.server_name().await.expect("its name")];
            bob.matrix.join_via(&room, &via).await.expect("join");
            is_there.set(true);
            let mut setting_now = None;
            sync_until(&here, &bob, "the last message", |item| {
                let (SyncItem::State(event) | SyncItem::Timeline(event)) = item else {
                    return None;
                };
                if event.event_type == setting {
                    setting_now = Some(event.content["n"].clone());
                }
                (event.content["is_last"] == true).then_some(())
            })
            .await;
            setting_now
        };
        let ((), setting_now) = futures::join!(writes, reads);
        assert_eq!(setting_now, Some(json!(3)));
    });
}

/// `account` with cross-signing and secret storage under a new recovery key.
async fn enable_recovery(account: &TestAccount) -> RecoverySecret {
    let crypto = &account.crypto;
    crypto.bootstrap_cross_signing().await.expect("set up cross-signing");
    let key = RecoverySecret::Key(crypto.generate_recovery_key().expect("a recovery key"));
    crypto.enable_recovery(&key).await.expect("enable recovery");
    key
}

/// Whether `account` has an identity that `other` sees, and which has signed
/// all of its devices; the one of `account` must know the same of itself.
async fn is_set_up(account: &TestAccount, other: &TestAccount) -> bool {
    let own = account.crypto.own_cross_signing().await.expect("own cross-signing");
    let seen = other.crypto.fetch_peer_cross_signing(&account.user_id).await;
    let seen = seen.expect("ask the server").master_key;
    assert_eq!(own.master_key, seen, "what the server has");
    let devices = other.matrix.devices(&account.user_id).await.expect("devices");
    let is_signed = seen.is_some() && devices.iter().all(|device| device.signed_by == seen);
    assert_eq!(own.has_private_keys && own.device_signed, is_signed, "{own:?}");
    is_signed
}

/// The set-up of cross-signing goes on where it stopped: matrix-sdk keeps a
/// new identity before the server has it, and from then on takes it for the
/// account's.
#[test]
fn a_set_up_that_stopped_halfway_goes_on() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let bob = harness.new_account().await;
        // The keys of a device that has synced are on the server already,
        // without a signature.
        for (upload, uploads, synced) in [
            ("/keys/device_signing/upload", Uploads::Refuse, false),
            ("/keys/device_signing/upload", Uploads::Refuse, true),
            ("/keys/device_signing/upload", Uploads::LoseAnswer, true),
            ("/keys/signatures/upload", Uploads::Refuse, true),
            ("/keys/signatures/upload", Uploads::LoseAnswer, true),
        ] {
            let what = format!("{upload}, {uploads:?}, {synced}");
            let alice = harness.new_account_behind(upload, uploads).await;
            if synced {
                alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
            }
            let stopped = alice.crypto.bootstrap_cross_signing().await;
            assert!(stopped.expect_err(&what).is_retryable(), "{what}");
            // The app is closed, and what stopped it does so once more.
            let alice = harness.restart(alice).await;
            let is_done = is_set_up(&alice, &bob).await;
            assert_eq!(is_done, upload.contains("signatures") && uploads == Uploads::LoseAnswer);
            let again = alice.crypto.bootstrap_cross_signing().await;
            // What the server has heard of does not go out again.
            assert_eq!(again.is_ok(), uploads == Uploads::LoseAnswer, "{what}: {again:?}");

            harness.tell(&alice, Uploads::PassOn);
            alice.crypto.bootstrap_cross_signing().await.expect(&what);
            assert!(is_set_up(&alice, &bob).await, "{what}");
        }
    });
}

/// The server has taken a new identity, and the app is closed before this
/// device hears of it. It goes on with the same one, without another
/// verification. When the server has not heard of it, nothing has changed.
#[test]
fn a_reset_whose_answer_got_lost_goes_on() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let bob = harness.new_account().await;
        for (uploads, is_taken) in [(Uploads::Refuse, false), (Uploads::LoseAnswer, true)] {
            let what = format!("{uploads:?}");
            let upload = "/keys/device_signing/upload";
            let alice = harness.new_account_behind(upload, Uploads::PassOn).await;
            alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
            alice.crypto.bootstrap_cross_signing().await.expect("an identity");
            let before = alice.crypto.own_cross_signing().await.expect("the identity").master_key;
            let made = alice.crypto.start_cross_signing_reset().await.expect("make the keys");
            let submitted = alice.crypto.submit_cross_signing_reset().await;
            let CrossSigningReset::NeedsReauth { uia_session } = submitted.expect("submit them") else {
                panic!("the account has an identity");
            };
            // The keys are kept for as long as there is no answer.
            let keeps_them = async |alice: &TestAccount| {
                let (store, _) = harness.crypto_store(alice).await;
                let kept = store.get_custom_value("org.usir.cross_signing_reset").await;
                kept.expect("read the store").is_some()
            };
            assert!(!keeps_them(&alice).await, "{what}: asked for a verification");
            let nobody = ReauthCredential::new("not a credential".to_owned());
            let refused = alice.crypto.finish_cross_signing_reset(&nobody).await;
            assert_eq!(refused.expect_err(&what).code, codes::REAUTH_REFUSED, "{what}");
            assert!(!keeps_them(&alice).await, "{what}: refused");
            let credential = harness.reauth_credential(&alice, &uia_session).await;
            harness.tell(&alice, uploads);
            let lost = alice.crypto.finish_cross_signing_reset(&credential).await;
            assert!(lost.expect_err(&what).is_retryable(), "{what}");
            assert!(keeps_them(&alice).await, "{what}: no answer");
            harness.tell(&alice, Uploads::PassOn);

            let alice = harness.restart(alice).await;
            let own = alice.crypto.own_cross_signing().await.expect("the identity");
            assert_eq!(own.has_private_keys, !is_taken, "{what}");
            let again = alice.crypto.submit_cross_signing_reset().await;
            let now = if is_taken {
                assert_eq!(again, Ok(CrossSigningReset::Done));
                Some(made)
            } else {
                let refused = again.expect_err(&what).code;
                assert_eq!(refused, codes::CROSS_SIGNING_RESET_NOT_STARTED);
                before
            };
            assert!(is_set_up(&alice, &bob).await, "{what}");
            assert_eq!(alice.crypto.held_master_key().await, Ok(now), "{what}");
            assert_eq!(keeps_them(&alice).await, !is_taken, "{what}: in the end");
        }
    });
}

/// A new phone that took the private keys, and stopped before the server had
/// its signature, signs itself the next time. For that it needs no recovery
/// key, which only the user has. The server takes an identity that comes from
/// another device than the first for a new one, so uploading it once more
/// would not do.
#[test]
fn a_recovery_that_stopped_before_the_signature_goes_on() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let bob = harness.new_account().await;
        for uploads in [Uploads::Refuse, Uploads::LoseAnswer] {
            let alice = harness.new_account().await;
            let key = enable_recovery(&alice).await;
            harness.put_behind(&alice.user_id, "/keys/signatures/upload", uploads);
            let phone = harness.new_device(&alice).await;
            phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
            let stopped = phone.crypto.recover(&key).await;
            assert!(stopped.expect_err("no answer").is_retryable(), "{uploads:?}");
            let phone = harness.restart(phone).await;
            assert_eq!(is_set_up(&phone, &bob).await, uploads == Uploads::LoseAnswer);

            harness.tell(&phone, Uploads::PassOn);
            phone.crypto.bootstrap_cross_signing().await.expect("sign the phone");
            assert!(is_set_up(&phone, &bob).await, "{uploads:?}");
            assert_eq!(
                phone.crypto.own_cross_signing().await,
                alice.crypto.own_cross_signing().await
            );
        }
    });
}

/// Whose message it is shows once the server has answered who the sender is:
/// this device hears of the room key then, and the message it has is enough.
#[test]
fn senders_are_named_once_the_server_answers() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let alice = harness.new_account().await;
        let bob = harness.new_account_behind("/keys/query", Uploads::PassOn).await;
        for account in [&alice, &bob] {
            let set_up = account.crypto.bootstrap_cross_signing().await;
            set_up.expect("set up cross-signing");
        }
        let room = alice.matrix.create_room(CreateRoom {
            invite: vec![bob.user_id.clone()],
            ..CreateRoom::default()
        });
        let room = room.await.expect("create a room");
        alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
        let rule = alice.matrix.set_key_rule(&room, its_own_space(&room)).await;
        rule.expect("set the key rule");

        harness.tell(&bob, Uploads::Refuse);
        let is_invite = |item: &SyncItem| matches!(item, SyncItem::Invited { room_id, .. } if *room_id == room);
        sync_until(&harness, &bob, "the invite", |item| is_invite(item).then_some(())).await;
        bob.matrix.join(&room).await.expect("join");
        let joins = |item: &SyncItem| match item {
            SyncItem::Timeline(event) => event.state_key.as_deref() == Some(bob.user_id.as_str()),
            _ => false,
        };
        sync_until(&harness, &alice, "the join", |item| joins(item).then_some(())).await;
        let content = json!({ "msgtype": "m.text", "body": "from whom?" });
        let sent = alice.matrix.send_message(&room, "m.room.message", content).await;
        let sent = sent.expect("send a message");
        let read = sync_until(&harness, &bob, "the message", |item| match item {
            SyncItem::Timeline(event) if event.event_id == sent => Some(event.clone()),
            _ => None,
        })
        .await;
        assert_eq!(read.content["body"], "from whom?");
        let EventEncryption::Decrypted {
            sender_master_key: None,
            room_key,
            ..
        } = &read.encryption
        else {
            panic!("{read:?}")
        };

        let mut keys = bob.matrix.room_keys();
        harness.tell(&bob, Uploads::PassOn);
        assert_eq!(bob.matrix.look_again(&read).await, Ok(read.clone()));
        let named = (room.clone(), room_key.clone());
        let mut is_named = false;
        for _ in 0..harness.max_syncs() {
            bob.matrix.sync_once(Duration::ZERO).await.expect("sync");
            while let Some(Some(some)) = keys.next().now_or_never() {
                is_named |= some.contains(&named);
            }
            if is_named {
                break;
            }
        }
        assert!(is_named, "nobody hears of the key");
        let now = bob.matrix.look_again(&read).await.expect("look again");
        let alices = alice
            .crypto
            .own_cross_signing()
            .await
            .expect("cross-signing")
            .master_key;
        assert!(alices.is_some());
        match &now.encryption {
            EventEncryption::Decrypted { sender_master_key, .. } => assert_eq!(*sender_master_key, alices),
            other => panic!("{other:?}"),
        }
        assert_eq!(now.content, read.content);
        assert_eq!(bob.matrix.event(&room, &sent).await, Ok(now));
    });
}

/// Rounds of syncs that a room key request and its answer get.
const REQUEST_ROUNDS: usize = 6;

/// A phone of the account that misses a room key asks the others for it, and
/// one that has it answers a phone that the account signed. Not while a key
/// rotation pauses it, also after a restart: whoever has the old seed can
/// have a phone signed (C7 `identity.md`, "停下的几件事").
#[test]
fn a_pause_answers_no_room_key_requests() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let alice = harness.new_account().await;
        let key = enable_recovery(&alice).await;
        let room = alice.matrix.create_room(CreateRoom::default()).await;
        let room = room.expect("create a room");
        alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
        let rule = alice.matrix.set_key_rule(&room, its_own_space(&room)).await;
        rule.expect("set the key rule");
        let content = json!({ "msgtype": "m.text", "body": "from before the phones" });
        let sent = alice.matrix.send_message(&room, "m.room.message", content).await;
        let sent = sent.expect("send a message");

        // A new phone that the account signed comes across the message, for
        // which it has no key. Answers whether its request came to `alice`,
        // and whether the phone reads the message in the end.
        let asks = async |alice: &TestAccount| {
            let phone = harness.new_device(alice).await;
            phone.crypto.recover(&key).await.expect("recover");
            // `alice` learns that the phone is signed before it asks.
            alice.matrix.sync_once(harness.sync_timeout()).await.expect("sync");
            alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
            let mut asked = false;
            for _ in 0..REQUEST_ROUNDS {
                phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
                let seen = phone.matrix.event(&room, &sent).await.expect("fetch the message");
                if matches!(seen.encryption, EventEncryption::Decrypted { .. }) {
                    return (asked, true);
                }
                let waiting = harness.waiting_to_device(alice).await;
                asked |= waiting.iter().any(|event| event["type"] == "m.room_key_request");
                alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
            }
            (asked, false)
        };
        assert_eq!(asks(&alice).await, (true, true), "without a pause");
        alice.crypto.pause_for_key_rotation().await.expect("pause");
        let alice = harness.restart(alice).await;
        assert_eq!(asks(&alice).await, (true, false), "during the pause");
    });
}

/// What a [`Gateway`] does with an upload of room keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Uploads {
    PassOn,
    /// Nothing, until it is told something else.
    Hold,
    /// Answers that it failed.
    Refuse,
    /// Passes it on, and answers that it failed.
    LoseAnswer,
    /// Answers that another version of the key backup is the current one.
    WrongVersion,
    /// Answers that the server took it, which never hears of it.
    Swallow,
}

/// The lists of an answer to `POST /keys/query` that have the public
/// cross-signing keys of an account.
const IDENTITY_KEYS: [&str; 3] = ["master_keys", "self_signing_keys", "user_signing_keys"];

/// What the server behind a [`Gateway`] says that is not true.
#[derive(Clone, Default)]
struct Lies {
    /// The public cross-signing keys of an account, an answer of
    /// [`MatrixHarness::shown_identity`].
    identity: Option<(UserId, Value)>,
    /// Whoever asks for the first event gets the second one, under the ID of
    /// the first.
    event: Option<(EventId, EventId)>,
    /// Who created a room, in what a sync brings of it.
    creation: Option<(RoomId, UserId)>,
}

/// What a [`Gateway`] makes of an answer of the server.
type Rewrite = Box<dyn FnOnce(&mut Value)>;

/// A way to the development server that passes every request on, except the
/// uploads of room keys, with which it does as it is told, and what gets
/// [`Lies`] for an answer.
struct Gateway {
    url: String,
    state: Arc<GatewayState>,
}

struct GatewayState {
    server: String,
    /// What the first line of a request says when it is such an upload.
    upload: &'static str,
    uploads: Mutex<Uploads>,
    told: Condvar,
    /// How many uploads came that it did not pass on at once.
    caught: AtomicU64,
    lies: Mutex<Lies>,
}

impl Gateway {
    fn to(homeserver_url: &str, upload: &'static str, uploads: Uploads) -> Self {
        let server = homeserver_url.strip_prefix("http://").expect("plain HTTP");
        let state = Arc::new(GatewayState {
            server: server.trim_end_matches('/').to_owned(),
            upload,
            uploads: Mutex::new(uploads),
            told: Condvar::new(),
            caught: AtomicU64::new(0),
            lies: Mutex::default(),
        });
        let listener = TcpListener::bind("127.0.0.1:0").expect("listen");
        let url = format!("http://{}", listener.local_addr().expect("address"));
        let shared = Arc::clone(&state);
        thread::spawn(move || {
            for client in listener.incoming().map_while(Result::ok) {
                let state = Arc::clone(&shared);
                thread::spawn(move || state.answer(client));
            }
        });
        Self { url, state }
    }

    /// From now on it does `uploads`, also with those that it holds.
    fn tell(&self, uploads: Uploads) {
        *self.state.uploads.lock().expect("what to do") = uploads;
        self.state.told.notify_all();
    }

    /// Waits until it has caught an upload.
    async fn catches_one(&self) {
        let caught = async {
            while self.state.caught.load(Ordering::SeqCst) == 0 {
                DevClock.sleep(Duration::from_millis(20)).await;
            }
        };
        let caught = timeout(&DevClock, Duration::from_secs(10), caught).await;
        caught.expect("the upload goes out");
    }
}

/// Sends the response `status` with the JSON body `answer` to `client`.
fn respond(client: &mut TcpStream, status: &str, answer: &Value) -> io::Result<()> {
    let answer = answer.to_string();
    let length = answer.len();
    write!(
        client,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{answer}"
    )
}

impl GatewayState {
    /// Answers the one request of the connection `client`.
    fn answer(&self, mut client: TcpStream) -> io::Result<()> {
        let mut request = BufReader::new(client.try_clone()?);
        let mut head = String::new();
        request.read_line(&mut head)?;
        let is_upload = head.contains(self.upload);
        let rewrite = self.rewrite(&mut head);
        head.push_str("Connection: close\r\n");
        let mut length = 0;
        loop {
            let mut header = String::new();
            if request.read_line(&mut header)? == 0 {
                return Ok(());
            }
            let lower = header.to_ascii_lowercase();
            if let Some(value) = lower.strip_prefix("content-length:") {
                length = value.trim().parse().unwrap_or(0);
            }
            if !lower.starts_with("connection:") && !(rewrite.is_some() && lower.starts_with("accept-encoding:")) {
                head.push_str(&header);
            }
            if header == "\r\n" {
                break;
            }
        }
        let mut body = vec![0; length];
        request.read_exact(&mut body)?;
        let uploads = if is_upload { self.catch() } else { Uploads::PassOn };
        let made_up = match uploads {
            Uploads::PassOn | Uploads::LoseAnswer | Uploads::Hold => None,
            Uploads::Refuse => Some(("502 Bad Gateway", json!({ "errcode": "M_UNKNOWN", "error": "refused" }))),
            Uploads::WrongVersion => Some((
                "403 Forbidden",
                json!({ "errcode": "M_WRONG_ROOM_KEYS_VERSION", "error": "refused", "current_version": "3" }),
            )),
            Uploads::Swallow => Some(("200 OK", json!({ "etag": "1", "count": 1 }))),
        };
        if let Some((status, answer)) = made_up {
            return respond(&mut client, status, &answer);
        }
        let mut server = TcpStream::connect(&self.server)?;
        server.write_all(head.as_bytes())?;
        server.write_all(&body)?;
        if uploads == Uploads::LoseAnswer {
            io::copy(&mut server, &mut io::sink())?;
            let lost = json!({ "errcode": "M_UNKNOWN", "error": "the answer is lost" });
            return respond(&mut client, "502 Bad Gateway", &lost);
        }
        let Some(rewrite) = rewrite else {
            io::copy(&mut server, &mut client)?;
            return Ok(());
        };
        let mut response = String::new();
        server.read_to_string(&mut response)?;
        let (head, answer) = response.split_once("\r\n\r\n").expect("an HTTP response");
        let (_, status) = head
            .lines()
            .next()
            .and_then(|line| line.split_once(' '))
            .expect("a status");
        let mut answer: Value = serde_json::from_str(answer).expect("a JSON answer");
        rewrite(&mut answer);
        respond(&mut client, status, &answer)
    }

    /// What to make of the answer to the request with the first line `line`,
    /// when it gets a lie. Changes the line to ask for what the lie is made
    /// of, and for an answer in one piece.
    fn rewrite(&self, line: &mut String) -> Option<Rewrite> {
        let lies = self.lies.lock().expect("the lies").clone();
        let in_one_piece = |line: &str| line.replace("HTTP/1.1", "HTTP/1.0");
        if let Some((user, identity)) = lies.identity
            && line.contains("/keys/query")
        {
            *line = in_one_piece(line);
            return Some(Box::new(move |answer| {
                for list in IDENTITY_KEYS {
                    if let Some(key) = answer[list].get_mut(user.as_str()) {
                        *key = identity[list].clone();
                    }
                }
            }));
        }
        if let Some((room, creator)) = lies.creation
            && line.contains("/sync?")
        {
            *line = in_one_piece(line);
            return Some(Box::new(move |answer| {
                let joined = answer.pointer_mut("/rooms/join");
                let Some(room) = joined.and_then(|rooms| rooms.get_mut(room.as_str())) else {
                    return;
                };
                // The state comes under another name when the SDK asks for the
                // one after the timeline.
                for list in room.as_object_mut().into_iter().flat_map(|room| room.values_mut()) {
                    let events = list.get_mut("events").and_then(Value::as_array_mut);
                    for event in events.into_iter().flatten() {
                        if event["type"] == "m.room.create" {
                            event["sender"] = json!(creator.as_str());
                        }
                    }
                }
            }));
        }
        if let Some((asked, instead)) = lies.event
            && line.contains("/event/")
            && line.contains(&asked.as_str()[1..])
        {
            *line = in_one_piece(line).replace(&asked.as_str()[1..], &instead.as_str()[1..]);
            return Some(Box::new(move |answer| answer["event_id"] = json!(asked.as_str())));
        }
        None
    }

    /// What to do with an upload that came, once it is not to be held.
    fn catch(&self) -> Uploads {
        let uploads = self.uploads.lock().expect("what to do");
        if *uploads != Uploads::PassOn {
            self.caught.fetch_add(1, Ordering::SeqCst);
        }
        let told = self.told.wait_while(uploads, |uploads| *uploads == Uploads::Hold);
        *told.expect("what to do")
    }
}

/// A server that never answers the upload of room keys does not hold up a
/// key rotation: the pause has begun before it waits for the upload, and the
/// wait ends by this device's clock.
#[test]
fn a_pause_waits_only_so_long_for_an_upload() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let alice = harness.new_account().await;
        let key = enable_recovery(&alice).await;
        alice.crypto.reset_key_backup(&key).await.expect("a key backup");

        let gateway = Gateway::to(harness.server.homeserver_url(), "/room_keys/keys", Uploads::Hold);
        let clock = Arc::new(ManualClock::new(Timestamp::from_millis(1_800_000_000_000)));
        let session = alice.matrix.session().expect("session");
        let (dir, store_key) = harness.store_of(&alice);
        drop(alice);
        let config = MatrixConfig::new(&gateway.url, &dir).with_clock(clock.clone());
        let alice = MatrixClient::new(config, &store_key).await.expect("open the client");
        alice.restore_session(session).await.expect("restore the session");
        let room = alice.create_room(CreateRoom::default()).await.expect("create a room");
        alice.sync_once(Duration::ZERO).await.expect("sync");
        let rule = alice.set_key_rule(&room, its_own_space(&room)).await;
        rule.expect("set the key rule");
        let content = json!({ "msgtype": "m.text", "body": "before the pause" });
        let sent = alice.send_message(&room, "m.room.message", content).await;
        sent.expect("send a message");
        alice.sync_once(Duration::ZERO).await.expect("sync");
        gateway.catches_one().await;

        let mut pausing = alice.pause_for_key_rotation();
        let waiting = timeout(&DevClock, Duration::from_secs(1), &mut pausing).await;
        assert!(waiting.is_err(), "it waits for the upload");
        assert!(alice.paused_for_key_rotation().expect("the pause"));
        clock.advance(Duration::from_secs(10));
        let paused = timeout(&DevClock, Duration::from_secs(5), pausing).await;
        paused.expect("the wait ends").expect("pause");
    });
}

/// The key of a new key backup takes the place of the one before once the room
/// keys are in there, and at the latest after some seconds of this device's
/// clock: a server that never answers their upload does not hold it up, nor
/// one that refuses it. They get there later. What this device writes meanwhile
/// has room keys that are not in the one before.
#[test]
fn a_new_key_backup_waits_only_so_long_for_its_room_keys() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let alice = harness.new_account().await;
        let key = enable_recovery(&alice).await;
        alice.crypto.reset_key_backup(&key).await.expect("a key backup");
        let room = alice.matrix.create_room(CreateRoom::default()).await;
        let room = room.expect("create a room");
        alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
        let rule = alice.matrix.set_key_rule(&room, its_own_space(&room)).await;
        rule.expect("set the key rule");
        send_text(&alice, &room, "in the first key backup").await;
        let mut room_keys = 1;
        let is_there = async || harness.key_backup(&alice, None).await.expect("the version");
        while is_there().await.count == 0 {
            alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
        }

        let stored = async || harness.account_data(&alice, "m.megolm_backup.v1").await;
        for (upload, uploads) in [
            ("/room_keys/keys?version=2", Uploads::Hold),
            ("/room_keys/keys?version=3", Uploads::Refuse),
        ] {
            let gateway = Gateway::to(harness.server.homeserver_url(), upload, uploads);
            let clock = Arc::new(ManualClock::new(Timestamp::from_millis(1_800_000_000_000)));
            let phone = harness.new_device(&alice).await;
            let session = phone.matrix.session().expect("session");
            let (dir, store_key) = harness.store_of(&phone);
            drop(phone);
            let config = MatrixConfig::new(&gateway.url, &dir).with_clock(clock.clone());
            let phone = MatrixClient::new(config, &store_key).await.expect("open the client");
            phone.restore_session(session).await.expect("restore the session");
            let phone = TestAccount::new(Arc::new(phone));
            phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
            assert_eq!(phone.crypto.recover(&key).await, Ok(RecoveryOutcome::Complete));
            assert_eq!(phone.crypto.restore_room_keys_from_backup().await, Ok(room_keys));
            let rule = phone.matrix.set_key_rule(&room, its_own_space(&room)).await;
            rule.expect("set the key rule");
            let first = send_text(&phone, &room, "in the key backup before").await;
            let second = send_text(&phone, &room, "with the same room key").await;
            let session = harness.session_of(&alice, &room, &first).await;
            assert_eq!(harness.session_of(&alice, &room, &second).await, session);
            room_keys += 1;

            let (before, version) = (stored().await, is_there().await.version);
            let mut resetting = phone.crypto.reset_key_backup(&key);
            if uploads == Uploads::Hold {
                let waiting = timeout(&DevClock, Duration::from_secs(2), &mut resetting).await;
                assert!(waiting.is_err(), "it waits for the upload");
                assert_eq!(stored().await, before);
                let third = send_text(&phone, &room, "while it waits").await;
                assert_ne!(harness.session_of(&alice, &room, &third).await, session);
                room_keys += 1;
                clock.advance(Duration::from_secs(10));
            }
            let reset = timeout(&DevClock, Duration::from_secs(10), resetting).await;
            reset.expect("the wait ends").expect("a new key backup");
            gateway.catches_one().await;
            assert_ne!(stored().await, before);
            let current = is_there().await;
            assert_ne!(current.version, version);
            assert_eq!(current.count, 0, "{uploads:?}");
            gateway.tell(Uploads::PassOn);
            while is_there().await.count < room_keys {
                phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
            }
        }
    });
}

/// A phone at the end of a key rotation, behind a [`Gateway`]: it has a room
/// key from the second message on, the old key backup has it from the first
/// on, and the gateway has caught the upload of the phone's copy to the new
/// one.
struct EndingRotation {
    harness: SynapseHarness,
    /// The device that made the old key backup and has sent both messages.
    alice: TestAccount,
    gateway: Gateway,
    phone: MatrixClient,
    new: RecoverySecret,
    room: RoomId,
    messages: [EventId; 2],
    /// How many room keys the old key backup has.
    sessions: u64,
}

impl EndingRotation {
    async fn behind(uploads: Uploads) -> Self {
        let harness = SynapseHarness::new();
        let alice = harness.new_account().await;
        let old = enable_recovery(&alice).await;
        alice.crypto.reset_key_backup(&old).await.expect("a key backup");
        // Someone else's room: a new device of the creator changes the
        // session of a community's room.
        let request = CreateRoom {
            invite: vec![alice.user_id.clone()],
            ..CreateRoom::default()
        };
        let room = harness.new_account().await.matrix.create_room(request).await;
        let room = room.expect("create a room");
        sync_until(&harness, &alice, "the invite", |item| {
            matches!(item, SyncItem::Invited { room_id, .. } if *room_id == room).then_some(())
        })
        .await;
        alice.matrix.join(&room).await.expect("join");
        while alice.matrix.set_key_rule(&room, its_own_space(&room)).await.is_err() {
            alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
        }
        // matrix-sdk starts new sessions until it has the room's members.
        let first = send_text(&alice, &room, "before the phone").await;
        let mut session = harness.session_of(&alice, &room, &first).await;
        let mut sessions = 1;
        loop {
            alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
            let next = send_text(&alice, &room, "before the phone").await;
            let next = harness.session_of(&alice, &room, &next).await;
            if next == session {
                break;
            }
            session = next;
            sessions += 1;
        }
        while harness.key_backup(&alice, None).await.expect("the version").count < sessions {
            alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
        }

        let phone = harness.new_device(&alice).await;
        phone.crypto.recover(&old).await.expect("recover on the phone");
        let is_signed = async || {
            alice.matrix.sync_once(Duration::ZERO).await.expect("sync");
            let devices = alice.matrix.devices(&alice.user_id).await.expect("the devices");
            let signed = |device: &DeviceInfo| device.device_id == phone.device_id() && device.signed_by.is_some();
            devices.iter().any(signed)
        };
        while !is_signed().await {}
        let second = send_text(&alice, &room, "to the phone too").await;
        phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
        while !reads(phone.matrix.as_ref(), &room, &second).await {
            phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
        }
        assert!(!reads(phone.matrix.as_ref(), &room, &first).await);

        // The second version of a new account.
        let gateway = Gateway::to(harness.server.homeserver_url(), "/room_keys/keys?version=2", uploads);
        let session = phone.matrix.session().expect("session");
        let (dir, store_key) = harness.store_of(&phone);
        drop(phone);
        let config = MatrixConfig::new(&gateway.url, &dir).with_clock(Arc::new(DevClock));
        let phone = MatrixClient::new(config, &store_key).await.expect("open the client");
        phone.restore_session(session).await.expect("restore the session");

        // Without a reset of cross-signing, which the end does not ask about.
        let new = RecoverySecret::Key(phone.generate_recovery_key().expect("a recovery key"));
        let statement = [("seq".to_owned(), canonical_json::Value::Integer(1))];
        let chain = canonical_json::Value::Array(vec![canonical_json::Value::Object(statement.into())]);
        phone.prepare_key_rotation(&old, &new, &chain).await.expect("prepare");
        phone.set_default_recovery_key(&new).await.expect("the new default");
        let master_key = phone.held_master_key().await.expect("the identity");
        let master_key = master_key.expect("its private keys");
        phone
            .store_cross_signing_keys(&new, &master_key)
            .await
            .expect("store the keys");
        phone.reset_key_backup(&new).await.expect("a new key backup");
        phone.sync_once(Duration::ZERO).await.expect("sync");
        gateway.catches_one().await;
        Self {
            harness,
            alice,
            gateway,
            phone,
            new,
            room,
            messages: [first, second],
            sessions,
        }
    }

    /// The rotation `ended`, with `room_keys` restored: the old key backup is
    /// gone, and another phone reads both messages with the new one.
    async fn is_over(&self, ended: Result<OldKeyBackups, UsirError>, room_keys: u64) {
        let left = Vec::new();
        assert_eq!(
            ended.expect("end the rotation"),
            OldKeyBackups::Restored { room_keys, left }
        );
        assert_eq!(self.harness.key_backup(&self.alice, Some("1")).await, None);
        let next = self.harness.new_device(&self.alice).await;
        next.matrix.sync_once(Duration::ZERO).await.expect("sync");
        next.crypto.recover(&self.new).await.expect("recover on the next phone");
        let restored = next.crypto.restore_room_keys_from_backup().await;
        assert_eq!(restored.expect("restore the room keys"), self.sessions);
        for message in &self.messages {
            assert!(reads(next.matrix.as_ref(), &self.room, message).await);
        }
    }
}

async fn send_text(sender: &TestAccount, room: &RoomId, body: &str) -> EventId {
    let content = json!({ "msgtype": "m.text", "body": body });
    let sent = sender.matrix.send_message(room, "m.room.message", content).await;
    sent.expect("send a message")
}

/// Whether `reader` has the room key of `message`.
async fn reads(reader: &dyn MatrixGateway, room: &RoomId, message: &EventId) -> bool {
    let seen = reader.event(room, message).await.expect("fetch the message");
    matches!(seen.encryption, EventEncryption::Decrypted { .. })
}

/// The end of a key rotation restores a room key from its first message on
/// while the upload of the later copy is under way: the server gets the
/// restored one too before the old key backup goes.
#[test]
fn a_rotation_ends_while_an_upload_is_under_way() {
    usir_testkit::block_on(async {
        let ending = EndingRotation::behind(Uploads::Hold).await;
        let restored = async {
            while !reads(&ending.phone, &ending.room, &ending.messages[0]).await {
                DevClock.sleep(Duration::from_millis(50)).await;
            }
            ending.gateway.tell(Uploads::PassOn);
        };
        let (ended, ()) = futures::join!(ending.phone.finish_key_rotation(&ending.new), restored);
        ending.is_over(ended, ending.sessions).await;
    });
}

/// The same after that upload failed: matrix-sdk keeps it and sends it once
/// more, as it was.
#[test]
fn a_rotation_ends_after_an_upload_failed() {
    usir_testkit::block_on(async {
        let ending = EndingRotation::behind(Uploads::Refuse).await;
        ending.gateway.tell(Uploads::PassOn);
        let ended = ending.phone.finish_key_rotation(&ending.new).await;
        ending.is_over(ended, ending.sessions).await;
    });
}

/// The old key backup stays until the server shows the restored room keys in
/// the new one, whatever it answered to the uploads.
#[test]
fn a_rotation_does_not_end_while_the_server_loses_uploads() {
    usir_testkit::block_on(async {
        let ending = EndingRotation::behind(Uploads::Swallow).await;
        let refused = ending.phone.finish_key_rotation(&ending.new).await;
        let refused = refused.expect_err("the server does not have the room key");
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::Unavailable, codes::SECRET_NOT_KEPT)
        );
        let old = ending.harness.key_backup(&ending.alice, Some("1")).await;
        assert_eq!(old.map(|backup| backup.count), Some(ending.sessions));
        ending.gateway.tell(Uploads::PassOn);
        let ended = ending.phone.finish_key_rotation(&ending.new).await;
        // The first try restored it on the phone.
        ending.is_over(ended, 0).await;
    });
}

/// Once the server has refused an upload because another version of the key
/// backup was the current one, matrix-sdk uploads nothing any more, although
/// the phone holds the key of the current version. The end of a key rotation
/// says so, and the old key backup stays; with the keys taken again it goes
/// ahead.
#[test]
fn a_rotation_does_not_end_once_the_upload_has_stopped() {
    usir_testkit::block_on(async {
        let ending = EndingRotation::behind(Uploads::WrongVersion).await;
        ending.gateway.tell(Uploads::PassOn);
        let refused = ending.phone.finish_key_rotation(&ending.new).await;
        let refused = refused.expect_err("the phone uploads nothing");
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::Conflict, codes::BACKUP_UPLOAD_STOPPED)
        );
        let old = ending.harness.key_backup(&ending.alice, Some("1")).await;
        assert_eq!(old.map(|backup| backup.count), Some(ending.sessions));
        let outcome = ending.phone.recover(&ending.new).await.expect("recover again");
        assert_eq!(outcome, RecoveryOutcome::Complete);
        let ended = ending.phone.finish_key_rotation(&ending.new).await;
        // The first try restored it on the phone.
        ending.is_over(ended, 0).await;
    });
}

/// A server that wants to read a message nobody reported answers with that
/// one when the app asks for the reported message, whose key it is about to
/// get. The phone decrypts what it got and sees that it is another message.
#[test]
fn swapped_messages_give_no_key() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let phone = harness.new_deceivable_account().await;
        phone
            .crypto
            .bootstrap_cross_signing()
            .await
            .expect("set up cross-signing");
        let room = phone.matrix.create_room(CreateRoom::default()).await;
        let room = room.expect("create a room");
        phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
        let rule = phone.matrix.set_key_rule(&room, its_own_space(&room)).await;
        rule.expect("set the key rule");
        let reported = send_text(&phone, &room, "the reported message").await;
        let private = send_text(&phone, &room, "nobody reports this").await;
        let shown = phone.matrix.event(&room, &reported).await.expect("the message");
        let is_shown = |copy: &RoomEvent| copy.sender == shown.sender && copy.content == shown.content;
        let ask = async || {
            let events = std::slice::from_ref(&reported);
            phone.crypto.message_keys(&room, events, &is_shown).await
        };
        let honest = ask().await.expect("the key of the message");
        assert!(harness.opens(&phone, &room, &reported, &honest[0].key).await);

        let event = Some((reported.clone(), private));
        let lies = Lies {
            event,
            ..Lies::default()
        };
        harness.tell_lies(&phone, lies);
        let refused = ask().await.expect_err("another message");
        assert_eq!(
            (refused.kind, refused.code.as_str()),
            (ErrorKind::Conflict, codes::EVENT_NOT_AS_SHOWN)
        );
        harness.tell_lies(&phone, Lies::default());
        assert_eq!(ask().await.expect("the key of the message"), honest);
    });
}

/// A report of a message in a direct chat, sent as the app sends it to its own
/// server (`submitReport` of C3, ADR 0003). With the key that
/// [`CryptoGateway::message_keys`] gives, the module opens the server's copy
/// of that message, and nothing else: the next message of the same session,
/// which a key of the session would open as well, stays closed to it.
#[test]
fn a_report_opens_the_reported_message_only() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let (alice, bob, room) = shared_encrypted_room(&harness).await;
        let reported = send_text(&alice, &room, "the reported message").await;
        let private = send_text(&alice, &room, "nobody reports this").await;
        let session = harness.session_of(&bob, &room, &reported).await;
        assert_eq!(harness.session_of(&bob, &room, &private).await, session);
        let shown = sync_until(&harness, &bob, "the message", |item| match item {
            SyncItem::Timeline(event) if event.event_id == reported => Some(event.clone()),
            _ => None,
        })
        .await;
        let is_shown = |copy: &RoomEvent| copy.sender == shown.sender && copy.content == shown.content;
        let events = std::slice::from_ref(&reported);
        let keys = bob.crypto.message_keys(&room, events, &is_shown).await;
        let keys = keys.expect("the key of the message");
        let key = URL_SAFE_NO_PAD.encode(keys[0].key.expose());

        let token = bob.matrix.session().expect("session").access_token;
        let report = json!({
            "v": 1,
            "target": { "kind": "dm", "room_id": room.as_str(), "user_id": alice.user_id.as_str() },
            "reason": "harassment",
            "evidence": [{
                "type": "megolm",
                "room_id": room.as_str(),
                "events": [
                    { "event_id": reported.as_str(), "message_key": key },
                    { "event_id": private.as_str(), "message_key": key },
                ],
            }],
        });
        let answer = harness
            .server
            .post_json("/_usir/client/v1/reports", &token, &report)
            .await;
        assert_eq!(
            answer.expect("the server takes the report")["evidence"],
            json!([
                { "event_id": reported.as_str(), "status": "verified" },
                { "event_id": private.as_str(), "status": "failed" },
            ])
        );
    });
}

/// Private cross-signing keys that a device takes, from a reset or from a
/// recovery, end the trust that it alone noted in another device, and drop
/// the backup key that one sent: matrix-sdk would hand it the keys and use
/// its backup key (`tests/old_phone.rs`).
#[test]
fn cross_signing_keys_end_earlier_trust() {
    usir_testkit::block_on(async {
        let harness = SynapseHarness::new();
        let alice = harness.new_reauth_account().await;
        let key = enable_recovery(&alice).await;
        let tablet = harness.new_device(&alice).await;
        tablet.crypto.recover(&key).await.expect("recover on the tablet");
        let old_phone = harness.new_device(&alice).await;
        old_phone.matrix.sync_once(Duration::ZERO).await.expect("sync");
        let user: OwnedUserId = alice.user_id.as_str().try_into().expect("a user ID");
        let old_phone: OwnedDeviceId = old_phone.device_id().as_str().into();

        // As comparing emoji with the old phone leaves it, and a request for
        // its backup key.
        let trust = async |device: &TestAccount| {
            device
                .matrix
                .devices(&device.user_id)
                .await
                .expect("learn of the old phone");
            let (store, machine) = harness.crypto_store(device).await;
            let known = machine.get_device(&user, &old_phone, None).await;
            let known = known.expect("read the device").expect("the old phone");
            known.set_local_trust(LocalTrust::Verified).await.expect("trust it");
            let sent = SecretsInboxItem {
                secret_name: SecretName::RecoveryKey,
                secret: BackupDecryptionKey::new().to_base64().into(),
            };
            let changes = Changes {
                secrets: vec![sent],
                ..Changes::default()
            };
            store.save_changes(changes).await.expect("take its backup key");
        };
        let trusts = async |device: &TestAccount| {
            let (store, machine) = harness.crypto_store(device).await;
            let known = machine.get_device(&user, &old_phone, None).await;
            let known = known.expect("read the device").expect("the old phone");
            let inbox = store.get_secrets_from_inbox(&SecretName::RecoveryKey).await;
            (known.is_locally_trusted(), !inbox.expect("read the inbox").is_empty())
        };
        trust(&alice).await;
        trust(&tablet).await;

        let crypto = &alice.crypto;
        let made = crypto.start_cross_signing_reset().await.expect("make the keys");
        let submitted = crypto.submit_cross_signing_reset().await.expect("submit them");
        let CrossSigningReset::NeedsReauth { uia_session } = submitted else {
            panic!("resetting existing cross-signing needs a second verification");
        };
        assert_eq!(trusts(&alice).await, (true, true), "nothing changed yet");
        let credential = harness.reauth_credential(&alice, &uia_session).await;
        let finished = crypto.finish_cross_signing_reset(&credential).await;
        finished.expect("finish the reset");
        assert_eq!(trusts(&alice).await, (false, false), "after the reset");

        let stored = crypto.store_cross_signing_keys(&key, &made).await;
        stored.expect("store the new keys");
        assert_eq!(trusts(&tablet).await, (true, true), "the tablet has the old keys");
        tablet.crypto.recover(&key).await.expect("recover the new keys");
        assert_eq!(trusts(&tablet).await, (false, false), "after the recovery");
        trust(&tablet).await;
        tablet.crypto.recover(&key).await.expect("recover them again");
        assert_eq!(trusts(&tablet).await, (false, false), "the same keys again");
    });
}
