// SPDX-License-Identifier: AGPL-3.0-only

//! The fake [`IdentityProvider`] (WP4).
//!
//! [`FakeIdentityNetwork`] stands for what the servers hold for every
//! account: the identity declaration in its profile and the record key in its
//! secret storage. Each [`FakeIdentity`] is the provider of one device. It
//! reads master keys and the verified flag from the [`CryptoGateway`] and its
//! own account from the [`MatrixGateway`] session of the same device, usually
//! one [`FakeMatrixClient`](crate::matrix::FakeMatrixClient).
//!
//! Behaves like the real provider: the key identity of a device, the
//! declaration published once cross-signing exists, the checks of a
//! contact's declaration in the order and with the reason codes of
//! `identity.md` (for the faults the fake can show), the memory of the
//! longest chain per root ID with chain ends from peer records, sealing that
//! only opens for the same account, room, purpose and record key, and the
//! events.
//!
//! Not cryptography, and not the C7 formats: keys are random bytes, the root
//! ID has the right shape but is not the SHA-256 derivation of
//! `account-id.md`, signatures and sealing use SipHash, and mnemonics use the
//! BIP-39 word lists with a simpler checksum, so the fake reads only
//! mnemonics it made. Test the formats against `usir-security` and the test
//! vectors.
//!
//! Besides the interface, the fakes have controls only tests use: a device
//! rotates its key ([`FakeIdentity::rotate_key`]), the user confirms a
//! changed contact ([`FakeIdentity::confirm_contact`]), devices change
//! ([`FakeIdentity::devices_changed`]), the record key is missing
//! ([`FakeIdentity::set_record_key_available`]); and what a dishonest server
//! could do: replace or remove a declaration
//! ([`FakeIdentityNetwork::set_declaration`]).

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hasher};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde_json::{Value, json};
use usir_types::error::codes as client_codes;
use usir_types::identity::{
    ChainComparison, ChainEnd, DeclarationStatus, IdentityCheck, IdentityEvent, IdentityProvider, IdentityPublicKey,
    KeyIdentityCheck, Mnemonic, MnemonicLanguage, NewKeyIdentity, OwnKeyIdentity, codes,
};
use usir_types::{Clock, CryptoGateway, ErrorKind, MasterKey, MatrixGateway, Result, Rng, RoomId, UserId, UsirError};

use crate::broadcast::Subscribers;

#[cfg(test)]
mod tests;

const ENGLISH: &str = include_str!("../../../../contracts/formats/bip39/english.txt");
const CHINESE_SIMPLIFIED: &str = include_str!("../../../../contracts/formats/bip39/chinese_simplified.txt");

const SEED_BYTES: usize = 16;
const KEY_BYTES: usize = 32;
const SIGNATURE_BYTES: usize = 64;
const NONCE_BYTES: usize = 24;
const TAG_BYTES: usize = 16;
const ROOT_ID_CHARS: usize = 32;
const KEY_LOGIN_CTX: &str = "usir:key-login:v1";
const SEALED_FORMAT: &str = "usir-sealed-v1";
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// A declaration in a profile, as the fake checks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeDeclaration {
    /// A declaration made by the device of `user_id`: the rotation chain,
    /// root key first, and the master key it binds. It checks out when it is
    /// in the profile of `user_id`, the root key derives that account and
    /// the account uses this master key.
    Signed {
        /// The account the declaration names.
        user_id: UserId,
        /// The keys of the chain, root key first.
        chain: Vec<IdentityPublicKey>,
        /// The master key it binds.
        master_key: MasterKey,
    },
    /// A declaration that fails with `reason`, a reason code of
    /// `identity.md`, for faults the fake does not model, for example
    /// `bad_signature` or `chain_broken`.
    Invalid {
        /// The reason code.
        reason: String,
    },
}

