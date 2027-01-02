// SPDX-License-Identifier: AGPL-3.0-only

//! What the servers show the real provider in its tests.
//!
//! The fake Matrix server names master keys instead of having them, and has
//! no controls of what a profile shows. So the gateways of every provider go
//! through here: [`Profiles`] keeps the declarations in the profiles, and
//! [`Keys`] shows an Ed25519 key for the name of each master key. Whoever the
//! test stands for signs with the keys that [`Network`] has seen: those of
//! the master keys, and the seeds that the providers kept
//! ([`SeenSecretStore`]).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::Poll;
use std::time::Duration;

use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use ed25519_dalek::{Signer as _, SigningKey};
use futures::stream::BoxStream;
use serde_json::Value as Json;
use sha2::{Digest as _, Sha256};
use usir_testkit::archive::MemoryArchive;
use usir_testkit::identity::FakeDeclaration;
use usir_testkit::platform::MemorySecretStore;
use usir_testkit::server_api::FakeServerApi;
use usir_types::archive::codes as archive_codes;
use usir_types::archive::{
    ArchiveChange, ArchiveRow, ConversationRecord, FileReader, FileRecord, FileSpace, FileWriter, Imported,
    MessageRecord, Mutation, Window,
};
use usir_types::crypto::{
    CrossSigningReset, KeyRotationChain, KeyRotationPrepared, OldKeyBackups, OwnCrossSigning, PeerCrossSigning,
    PrivateKeys, ReauthCredential, RecoveryKey, RecoveryKeyCheck, RecoveryNote, RecoveryOutcome, RecoverySecret,
    RecoveryState, RoomKeysImported,
};
use usir_types::error::codes as client_codes;
use usir_types::identity::IdentityPublicKey;
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceTarget, KeyRule, Member, RoomEvent, Session, StateEvent, SyncItem, ToDeviceEvent,
    ToDeviceReport,
};
use usir_types::server_api::{
    KeyChallenge, KeyLogin, LoginResult, ReauthProof, ReauthScope, ReauthSigner, ReauthStarted, Reauthenticated,
    ServerAddress,
};
use usir_types::verification::{DeviceVerification, VerificationRequest};
use usir_types::{
    Archive, ConversationId, CryptoGateway, DeviceId, ErrorKind, EventId, FileId, MasterKey, MatrixGateway, MessageId,
    Result, RoomId, SecretAccess, SecretBytes, SecretStore, ServerApi, Timestamp, UserId, UsirError,
};

use super::super::DECLARATION_FIELD;
use crate::account_id;
use crate::b64;
use crate::canonical_json::{MAX_SAFE_INTEGER, Object, Value};
use crate::declaration::{self, DECLARATION_CTX, MASTER_SIG, ROTATION_CTX};
use crate::own;
use crate::seed::{IdentityKey, IdentitySeed};
use crate::signed::object_with;
use crate::signing::{PublicKey, SIG};

/// The declarations in the profiles of every server, and the keys to sign
/// others with.
#[derive(Default)]
pub(super) struct Network {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    profiles: HashMap<UserId, Json>,
    /// Every declaration that the test read or made, by what it says: set
    /// again, it is the same text.
    known: Vec<(FakeDeclaration, Json)>,
    /// Accounts whose server drops what is written to their profile.
    dropping: HashSet<UserId>,
    /// Servers whose profiles cannot be fetched.
    unreachable: HashSet<String>,
    /// Accounts whose profile the server does not show to strangers.
    private: HashSet<UserId>,
    /// The request whose next answer takes many turns.
    slow: Option<&'static str>,
    /// The master keys that the next look at an account still shows.
    outdated: HashMap<UserId, MasterKey>,
    /// The identity that a device goes on with until it asks its server.
    unheard: Option<MasterKey>,
    /// Every device that a to-device message went to.
    messaged: Vec<DeviceTarget>,
    /// The answer to the next to-device message, which does not arrive.
    lost_message: Option<Result<ToDeviceReport>>,
    /// The requests of the devices, by the name of the call.
    requests: Vec<&'static str>,
    /// How many requests get their answer before one does not, and whether
    /// the server does what that one asks for.
    breaks: Option<(usize, bool)>,
    /// The request whose next answer gets lost, and whether the server does
    /// what it asks for.
    breaks_at: Option<(&'static str, bool)>,
    /// The request for whose next answer the phone has no space.
    full_at: Option<&'static str>,
    /// No request gets an answer, and the server hears of none.
    is_offline: bool,
    /// How many more times a phone writes something down before it cannot, and
    /// whether that is written all the same.
    write_fails: Option<(usize, bool)>,
    /// The seed of every identity key that a provider kept.
    seeds: HashMap<PublicKey, IdentitySeed>,
    /// The private key of every master key that was shown.
    master_keys: HashMap<PublicKey, SigningKey>,
    /// What the fake server calls each master key that was shown.
    names: HashMap<MasterKey, MasterKey>,
    /// The fake server's own text for each private master key that a device
    /// gave out.
    private_keys: HashMap<Vec<u8>, SecretBytes>,
}

impl Inner {
    /// Fails when the phone has no space for what `request` brings.
    fn has_space_for(&mut self, request: &str) -> Result<()> {
        match self.full_at.take_if(|full_at| *full_at == request) {
            None => Ok(()),
            Some(_) => {
                let (kind, code) = (ErrorKind::Conflict, archive_codes::STORAGE_FULL);
                Err(UsirError::new(kind, code, "no space for the answer"))
            }
        }
    }
}

/// Counts one more against `failure`, which comes after a number of others.
/// When it is this one, answers whether it is done all the same.
fn fails_now(failure: &mut Option<(usize, bool)>) -> Option<bool> {
    let now = failure.take_if(|(others, _)| *others == 0);
    if let Some((others, _)) = failure {
        *others -= 1;
    }
    now.map(|(_, is_done)| is_done)
}

/// More turns than anything takes in these tests.
const SLOW_TURNS: usize = 10_000;

/// The Ed25519 key of a master key that the fake server names.
fn signing_key(name: &MasterKey) -> SigningKey {
    SigningKey::from_bytes(&Sha256::digest(name.as_str()).into())
}

/// The same as text, as secret storage and a backup have it.
fn private_key(name: &MasterKey) -> SecretBytes {
    SecretBytes::new(STANDARD_NO_PAD.encode(signing_key(name).to_bytes()).into_bytes())
}

fn key_bytes(key: &IdentityPublicKey) -> PublicKey {
    b64::decode_array(key.as_str()).expect("an identity key")
}

fn text(key: &PublicKey) -> IdentityPublicKey {
    IdentityPublicKey::new(b64::encode(key))
}

fn shown(key: &PublicKey) -> MasterKey {
    MasterKey::new(STANDARD_NO_PAD.encode(key))
}

impl Network {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().expect("the network of the test")
    }

