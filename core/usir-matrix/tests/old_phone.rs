// SPDX-License-Identifier: AGPL-3.0-only

//! What matrix-sdk still trusts once cross-signing was reset, and what this
//! crate therefore clears when it takes new private keys (C7 `identity.md`,
//! "换私钥时清掉以前的信任"; `take_keys` in `src/recovery.rs`).
//!
//! The user compared emoji with an old phone, lost it and reset
//! cross-signing on the new one; the server never logged the old phone out.
//! Both phones are real `OlmMachine`s without this crate around them, and the
//! test plays the server. The first case records what the SDK does by itself:
//! when a later version makes it fail, look again at what is left to clear
//! (`docs/adr/0010-secret-storage-account-data.md`). Two of this crate's
//! clients verify each other in `verifying.rs`.

use std::collections::BTreeMap;

use matrix_sdk::ruma::api::client::keys::{claim_keys, get_keys, upload_keys, upload_signatures};
use matrix_sdk::ruma::api::client::sync::sync_events::DeviceLists;
use matrix_sdk::ruma::api::client::to_device::send_event_to_device;
use matrix_sdk::ruma::events::AnyToDeviceEvent;
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{DeviceId, OneTimeKeyAlgorithm, OwnedDeviceId, OwnedUserId, uint};
use matrix_sdk_base::crypto::store::types::BackupDecryptionKey;
use matrix_sdk_base::crypto::types::requests::{AnyOutgoingRequest, OutgoingVerificationRequest, ToDeviceRequest};
use matrix_sdk_base::crypto::{
    DecryptionSettings, Device, EncryptionSyncChanges, LocalTrust, OlmMachine, Sas, TrustRequirement, Verification,
};
use serde_json::{Map, Value, json};

const USER: &str = "@alice:example.org";
const NEW_PHONE: &str = "NEWPHONE";
const OLD_PHONE: &str = "OLDPHONE";

fn user() -> OwnedUserId {
    USER.try_into().expect("a user ID")
}

fn raw<T>(value: &Value) -> Raw<T> {
    serde_json::from_value(value.clone()).expect("JSON")
}

/// What the server keeps for the account.
#[derive(Default)]
struct Server {
    /// The device keys, with every signature uploaded for them.
    devices: BTreeMap<String, Value>,
    one_time_keys: BTreeMap<String, Map<String, Value>>,
    /// `master_key`, `self_signing_key` and `user_signing_key`.
    cross_signing: BTreeMap<String, Value>,
    /// The to-device messages that wait for each device.
    inbox: BTreeMap<String, Vec<Value>>,
}

impl Server {
    fn carry(&mut self, request: &ToDeviceRequest) {
        for (target, content) in &request.messages[&user()] {
            let targets: Vec<String> = match target.to_string().as_str() {
                "*" => self.devices.keys().cloned().collect(),
                one => vec![one.to_owned()],
            };
            for target in targets {
                let event = json!({ "type": request.event_type.to_string(), "sender": USER, "content": content });
                self.inbox.entry(target).or_default().push(event);
            }
        }
    }

    fn signatures(&mut self, request: &upload_signatures::v3::Request) {
        let signed = serde_json::to_value(&request.signed_keys[&user()]).expect("JSON");
        for (id, object) in signed.as_object().expect("what was signed") {
            // By device ID, or else the master key.
            let kept = match self.devices.get_mut(id) {
                Some(device) => device,
                None => self.cross_signing.get_mut("master_key").expect("a master key"),
            };
            let new = object["signatures"][USER].as_object().expect("signatures").clone();
            let kept = kept["signatures"][USER].as_object_mut().expect("signatures");
            kept.extend(new);
        }
    }