/// The profiles and secret storage of every account, shared by all
/// [`FakeIdentity`]s of a test. Clones are the same network.
#[derive(Clone, Default)]
pub struct FakeIdentityNetwork {
    inner: Arc<Mutex<Network>>,
}

#[derive(Default)]
struct Network {
    declarations: HashMap<UserId, FakeDeclaration>,
    record_keys: HashMap<UserId, [u8; KEY_BYTES]>,
}

impl FakeIdentityNetwork {
    /// An empty network.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Network> {
        self.inner.lock().expect("fake identity network lock")
    }

    /// The declaration in the profile of `user`.
    pub fn declaration(&self, user: &UserId) -> Option<FakeDeclaration> {
        self.lock().declarations.get(user).cloned()
    }

    /// Puts `declaration` into the profile of `user`, or removes it, as a
    /// dishonest server could.
    pub fn set_declaration(&self, user: &UserId, declaration: Option<FakeDeclaration>) {
        let mut network = self.lock();
        match declaration {
            Some(declaration) => network.declarations.insert(user.clone(), declaration),
            None => network.declarations.remove(user),
        };
    }

    /// Replaces the record key in the secret storage of `user`, so that the
    /// records sealed before no longer open.
    pub fn reset_record_key(&self, user: &UserId, rng: &dyn Rng) {
        let mut key = [0u8; KEY_BYTES];
        rng.fill_bytes(&mut key);
        self.lock().record_keys.insert(user.clone(), key);
    }

    fn record_key(&self, user: &UserId, rng: &dyn Rng) -> [u8; KEY_BYTES] {
        *self.lock().record_keys.entry(user.clone()).or_insert_with(|| {
            let mut key = [0u8; KEY_BYTES];
            rng.fill_bytes(&mut key);
            key
        })
    }
}

/// The fake provider of one device.
pub struct FakeIdentity {
    network: FakeIdentityNetwork,
    matrix: Arc<dyn MatrixGateway>,
    crypto: Arc<dyn CryptoGateway>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    state: Mutex<Device>,
}

struct Device {
    own: Option<Own>,
    /// What is remembered for every root ID.
    memory: HashMap<String, Remembered>,
    /// The last check of every account, for [`IdentityEvent::ContactChanged`].
    last_checks: HashMap<UserId, IdentityCheck>,
    record_key_available: bool,
    subscribers: Subscribers<IdentityEvent>,
}

struct Own {
    user_id: UserId,
    /// One seed per key of the chain, root first.
    seeds: Vec<[u8; SEED_BYTES]>,
    /// This device published a declaration, so a rotation publishes again.
    published: bool,
}

impl Own {
    fn keys(&self) -> Vec<IdentityPublicKey> {
        self.seeds.iter().map(public_key).collect()
    }

    fn identity(&self) -> OwnKeyIdentity {
        let keys = self.keys();
        OwnKeyIdentity {
            user_id: self.user_id.clone(),
            root_key: keys[0].clone(),
            current_key: keys[keys.len() - 1].clone(),
            rotations: (keys.len() - 1) as u32,
        }
    }
}

#[derive(Clone)]
enum Remembered {
    /// A chain from a valid declaration, root key first.
    Chain(Vec<IdentityPublicKey>),
    /// Only the end, from a peer record.
    End(ChainEnd),
}

impl Remembered {
    fn end(&self) -> ChainEnd {
        match self {
            Self::Chain(keys) => chain_end(keys),
            Self::End(end) => end.clone(),
        }
    }

    fn length(&self) -> u32 {
        match self {
            Self::Chain(keys) => (keys.len() - 1) as u32,
            Self::End(end) => end.length,
        }
    }

