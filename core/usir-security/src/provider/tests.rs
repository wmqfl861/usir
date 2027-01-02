// SPDX-License-Identifier: AGPL-3.0-only

//! The identity conformance suite on the real provider, and what the suite
//! cannot show: what a restart keeps, the record key handed to another
//! device, and what the archive or secret storage holds that this version
//! does not read.

use std::sync::atomic::Ordering;
use std::time::Duration;

use futures::future::join;
use serde_json::json;
use usir_testkit::block_on;
use usir_testkit::clock::ManualClock;
use usir_testkit::identity::FakeDeclaration;
use usir_testkit::identity::conformance::{
    CTX, IdentityHarness, OTHER_SERVER, Phone, SERVER, START, Setup, code, does_not_fit, drain, passphrase, reason,
    regular, valid,
};
use usir_testkit::matrix::{FakeMatrix, FakeMatrixClient};
use usir_testkit::platform::SeededRng;
use usir_types::SecretAccess;
use usir_types::identity::{ChainEnd, DeclarationStatus, KnownAccounts};
use usir_types::matrix::{DeviceTarget, ToDeviceEvent};

use super::record_key::{MAX_OFFERED, MAX_OTHER_KEYS};
use super::*;
use crate::record_key::{BoundRecordKey, RECORD_KEY_SECRET};
use crate::sealed::RecordKey;
use crate::{key_reauth, own_chain, signing};

mod changing_phones;
mod checking;
mod files;
mod handing_over;
mod logging_in_again;
mod migrating;
mod moving;
mod network;
mod notices;
mod recovering;
mod replacing;
mod resetting;
mod restoring;
mod scanning;
mod setting_up;
mod standing;
mod storage_keys;
mod verifying;
mod walking;
mod walking_keys;
mod whose_key;

use network::{Keys, Network, Profiles, SeenSecretStore, SlowArchive};

/// A chain secret in a version of its format that does not exist yet.
const NEWER_CHAIN: &str = r#"{"links":[],"v":2}"#;

/// The harness that runs the suite against [`DeviceIdentity`]: on the fake
/// Matrix server and the gateways of [`network`], with a device's storage in
/// memory.
struct RealIdentityHarness {
    network: Arc<Network>,
    clock: Arc<ManualClock>,
    /// The crypto gateway of every provider made.
    devices: Mutex<Vec<Arc<Keys>>>,
    /// The secure storage of every provider made.
    stores: Mutex<Vec<Arc<SeenSecretStore>>>,
    /// The archive of every provider made.
    archives: Mutex<Vec<Arc<SlowArchive>>>,
}

impl RealIdentityHarness {
    fn new() -> Self {
        Self {
            network: Arc::default(),
            clock: Arc::new(ManualClock::new(Timestamp::from_millis(START))),
            devices: Mutex::default(),
            stores: Mutex::default(),
            archives: Mutex::default(),
        }
    }

    /// The crypto gateway of `provider`.
    fn keys(&self, provider: &DeviceIdentity) -> Arc<Keys> {
        let devices = lock(&self.devices);
        let keys = devices
            .iter()
            .find(|keys| std::ptr::addr_eq(Arc::as_ptr(keys), Arc::as_ptr(&provider.crypto)));
        keys.expect("a provider of this harness").clone()
    }

    /// The secure storage of `provider`.
    fn secrets(&self, provider: &DeviceIdentity) -> Arc<SeenSecretStore> {
        let stores = lock(&self.stores);
        let store = stores
            .iter()
            .find(|store| std::ptr::addr_eq(Arc::as_ptr(store), Arc::as_ptr(&provider.secrets)));
        store.expect("a provider of this harness").clone()
    }

    /// The archive of `provider`.
    fn archive(&self, provider: &DeviceIdentity) -> Arc<SlowArchive> {
        let archives = lock(&self.archives);
        let archive = archives
            .iter()
            .find(|archive| std::ptr::addr_eq(Arc::as_ptr(archive), Arc::as_ptr(&provider.archive)));
        archive.expect("a provider of this harness").clone()
    }

    /// Steps 2 and 4 of a rotation from `old` to `key` for the logged-in
    /// `provider`: a new default key, with only the transition secret under
    /// it.
    async fn change_default_key(&self, provider: &DeviceIdentity, old: &OwnKey, key: &OwnKey) {
        let (current, new) = (old.recovery().unwrap(), key.recovery().unwrap());
        let chain = Value::Array(key.own.chain.statements().to_vec());
        let device = &self.keys(provider).device;
        let prepared = device.prepare_key_rotation(&current, &new, &chain);
        prepared.await.unwrap();
        device.set_default_recovery_key(&new).await.unwrap();
    }
}

#[async_trait]
impl IdentityHarness for RealIdentityHarness {
    type Provider = DeviceIdentity;

    fn clock(&self) -> &ManualClock {
        &self.clock
    }

    fn provider(&self, matrix: Arc<dyn MatrixGateway>, crypto: Arc<dyn CryptoGateway>, seed: u64) -> DeviceIdentity {
        let keys = Arc::new(Keys::new(crypto, self.network.clone()));
        lock(&self.devices).push(keys.clone());
        let secrets = Arc::new(SeenSecretStore {
            network: self.network.clone(),
            ..SeenSecretStore::default()
        });
        lock(&self.stores).push(secrets.clone());
        let archive = Arc::new(SlowArchive {
            network: self.network.clone(),
            ..SlowArchive::default()
        });
        lock(&self.archives).push(archive.clone());
        DeviceIdentity::new(
            Arc::new(Profiles {
                device: matrix,
                network: self.network.clone(),
            }),
            keys,
            secrets,
            archive,
            self.clock.clone(),
            Arc::new(SeededRng::new(seed)),
        )
    }

    fn master_key(&self, key: &MasterKey) -> MasterKey {
        self.network.master_key(key)
    }

    fn declaration(&self, user: &UserId) -> Option<FakeDeclaration> {
        self.network.declaration(user)
    }

    fn set_declaration(&self, user: &UserId, declaration: Option<FakeDeclaration>) {
        self.network.set_declaration(user, declaration);
    }

    fn keep_declarations(&self, user: &UserId, keep: bool) {
        self.network.keep_declarations(user, keep);
    }

    fn notice(&self, user: &UserId, declaration: &FakeDeclaration) -> Json {
        json!({ "v": 1, "user_id": user, "declaration": self.network.signed(user, declaration) })
    }

    async fn receive(&self, provider: &DeviceIdentity, message: &ToDeviceEvent) {
        let message = SyncItem::ToDevice(message.clone());
        provider.handle(&message).await.unwrap();
    }

    fn set_reachable(&self, server_name: &str, reachable: bool) {
        self.network.set_reachable(server_name, reachable);
    }

    async fn rotate_key(&self, _: &FakeMatrix, provider: &DeviceIdentity) -> OwnKeyIdentity {
        let old = provider.own_key().await.unwrap();
        let seed = IdentitySeed::generate(&*provider.rng);
        let new_key = seed.identity_key().public_key();
        let statement = declaration::rotation_statement(&old.seed.identity_key(), &new_key, self.clock.now()).unwrap();
        let chain = [old.own.chain.statements(), &[statement]].concat();
        let user_id = old.own.user_id.clone();
        let chain = own_chain::verify_own_chain(&Value::Array(chain), user_id.as_str(), &new_key).unwrap();
        let key = OwnKey {
            own: Own { user_id, chain },
            seed,
            new: None,
        };
        let mut known = provider.own.lock().await;
        provider.keep_own_key(&mut known, &key).await.unwrap();
        drop(known);
        if provider.own_session().await.is_ok() {
            self.change_default_key(provider, &old, &key).await;
        }
        key.own.identity()
    }

    async fn store_cross_signing_keys(&self, provider: &DeviceIdentity, _: &MasterKey) {
        let recovery = provider.recovery_secret().await.unwrap();
        let device = &self.keys(provider).device;
        let made = device.held_master_key().await.unwrap().expect("the keys of the reset");
        device.store_cross_signing_keys(&recovery, &made).await.unwrap();
    }