    /// The answer to a keys query about the account.
    fn keys(&self) -> get_keys::v3::Response {
        let mut response = get_keys::v3::Response::new();
        let devices = self.devices.iter();
        let devices = devices.map(|(id, keys)| (OwnedDeviceId::from(id.as_str()), raw(keys)));
        response.device_keys.insert(user(), devices.collect());
        if let Some(master_key) = self.cross_signing.get("master_key") {
            let (self_signing, user_signing) = (
                &self.cross_signing["self_signing_key"],
                &self.cross_signing["user_signing_key"],
            );
            response.master_keys.insert(user(), raw(master_key));
            response.self_signing_keys.insert(user(), raw(self_signing));
            response.user_signing_keys.insert(user(), raw(user_signing));
        }
        response
    }

    /// The server takes what `phone` has to send and answers it.
    async fn take(&mut self, phone: &OlmMachine) {
        let id = phone.device_id().to_string();
        let counts = BTreeMap::from([(OneTimeKeyAlgorithm::SignedCurve25519, uint!(50))]);
        for request in phone.outgoing_requests().await.expect("what to send") {
            let txn = request.request_id();
            let marked = match request.request() {
                AnyOutgoingRequest::KeysUpload(upload) => {
                    if let Some(keys) = &upload.device_keys {
                        self.devices.insert(id.clone(), json!(keys));
                    }
                    let new = json!(upload.one_time_keys);
                    let kept = self.one_time_keys.entry(id.clone()).or_default();
                    kept.extend(new.as_object().expect("one-time keys").clone());
                    let response = upload_keys::v3::Response::new(counts.clone());
                    phone.mark_request_as_sent(txn, &response).await
                }
                AnyOutgoingRequest::KeysQuery(_) => phone.mark_request_as_sent(txn, &self.keys()).await,
                AnyOutgoingRequest::ToDeviceRequest(request) => {
                    self.carry(request);
                    let response = send_event_to_device::v3::Response::new();
                    phone.mark_request_as_sent(txn, &response).await
                }
                AnyOutgoingRequest::SignatureUpload(request) => {
                    self.signatures(request);
                    let response = upload_signatures::v3::Response::new();
                    phone.mark_request_as_sent(txn, &response).await
                }
                other => panic!("not expected here: {other:?}"),
            };
            marked.expect("take the answer");
        }

        let missing = phone.get_missing_sessions(std::iter::once(&*user())).await;
        if let Some((txn, claim)) = missing.expect("the sessions it needs") {
            let mut claimed = BTreeMap::new();
            for device in claim.one_time_keys[&user()].keys() {
                let kept = self.one_time_keys.get_mut(device.as_str()).expect("its keys");
                let name = kept.keys().next().expect("a one-time key").clone();
                let key = raw(&kept.remove(&name).expect("the key"));
                let name = name.as_str().try_into().expect("the ID of a key");
                claimed.insert(device.clone(), BTreeMap::from([(name, key)]));
            }
            let response = claim_keys::v3::Response::new([(user(), claimed)].into());
            let marked = phone.mark_request_as_sent(&txn, &response).await;
            marked.expect("take the answer");
        }
    }

    /// `phone` syncs: it gets the messages that wait for it and learns that
    /// the account's devices changed.
    async fn deliver(&mut self, phone: &OlmMachine) {
        let waiting = self.inbox.remove(phone.device_id().as_str()).unwrap_or_default();
        let events: Vec<Raw<AnyToDeviceEvent>> = waiting.iter().map(raw).collect();
        let mut changed = DeviceLists::new();
        changed.changed.push(user());
        let changes = EncryptionSyncChanges {
            to_device_events: events,
            changed_devices: &changed,
            one_time_keys_counts: &[(OneTimeKeyAlgorithm::SignedCurve25519, uint!(50))].into(),
            unused_fallback_keys: None,
            next_batch_token: None,
        };
        let settings = DecryptionSettings {
            sender_device_trust_requirement: TrustRequirement::Untrusted,
        };
        let received = phone.receive_sync_changes(changes, &settings).await;
        received.expect("take the sync");
    }