    fn compare(&self, presented: &[IdentityPublicKey]) -> ChainComparison {
        match self {
            Self::Chain(known) if presented == known.as_slice() => ChainComparison::Same,
            Self::Chain(known) if presented.starts_with(known) => ChainComparison::Extended,
            Self::Chain(known) if known.starts_with(presented) => ChainComparison::Shorter,
            Self::Chain(_) => ChainComparison::Forked,
            Self::End(end) => {
                let length = end.length as usize;
                match presented.get(length) {
                    None => ChainComparison::Shorter,
                    Some(key) if *key != end.key => ChainComparison::Forked,
                    Some(_) if presented.len() == length + 1 => ChainComparison::Same,
                    Some(_) => ChainComparison::Extended,
                }
            }
        }
    }
}

impl FakeIdentity {
    /// The provider of the device `client` (both gateways of one device, for
    /// example a `FakeMatrixClient`) on `network`.
    pub fn new<C>(network: &FakeIdentityNetwork, client: Arc<C>, clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> Self
    where
        C: MatrixGateway + CryptoGateway + 'static,
    {
        Self {
            network: network.clone(),
            matrix: client.clone(),
            crypto: client,
            clock,
            rng,
            state: Mutex::new(Device {
                own: None,
                memory: HashMap::new(),
                last_checks: HashMap::new(),
                record_key_available: true,
                subscribers: Subscribers::new(),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Device> {
        self.state.lock().expect("fake identity lock")
    }

    fn session_user(&self) -> Result<UserId> {
        self.matrix
            .session()
            .map(|session| session.user_id)
            .ok_or_else(|| UsirError::new(ErrorKind::Unauthorized, client_codes::NO_SESSION, "not logged in"))
    }

    /// Rotates the key of this device's key identity: a new seed and key at
    /// the end of the chain. When this device published a declaration, it
    /// publishes one for the new chain. Sends no rotation notice.
    pub async fn rotate_key(&self, language: MnemonicLanguage) -> Result<NewKeyIdentity> {
        let mut seed = [0u8; SEED_BYTES];
        self.rng.fill_bytes(&mut seed);
        let (identity, published) = {
            let mut device = self.lock();
            let own = device.own.as_mut().ok_or_else(no_key_identity)?;
            own.seeds.push(seed);
            (own.identity(), own.published)
        };
        if published {
            self.publish_declaration().await?;
        }
        Ok(NewKeyIdentity {
            identity,
            mnemonic: mnemonic_of(&seed, language),
        })
    }

    /// The keys of this device's rotation chain, root key first; empty
    /// without a key identity. For tests that publish an older chain.
    pub fn chain(&self) -> Vec<IdentityPublicKey> {
        self.lock().own.as_ref().map(Own::keys).unwrap_or_default()
    }

    /// The user confirms the changed identity of `user`, as `SecurityApi`
    /// will: sends [`IdentityEvent::ContactConfirmed`] with the master key
    /// and remembered chain end of the last check of `user`. Fails with
    /// `NotFound` when `user` was not checked or has no master key.
    pub fn confirm_contact(&self, user: &UserId) -> Result<()> {
        let mut device = self.lock();
        let check = device
            .last_checks
            .get(user)
            .cloned()
            .ok_or_else(|| not_found("the contact was not checked"))?;
        let master_key = check
            .master_key
            .ok_or_else(|| not_found("the contact has no master key"))?;
        let event = IdentityEvent::ContactConfirmed {
            user_id: user.clone(),
            master_key,
            chain_end: check.key_identity.and_then(|k| k.remembered),
        };
        device.subscribers.send(&event);
        Ok(())
    }

    /// The devices of `user` changed: sends [`IdentityEvent::DevicesChanged`].
    pub fn devices_changed(&self, user: &UserId) {
        let event = IdentityEvent::DevicesChanged { user_id: user.clone() };
        self.lock().subscribers.send(&event);
    }

    /// Whether this device has the record key; it has by default, as after a
    /// recovery. Without it, sealing and unsealing fail with
    /// [`codes::RECORD_KEY_MISSING`].
    pub fn set_record_key_available(&self, available: bool) {
        self.lock().record_key_available = available;
    }

    /// The end of the chain remembered for the root ID of `user`.
    pub fn remembered(&self, user: &UserId) -> Option<ChainEnd> {
        let root = root_id_of(user)?;
        self.lock().memory.get(root).map(Remembered::end)
    }

    fn record_key(&self) -> Result<(UserId, [u8; KEY_BYTES])> {
        let user = self.session_user()?;
        if !self.lock().record_key_available {
            return Err(UsirError::new(
                ErrorKind::NotFound,
                codes::RECORD_KEY_MISSING,
                "this device has no record key",
            ));
        }
        let key = self.network.record_key(&user, self.rng.as_ref());
        Ok((user, key))
    }

    fn check_declaration(
        &self,
        device: &mut Device,
        user: &UserId,
        root: &str,
        master_key: Option<&MasterKey>,
    ) -> KeyIdentityCheck {
        let declaration = match self.network.declaration(user) {
            None => DeclarationStatus::Missing,
            Some(FakeDeclaration::Invalid { reason }) => DeclarationStatus::Invalid { reason },
            Some(FakeDeclaration::Signed {
                user_id,
                chain,
                master_key: declared,
            }) => {
                let reason = if chain.is_empty() {
                    Some("malformed")
                } else if user_id != *user {
                    Some("user_id_mismatch")
                } else if fake_root_id(&chain[0]).as_deref() != Some(root) {
                    Some("root_key_mismatch")
                } else if master_key != Some(&declared) {
                    Some("master_key_mismatch")
                } else {
                    None
                };
                match reason {
                    Some(reason) => DeclarationStatus::Invalid { reason: reason.into() },
                    None => {
                        let comparison = device
                            .memory
                            .get(root)
                            .map_or(ChainComparison::New, |known| known.compare(&chain));
                        if comparison.is_trusted() {
                            device.memory.insert(root.to_owned(), Remembered::Chain(chain.clone()));
                        }
                        DeclarationStatus::Valid {
                            chain: comparison,
                            presented: chain_end(&chain),
                        }
                    }
                }
            }
        };
        KeyIdentityCheck {
            declaration,
            remembered: device.memory.get(root).map(Remembered::end),
        }
    }
}

#[async_trait]
impl IdentityProvider for FakeIdentity {
    async fn create_key_identity(&self, server_name: &str, language: MnemonicLanguage) -> Result<NewKeyIdentity> {
        check_server_name(server_name)?;
        let mut device = self.lock();
        if device.own.is_some() {
            return Err(key_identity_exists());
        }
        let mut seed = [0u8; SEED_BYTES];
        self.rng.fill_bytes(&mut seed);
        let own = Own {
            user_id: user_id_of(&seed, server_name),
            seeds: vec![seed],
            published: false,
        };
        let identity = own.identity();
        device.own = Some(own);
        Ok(NewKeyIdentity {
            identity,
            mnemonic: mnemonic_of(&seed, language),
        })
    }

    async fn restore_key_identity(&self, mnemonic: &str, server_name: &str) -> Result<OwnKeyIdentity> {
        check_server_name(server_name)?;
        let seed = parse_mnemonic(mnemonic)?;
        let user_id = user_id_of(&seed, server_name);
        let mut device = self.lock();
        match &device.own {
            Some(own) if own.user_id == user_id && own.seeds.last() == Some(&seed) => Ok(own.identity()),
            Some(_) => Err(key_identity_exists()),
            None => {
                let own = Own {
                    user_id,
                    seeds: vec![seed],
                    published: false,
                };
                let identity = own.identity();
                device.own = Some(own);
                Ok(identity)
            }
        }
    }

    async fn own_key_identity(&self) -> Result<Option<OwnKeyIdentity>> {
        Ok(self.lock().own.as_ref().map(Own::identity))
    }

    async fn forget_key_identity(&self) -> Result<()> {
        self.lock().own = None;
        Ok(())
    }

    async fn sign_key_login(&self, server_name: &str, challenge: &[u8; 32]) -> Result<Value> {
        let key = {
            let device = self.lock();
            let own = device.own.as_ref().ok_or_else(no_key_identity)?;
            own.identity().current_key
        };
        let mut object = json!({
            "v": 1,
            "ctx": KEY_LOGIN_CTX,
            "server_name": server_name,
            "challenge": b64url(challenge),
            "ts": self.clock.now().as_millis(),
        });
        let sig = fake_signature(&key, &object);
        object["sig"] = Value::String(sig);
        Ok(object)
    }

    async fn publish_declaration(&self) -> Result<()> {
        let (user_id, chain) = {
            let device = self.lock();
            let own = device.own.as_ref().ok_or_else(no_key_identity)?;
            (own.user_id.clone(), own.keys())
        };
        let account = self.session_user()?;
        let master_key = self.crypto.own_cross_signing().await?.master_key.ok_or_else(|| {
            UsirError::new(
                ErrorKind::Conflict,
                codes::NO_CROSS_SIGNING,
                "cross-signing is not set up",
            )
        })?;
        self.network.set_declaration(
            &account,
            Some(FakeDeclaration::Signed {
                user_id,
                chain,
                master_key,
            }),
        );
        if let Some(own) = self.lock().own.as_mut() {
            own.published = true;
        }
        Ok(())
    }

    async fn check_contact(&self, user: &UserId) -> Result<IdentityCheck> {
        let peer = self.crypto.peer_cross_signing(user).await?;
        let mut device = self.lock();
        let key_identity =
            root_id_of(user).map(|root| self.check_declaration(&mut device, user, root, peer.master_key.as_ref()));
        let check = IdentityCheck {
            user_id: user.clone(),
            master_key: peer.master_key,
            verified: peer.verified,
            key_identity,
        };
        if let Some(last) = device.last_checks.insert(user.clone(), check.clone())
            && differs(&last, &check)
        {
            device.subscribers.send(&IdentityEvent::ContactChanged(check.clone()));
        }
        Ok(check)
    }

    async fn remember_chain_end(&self, user: &UserId, end: &ChainEnd) -> Result<()> {
        let root = root_id_of(user).ok_or_else(|| {
            UsirError::new(
                ErrorKind::InvalidInput,
                client_codes::INVALID_INPUT,
                "not a key identity",
            )
        })?;
        let mut device = self.lock();
        let longer_known = device
            .memory
            .get(root)
            .is_some_and(|known| known.length() >= end.length);
        if !longer_known {
            device.memory.insert(root.to_owned(), Remembered::End(end.clone()));
        }
        Ok(())
    }

    async fn seal(&self, ctx: &str, room: &RoomId, record: &Value) -> Result<Value> {
        if record.get("room_id").and_then(Value::as_str) != Some(room.as_str()) || !within_limits(record) {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                client_codes::INVALID_INPUT,
                "a record is an object with the room's room_id, in canonical JSON",
            ));
        }
        let (user, key) = self.record_key()?;
        let mut nonce = [0u8; NONCE_BYTES];
        self.rng.fill_bytes(&mut nonce);
        let payload = serde_json::to_vec(&json!({
            "aad": { "ctx": ctx, "room_id": room.as_str(), "user_id": user.as_str() },
            "record": record,
        }))
        .expect("JSON serializes");
        let mut sealed = keystream_xor(&key, &nonce, &payload);
        sealed.extend_from_slice(&tag(&key, &nonce, &payload));
        Ok(json!({
            "v": 1,
            "format": SEALED_FORMAT,
            "nonce": b64url(&nonce),
            "ciphertext": b64url(&sealed),
        }))
    }

    async fn unseal(&self, ctx: &str, room: &RoomId, sealed: &Value) -> Result<Option<Value>> {
        let (user, key) = self.record_key()?;
        Ok(open(&key, &user, ctx, room, sealed))
    }

    fn subscribe(&self) -> BoxStream<'static, IdentityEvent> {
        self.lock().subscribers.subscribe([])
    }
}

/// Whether `object`, made by [`IdentityProvider::sign_key_login`] of a fake,
/// carries a signature by `key`. For fakes of the server side.
pub fn key_login_is_signed_by(key: &IdentityPublicKey, object: &Value) -> bool {
    let Some(sig) = object.get("sig").and_then(Value::as_str) else {
        return false;
    };
    let mut unsigned = object.clone();
    if let Some(fields) = unsigned.as_object_mut() {
        fields.remove("sig");
    }
    unsigned.get("ctx").and_then(Value::as_str) == Some(KEY_LOGIN_CTX) && fake_signature(key, &unsigned) == sig
}

fn open(key: &[u8; KEY_BYTES], user: &UserId, ctx: &str, room: &RoomId, sealed: &Value) -> Option<Value> {
    if sealed.get("v") != Some(&json!(1)) || sealed.get("format").and_then(Value::as_str) != Some(SEALED_FORMAT) {
        return None;
    }
    let nonce: [u8; NONCE_BYTES] = b64url_decode(sealed.get("nonce")?.as_str()?)?.try_into().ok()?;
    let ciphertext = b64url_decode(sealed.get("ciphertext")?.as_str()?)?;
    let (body, received_tag) = ciphertext.split_at(ciphertext.len().checked_sub(TAG_BYTES)?);
    let payload = keystream_xor(key, &nonce, body);
    if tag(key, &nonce, &payload) != received_tag {
        return None;
    }
    let mut payload: Value = serde_json::from_slice(&payload).ok()?;
    let expected = json!({ "ctx": ctx, "room_id": room.as_str(), "user_id": user.as_str() });
    if payload.get("aad") != Some(&expected) {
        return None;
    }
    let record = payload.get_mut("record")?.take();
    (record.get("room_id").and_then(Value::as_str) == Some(room.as_str())).then_some(record)
}

/// Whether two checks of one account differ in substance: another master
/// key, declaration or remembered chain. A second look at the same valid
/// declaration (`New`, then `Same`) and the verified flag do not count.
fn differs(last: &IdentityCheck, now: &IdentityCheck) -> bool {
    fn substance(check: &IdentityCheck) -> (Option<&MasterKey>, Option<(String, Option<&ChainEnd>)>) {
        let key_identity = check.key_identity.as_ref().map(|k| {
            let declaration = match &k.declaration {
                DeclarationStatus::Missing => "missing".to_owned(),
                DeclarationStatus::Invalid { reason } => format!("invalid {reason}"),
                DeclarationStatus::Valid { presented, .. } => {
                    format!("valid {} {}", presented.length, presented.key)
                }
            };
            (declaration, k.remembered.as_ref())
        });
        (check.master_key.as_ref(), key_identity)
    }
    substance(last) != substance(now)
}

fn no_key_identity() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::NO_KEY_IDENTITY,
        "this device holds no key identity",
    )
}