    async fn copy_key_identity(&self, from: &DeviceIdentity, to: &DeviceIdentity) {
        let key = from.own_key().await.unwrap();
        to.keep_own_key(&mut *to.own.lock().await, &key).await.unwrap();
        for record in [DECLARATION_RECORD, DECLARED_TS_RECORD] {
            let declaration = from.archive.record(MODULE, record).await.unwrap();
            to.write_record(record.to_owned(), declaration).await.unwrap();
        }
    }

    async fn make_key_identity_unreadable(&self, provider: &DeviceIdentity, newer: bool) {
        let mut known = provider.own.lock().await;
        let stored = provider
            .secrets
            .get(own::SECRET_NAME)
            .await
            .unwrap()
            .expect("a key identity");
        let mut bytes = stored.expose().to_vec();
        if newer {
            bytes[0] += 1;
        } else {
            bytes.pop();
        }
        provider
            .secrets
            .put(own::SECRET_NAME, SecretBytes::new(bytes))
            .await
            .unwrap();
        *known = None;
    }

    fn lose_seed(&self, provider: &DeviceIdentity) {
        let secrets = &self.secrets(provider).store;
        for name in [own::SEED_NAME, own::SECOND_SEED_NAME] {
            secrets.lose(name);
        }
    }

    fn set_phone_locked(&self, provider: &DeviceIdentity, locked: bool) {
        self.secrets(provider).store.set_locked(locked);
    }

    async fn mnemonic(&self, provider: &DeviceIdentity) -> String {
        let key = provider.own_key().await.unwrap();
        mnemonic::to_text(&key.seed, word_list(MnemonicLanguage::English)).to_string()
    }

    async fn chain(&self, provider: &DeviceIdentity) -> Vec<IdentityPublicKey> {
        let own = provider.own().await.unwrap().expect("a key identity");
        let keys = own.chain.keys().iter();
        keys.map(|key| IdentityPublicKey::new(b64::encode(key))).collect()
    }

    async fn remembered(&self, provider: &DeviceIdentity, user: &UserId) -> Option<ChainEnd> {
        let contact = provider.contact(user).await.unwrap();
        contact.root.map(|root| root.accepted())
    }

    fn set_storage_opens(&self, provider: &DeviceIdentity, opens: bool) {
        let error = (!opens).then_some(matrix_codes::RECOVERY_SECRET_WRONG);
        self.keys(provider).fail(error);
    }

    async fn reset_record_key(&self, provider: &DeviceIdentity) {
        let recovery = provider.recovery_secret().await.unwrap();
        let held = provider.crypto.held_master_key().await.unwrap();
        let bound = BoundRecordKey {
            key: RecordKey::generate(&SeededRng::new(153)),
            master_key: held.as_ref().and_then(master_key_bytes).expect("it holds them"),
        };
        let secret = SecretBytes::new(bound.to_secret().as_bytes().to_vec());
        let stored = provider.crypto.set_secret(&recovery, RECORD_KEY_SECRET, &secret);
        stored.await.unwrap();
    }

    async fn hide_record_key(&self, server: &FakeMatrix, provider: &DeviceIdentity) {
        let user = provider.own_session().await.unwrap().user_id.clone();
        server.set_account_data(&user, RECORD_KEY_SECRET, None).unwrap();
    }

    async fn write_newer_chain(&self, provider: &DeviceIdentity) {
        let recovery = provider.recovery_secret().await.unwrap();
        let secret = SecretBytes::new(NEWER_CHAIN.into());
        let written = provider.crypto.set_secret(&recovery, IDENTITY_CHAIN_SECRET, &secret);
        written.await.unwrap();
    }

    async fn newer_chain_is_there(&self, provider: &DeviceIdentity) -> bool {
        let recovery = provider.recovery_secret().await.unwrap();
        let secret = provider.crypto.secret(&recovery, IDENTITY_CHAIN_SECRET).await.unwrap();
        secret.is_some_and(|secret| secret.expose() == NEWER_CHAIN.as_bytes())
    }

    fn key_login_is_signed_by(&self, key: &IdentityPublicKey, object: &Json) -> bool {
        is_signed_by(key, object, crate::key_login::LOGIN_CTX)
    }

    fn key_reauth_is_signed_by(&self, key: &IdentityPublicKey, object: &Json) -> bool {
        is_signed_by(key, object, key_reauth::REAUTH_CTX)
    }
}

fn is_signed_by(key: &IdentityPublicKey, object: &Json, ctx: &str) -> bool {
    let key = b64::decode_array(key.as_str()).expect("an identity key");
    let object = Value::from_json(object).expect("canonical JSON");
    signing::verify(&object, ctx, &key).is_ok()
}

usir_testkit::identity_conformance_tests!(RealIdentityHarness::new());

/// `provider` after the app was closed and started again.
fn restarted(provider: &DeviceIdentity) -> DeviceIdentity {
    DeviceIdentity::new(
        provider.matrix.clone(),
        provider.crypto.clone(),
        provider.secrets.clone(),
        provider.archive.clone(),
        provider.clock.clone(),
        provider.rng.clone(),
    )
}

fn dm() -> (RoomId, Json) {
    let room = RoomId::new("!dm:hs1.usir.test");
    let record = json!({ "v": 1, "room_id": room.as_str() });
    (room, record)
}

/// The device of `client`.
fn device(client: &FakeMatrixClient) -> DeviceTarget {
    let session = client.session().unwrap();
    DeviceTarget {
        user_id: session.user_id,
        device_id: session.device_id,
    }
}

/// The content of the message that hands over `key`, which goes with
/// `master_key`.
fn handing_over(key: &RecordKey, master_key: &MasterKey) -> Json {
    json!({ "v": 1, "record_key": key.to_text().as_str(), "master_key": master_key.as_str() })
}

/// `key` handed over by a device that the identity of `phone`'s account
/// signed.
async fn handed_over(phone: &Phone<'_, RealIdentityHarness>, key: &RecordKey) -> ToDeviceEvent {
    let master_key = phone.master_key().await;
    ToDeviceEvent {
        sender: phone.user_id(),
        sender_device: None,
        sender_key: None,
        content: handing_over(key, &master_key),
        sender_master_key: Some(master_key),
        event_type: RECORD_KEY_MESSAGE.into(),
    }
}

/// The key ID that `provider` seals with.
async fn sealed_with(provider: &DeviceIdentity) -> Json {
    let (room, record) = dm();
    provider.seal(CTX, &room, &record).await.unwrap()["kid"].clone()
}

/// The error of sealing while there is no record key to use.
async fn cannot_seal(provider: &DeviceIdentity) -> (ErrorKind, String) {
    let (room, record) = dm();
    code(provider.seal(CTX, &room, &record).await.unwrap_err())
}

/// It is to wait for the record key.
fn waits() -> (ErrorKind, String) {
    (ErrorKind::NotFound, codes::RECORD_KEY_PENDING.into())
}

/// It is not to wait: there is no record key, or this phone gets none.
fn has_none() -> (ErrorKind, String) {
    (ErrorKind::NotFound, codes::NO_RECORD_KEY.into())
}

/// What the next sync of `phone` brings goes to its provider. Answers how
/// much that was.
async fn sync(harness: &RealIdentityHarness, phone: &Phone<'_, RealIdentityHarness>) -> usize {
    let items = phone.client.sync_once(Duration::ZERO).await.unwrap();
    let count = items.len();
    for item in items {
        phone.identity.handle(&harness.network.item(item)).await.unwrap();
    }
    count
}