    /// The master key shown for the one that the fake server names.
    pub(super) fn master_key(&self, name: &MasterKey) -> MasterKey {
        let key = signing_key(name);
        let public = key.verifying_key().to_bytes();
        let mut inner = self.lock();
        inner.master_keys.insert(public, key);
        inner.names.insert(shown(&public), name.clone());
        shown(&public)
    }

    /// What the fake server calls `master_key`, one that was shown.
    fn name(&self, master_key: &MasterKey) -> MasterKey {
        let name = self.lock().names.get(master_key).cloned();
        name.expect("a master key that was shown")
    }

    /// `item` of the fake server as a provider gets it.
    pub(super) fn item(&self, item: SyncItem) -> SyncItem {
        match item {
            SyncItem::ToDevice(event) => SyncItem::ToDevice(ToDeviceEvent {
                sender_master_key: event.sender_master_key.map(|name| self.master_key(&name)),
                ..event
            }),
            item => item,
        }
    }

    /// What the profile of `user` holds.
    pub(super) fn profile(&self, user: &UserId) -> Option<Json> {
        self.lock().profiles.get(user).cloned()
    }

    /// Writes `json` into the profile of `user`, whatever it is.
    pub(super) fn set_profile(&self, user: &UserId, json: Json) {
        self.lock().profiles.insert(user.clone(), json);
    }

    /// The next answer to `request` arrives long after everything else that
    /// runs at the same time.
    pub(super) fn slow_down(&self, request: &'static str) {
        self.lock().slow = Some(request);
    }

    /// Waits until the slow request was made.
    pub(super) async fn slow_request(&self) {
        for _ in 0..SLOW_TURNS {
            if self.lock().slow.is_none() {
                return;
            }
            turn().await;
        }
        panic!("the slow request was never made");
    }

    /// The next look at the cross-signing of `user` still shows
    /// `master_key`.
    pub(super) fn show_once(&self, user: &UserId, master_key: MasterKey) {
        self.lock().outdated.insert(user.clone(), master_key);
    }

    /// The account has another identity by now. Its device goes on with
    /// `master_key`, which it held, until it asks for that, as the real client
    /// does. The one of the fake server knows at once.
    pub(super) fn has_not_heard(&self, master_key: MasterKey) {
        self.lock().unheard = Some(master_key);
    }

    /// The devices that to-device messages went to since the last call.
    pub(super) fn messaged(&self) -> Vec<DeviceTarget> {
        std::mem::take(&mut self.lock().messaged)
    }

    /// The next to-device message does not arrive, and gets `answer`.
    pub(super) fn lose_message(&self, answer: Result<ToDeviceReport>) {
        self.lock().lost_message = Some(answer);
    }