fn key_identity_exists() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::KEY_IDENTITY_EXISTS,
        "this device already holds another key identity",
    )
}

fn not_found(message: &str) -> UsirError {
    UsirError::new(ErrorKind::NotFound, client_codes::NOT_FOUND, message)
}

fn check_server_name(server_name: &str) -> Result<()> {
    let valid = !server_name.is_empty()
        && server_name.len() <= 230
        && server_name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:[]".contains(&b));
    if valid {
        Ok(())
    } else {
        Err(UsirError::new(
            ErrorKind::InvalidInput,
            client_codes::INVALID_INPUT,
            "not a server name",
        ))
    }
}

/// The 32 characters of a key identity's account ID (`@k<32>:<server>`).
fn root_id_of(user: &UserId) -> Option<&str> {
    let rest = user.as_str().strip_prefix("@k")?;
    let (root, server) = rest.split_once(':')?;
    let valid = root.len() == ROOT_ID_CHARS
        && root
            .bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
        && !server.is_empty();
    valid.then_some(root)
}

fn key_bytes(seed: &[u8; SEED_BYTES]) -> [u8; KEY_BYTES] {
    let mut key = [0u8; KEY_BYTES];
    key[..SEED_BYTES].copy_from_slice(seed);
    for (i, byte) in seed.iter().enumerate() {
        key[SEED_BYTES + i] = byte ^ 0x5c;
    }
    key
}