#[test]
fn a_restart_keeps_what_was_remembered() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(400).await;
        let alice_id = alice.user_id();
        let carol = setup.key_account(401).await;
        let carol_id = carol.user_id();
        let bob = setup.regular_account("bob", 402).await;
        bob.check(&alice_id).await;
        setup.rotate(&alice).await;
        let rotated = bob.check(&alice_id).await;
        let confirmed = bob.confirm(&rotated).await;
        let scanned = carol.scan().await;
        let verified = bob.identity.verify_in_person(&carol_id, &scanned).await.unwrap();
        let again = restarted(&bob.identity);
        for (user, known) in [(&alice_id, confirmed), (&carol_id, verified)] {
            assert_eq!(again.last_check(user).await.unwrap().as_ref(), Some(&known));
            assert_eq!(again.check_contact(user).await.unwrap(), known);
        }

        // The declaration signed last is written again, not another one.
        let (room, record) = dm();
        alice.identity.set_up_record_key(None).await.unwrap();
        let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
        let declaration = harness.network.profile(&alice_id);
        let again = restarted(&alice.identity);
        assert_eq!(
            again.own_key_identity().await.unwrap(),
            alice.identity.own_key_identity().await.unwrap()
        );
        assert_eq!(
            again.recovery_secret().await.unwrap(),
            alice.identity.recovery_secret().await.unwrap()
        );
        harness.network.set_declaration(&alice_id, None);
        again.publish_declaration().await.unwrap();
        assert_eq!(harness.network.profile(&alice_id), declaration);
        assert_eq!(
            again.unseal(CTX, &room, &sealed).await.unwrap(),
            Unsealed::Record(record)
        );
    });
}

/// A phone restored with the mnemonic takes the account's cross-signing keys
/// from the secret storage that publishing filled, before a rotation and
/// after it.
#[test]
fn the_seed_gets_cross_signing_back() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(410).await;
        let alice_id = alice.user_id();
        for seed in [411, 412] {
            let second = setup.on_a_new_phone(&alice, seed).await;
            assert_eq!(
                second.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::NotHeld
            );
            let recovery = second.identity.recovery_secret().await.unwrap();
            second.client.recover(&recovery).await.unwrap();
            assert_eq!(
                second.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Published
            );
            harness.network.set_declaration(&alice_id, None);
            second.identity.publish_declaration().await.unwrap();
            assert_eq!(
                alice.identity.check_own_declaration().await.unwrap(),
                OwnDeclaration::Published
            );
            setup.rotate(&alice).await;
        }
    });
}

/// Without the network a phone goes on with the record key it kept, and
/// says nothing final about a record of another key. One that kept none says
/// that it is offline.
#[test]
fn the_record_key_kept_works_offline() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(420).await;
        let (room, record) = dm();
        alice.identity.set_up_record_key(None).await.unwrap();
        let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
        harness.reset_record_key(&alice.identity).await;
        let second = setup.on_a_new_phone(&alice, 421).await;
        setup.recover_from(&alice, &second).await;
        let newer = second.identity.seal(CTX, &room, &record).await.unwrap();

        let again = restarted(&alice.identity);
        harness.keys(&again).fail(Some(client_codes::NETWORK));
        assert_eq!(
            again.unseal(CTX, &room, &sealed).await.unwrap(),
            Unsealed::Record(record.clone())
        );
        assert_eq!(
            again.unseal(CTX, &room, &newer).await.unwrap(),
            Unsealed::OtherRecordKey
        );
        let offline = again.seal(CTX, &room, &record).await.unwrap();
        assert_eq!(offline["kid"], sealed["kid"]);

        let third = setup.on_a_new_phone(&alice, 422).await;
        setup.recover_from(&alice, &third).await;
        harness.keys(&third.identity).fail(Some(client_codes::NETWORK));
        let error = third.identity.seal(CTX, &room, &record).await.unwrap_err();
        assert_eq!(code(error), (ErrorKind::Network, client_codes::NETWORK.into()));

        // The same when the server spoils what is there: one that kept none
        // waits. But not when the account has no secret storage any more.
        for spoiled in [
            matrix_codes::RECOVERY_PARAMS_REJECTED,
            matrix_codes::RECOVERY_SECRET_WRONG,
            matrix_codes::RECOVERY_INCOMPLETE,
            matrix_codes::CROSS_SIGNING_MISMATCH,
        ] {
            harness.keys(&again).fail(Some(spoiled));
            let kept = again.seal(CTX, &room, &record).await.unwrap();
            assert_eq!(kept["kid"], sealed["kid"], "{spoiled}");
            harness.keys(&third.identity).fail(Some(spoiled));
            assert_eq!(cannot_seal(&third.identity).await, waits(), "{spoiled}");
        }
        harness.keys(&again).fail(Some(matrix_codes::RECOVERY_DISABLED));
        let none = again.seal(CTX, &room, &record).await.unwrap_err();
        assert_eq!(code(none), has_none());

        // Back online it moves on to the key that is there now.
        harness.keys(&again).fail(None);
        assert_eq!(
            again.unseal(CTX, &room, &newer).await.unwrap(),
            Unsealed::Record(record)
        );
    });
}

/// Opening secret storage takes a phone up to a second. It is read once, and
/// once more for each other key that a record names: at most
/// [`MAX_OTHER_KEYS`] times, whatever a server makes up.
#[test]
fn made_up_key_ids_do_not_open_secret_storage_without_end() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(430).await;
        let (room, record) = dm();
        alice.identity.set_up_record_key(None).await.unwrap();
        let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
        let named = |byte: u8| {
            let mut sealed = sealed.clone();
            sealed["kid"] = json!(b64::encode(&[byte; KID_BYTES]));
            sealed
        };
        let phone = restarted(&alice.identity);
        let keys = harness.keys(&phone);
        let start = keys.reads.load(Ordering::Relaxed);
        let reads = || keys.reads.load(Ordering::Relaxed) - start;
        let opened = Unsealed::Record(record);
        for _ in 0..3 {
            assert_eq!(phone.unseal(CTX, &room, &sealed).await.unwrap(), opened);
            assert_eq!(reads(), 1);
        }
        for other in 1..=MAX_OTHER_KEYS {
            let sealed = named(u8::try_from(other).unwrap());
            for _ in 0..2 {
                assert_eq!(phone.unseal(CTX, &room, &sealed).await.unwrap(), Unsealed::Unreadable);
            }
            assert_eq!(reads(), 1 + other);
        }
        // From here on it does not know, so the record is not written over.
        for other in 101..110 {
            assert_eq!(
                phone.unseal(CTX, &room, &named(other)).await.unwrap(),
                Unsealed::OtherRecordKey
            );
        }
        assert_eq!(phone.unseal(CTX, &room, &sealed).await.unwrap(), opened);
        assert_eq!(reads(), 1 + MAX_OTHER_KEYS);

        // A server that shows another one of the account's keys each time
        // gets no further.
        let user = alice.user_id();
        let shown = || setup.server.account_data(&user, RECORD_KEY_SECRET);
        let first = shown();
        harness.reset_record_key(&alice.identity).await;
        let second = shown();
        let phone = restarted(&alice.identity);
        let before = keys.reads.load(Ordering::Relaxed);
        for (other, key) in (201..=250).zip([&first, &second].into_iter().cycle()) {
            setup
                .server
                .set_account_data(&user, RECORD_KEY_SECRET, key.clone())
                .unwrap();
            phone.unseal(CTX, &room, &named(other)).await.unwrap();
        }
        assert_eq!(keys.reads.load(Ordering::Relaxed) - before, 1 + MAX_OTHER_KEYS);
    });
}

/// The record key made where secret storage is set up reaches the account's
/// other cross-signed devices, which open and seal records with it.
#[test]
fn a_new_record_key_goes_to_the_accounts_other_devices() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.regular_account("alice", 440).await;
        let recovery = passphrase("the recovery password of Alice");
        alice.client.enable_recovery(&recovery).await.unwrap();
        let another = || async { setup.server.logged_in_client(&regular("alice")).await };
        let second = setup.phone_of(another().await, 441);
        second.client.recover(&recovery).await.unwrap();
        let unsigned = setup.phone_of(another().await, 442);
        // Not before the account has it.
        let keys = harness.keys(&alice.identity);
        keys.refuses_secrets.store(true, Ordering::Relaxed);
        alice.identity.set_up_record_key(Some(&recovery)).await.unwrap_err();
        assert_eq!(harness.network.messaged(), []);
        keys.refuses_secrets.store(false, Ordering::Relaxed);
        alice.identity.set_up_record_key(Some(&recovery)).await.unwrap();
        assert_eq!(harness.network.messaged(), [device(&second.client)]);
        let (room, record) = dm();
        let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();

        sync(&harness, &second).await;
        assert_eq!(
            second.identity.unseal(CTX, &room, &sealed).await.unwrap(),
            Unsealed::Record(record.clone())
        );
        sync(&harness, &unsigned).await;
        assert_eq!(cannot_seal(&unsigned.identity).await, waits());

        // The key that is there already is not sent again.
        for phone in [&alice, &second] {
            phone.identity.set_up_record_key(Some(&recovery)).await.unwrap();
        }
        assert_eq!(harness.network.messaged(), []);
    });
}