    /// The phones send and sync until nothing is left to say.
    async fn settle(&mut self, phones: &Phones) {
        for _ in 0..6 {
            for phone in [&phones.new, &phones.old] {
                self.take(phone).await;
                self.deliver(phone).await;
            }
        }
    }

    fn verification(&mut self, request: OutgoingVerificationRequest) {
        match request {
            OutgoingVerificationRequest::ToDevice(request) => self.carry(&request),
            OutgoingVerificationRequest::InRoom(_) => panic!("the phones have no room"),
        }
    }
}

struct Phones {
    new: OlmMachine,
    old: OlmMachine,
}

impl Phones {
    /// Both phones on `server`; the new one set up cross-signing.
    async fn new(server: &mut Server) -> Self {
        let machine = async |id: &str| OlmMachine::new(&user(), <&DeviceId>::from(id)).await;
        let phones = Self {
            new: machine(NEW_PHONE).await,
            old: machine(OLD_PHONE).await,
        };
        server.settle(&phones).await;
        phones.reset_cross_signing(server).await;
        phones
    }

    /// The new phone makes cross-signing keys, which replace the account's.
    async fn reset_cross_signing(&self, server: &mut Server) {
        let made = self.new.bootstrap_cross_signing(true).await.expect("new keys");
        let keys = made.upload_signing_keys_req;
        server.cross_signing = BTreeMap::from([
            ("master_key".to_owned(), json!(keys.master_key)),
            ("self_signing_key".to_owned(), json!(keys.self_signing_key)),
            ("user_signing_key".to_owned(), json!(keys.user_signing_key)),
        ]);
        server.signatures(&made.upload_signatures_req);
        server.settle(self).await;
    }

    /// The old phone as the new one sees it.
    async fn old_device(&self) -> Device {
        let device = self.new.get_device(&user(), <&DeviceId>::from(OLD_PHONE), None).await;
        device.expect("read the device").expect("the old phone")
    }

    /// The user compares emoji on both phones.
    async fn compare_emoji(&self, server: &mut Server) {
        let (request, message) = self.old_device().await.request_verification();
        server.verification(message);
        server.settle(self).await;
        let flow = request.flow_id().as_str().to_owned();
        let asked = self.old.get_verification_request(&user(), &flow);
        let accepted = asked.expect("the request").accept();
        server.verification(accepted.expect("to accept it"));
        server.settle(self).await;
        let (_, message) = request.start_sas().await.expect("start").expect("both can");
        server.verification(message);
        server.settle(self).await;
        let theirs = sas(&self.old, &flow);
        server.verification(theirs.accept().expect("to accept it"));
        server.settle(self).await;
        let ours = sas(&self.new, &flow);
        assert!(ours.can_be_presented());
        assert_eq!(ours.emoji(), theirs.emoji());
        // Each confirms, and says that it is done once both have.
        for _ in 0..4 {
            for sas in [&ours, &theirs] {
                let (messages, signatures) = sas.confirm().await.expect("confirm");
                for message in messages {
                    server.verification(message);
                }
                if let Some(signatures) = signatures {
                    server.signatures(&signatures);
                }
            }
            server.settle(self).await;
        }
        assert!(ours.is_done() && theirs.is_done());
    }

    /// The old phone asks for the secrets it misses, as the SDK does by
    /// itself after a verification; answers whether it then has the
    /// account's current cross-signing keys, and whether `backup` waits in
    /// its inbox.
    async fn old_phone_gets(&self, server: &mut Server, backup: &str) -> (bool, bool) {
        let asked = self.old.query_missing_secrets_from_other_sessions().await;
        asked.expect("ask for the secrets");
        server.settle(self).await;
        server.settle(self).await;
        let private = self.old.export_cross_signing_keys().await.expect("read its keys");
        let private = private.and_then(|keys| keys.master_key.clone());
        let has_current = private.is_some_and(|master_key| {
            let public = public_key_of(&master_key);
            server.cross_signing["master_key"]["keys"]
                .as_object()
                .expect("a key")
                .values()
                .any(|key| *key == public)
        });
        (has_current, waits_in_inbox(&self.old, backup).await)
    }
}