    /// The requests since the last call.
    pub(super) fn requests(&self) -> Vec<&'static str> {
        std::mem::take(&mut self.lock().requests)
    }

    /// The connection breaks after `answered` more requests: the next one
    /// gets no answer, and only when it is `heard` the server does what it
    /// asks for.
    pub(super) fn break_after(&self, answered: usize, heard: bool) {
        self.lock().breaks = Some((answered, heard));
    }

    /// The connection breaks at the next `request`, which is `heard` or not.
    pub(super) fn break_at(&self, request: &'static str, heard: bool) {
        self.lock().breaks_at = Some((request, heard));
    }

    /// The phone has no space for what the next `request` brings.
    pub(super) fn fill_at(&self, request: &'static str) {
        self.lock().full_at = Some(request);
    }

    /// Whether the connection still is to break.
    pub(super) fn is_whole(&self) -> bool {
        self.lock().breaks.is_some()
    }

    /// Whether there is no connection at all.
    pub(super) fn set_offline(&self, is_offline: bool) {
        self.lock().is_offline = is_offline;
    }

    /// The phone writes down `written` more things, in its secure storage or
    /// its archive, and the next one fails, which `is_done` all the same or
    /// not.
    pub(super) fn fail_to_write_after(&self, written: usize, is_done: bool) {
        self.lock().write_fails = Some((written, is_done));
    }

    /// Nothing is to break or fail any more. Answers whether anything did
    /// since that was asked for.
    pub(super) fn mend(&self) -> bool {
        let mut inner = self.lock();
        let left = [inner.breaks.take().is_some(), inner.write_fails.take().is_some()];
        left == [false; 2]
    }

    /// Whether writing something down still is to fail.
    pub(super) fn can_write(&self) -> bool {
        self.lock().write_fails.is_some()
    }

    /// The request `name`, for which the server does `work`. Its answer takes
    /// a while.
    async fn request<T>(&self, name: &'static str, work: impl Future<Output = Result<T>> + Send) -> Result<T> {
        let broken = {
            let mut inner = self.lock();
            inner.requests.push(name);
            inner.has_space_for(name)?;
            let broken = fails_now(&mut inner.breaks);
            let broken_here = inner.breaks_at.take_if(|(request, _)| *request == name);
            let broken = broken.or(broken_here.map(|(_, heard)| heard));
            inner.is_offline.then_some(false).or(broken)
        };
        match broken {
            None => {
                let answer = work.await;
                self.arrives(name).await;
                answer
            }
            Some(heard) => {
                if heard {
                    let _ = work.await;
                }
                Err(UsirError::network("the connection broke"))
            }
        }
    }

    /// Something that a phone writes down, which `work` does.
    async fn write<T>(&self, work: impl Future<Output = Result<T>> + Send) -> Result<T> {
        turn().await;
        let fails = fails_now(&mut self.lock().write_fails);
        match fails {
            None => work.await,
            Some(is_done) => {
                if is_done {
                    let _ = work.await;
                }
                Err(UsirError::internal("the phone cannot write that down"))
            }
        }
    }

    /// Waits until the answer to `request` arrives. Whatever else runs at
    /// the same time goes on meanwhile.
    async fn arrives(&self, request: &str) {
        let slow = self.lock().slow.take_if(|slow| *slow == request).is_some();
        for _ in 0..if slow { SLOW_TURNS } else { 1 } {
            turn().await;
        }
    }

    /// What the declaration in the profile of `user` says.
    pub(super) fn declaration(&self, user: &UserId) -> Option<FakeDeclaration> {
        let mut inner = self.lock();
        let json = inner.profiles.get(user)?.clone();
        if let Some((known, _)) = inner.known.iter().find(|(_, of)| *of == json) {
            return Some(known.clone());
        }
        let value = Value::from_json(&json).expect("a provider writes canonical JSON");
        let says = match declaration::verify_but_master_key(&value, user.as_str()) {
            Ok(declaration) => FakeDeclaration::Signed {
                user_id: user.clone(),
                chain: declaration.keys.iter().map(text).collect(),
                master_key: shown(&declaration.cross_signing_master_key),
                master_signed: true,
                ts: declaration.ts.as_millis(),
            },
            Err(error) => panic!("a provider published a declaration that fails: {error}"),
        };
        inner.known.push((says.clone(), json));
        Some(says)
    }

    /// Puts a declaration that says `says` into the profile of `user`, or
    /// removes the one there.
    pub(super) fn set_declaration(&self, user: &UserId, says: Option<FakeDeclaration>) {
        let json = says.map(|says| self.signed(user, &says));
        let profiles = &mut self.lock().profiles;
        match json {
            Some(json) => drop(profiles.insert(user.clone(), json)),
            None => drop(profiles.remove(user)),
        }
    }

    /// A declaration that says `says`, as it can stand in the profile of
    /// `user`: the one that did, or a new one.
    pub(super) fn signed(&self, user: &UserId, says: &FakeDeclaration) -> Json {
        let mut inner = self.lock();
        if let Some((_, json)) = inner.known.iter().find(|(known, _)| known == says) {
            return json.clone();
        }
        let json = inner.sign(user, says).to_json();
        inner.known.push((says.clone(), json.clone()));
        json
    }

    pub(super) fn keep_declarations(&self, user: &UserId, keep: bool) {
        let mut inner = self.lock();
        match keep {
            true => inner.dropping.remove(user),
            false => inner.dropping.insert(user.clone()),
        };
    }

    pub(super) fn set_reachable(&self, server_name: &str, reachable: bool) {
        let mut inner = self.lock();
        match reachable {
            true => inner.unreachable.remove(server_name),
            false => inner.unreachable.insert(server_name.to_owned()),
        };
    }

    /// From now on the server refuses to show the profile of `user`.
    pub(super) fn keep_private(&self, user: &UserId) {
        self.lock().private.insert(user.clone());
    }
}

impl Inner {
    fn identity_key(&self, key: &IdentityPublicKey) -> IdentityKey {
        self.seeds
            .get(&key_bytes(key))
            .expect("the seed of a key that a provider kept")
            .identity_key()
    }

    /// The declaration in the profile of `user` that says `says`, signed with
    /// the keys it names.
    fn sign(&self, user: &UserId, says: &FakeDeclaration) -> Value {
        match says {
            FakeDeclaration::Signed {
                user_id,
                chain,
                master_key,
                master_signed,
                ts,
            } => {
                let master_key = STANDARD_NO_PAD.decode(master_key.as_str()).expect("a master key");
                let master = self
                    .master_keys
                    .get(master_key.as_slice())
                    .expect("the private key of a master key that was shown");
                self.sign_with(user_id, chain, master, *master_signed, *ts)
            }
            FakeDeclaration::Invalid { reason } => {
                assert_eq!(reason, "bad_signature", "the only one the suite uses");
                // The account's root key and one of the master keys, and a
                // signature that is the master key's.
                let is_root = |key: &PublicKey| Some(account_id::key_localpart(key).as_str()) == user.localpart();
                let root = self.seeds.keys().find(|key| is_root(key)).expect("the root key");
                let master = self.master_keys.values().next().expect("a master key");
                let mut object = match self.sign_with(user, &[text(root)], master, true, 0) {
                    Value::Object(object) => object,
                    _ => unreachable!("a declaration is an object"),
                };
                let other = object[MASTER_SIG].clone();
                object.insert(SIG.to_owned(), other);
                Value::Object(object)
            }
        }
    }