/// The server shows another identity for the account, and its devices, once
/// this phone has looked at its own: they do not get the record key.
#[test]
fn a_record_key_does_not_go_to_devices_of_another_identity() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.regular_account("alice", 445).await;
        let recovery = passphrase("the recovery password of Alice");
        alice.client.enable_recovery(&recovery).await.unwrap();
        harness.network.slow_down("devices");
        let (set_up, impostor) = join(alice.identity.set_up_record_key(Some(&recovery)), async {
            harness.network.slow_request().await;
            setup.server.replace_identity(&alice.user_id()).unwrap()
        })
        .await;
        set_up.unwrap();
        assert_eq!(harness.network.messaged(), []);
        let items = impostor.sync_once(Duration::ZERO).await.unwrap();
        assert!(
            !items.iter().any(|item| matches!(item, SyncItem::ToDevice(_))),
            "{items:?}"
        );
    });
}

/// A record key counts only from a device of the same account that the
/// identity signed whose private keys this phone holds, and only one that
/// goes with this identity: whoever chose the record key reads what is
/// sealed with it, and writes records this phone believes.
#[test]
fn a_record_key_from_elsewhere_is_ignored() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.regular_account("alice", 450).await;
        let recovery = passphrase("the recovery password of Alice");
        alice.client.enable_recovery(&recovery).await.unwrap();
        let another = || async { setup.server.logged_in_client(&regular("alice")).await };
        let (second, unsigned) = (another().await, another().await);
        second.recover(&recovery).await.unwrap();
        let bob = setup.regular_account("bob", 452).await;
        let key = RecordKey::generate(&SeededRng::new(453));
        let content = handing_over(&key, &alice.master_key().await);
        let to = [device(&alice.client)];
        let identity = alice.client.own_cross_signing().await.unwrap().master_key.unwrap();
        let changed = |field: &str, value: Json| {
            let mut content = content.clone();
            content[field] = value;
            content
        };
        // From here on there is only what is sent.
        sync(&harness, &alice).await;
        for (from, event_type, content) in [
            (&unsigned, RECORD_KEY_MESSAGE, content.clone()),
            (&bob.client, RECORD_KEY_MESSAGE, content.clone()),
            (&second, "org.usir.p2p.offer", content.clone()),
            (&second, RECORD_KEY_MESSAGE, changed("v", json!(2))),
            (
                &second,
                RECORD_KEY_MESSAGE,
                changed("record_key", json!(b64::encode(&[1; 31]))),
            ),
            (&second, RECORD_KEY_MESSAGE, changed("master_key", json!(null))),
            // One that went with an earlier identity of the account.
            (
                &second,
                RECORD_KEY_MESSAGE,
                changed("master_key", json!(bob.master_key().await)),
            ),
            (&second, RECORD_KEY_MESSAGE, json!({ "v": 1 })),
            (&second, RECORD_KEY_MESSAGE, json!([])),
        ] {
            let what = format!("{event_type} {content} from {:?}", device(from));
            let sent = from.send_to_device(event_type, &to, &identity, content).await.unwrap();
            assert_eq!(sent.failed, [], "{what}");
            assert_eq!(sync(&harness, &alice).await, 1, "{what}");
            assert_eq!(cannot_seal(&alice.identity).await, has_none(), "{what}");
        }
        // The server gives a device of its own the ID of a real one.
        let forged = setup
            .server
            .forge_to_device(&device(&second), &to[0], RECORD_KEY_MESSAGE, content.clone());
        forged.unwrap();
        assert_eq!(sync(&harness, &alice).await, 1);
        assert_eq!(cannot_seal(&alice.identity).await, has_none());
        let of_bob = ToDeviceEvent {
            sender: bob.user_id(),
            ..handed_over(&alice, &key).await
        };
        alice.identity.handle(&SyncItem::ToDevice(of_bob)).await.unwrap();
        assert_eq!(cannot_seal(&alice.identity).await, has_none());
        // One that an identity made up by the server signed, for that one.
        let made_up = setup.master_key("made-up");
        let of_another = ToDeviceEvent {
            content: handing_over(&key, &made_up),
            sender_master_key: Some(made_up),
            ..handed_over(&alice, &key).await
        };
        alice.identity.handle(&SyncItem::ToDevice(of_another)).await.unwrap();
        assert_eq!(cannot_seal(&alice.identity).await, has_none());

        let kid = json!(b64::encode(&key.key_id()));
        let mut events = alice.identity.subscribe();
        for expected in [&[IdentityEvent::RecordKeyChanged][..], &[]] {
            let sent = second.send_to_device(RECORD_KEY_MESSAGE, &to, &identity, content.clone());
            assert_eq!(sent.await.unwrap().failed, []);
            assert_eq!(sync(&harness, &alice).await, 1);
            assert_eq!(drain(&mut events), expected);
            assert_eq!(sealed_with(&alice.identity).await, kid);
        }

        // The server shows another identity, whose keys this phone does not
        // hold: neither the one it has nor the server's goes with it.
        setup.server.replace_identity(&alice.user_id()).unwrap();
        let of_the_server = handed_over(&alice, &RecordKey::generate(&SeededRng::new(454))).await;
        alice.identity.handle(&SyncItem::ToDevice(of_the_server)).await.unwrap();
        assert_eq!(cannot_seal(&alice.identity).await, waits());
        assert_ne!(alice.identity.offered(&alice.user_id()).await.unwrap().len(), 0);
    });
}