/// The public key of the private key `seed`, both in unpadded base64.
fn public_key_of(seed: &str) -> String {
    let key = matrix_sdk_base::crypto::vodozemac::Ed25519SecretKey::from_base64(seed);
    key.expect("a private key").public_key().to_base64()
}

/// The comparison that `flow` has reached on `phone`.
fn sas(phone: &OlmMachine, flow: &str) -> Sas {
    match phone.get_verification(&user(), flow) {
        Some(Verification::SasV1(sas)) => *sas,
        other => panic!("no comparison of emoji: {other:?}"),
    }
}

/// Whether the backup key `secret` waits in the inbox of `phone`.
async fn waits_in_inbox(phone: &OlmMachine, secret: &str) -> bool {
    let waiting = phone.store().get_secrets_from_inbox(&SecretName::RecoveryKey).await;
    waiting.expect("read the inbox").iter().any(|found| **found == secret)
}

/// The new phone starts key backup version 2; answers its key.
async fn new_backup(phone: &OlmMachine) -> String {
    let key = BackupDecryptionKey::new();
    let text = key.to_base64();
    let saved = phone.backup_machine().save_decryption_key(Some(key), Some("2".into()));
    saved.await.expect("save the backup key");
    text
}

/// Left alone, matrix-sdk goes on trusting a phone that was compared before
/// the reset: it hands it the new cross-signing keys and the new backup key.
#[tokio::test]
async fn matrix_sdk_hands_new_keys_to_a_phone_compared_before_a_reset() {
    let mut server = Server::default();
    let phones = Phones::new(&mut server).await;
    phones.compare_emoji(&mut server).await;
    phones.reset_cross_signing(&mut server).await;
    let old = phones.old_device().await;
    assert!(!old.is_cross_signed_by_owner(), "the new keys did not sign it");
    assert!(old.is_verified(), "and yet");
    let backup = new_backup(&phones.new).await;
    assert_eq!(phones.old_phone_gets(&mut server, &backup).await, (true, true));
}

/// With the local trust gone, the old phone gets neither.
#[tokio::test]
async fn without_local_trust_the_old_phone_gets_nothing() {
    let mut server = Server::default();
    let phones = Phones::new(&mut server).await;
    phones.compare_emoji(&mut server).await;
    let cleared = phones.old_device().await.set_local_trust(LocalTrust::Unset).await;
    cleared.expect("clear the trust");
    phones.reset_cross_signing(&mut server).await;
    assert!(!phones.old_device().await.is_verified());
    let backup = new_backup(&phones.new).await;
    assert_eq!(phones.old_phone_gets(&mut server, &backup).await, (false, false));
}

/// What the old phone sent while the old keys still counted waits in the
/// inbox: matrix-sdk would use it as soon as the server shows a key backup
/// that fits. So the inbox is emptied after the reset as well.
#[tokio::test]
async fn a_backup_key_from_before_the_reset_waits_in_the_inbox() {
    let mut server = Server::default();
    let phones = Phones::new(&mut server).await;
    phones.compare_emoji(&mut server).await;
    let foreign = new_backup(&phones.old).await;
    let cleared = phones.old_device().await.set_local_trust(LocalTrust::Unset).await;
    cleared.expect("clear the trust");
    let asked = phones.new.query_missing_secrets_from_other_sessions().await;
    asked.expect("ask for the secrets");
    server.settle(&phones).await;
    server.settle(&phones).await;
    phones.reset_cross_signing(&mut server).await;
    assert!(!phones.old_device().await.is_verified());
    assert!(waits_in_inbox(&phones.new, &foreign).await);

    let emptied = phones.new.store().delete_secrets_from_inbox(&SecretName::RecoveryKey);
    emptied.await.expect("empty the inbox");
    assert!(!waits_in_inbox(&phones.new, &foreign).await);
}