fn public_key(seed: &[u8; SEED_BYTES]) -> IdentityPublicKey {
    IdentityPublicKey::new(b64url(&key_bytes(seed)))
}

/// The fake root ID: the right shape, not the derivation of `account-id.md`.
fn fake_root_id(key: &IdentityPublicKey) -> Option<String> {
    let bytes = b64url_decode(key.as_str())?;
    (bytes.len() == KEY_BYTES).then(|| base32_lower(&bytes[..20]))
}

fn user_id_of(seed: &[u8; SEED_BYTES], server_name: &str) -> UserId {
    let root = base32_lower(&key_bytes(seed)[..20]);
    UserId::new(format!("@k{root}:{server_name}"))
}

fn chain_end(keys: &[IdentityPublicKey]) -> ChainEnd {
    ChainEnd {
        length: (keys.len() - 1) as u32,
        key: keys[keys.len() - 1].clone(),
    }
}

fn within_limits(value: &Value) -> bool {
    match value {
        Value::Number(n) => n
            .as_i64()
            .is_some_and(|n| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&n)),
        Value::Array(items) => items.iter().all(within_limits),
        Value::Object(fields) => fields.values().all(within_limits),
        Value::Null | Value::Bool(_) | Value::String(_) => true,
    }
}

// ---------------------------------------------------------------------------
// SipHash stands in for signatures and encryption.