/// A phone that another one verified gets the private keys and the record
/// key in one go, in any order: the record key waits for the private keys of
/// the identity it goes with. Those of other identities, which a server can
/// make up, crowd out only the oldest.
#[test]
fn a_record_key_waits_for_the_private_keys() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.regular_account("alice", 455).await;
        let recovery = passphrase("the recovery password of Alice");
        alice.client.enable_recovery(&recovery).await.unwrap();
        alice.identity.set_up_record_key(Some(&recovery)).await.unwrap();
        let user = alice.user_id();
        let another = async |seed| {
            let client = setup.server.logged_in_client(&regular("alice")).await;
            setup.phone_of(client, seed)
        };
        let take = async |phone: &DeviceIdentity, event: &ToDeviceEvent| {
            let item = SyncItem::ToDevice(event.clone());
            phone.handle(&item).await.unwrap();
        };
        let genuine = RecordKey::generate(&SeededRng::new(1));
        let kid = json!(b64::encode(&genuine.key_id()));
        let genuine = handed_over(&alice, &genuine).await;
        let earlier = handed_over(&alice, &RecordKey::generate(&SeededRng::new(2))).await;
        let made_up = |n: usize| {
            let master_key = setup.master_key(&format!("made-up-{n}"));
            ToDeviceEvent {
                content: handing_over(&RecordKey::generate(&SeededRng::new(3)), &master_key),
                sender_master_key: Some(master_key),
                ..genuine.clone()
            }
        };
        let changed = [IdentityEvent::RecordKeyChanged];

        // The sync loop finds it, before anything is sealed: the last one of
        // two, whatever else came before, in between and after.
        let other = ToDeviceEvent {
            event_type: "org.usir.p2p.offer".into(),
            ..genuine.clone()
        };
        let second = another(456).await;
        let mut events = second.identity.subscribe();
        for event in [&other, &earlier, &other, &genuine, &other] {
            take(&second.identity, event).await;
        }
        assert_eq!(cannot_seal(&second.identity).await, waits());
        second.client.recover(&recovery).await.unwrap();
        assert_eq!(drain(&mut events), []);
        for expected in [&changed[..], &[]] {
            take(&second.identity, &other).await;
            assert_eq!(drain(&mut events), expected);
        }
        assert_eq!(sealed_with(&second.identity).await, kid);

        // Or whatever needs it first, also after a restart. What the server
        // makes up came before it and after it, and an earlier one of the
        // same identity.
        let third = another(457).await;
        for n in 0..MAX_OFFERED + 3 {
            take(&third.identity, &made_up(n)).await;
        }
        for event in [&earlier, &genuine] {
            take(&third.identity, event).await;
        }
        for n in 0..MAX_OFFERED - 1 {
            take(&third.identity, &made_up(100 + n)).await;
        }
        assert_eq!(third.identity.offered(&user).await.unwrap().len(), MAX_OFFERED);
        assert_eq!(cannot_seal(&third.identity).await, waits());
        let restarted = restarted(&third.identity);
        third.client.recover(&recovery).await.unwrap();
        let mut events = restarted.subscribe();
        assert_eq!(sealed_with(&restarted).await, kid);
        assert_eq!(drain(&mut events), changed);
        assert_eq!(restarted.offered(&user).await.unwrap().len(), 0);

        // One more, and it is gone. The password gives the account's.
        let fourth = another(458).await;
        take(&fourth.identity, &genuine).await;
        for n in 0..MAX_OFFERED {
            take(&fourth.identity, &made_up(n)).await;
        }
        fourth.client.recover(&recovery).await.unwrap();
        assert_eq!(cannot_seal(&fourth.identity).await, has_none());
        fourth.identity.receive_record_key(&recovery).await.unwrap();
        assert_eq!(sealed_with(&fourth.identity).await, sealed_with(&alice.identity).await);
        assert_eq!(fourth.identity.offered(&user).await.unwrap().len(), 0);
    });
}

/// A message from before the account reset its cryptographic identity,
/// which the server delivers only now: the device it comes from recovered
/// since, so the new identity signed it as well. It changes nothing, on a
/// phone that has the new record key and on one that has none.
#[test]
fn a_record_key_from_before_a_reset_is_not_taken_from_a_device() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.regular_account("alice", 465).await;
        let recovery = passphrase("the recovery password of Alice");
        alice.client.enable_recovery(&recovery).await.unwrap();
        alice.identity.set_up_record_key(Some(&recovery)).await.unwrap();
        let old = sealed_with(&alice.identity).await;
        let late = handed_over(&alice, &RecordKey::generate(&SeededRng::new(466))).await;
        setup.reset_cross_signing(&alice).await;
        let recovery = passphrase("another recovery password of Alice");
        alice.client.enable_recovery(&recovery).await.unwrap();
        // Nobody made the new one yet.
        let second = setup.server.logged_in_client(&regular("alice")).await;
        let second = setup.phone_of(second, 467);
        second.client.recover(&recovery).await.unwrap();
        let late = SyncItem::ToDevice(ToDeviceEvent {
            sender_master_key: Some(alice.master_key().await),
            ..late
        });
        second.identity.handle(&late).await.unwrap();
        assert_eq!(cannot_seal(&second.identity).await, has_none());
        alice.identity.set_up_record_key(Some(&recovery)).await.unwrap();
        let new = sealed_with(&alice.identity).await;
        assert_ne!(new, old);
        alice.identity.handle(&late).await.unwrap();
        assert_eq!(sealed_with(&alice.identity).await, new);
    });
}

/// A newer version of the app wrote the record key into the secret storage
/// of a key identity: a phone goes on with the one it kept and says nothing
/// final about other records, and one that kept none waits.
#[test]
fn a_key_identitys_record_key_of_a_newer_app_is_left_alone() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(475).await;
        alice.identity.set_up_record_key(None).await.unwrap();
        let kept = sealed_with(&alice.identity).await;
        let second = setup.on_a_new_phone(&alice, 476).await;
        setup.recover_from(&alice, &second).await;
        let recovery = alice.identity.recovery_secret().await.unwrap();
        let newer = SecretBytes::new(br#"{"v":2}"#.to_vec());
        let written = alice.client.set_secret(&recovery, RECORD_KEY_SECRET, &newer);
        written.await.unwrap();

        let again = restarted(&alice.identity);
        let (mut events, mut seconds) = (again.subscribe(), second.identity.subscribe());
        let (room, record) = dm();
        let mut other = again.seal(CTX, &room, &record).await.unwrap();
        assert_eq!(other["kid"], kept);
        other["kid"] = json!(b64::encode(&[1; KID_BYTES]));
        assert_eq!(
            again.unseal(CTX, &room, &other).await.unwrap(),
            Unsealed::OtherRecordKey
        );
        for _ in 0..2 {
            assert_eq!(cannot_seal(&second.identity).await, waits());
        }
        for phone in [&again, &second.identity] {
            let error = phone.set_up_record_key(None).await.unwrap_err();
            assert_eq!(code(error), waits());
        }
        for events in [&mut events, &mut seconds] {
            assert_eq!(drain(events), [IdentityEvent::UpdateNeeded]);
        }
        let shown = alice.client.secret(&recovery, RECORD_KEY_SECRET).await.unwrap();
        assert_eq!(shown, Some(newer));
    });
}

/// The phone of a key identity takes the record key only from secret
/// storage; a message makes it look there again.
#[test]
fn a_key_identitys_phone_looks_again_when_it_is_told() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(460).await;
        let (room, record) = dm();
        alice.identity.set_up_record_key(None).await.unwrap();
        let sealed = alice.identity.seal(CTX, &room, &record).await.unwrap();
        harness.reset_record_key(&alice.identity).await;
        assert_eq!(
            alice.identity.seal(CTX, &room, &record).await.unwrap()["kid"],
            sealed["kid"]
        );
        let key = RecordKey::generate(&SeededRng::new(461));
        let told = handed_over(&alice, &key).await;
        alice.identity.handle(&SyncItem::ToDevice(told)).await.unwrap();
        let keys = harness.keys(&alice.identity);
        keys.fail(Some(client_codes::NETWORK));
        let offline = alice.identity.seal(CTX, &room, &record).await.unwrap();
        assert_eq!(offline["kid"], sealed["kid"]);
        keys.fail(None);
        let now = alice.identity.seal(CTX, &room, &record).await.unwrap();
        assert_ne!(now["kid"], sealed["kid"]);
        assert_ne!(now["kid"], json!(b64::encode(&key.key_id())));

        // Nor does it let one wait that comes before the private keys.
        let second = setup.on_a_new_phone(&alice, 462).await;
        let told = handed_over(&alice, &key).await;
        second.identity.handle(&SyncItem::ToDevice(told)).await.unwrap();
        assert_eq!(second.identity.offered(&alice.user_id()).await.unwrap().len(), 0);
        setup.recover_from(&alice, &second).await;
        assert_eq!(sealed_with(&second.identity).await, now["kid"]);
    });
}

/// The app starts with what the phone keeps: nobody waits for a server then,
/// nor for somebody else who does.
#[test]
fn the_number_of_the_record_key_needs_no_server() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(463).await;
        alice.identity.set_up_record_key(None).await.unwrap();
        let kid = sealed_with(&alice.identity).await;
        let again = restarted(&alice.identity);
        harness.network.requests();
        let _reads_the_secret_storage = again.record_key.lock().await;
        #[expect(clippy::disallowed_methods, reason = "a wrong one would wait for ever")]
        let number = tokio::time::timeout(Duration::from_secs(10), again.record_key_id());
        let number = number.await.expect("an answer while the other one waits");
        assert_eq!(number.unwrap().map(Json::from), Some(kid));
        assert_eq!(harness.network.requests(), [""; 0]);
    });
}