    fn sign_with(
        &self,
        user: &UserId,
        chain: &[IdentityPublicKey],
        master: &SigningKey,
        master_signed: bool,
        ts: i64,
    ) -> Value {
        let (Some(root), Some(current)) = (chain.first(), chain.last()) else {
            // Without a key there is nothing to sign with.
            return Value::Object(object_with(DECLARATION_CTX, vec![("chain", Value::Array(Vec::new()))]));
        };
        let statements = chain.windows(2).map(|keys| self.rotation(&keys[0], &keys[1])).collect();
        // Canonical JSON holds no time out of range, so that nobody signs one.
        let signed_ts = ts.clamp(0, MAX_SAFE_INTEGER);
        let mut object = object_with(
            DECLARATION_CTX,
            vec![
                ("root_key", root.as_str().into()),
                ("current_key", current.as_str().into()),
                ("chain", Value::Array(statements)),
                ("user_id", user.as_str().into()),
                (
                    "cross_signing_master_key",
                    b64::encode(&master.verifying_key().to_bytes()).into(),
                ),
                ("ts", signed_ts.into()),
            ],
        );
        let mut message = canonical(&object);
        if !master_signed {
            // By the master key, but of something else.
            message.push(b' ');
        }
        let master_sig = b64::encode(&master.sign(&message).to_bytes());
        object.insert(MASTER_SIG.to_owned(), master_sig.into());
        self.identity_key(current).sign(&mut object).expect("canonical JSON");
        object.insert("ts".to_owned(), ts.into());
        Value::Object(object)
    }

    /// A rotation statement, also from a key to itself.
    fn rotation(&self, prev: &IdentityPublicKey, new: &IdentityPublicKey) -> Value {
        let mut object = object_with(
            ROTATION_CTX,
            vec![
                ("prev_key", prev.as_str().into()),
                ("new_key", new.as_str().into()),
                ("ts", 0.into()),
            ],
        );
        self.identity_key(prev).sign(&mut object).expect("canonical JSON");
        Value::Object(object)
    }
}

fn canonical(object: &Object) -> Vec<u8> {
    let text = Value::Object(object.clone()).to_canonical();
    text.expect("canonical JSON").into_bytes()
}

/// Lets whatever else runs at the same time go first.
pub(super) async fn turn() {
    let mut waited = false;
    std::future::poll_fn(|context| {
        if waited {
            return Poll::Ready(());
        }
        waited = true;
        context.waker().wake_by_ref();
        Poll::Pending
    })
    .await;
}

/// The secure storage of a device. The network sees the seeds put there.
#[derive(Default)]
pub(super) struct SeenSecretStore {
    pub(super) store: MemorySecretStore,
    pub(super) network: Arc<Network>,
    /// How often the seed was asked for.
    pub(super) seed_reads: AtomicUsize,
}

#[async_trait]
impl SecretStore for SeenSecretStore {
    async fn get(&self, name: &str) -> Result<Option<SecretBytes>> {
        turn().await;
        self.seed_reads
            .fetch_add(usize::from(name == own::SEED_NAME), Ordering::Relaxed);
        self.store.get(name).await
    }

    async fn put_with_access(&self, name: &str, secret: SecretBytes, access: SecretAccess) -> Result<()> {
        if [own::SEED_NAME, own::SECOND_SEED_NAME].contains(&name)
            && let Ok(seed) = own::seed_from_secret(&secret)
        {
            let public = seed.identity_key().public_key();
            self.network.lock().seeds.insert(public, seed);
        }
        let put = self.store.put_with_access(name, secret, access);
        self.network.write(put).await
    }

    async fn delete(&self, name: &str) -> Result<()> {
        self.network.write(self.store.delete(name)).await
    }
}

/// The crypto gateway of a device of the fake server, with a master key for
/// each name of one.
pub(super) struct Keys {
    pub(super) device: Arc<dyn CryptoGateway>,
    pub(super) network: Arc<Network>,
    /// What opening secret storage fails with, and asking for a device of the
    /// account.
    pub(super) fails: Mutex<Option<UsirError>>,
    /// The server refuses to store a secret.
    pub(super) refuses_secrets: AtomicBool,
    /// How often secret storage was opened to read a secret.
    pub(super) reads: AtomicUsize,
    /// How often private keys of a backup came.
    pub(super) imports: AtomicUsize,
    /// How often the server was asked for the account's own identity.
    pub(super) looks: AtomicUsize,
}

impl Keys {
    pub(super) fn new(device: Arc<dyn CryptoGateway>, network: Arc<Network>) -> Self {
        Self {
            device,
            network,
            fails: Mutex::default(),
            refuses_secrets: AtomicBool::new(false),
            reads: AtomicUsize::new(0),
            imports: AtomicUsize::new(0),
            looks: AtomicUsize::new(0),
        }
    }

    /// Opening secret storage fails with `code` from now on, or works; and
    /// so does asking for a device of the account.
    pub(super) fn fail(&self, code: Option<&str>) {
        let kind = if code == Some(client_codes::NETWORK) {
            ErrorKind::Network
        } else {
            ErrorKind::InvalidInput
        };
        let error = code.map(|code| UsirError::new(kind, code, "secret storage does not open"));
        *self.fails.lock().unwrap() = error;
    }