fn hash(parts: &[&[u8]], counter: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    for part in parts {
        hasher.write_usize(part.len());
        hasher.write(part);
    }
    hasher.write_u64(counter);
    hasher.finish()
}

fn expand(parts: &[&[u8]], len: usize) -> Vec<u8> {
    (0..len.div_ceil(8) as u64)
        .flat_map(|counter| hash(parts, counter).to_le_bytes())
        .take(len)
        .collect()
}

fn fake_signature(key: &IdentityPublicKey, object: &Value) -> String {
    let message = serde_json::to_vec(object).expect("JSON serializes");
    b64url(&expand(&[b"sig", key.as_str().as_bytes(), &message], SIGNATURE_BYTES))
}

fn keystream_xor(key: &[u8; KEY_BYTES], nonce: &[u8; NONCE_BYTES], data: &[u8]) -> Vec<u8> {
    let stream = expand(&[b"stream", key, nonce], data.len());
    data.iter().zip(stream).map(|(d, s)| d ^ s).collect()
}

fn tag(key: &[u8; KEY_BYTES], nonce: &[u8; NONCE_BYTES], payload: &[u8]) -> Vec<u8> {
    expand(&[b"tag", key, nonce, payload], TAG_BYTES)
}

// ---------------------------------------------------------------------------
// Mnemonics: the BIP-39 word lists, 128 bits of seed and a 4-bit checksum
// that is the XOR of the seed's nibbles (BIP-39 takes SHA-256).