/// Whoever keeps something for the phones of an account hears that they
/// changed: those of a contact, and those of the account itself.
#[test]
fn changed_devices_are_passed_on() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.regular_account("alice", 465).await;
        let bob = setup.regular_account("bob", 466).await.user_id();
        let mut events = alice.identity.subscribe();
        let news = SyncItem::PeerDevices { user_id: bob.clone() };
        alice.identity.handle(&news).await.unwrap();
        alice.identity.handle(&SyncItem::OwnDevices).await.unwrap();
        let changed = [bob, alice.user_id()].map(|user_id| IdentityEvent::DevicesChanged { user_id });
        assert_eq!(drain(&mut events), changed);
    });
}

/// A record key that the server did not store. The phone of a regular account
/// stores the same one the next time: what it sealed with it stays readable.
/// The phone of a key identity, whose seed reads secret storage any time,
/// keeps and uses none before it is stored.
#[test]
fn a_record_key_that_was_not_stored_is_tried_again() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let (room, record) = dm();
        let regular = setup.regular_account("alice", 470).await;
        let recovery = passphrase("the recovery password of Alice");
        regular.client.enable_recovery(&recovery).await.unwrap();
        let key_identity = setup.key_account(471).await;
        for (alice, recovery) in [(regular, Some(&recovery)), (key_identity, None)] {
            let keys = harness.keys(&alice.identity);
            keys.refuses_secrets.store(true, Ordering::Relaxed);
            alice.identity.set_up_record_key(recovery).await.unwrap_err();
            let sealed = alice.identity.seal(CTX, &room, &record).await;
            let name = record_key_record(&alice.user_id());
            let kept = alice.identity.archive.record(MODULE, &name).await.unwrap();
            assert_eq!(kept.is_some(), recovery.is_some());
            keys.refuses_secrets.store(false, Ordering::Relaxed);
            alice.identity.set_up_record_key(recovery).await.unwrap();
            let again = alice.identity.seal(CTX, &room, &record).await.unwrap();
            if recovery.is_some() {
                assert_eq!(sealed.unwrap()["kid"], again["kid"]);
            } else {
                let none = code(sealed.unwrap_err());
                assert_eq!(none, has_none());
            }
        }
    });
}

/// What is stored but cannot be read is an error, never nothing remembered:
/// that would take the next declaration for a first sight, or make a new
/// key identity over the one there.
#[test]
fn what_cannot_be_read_does_not_count_as_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(480).await;
        let alice_id = alice.user_id();
        let carol_id = setup.regular_account("carol", 483).await.user_id();
        let root = contacts::root_id(&alice_id).unwrap();
        for (n, (user, key)) in [
            (&alice_id, root_record(root)),
            (&alice_id, scan_record(root)),
            (&alice_id, in_person_record(&alice_id)),
            (&alice_id, mismatch_record(&alice_id)),
            (&alice_id, check_record(&alice_id)),
            (&carol_id, accepted_record(&carol_id)),
            (&carol_id, mismatch_record(&carol_id)),
        ]
        .into_iter()
        .enumerate()
        {
            let bob = setup.regular_account(&format!("bob{n}"), 481).await;
            bob.check(user).await;
            let unreadable = Some(b"{\"from\":\"a later version\"}".to_vec());
            bob.identity
                .write_record(key.clone(), unreadable.clone())
                .await
                .unwrap();
            for error in [
                bob.identity.check_contact(user).await.unwrap_err(),
                bob.identity.last_check(user).await.unwrap_err(),
            ] {
                assert_eq!(error.kind, ErrorKind::Internal, "{key}");
            }
            assert_eq!(bob.identity.archive.record(MODULE, &key).await.unwrap(), unreadable);
        }
    });
}

/// A secure storage that does not answer, as before a phone's first unlock.
struct Locked;

#[async_trait]
impl SecretStore for Locked {
    async fn get(&self, _: &str) -> Result<Option<SecretBytes>> {
        Err(UsirError::new(ErrorKind::Unavailable, "LOCKED", "not unlocked yet"))
    }

    async fn put_with_access(&self, name: &str, _: SecretBytes, _: SecretAccess) -> Result<()> {
        panic!("{name} was written over");
    }

    async fn delete(&self, name: &str) -> Result<()> {
        panic!("{name} was removed");
    }
}

/// A key identity that is stored but not read stays as it is, whatever is
/// called. When the storage does not answer, it may well be one that can be
/// read: then it does not go when the user agrees either.
#[test]
fn a_stored_key_identity_is_not_written_over() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let mnemonic = setup.key_account(482).await.mnemonic.unwrap();
        let broken = setup.phone(483).identity;
        let newer = setup.phone(484).identity;
        for (phone, version) in [(&broken, 1), (&newer, 9)] {
            let stored = SecretBytes::new(vec![version; 40]);
            phone.secrets.put(own::SECRET_NAME, stored).await.unwrap();
        }
        let mut locked = setup.phone(485).identity;
        locked.secrets = Arc::new(Locked);
        for (phone, code) in [
            (&broken, codes::KEY_IDENTITY_UNREADABLE),
            (&newer, codes::KEY_IDENTITY_NEWER),
            (&locked, "LOCKED"),
        ] {
            let created = phone.create_key_identity(SERVER, MnemonicLanguage::English).await;
            for answer in [
                phone.own_key_identity().await.map(drop),
                created.map(drop),
                phone.restore_key_identity(&mnemonic, SERVER).await.map(drop),
                phone.forget_key_identity().await,
            ] {
                assert_eq!(answer.unwrap_err().code, code);
            }
        }
        let refused = locked.discard_unreadable_key_identity().await.unwrap_err();
        assert_eq!(refused.code, "LOCKED");
        // One that was read before counts as it is stored now.
        let read = setup.key_account(486).await.identity;
        let stored = SecretBytes::new(vec![1; 40]);
        read.secrets.put(own::SECRET_NAME, stored).await.unwrap();
        read.discard_unreadable_key_identity().await.unwrap();
        assert_eq!(read.own_key_identity().await.unwrap(), None);
        for (phone, version) in [(&broken, 1), (&newer, 9)] {
            let stored = phone.secrets.get(own::SECRET_NAME).await.unwrap();
            assert_eq!(stored, Some(SecretBytes::new(vec![version; 40])));
        }
    });
}

/// What is kept about one account cannot be read, for example because a
/// later version of the app wrote it. The other accounts of its root ID can
/// be checked still.
#[test]
fn what_cannot_be_read_of_one_account_does_not_stop_the_others() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    let hs2 = FakeMatrix::new(OTHER_SERVER);
    block_on(async {
        let alice_id = setup.key_account(487).await.user_id();
        let moved_id = setup.key_account_on(&hs2, OTHER_SERVER, 487).await.user_id();
        let bob = setup.federated_account("bob", 488, &hs2).await;
        bob.check(&alice_id).await;
        let unreadable = Some(b"{}".to_vec());
        bob.identity
            .write_record(check_record(&alice_id), unreadable)
            .await
            .unwrap();
        assert!(bob.identity.check_contact(&alice_id).await.is_err());

        let check = bob.check(&moved_id).await;
        assert_eq!(check.verdict(), IdentityVerdict::Changed);
        let others = KnownAccounts::Others {
            accounts: vec![alice_id],
            rechecked: false,
        };
        assert_eq!(check.key_identity.unwrap().accounts, others);
    });
}