    async fn opened(&self, request: &str) -> Result<()> {
        self.network.arrives(request).await;
        self.fails.lock().unwrap().clone().map_or(Ok(()), Err)
    }

    fn peer(&self, peer: PeerCrossSigning) -> PeerCrossSigning {
        PeerCrossSigning {
            master_key: peer.master_key.map(|name| self.network.master_key(&name)),
            ..peer
        }
    }
}

#[async_trait]
impl CryptoGateway for Keys {
    async fn bootstrap_cross_signing(&self) -> Result<()> {
        let made = self.device.bootstrap_cross_signing();
        self.network.request("bootstrap_cross_signing", made).await
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        let shown = async {
            self.network.arrives("own_cross_signing").await;
            self.looks.fetch_add(1, Ordering::Relaxed);
            self.network.lock().unheard = None;
            let own = self.device.own_cross_signing().await?;
            Ok(OwnCrossSigning {
                master_key: own.master_key.map(|name| self.network.master_key(&name)),
                ..own
            })
        };
        self.network.request("own_cross_signing", shown).await
    }

    async fn held_master_key(&self) -> Result<Option<MasterKey>> {
        self.network.arrives("held_master_key").await;
        if let Some(held) = self.network.lock().unheard.clone() {
            return Ok(Some(held));
        }
        let held = self.device.held_master_key().await?;
        Ok(held.map(|name| self.network.master_key(&name)))
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        Ok(self.peer(self.device.peer_cross_signing(user).await?))
    }