fn word_list(language: MnemonicLanguage) -> Vec<&'static str> {
    let text = match language {
        MnemonicLanguage::English => ENGLISH,
        MnemonicLanguage::ChineseSimplified => CHINESE_SIMPLIFIED,
    };
    text.lines().collect()
}

fn checksum(seed: &[u8; SEED_BYTES]) -> u8 {
    seed.iter().fold(0, |sum, byte| sum ^ (byte >> 4) ^ (byte & 0xf))
}

/// The 132 bits of a mnemonic: the seed, then the checksum in the top half
/// of a 17th byte.
fn mnemonic_bits(seed: &[u8; SEED_BYTES]) -> [u8; SEED_BYTES + 1] {
    let mut bits = [0u8; SEED_BYTES + 1];
    bits[..SEED_BYTES].copy_from_slice(seed);
    bits[SEED_BYTES] = checksum(seed) << 4;
    bits
}

fn mnemonic_of(seed: &[u8; SEED_BYTES], language: MnemonicLanguage) -> Mnemonic {
    let words = word_list(language);
    let bits = mnemonic_bits(seed);
    let text = (0..12)
        .map(|word| {
            let index = (0..11).fold(0usize, |index, i| {
                let n = word * 11 + i;
                (index << 1) | usize::from((bits[n / 8] >> (7 - n % 8)) & 1)
            });
            words[index]
        })
        .collect::<Vec<_>>()
        .join(" ");
    Mnemonic::new(language, text)
}