/// The names and the texts of what the user accepted: backups and later
/// versions of the app have them.
#[test]
fn what_the_user_accepted_is_kept_by_these_names() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(484).await;
        let carol = setup.regular_account("carol", 485).await;
        let bob = setup.regular_account("bob", 486).await;
        // Alice is unbound when Bob scans her phone, and declares later.
        let declaration = harness.declaration(&alice.user_id());
        harness.set_declaration(&alice.user_id(), None);
        for contact in [&alice, &carol] {
            let scanned = contact.scan().await;
            let verified = bob.identity.verify_in_person(&contact.user_id(), &scanned).await;
            verified.unwrap();
        }
        let (alice_id, carol_id) = (alice.user_id(), carol.user_id());
        let root = contacts::root_id(&alice_id).unwrap();
        let (key, master_key) = (&alice.chain().await[0], alice.master_key().await);
        let carols = json!(carol.master_key().await.as_str());
        let scan = json!({ "key": key.as_str(), "master_key": master_key.as_str() });
        let kept = async |name: String| {
            let bytes = bob.identity.archive.record("identity", &name).await.unwrap();
            bytes.map(|bytes| serde_json::from_slice::<Json>(&bytes).unwrap())
        };
        assert_eq!(kept(format!("scan/{root}")).await, Some(scan));
        assert_eq!(
            kept(format!("in_person/{alice_id}")).await,
            Some(json!(master_key.as_str()))
        );
        assert_eq!(kept(format!("accepted/{alice_id}")).await, None);
        assert_eq!(kept(format!("in_person/{carol_id}")).await, Some(carols.clone()));
        let accepted = |from: &str| Some(json!({ "master_key": carols, "from": { "kind": from } }));
        assert_eq!(kept(format!("accepted/{carol_id}")).await, accepted("in_person"));
        assert_eq!(kept(format!("root/{root}")).await, None);

        harness.set_declaration(&alice_id, declaration);
        bob.check(&alice_id).await;
        assert_eq!(kept(format!("scan/{root}")).await, None);
        let account = json!({
            "user": alice_id.as_str(),
            "master_key": master_key.as_str(),
            "ts": START,
            "from": { "kind": "in_person" },
        });
        let memory = json!({
            "chain": { "keys": [key.as_str()] },
            "chain_from": { "kind": "in_person" },
            "pending": null,
            "disputed": false,
            "accounts": [account],
        });
        assert_eq!(kept(format!("root/{root}")).await, Some(memory));
    });
}

/// The link to a contact is the one that they would hand on themselves, as
/// long as what the user accepted of them goes with the chat's key.
#[test]
fn a_kept_link_names_what_the_user_accepted() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(487).await;
        let carol = setup.regular_account("carol", 488).await;
        let bob = setup.regular_account("bob", 489).await;
        let (alice_id, carol_id) = (alice.user_id(), carol.user_id());
        let own = async |phone: &Phone<'_, RealIdentityHarness>| phone.identity.own_link().await.unwrap().unwrap();
        let link = async |user: &UserId, key: &MasterKey| kept_link(&*bob.identity.archive, user, key).await.unwrap();

        let first = alice.master_key().await;
        assert_eq!(link(&alice_id, &first).await, None, "nothing seen yet");
        assert_eq!(
            link(&carol_id, &carol.master_key().await).await,
            Some(own(&carol).await)
        );
        assert_eq!(link(&carol_id, &MasterKey::new("no key")).await, None);

        bob.check(&alice_id).await;
        let first_link = Some(own(&alice).await);
        assert_eq!(link(&alice_id, &first).await, first_link);

        setup.rotate(&alice).await;
        let second = alice.master_key().await;
        let rotated = bob.check(&alice_id).await;
        assert_eq!(link(&alice_id, &first).await, first_link, "seen, not accepted");
        assert_eq!(link(&alice_id, &second).await, None, "seen, not accepted");
        bob.confirm(&rotated).await;
        assert_eq!(link(&alice_id, &first).await, None, "accepted");
        assert_eq!(link(&alice_id, &second).await, Some(own(&alice).await), "accepted");

        // Asks nobody, and what cannot be read has no key.
        harness.network.requests();
        let memory = root_record(contacts::root_id(&alice_id).unwrap());
        bob.identity.write_record(memory, Some(b"{}".to_vec())).await.unwrap();
        assert_eq!(link(&alice_id, &second).await, None, "cannot be read");
        assert_eq!(harness.network.requests(), [""; 0]);
    });
}

/// Forgetting the key identity leaves none of its secrets on the device.
#[test]
fn a_forgotten_key_identity_leaves_nothing_behind() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(490).await;
        let user = alice.user_id();
        alice.identity.set_up_record_key(None).await.unwrap();
        // Waits since the time when the seed was not here.
        let waiting = vec![7; 64];
        alice
            .identity
            .write_record(offered_record(&user), Some(waiting))
            .await
            .unwrap();
        // Another key is about to take the place of this one.
        let next = alice.identity.prepare_replacement(MnemonicLanguage::English);
        drop(next.await.unwrap());
        let of_a_replacement = [renew::RENEWAL_RECORD, renew::NEWS_RECORD];
        for record in of_a_replacement {
            let kept = alice.identity.write_record(record.to_owned(), Some(b"{}".to_vec()));
            kept.await.unwrap();
        }
        let logged_out = setup.phone(491).identity;
        let phone = DeviceIdentity {
            secrets: alice.identity.secrets.clone(),
            archive: alice.identity.archive.clone(),
            ..logged_out
        };
        assert_eq!(
            harness.secrets(&phone).store.names(),
            [own::SECRET_NAME, own::SEED_NAME, own::SECOND_SEED_NAME]
        );
        phone.forget_key_identity().await.unwrap();
        assert_eq!(phone.own_key_identity().await.unwrap(), None);
        assert_eq!(harness.secrets(&phone).store.names(), [""; 0]);
        for key in [
            DECLARATION_RECORD.to_owned(),
            record_key_record(&user),
            offered_record(&user),
        ]
        .into_iter()
        .chain(of_a_replacement.map(str::to_owned))
        {
            assert_eq!(phone.archive.record(MODULE, &key).await.unwrap(), None, "{key}");
        }
    });
}

/// The app was started while the phone is locked, by a push for example. What
/// it kept of the record key is all it has until the user is there: it reads
/// and writes with that, and leaves a record of another key alone.
#[test]
fn a_phone_started_while_it_is_locked_has_the_record_key_it_kept() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(495).await;
        alice.identity.set_up_record_key(None).await.unwrap();
        let (room, record) = dm();
        let first = alice.identity.seal(CTX, &room, &record).await.unwrap();
        let other = setup.on_a_new_phone(&alice, 496).await;
        setup.recover_from(&alice, &other).await;
        harness.reset_record_key(&other.identity).await;
        let second = other.identity.seal(CTX, &room, &record).await.unwrap();
        assert_ne!(first["kid"], second["kid"]);

        let phone = restarted(&alice.identity);
        let mut events = phone.subscribe();
        let read = async |sealed: &Json| phone.unseal(CTX, &room, sealed).await.unwrap();
        harness.set_phone_locked(&phone, true);
        assert_eq!(read(&first).await, Unsealed::Record(record.clone()));
        assert_eq!(sealed_with(&phone).await, first["kid"]);
        assert_eq!(read(&second).await, Unsealed::OtherRecordKey);
        assert_eq!(drain(&mut events), []);

        harness.set_phone_locked(&phone, false);
        assert_eq!(read(&second).await, Unsealed::Record(record.clone()));
        assert_eq!(drain(&mut events), [IdentityEvent::RecordKeyChanged]);
        assert_eq!(sealed_with(&phone).await, second["kid"]);
        assert_eq!(read(&first).await, Unsealed::Unreadable);
    });
}

/// Two calls at the same time make one key identity, one declaration and
/// one record key.
#[test]
fn two_calls_at_once_make_one_of_each() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let phone = setup.phone(500);
        let create = || {
            phone
                .identity
                .create_key_identity("hs1.usir.test", MnemonicLanguage::English)
        };
        let (one, other) = futures::join!(create(), create());
        let (made, refused) = if one.is_ok() { (one, other) } else { (other, one) };
        let made = made.unwrap().identity;
        assert_eq!(
            code(refused.map(drop).unwrap_err()),
            (ErrorKind::Conflict, codes::KEY_IDENTITY_EXISTS.into())
        );
        assert_eq!(phone.identity.own_key_identity().await.unwrap(), Some(made.clone()));

        phone.log_in(&setup.server, &made.user_id).await;
        phone.client.bootstrap_cross_signing().await.unwrap();
        // The first one waits for secret storage, after it saw that there is
        // no declaration yet.
        harness.network.slow_down("cross_signing_master_secret");
        let publish = || phone.identity.publish_declaration();
        let (one, other) = futures::join!(publish(), publish());
        one.and(other).unwrap();
        // A second one would be later.
        let Some(FakeDeclaration::Signed { ts, .. }) = harness.network.declaration(&made.user_id) else {
            panic!("no declaration");
        };
        assert_eq!(ts, START);

        let set_up = || phone.identity.set_up_record_key(None);
        let (one, other) = futures::join!(set_up(), set_up());
        one.and(other).unwrap();
        let (room, record) = dm();
        let sealed = phone.identity.seal(CTX, &room, &record).await.unwrap();
        let second = restarted(&phone.identity);
        assert_eq!(
            second.unseal(CTX, &room, &sealed).await.unwrap(),
            Unsealed::Record(record)
        );
    });
}