    async fn fetch_peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        let peer = self.peer(self.device.fetch_peer_cross_signing(user).await?);
        let outdated = self.network.lock().outdated.remove(user);
        self.network.arrives("fetch_peer_cross_signing").await;
        Ok(PeerCrossSigning {
            master_key: outdated.or(peer.master_key),
            ..peer
        })
    }

    fn generate_recovery_key(&self) -> Result<RecoveryKey> {
        self.device.generate_recovery_key()
    }

    fn read_recovery_key(&self, text: &str) -> Result<Option<RecoveryKey>> {
        self.device.read_recovery_key(text)
    }

    async fn recovery_state(&self) -> Result<RecoveryState> {
        let state = self.device.recovery_state();
        self.network.request("recovery_state", state).await
    }

    async fn default_recovery_key(&self) -> Result<Option<RecoveryKeyCheck>> {
        let key = self.device.default_recovery_key();
        self.network.request("default_recovery_key", key).await
    }

    async fn default_recovery_key_id(&self) -> Result<Option<String>> {
        let key_id = self.device.default_recovery_key_id();
        self.network.request("default_recovery_key_id", key_id).await
    }

    async fn recovery_note(&self) -> Result<Option<RecoveryNote>> {
        let note = self.device.recovery_note();
        self.network.request("recovery_note", note).await
    }

    async fn set_recovery_note(&self, note: &RecoveryNote) -> Result<()> {
        let set = self.device.set_recovery_note(note);
        self.network.request("set_recovery_note", set).await
    }

    async fn opens_recovery_key(&self, secret: &RecoverySecret) -> Result<bool> {
        let opens = self.device.opens_recovery_key(secret);
        self.network.request("opens_recovery_key", opens).await
    }

    async fn opens(&self, secret: &RecoverySecret, check: &RecoveryKeyCheck) -> Result<bool> {
        self.device.opens(secret, check).await
    }

    async fn recovery_key_check(&self, secret: &RecoverySecret) -> Result<RecoveryKeyCheck> {
        self.device.recovery_key_check(secret).await
    }

    async fn enable_recovery(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        let enabled = self.device.enable_recovery(secret);
        self.network.request("enable_recovery", enabled).await
    }

    async fn recover(&self, secret: &RecoverySecret) -> Result<RecoveryOutcome> {
        let recovered = async {
            self.opened("recover").await?;
            self.device.recover(secret).await
        };
        self.network.request("recover", recovered).await
    }

    async fn reset_key_backup(&self, recovery: &RecoverySecret) -> Result<()> {
        let reset = self.device.reset_key_backup(recovery);
        self.network.request("reset_key_backup", reset).await
    }

    async fn restore_room_keys_from_backup(&self) -> Result<u64> {
        let restored = async {
            self.network.arrives("restore_room_keys_from_backup").await;
            self.device.restore_room_keys_from_backup().await
        };
        self.network.request("restore_room_keys_from_backup", restored).await
    }

    async fn restore_room_keys_with(&self, secret: &RecoverySecret) -> Result<u64> {
        let restored = async {
            self.opened("restore_room_keys_with").await?;
            self.device.restore_room_keys_with(secret).await
        };
        self.network.request("restore_room_keys_with", restored).await
    }

    async fn prepare_key_rotation(
        &self,
        current: &RecoverySecret,
        new: &RecoverySecret,
        chain: &Value,
    ) -> Result<KeyRotationPrepared> {
        let prepared = self.device.prepare_key_rotation(current, new, chain);
        self.network.request("prepare_key_rotation", prepared).await
    }

    async fn key_rotation_chain(&self, recovery: &RecoverySecret) -> Result<KeyRotationChain> {
        let chain = async {
            self.opened("key_rotation_chain").await?;
            self.device.key_rotation_chain(recovery).await
        };
        self.network.request("key_rotation_chain", chain).await
    }

    async fn pause_for_key_rotation(&self) -> Result<()> {
        self.network.arrives("pause_for_key_rotation").await;
        self.device.pause_for_key_rotation().await
    }

    async fn resume_after_key_rotation(&self) -> Result<()> {
        self.network.arrives("resume_after_key_rotation").await;
        self.device.resume_after_key_rotation().await
    }

    fn paused_for_key_rotation(&self) -> Result<bool> {
        self.device.paused_for_key_rotation()
    }

    async fn abandon_key_rotation(&self, new: &RecoverySecret) -> Result<()> {
        let abandoned = self.device.abandon_key_rotation(new);
        self.network.request("abandon_key_rotation", abandoned).await
    }

    async fn set_default_recovery_key(&self, new: &RecoverySecret) -> Result<()> {
        let set = self.device.set_default_recovery_key(new);
        self.network.request("set_default_recovery_key", set).await
    }

    async fn finish_key_rotation(&self, recovery: &RecoverySecret) -> Result<OldKeyBackups> {
        let finished = self.device.finish_key_rotation(recovery);
        self.network.request("finish_key_rotation", finished).await
    }

    async fn secret(&self, recovery: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        let secret = async {
            self.reads.fetch_add(1, Ordering::Relaxed);
            self.opened("secret").await?;
            self.device.secret(recovery, name).await
        };
        self.network.request("secret", secret).await
    }

    async fn set_secret(&self, recovery: &RecoverySecret, name: &str, value: &SecretBytes) -> Result<()> {
        let stored = async {
            self.opened("set_secret").await?;
            if self.refuses_secrets.load(Ordering::Relaxed) {
                return Err(UsirError::new(
                    ErrorKind::Unavailable,
                    "M_UNKNOWN",
                    "the server stores nothing now",
                ));
            }
            self.device.set_secret(recovery, name, value).await
        };
        self.network.request("set_secret", stored).await
    }

    async fn cross_signing_master_secret(&self, recovery: &RecoverySecret) -> Result<Option<SecretBytes>> {
        let secret = async {
            self.opened("cross_signing_master_secret").await?;
            if self.device.cross_signing_master_secret(recovery).await?.is_none() {
                return Ok(None);
            }
            // It is the account's current one, or the call above fails.
            let name = self.device.own_cross_signing().await?.master_key;
            Ok(Some(private_key(&name.expect("the account has a master key"))))
        };
        self.network.request("cross_signing_master_secret", secret).await
    }

    async fn last_held_master_key(&self) -> Result<Option<MasterKey>> {
        self.network.arrives("last_held_master_key").await;
        let held = self.device.last_held_master_key().await?;
        Ok(held.map(|name| self.network.master_key(&name)))
    }

    async fn export_private_keys(&self) -> Result<PrivateKeys> {
        self.network.arrives("export_private_keys").await;
        let mut keys = self.device.export_private_keys().await?;
        if let Some(cross_signing) = &mut keys.cross_signing {
            let name = self.device.last_held_master_key().await?.expect("it holds the keys");
            let shown = private_key(&name);
            let own = std::mem::replace(&mut cross_signing.master, shown.clone());
            self.network.lock().private_keys.insert(shown.expose().to_vec(), own);
        }
        Ok(keys)
    }

    /// When the connection breaks although this was heard, the device has taken
    /// the keys, and could not tell the server that it has.
    async fn import_private_keys(&self, keys: &PrivateKeys) -> Result<RecoveryOutcome> {
        self.imports.fetch_add(1, Ordering::Relaxed);
        let mut keys = keys.clone();
        if let Some(cross_signing) = &mut keys.cross_signing {
            let own = self
                .network
                .lock()
                .private_keys
                .get(cross_signing.master.expose())
                .cloned();
            cross_signing.master = own.unwrap_or_else(|| cross_signing.master.clone());
        }
        self.network
            .request("import_private_keys", self.device.import_private_keys(&keys))
            .await
    }

    async fn export_room_keys(&self) -> Result<BoxStream<'static, Result<Json>>> {
        self.device.export_room_keys().await
    }

    async fn import_room_keys(&self, room_keys: Vec<Json>) -> Result<RoomKeysImported> {
        self.network.arrives("import_room_keys").await;
        self.network.lock().has_space_for("import_room_keys")?;
        self.device.import_room_keys(room_keys).await
    }

    async fn request_verification(&self) -> Result<Arc<dyn DeviceVerification>> {
        self.device.request_verification().await
    }

    fn verification_requests(&self) -> BoxStream<'static, Vec<VerificationRequest>> {
        self.device.verification_requests()
    }

    async fn accept_verification(&self, id: &str) -> Result<Arc<dyn DeviceVerification>> {
        self.device.accept_verification(id).await
    }

    async fn create_default_recovery_key(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        let created = self.device.create_default_recovery_key(secret);
        self.network.request("create_default_recovery_key", created).await
    }

    async fn start_cross_signing_reset(&self) -> Result<MasterKey> {
        self.network.arrives("start_cross_signing_reset").await;
        let made = self.device.start_cross_signing_reset().await?;
        Ok(self.network.master_key(&made))
    }

    async fn submit_cross_signing_reset(&self) -> Result<CrossSigningReset> {
        let submitted = self.device.submit_cross_signing_reset();
        self.network.request("submit_cross_signing_reset", submitted).await
    }

    async fn finish_cross_signing_reset(&self, credential: &ReauthCredential) -> Result<()> {
        let finished = self.device.finish_cross_signing_reset(credential);
        self.network.request("finish_cross_signing_reset", finished).await
    }

    async fn store_cross_signing_keys(&self, recovery: &RecoverySecret, master_key: &MasterKey) -> Result<()> {
        let name = self.network.name(master_key);
        let stored = self.device.store_cross_signing_keys(recovery, &name);
        self.network.request("store_cross_signing_keys", stored).await
    }

    async fn discard_outbound_room_keys(&self) -> Result<()> {
        self.network.arrives("discard_outbound_room_keys").await;
        self.device.discard_outbound_room_keys().await
    }

    async fn sign_with_device_key(&self, message: &str) -> Result<[u8; 64]> {
        self.network.arrives("sign_with_device_key").await;
        self.device.sign_with_device_key(message).await
    }

    async fn own_device_signing_key(&self, device: &DeviceId) -> Result<Option<[u8; 32]>> {
        self.opened("own_device_signing_key").await?;
        self.device.own_device_signing_key(device).await
    }
}