fn parse_mnemonic(text: &str) -> Result<[u8; SEED_BYTES]> {
    let invalid = |code: &str, message: &str| UsirError::new(ErrorKind::InvalidInput, code, message);
    let tokens: Vec<String> = text
        .split(char::is_whitespace)
        .filter(|token| !token.is_empty())
        .flat_map(|token| {
            if token.is_ascii() {
                vec![token.to_owned()]
            } else {
                token.chars().map(String::from).collect()
            }
        })
        .collect();
    if tokens.len() != 12 {
        return Err(invalid(codes::MNEMONIC_WORD_COUNT, "a mnemonic has 12 words"));
    }
    let indexes = [MnemonicLanguage::English, MnemonicLanguage::ChineseSimplified]
        .into_iter()
        .find_map(|language| {
            let words = word_list(language);
            tokens
                .iter()
                .map(|token| words.iter().position(|word| word == token))
                .collect::<Option<Vec<usize>>>()
        })
        .ok_or_else(|| invalid(codes::MNEMONIC_UNKNOWN_WORD, "a word is not in the word lists"))?;
    let mut bits = [0u8; SEED_BYTES + 1];
    for (word, index) in indexes.iter().enumerate() {
        for i in 0..11 {
            let n = word * 11 + i;
            if (index >> (10 - i)) & 1 == 1 {
                bits[n / 8] |= 1 << (7 - n % 8);
            }
        }
    }
    let seed: [u8; SEED_BYTES] = bits[..SEED_BYTES].try_into().expect("16 bytes");
    if mnemonic_bits(&seed) != bits {
        return Err(invalid(codes::MNEMONIC_CHECKSUM, "the checksum does not match"));
    }
    Ok(seed)
}

// ---------------------------------------------------------------------------
// Encodings

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(B64URL[((n >> (18 - 6 * i)) & 0x3f) as usize] as char);
        }
    }
    out
}

/// Strict: no padding, and no bits set beyond the last byte.
fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    if text.len() % 4 == 1 {
        return None;
    }
    let values = text
        .bytes()
        .map(|c| B64URL.iter().position(|b| *b == c).map(|v| v as u32))
        .collect::<Option<Vec<_>>>()?;
    let mut out = Vec::with_capacity(values.len() * 3 / 4);
    for chunk in values.chunks(4) {
        let n = chunk.iter().fold(0u32, |n, v| (n << 6) | v) << (6 * (4 - chunk.len()));
        let bytes = n.to_be_bytes();
        let len = chunk.len() - 1;
        if n & ((1 << (8 * (3 - len))) - 1) != 0 {
            return None;
        }
        out.extend_from_slice(&bytes[1..=len]);
    }
    Some(out)
}

fn base32_lower(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    let mut out = String::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for byte in bytes {
        buffer = (buffer << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 0x1f) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize] as char);
    }
    out
}