/// A contact that resets cross-signing changes the master key first and then
/// the declaration. A phone that asks in between looks at the master key
/// again.
#[test]
fn a_master_key_that_changed_meanwhile_is_asked_for_again() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(510).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 511).await;
        let first = bob.check(&alice_id).await;
        harness.clock.advance(Duration::from_secs(60));
        setup.reset_cross_signing(&alice).await;
        alice.identity.publish_declaration().await.unwrap();
        harness.network.show_once(&alice_id, first.master_key.unwrap());
        let reset = bob.check(&alice_id).await;
        assert_eq!(reset.verdict(), IdentityVerdict::Changed);
        assert_eq!(reset.master_key, Some(alice.master_key().await));
    });
}

/// A server may refuse to show a profile to who shares no room with the
/// account. That is an answer: it is there, and so is what it says of the
/// master key.
#[test]
fn a_server_that_shows_no_profile_has_answered() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let bob = setup.regular_account("bob", 512).await;
        let dave = setup.server.logged_in_client("dave").await;
        let user = dave.session().unwrap().user_id;
        harness.network.keep_private(&user);
        assert_eq!(bob.check(&user).await.master_key, None);
        dave.bootstrap_cross_signing().await.unwrap();
        assert!(bob.check(&user).await.master_key.is_some());
    });
}

/// Two checks of an account at once: what was fetched last is what the phone
/// remembers, however long the other answer took.
#[test]
fn a_slow_answer_does_not_replace_a_later_one() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice = setup.key_account(520).await;
        let alice_id = alice.user_id();
        let bob = setup.regular_account("bob", 521).await;
        bob.check(&alice_id).await;
        harness.network.slow_down("profile_field");
        let (before, after) = futures::join!(bob.check(&alice_id), async {
            harness.network.slow_request().await;
            setup.rotate(&alice).await;
            bob.check(&alice_id).await
        });
        assert_eq!(before.verdict(), IdentityVerdict::NoObjection);
        assert_eq!(after.verdict(), IdentityVerdict::Changed);
        assert_eq!(bob.identity.last_check(&alice_id).await.unwrap(), Some(after));
    });
}

/// Two accounts of one root ID checked at once: neither is forgotten.
#[test]
fn checks_at_once_forget_nothing() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    let hs2 = FakeMatrix::new(OTHER_SERVER);
    block_on(async {
        let alice_id = setup.key_account(530).await.user_id();
        let moved_id = setup.key_account_on(&hs2, OTHER_SERVER, 530).await.user_id();
        let bob = setup.federated_account("bob", 531, &hs2).await;
        let (one, other) = futures::join!(bob.check(&alice_id), bob.check(&moved_id));
        let accounts = |check: &IdentityCheck| check.key_identity.as_ref().unwrap().accounts.clone();
        assert_eq!(accounts(&one), KnownAccounts::This { others: Vec::new() });
        assert_eq!(
            accounts(&other),
            KnownAccounts::Others {
                accounts: vec![alice_id],
                rechecked: true,
            }
        );
    });
}

/// A contact that makes a new encryption identity has a minute to declare it.
/// From then on it is overdue, until the declaration is there. Only a check
/// finds that out.
#[test]
fn a_contact_has_a_minute_to_declare_a_new_identity() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let bob = setup.key_account(532).await;
        let carol = setup.regular_account("carol", 533).await;
        let user = bob.user_id();
        bob.identity.publish_declaration().await.unwrap();
        let declared = setup.server.shown_identity(&user).unwrap();
        let is_overdue = async || carol.identity.is_overdue(&user).await.unwrap();
        assert!(!is_overdue().await, "nobody has looked yet");
        carol.check(&user).await;
        assert!(!is_overdue().await);

        setup.server.replace_identity(&user).unwrap();
        for (later, expected) in [(0, false), (59, false), (1, true)] {
            harness.clock.advance(Duration::from_secs(later));
            assert!(!is_overdue().await);
            carol.check(&user).await;
            assert_eq!(is_overdue().await, expected, "{later} s later");
        }
        assert!(restarted(&carol.identity).is_overdue(&user).await.unwrap());

        setup.server.show_identity(&user, &declared).unwrap();
        assert!(is_overdue().await);
        carol.check(&user).await;
        assert!(!is_overdue().await);
    });
}

/// A root ID known from two accounts: when one of them cannot be checked
/// again, a third account does not count as checked against them.
#[test]
fn every_account_of_a_root_id_is_checked_again() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    let hs2 = FakeMatrix::new(OTHER_SERVER);
    block_on(async {
        let alice_id = setup.key_account(535).await.user_id();
        let moved_id = setup.key_account_on(&hs2, OTHER_SERVER, 535).await.user_id();
        let bob = setup.federated_account("bob", 536, &hs2).await;
        bob.check(&alice_id).await;
        let moved = bob.check(&moved_id).await;
        bob.confirm(&moved).await;
        let third_id = UserId::new(alice_id.as_str().replace(SERVER, "hs3.usir.test"));
        let known = |rechecked| KnownAccounts::Others {
            accounts: vec![alice_id.clone(), moved_id.clone()],
            rechecked,
        };
        let check = bob.check(&third_id).await;
        assert_eq!(check.key_identity.unwrap().accounts, known(true));
        for server in [SERVER, OTHER_SERVER] {
            harness.set_reachable(server, false);
            let check = bob.check(&third_id).await;
            assert_eq!(check.key_identity.unwrap().accounts, known(false));
            harness.set_reachable(server, true);
        }
    });
}

/// A profile field that is no canonical JSON is a declaration that fails,
/// not a missing one.
#[test]
fn a_declaration_outside_the_limits_of_canonical_json_is_malformed() {
    let harness = RealIdentityHarness::new();
    let setup = Setup::new(&harness);
    block_on(async {
        let alice_id = setup.key_account(540).await.user_id();
        let bob = setup.regular_account("bob", 541).await;
        let mut late = harness.network.profile(&alice_id).unwrap();
        late["ts"] = json!(START as f64 + 0.5);
        for json in [late, json!(1.5), json!("text"), json!([])] {
            harness.network.set_profile(&alice_id, json);
            let check = bob.check(&alice_id).await;
            let reason = DeclarationError::Malformed.code().to_owned();
            assert_eq!(
                check.key_identity.as_ref().unwrap().declaration,
                DeclarationStatus::Invalid { reason }
            );
            assert_eq!(check.verdict(), IdentityVerdict::Warning);
        }
    });
}

/// Publishing needs the private keys and this device's signature: it has one
/// without the other for a while after it was verified and after recovery.
#[test]
fn cross_signing_is_held_with_the_keys_and_the_signature() {
    let own = |has_private_keys, device_signed| OwnCrossSigning {
        master_key: Some(MasterKey::new("AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE")),
        has_private_keys,
        device_signed,
    };
    assert_eq!(held_master_key(&own(true, true)).unwrap(), [1; 32]);
    for (has_private_keys, device_signed) in [(true, false), (false, true), (false, false)] {
        let error = held_master_key(&own(has_private_keys, device_signed)).unwrap_err();
        assert_eq!(code(error), (ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_HELD.into()));
    }
}