/// The Matrix gateway of a device of the fake server, with the profiles of
/// the [`Network`].
pub(super) struct Profiles {
    pub(super) device: Arc<dyn MatrixGateway>,
    pub(super) network: Arc<Network>,
}

#[async_trait]
impl MatrixGateway for Profiles {
    async fn profile_field(&self, user: &UserId, field: &str) -> Result<Option<Json>> {
        let answer = {
            let inner = self.network.lock();
            let server = user.server_name();
            if server.is_some_and(|server| inner.unreachable.contains(server)) {
                Err(UsirError::new(
                    ErrorKind::Network,
                    client_codes::NETWORK,
                    "the profile's server could not be reached",
                ))
            } else if inner.private.contains(user) {
                let message = "the profile is not for strangers";
                Err(UsirError::new(ErrorKind::Forbidden, "M_FORBIDDEN", message))
            } else {
                Ok(inner.profiles.get(user).cloned())
            }
        };
        let shown = async {
            self.network.arrives("profile_field").await;
            match field {
                DECLARATION_FIELD => answer,
                // The rest is with the fake server.
                _ => {
                    answer?;
                    self.device.profile_field(user, field).await
                }
            }
        };
        self.network.request("profile_field", shown).await
    }

    async fn set_profile_field(&self, field: &str, value: Option<Json>) -> Result<()> {
        assert_eq!(field, DECLARATION_FIELD);
        let user = self.device.session().expect("only a logged-in device writes").user_id;
        let written = async {
            // The server says whether the account may.
            self.device.set_profile_field(field, value.clone()).await?;
            self.network.arrives("set_profile_field").await;
            let mut inner = self.network.lock();
            if !inner.dropping.contains(&user) {
                match value {
                    Some(value) => inner.profiles.insert(user, value),
                    None => inner.profiles.remove(&user),
                };
            }
            Ok(())
        };
        self.network.request("set_profile_field", written).await
    }

    fn session(&self) -> Option<Session> {
        self.device.session()
    }

    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>> {
        let shown = |device: DeviceInfo| DeviceInfo {
            signed_by: device.signed_by.map(|name| self.network.master_key(&name)),
            ..device
        };
        let devices = async {
            self.network.arrives("devices").await;
            let devices = self.device.devices(user).await?;
            Ok(devices.into_iter().map(shown).collect())
        };
        self.network.request("devices", devices).await
    }

    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Json,
    ) -> Result<ToDeviceReport> {
        let name = {
            let mut inner = self.network.lock();
            if let Some(answer) = inner.lost_message.take() {
                return answer;
            }
            inner.messaged.extend_from_slice(targets);
            inner.names.get(signed_by).cloned()
        };
        let signed_by = name.as_ref().unwrap_or(signed_by);
        let sent = self.device.send_to_device(event_type, targets, signed_by, content);
        self.network.request("send_to_device", sent).await
    }

    // The provider uses nothing else.

    async fn login_with_token(&self, _: &str, _: &DeviceId) -> Result<Session> {
        Err(unused())
    }

    async fn restore_session(&self, _: Session) -> Result<()> {
        Err(unused())
    }

    async fn sync_once(&self, _: Duration) -> Result<Vec<SyncItem>> {
        Err(unused())
    }

    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        self.device.subscribe()
    }

    async fn create_room(&self, _: CreateRoom) -> Result<RoomId> {
        Err(unused())
    }

    async fn invite(&self, _: &RoomId, _: &UserId) -> Result<()> {
        Err(unused())
    }

    async fn join(&self, _: &RoomId) -> Result<()> {
        Err(unused())
    }

    async fn leave(&self, _: &RoomId) -> Result<()> {
        Err(unused())
    }

    async fn join_via(&self, _: &RoomId, _: &[String]) -> Result<()> {
        Err(unused())
    }

    async fn knock(&self, _: &RoomId, _: &[String], _: Option<&str>) -> Result<()> {
        Err(unused())
    }

    async fn kick(&self, _: &RoomId, _: &UserId, _: Option<&str>) -> Result<()> {
        Err(unused())
    }

    async fn ban(&self, _: &RoomId, _: &UserId, _: Option<&str>) -> Result<()> {
        Err(unused())
    }

    async fn unban(&self, _: &RoomId, _: &UserId, _: Option<&str>) -> Result<()> {
        Err(unused())
    }

    async fn state(&self, _: &RoomId, _: &str, _: &str) -> Result<Option<Json>> {
        Err(unused())
    }

    async fn room_state(&self, _: &RoomId) -> Result<Vec<RoomEvent>> {
        Err(unused())
    }

    async fn members(&self, _: &RoomId) -> Result<Vec<Member>> {
        Err(unused())
    }

    async fn set_key_rule(&self, _: &RoomId, _: KeyRule) -> Result<()> {
        Err(unused())
    }

    fn key_rule(&self, _: &RoomId) -> Option<KeyRule> {
        None
    }

    async fn send_state(&self, _: &RoomId, _: StateEvent) -> Result<EventId> {
        Err(unused())
    }

    async fn send_message(&self, _: &RoomId, _: &str, _: Json) -> Result<EventId> {
        Err(unused())
    }

    async fn room_account_data(&self, _: &RoomId, _: &str) -> Result<Option<Json>> {
        Err(unused())
    }

    async fn set_room_account_data(&self, _: &RoomId, _: &str, _: Json) -> Result<()> {
        Err(unused())
    }
}

fn unused() -> UsirError {
    UsirError::unsupported("a provider calls nothing else")
}

/// The server of an account as a phone reaches it: these requests break like
/// all others.
pub(super) struct Reached {
    pub(super) api: FakeServerApi,
    pub(super) network: Arc<Network>,
    /// What it answers instead of replacing a key.
    pub(super) says: Option<Result<()>>,
}

#[async_trait]
impl ServerApi for Reached {
    fn address(&self) -> &ServerAddress {
        self.api.address()
    }

    fn server_time(&self) -> Option<Timestamp> {
        self.api.server_time()
    }

    async fn key_challenge(&self, user: Option<&UserId>) -> Result<KeyChallenge> {
        let made = self.api.key_challenge(user);
        self.network.request("key_challenge", made).await
    }

    async fn verify_key(&self, login: &KeyLogin) -> Result<LoginResult> {
        let verified = self.api.verify_key(login);
        self.network.request("verify_key", verified).await
    }

    async fn rotate_key(&self, proof: &Json) -> Result<()> {
        let rotated = async {
            self.network.arrives("rotate_key").await;
            match &self.says {
                Some(says) => says.clone(),
                None => self.api.rotate_key(proof).await,
            }
        };
        self.network.request("rotate_key", rotated).await
    }

    async fn start_signed_reauth(
        &self,
        scope: &ReauthScope,
        user: &UserId,
        signer: ReauthSigner,
    ) -> Result<ReauthStarted> {
        let started = self.api.start_signed_reauth(scope, user, signer);
        self.network.request("start_signed_reauth", started).await
    }

    async fn verify_reauth(&self, proof: &ReauthProof) -> Result<Reauthenticated> {
        let verified = self.api.verify_reauth(proof);
        self.network.request("verify_reauth", verified).await
    }
}

/// An archive that takes a turn for each request, as one on a disk does.
#[derive(Default)]
pub(super) struct SlowArchive {
    pub(super) archive: MemoryArchive,
    pub(super) network: Arc<Network>,
}

#[async_trait]
impl Archive for SlowArchive {
    async fn commit(&self, mutations: Vec<Mutation>) -> Result<Vec<ArchiveChange>> {
        self.network.write(self.archive.commit(mutations)).await
    }

    async fn record(&self, module: &str, key: &str) -> Result<Option<Vec<u8>>> {
        turn().await;
        self.archive.record(module, key).await
    }

    async fn records(&self, module: &str, prefix: &str) -> Result<Vec<(String, Vec<u8>)>> {
        turn().await;
        self.archive.records(module, prefix).await
    }

    async fn export(&self, after: Option<&ArchiveRow>, limit: usize) -> Result<Vec<ArchiveRow>> {
        turn().await;
        self.archive.export(after, limit).await
    }

    async fn import(&self, rows: Vec<ArchiveRow>) -> Result<Imported> {
        self.network.write(self.archive.import(rows)).await
    }

    async fn conversation(&self, id: &ConversationId) -> Result<Option<ConversationRecord>> {
        turn().await;
        self.archive.conversation(id).await
    }

    async fn message(&self, conversation: &ConversationId, id: &MessageId) -> Result<Option<MessageRecord>> {
        turn().await;
        self.archive.message(conversation, id).await
    }

    async fn message_of_event(&self, conversation: &ConversationId, event: &EventId) -> Result<Option<MessageRecord>> {
        turn().await;
        self.archive.message_of_event(conversation, event).await
    }

    async fn create_file(&self, size: Option<u64>) -> Result<Box<dyn FileWriter>> {
        turn().await;
        self.archive.create_file(size).await
    }

    async fn open_file(&self, id: &FileId) -> Result<Arc<dyn FileReader>> {
        turn().await;
        self.archive.open_file(id).await
    }

    async fn files_of(&self, conversation: &ConversationId, messages: &[MessageId]) -> Result<Vec<FileRecord>> {
        turn().await;
        self.archive.files_of(conversation, messages).await
    }

    async fn message_files(&self, after: Option<&FileId>, limit: usize) -> Result<Vec<FileRecord>> {
        turn().await;
        self.archive.message_files(after, limit).await
    }

    async fn file_space(&self) -> Result<Vec<FileSpace>> {
        turn().await;
        self.archive.file_space().await
    }

    // Neither the provider nor a backup uses anything else.

    async fn conversations(&self) -> Result<Vec<ConversationRecord>> {
        Err(unused())
    }

    async fn messages(&self, _: &ConversationId, _: Window) -> Result<Vec<MessageRecord>> {
        Err(unused())
    }

    async fn unread(&self, _: &ConversationId) -> Result<u32> {
        Err(unused())
    }

    async fn total_unread(&self) -> Result<u64> {
        Err(unused())
    }

    async fn setting(&self, _: &str) -> Result<Option<Json>> {
        Err(unused())
    }

    fn changes(&self) -> BoxStream<'static, Vec<ArchiveChange>> {
        self.archive.changes()
    }
}
