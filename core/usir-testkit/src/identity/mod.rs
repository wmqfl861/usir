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
//! Behaves like the real provider: the key identity of a device; the
//! declaration published once cross-signing exists, each one with a later
//! `ts` than the one before; the checks of a contact's declaration in the
//! order and with the reason codes of `identity.md`, for the faults the fake
//! can show; the memory per root ID of the longest chain, the accepted master
//! key and the original account, also from peer records; another master key
//! that asks for confirmation, or warns when an old declaration shows up
//! again; the same root ID on another account, only recognised; sealing that
//! only opens for the same account, room, purpose and record key; and the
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
//! could do: replace, remove or show again a declaration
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
    KeyIdentityCheck, MasterKeyBinding, Mnemonic, MnemonicLanguage, NewKeyIdentity, OwnKeyIdentity, codes,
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
/// The most rotations a declaration's chain holds (`identity.md`).
const MAX_ROTATIONS: usize = 64;
const KEY_LOGIN_CTX: &str = "usir:key-login:v1";
const KEY_REAUTH_CTX: &str = "usir:key-reauth:v1";
/// What a second verification can confirm (C3 `reauth/start`).
const REAUTH_PURPOSES: [&str; 2] = ["matrix_uia", "deactivate"];
const SEALED_FORMAT: &str = "usir-sealed-v1";
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

/// A declaration in a profile, as the fake checks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeDeclaration {
    /// A declaration made by the device of `user_id`: the rotation chain,
    /// root key first, the master key it binds, and when it was made. It
    /// checks out when it is in the profile of `user_id`, the root key
    /// derives that account, no key of the chain repeats and the account
    /// uses this master key.
    Signed {
        /// The account the declaration names.
        user_id: UserId,
        /// The keys of the chain, root key first.
        chain: Vec<IdentityPublicKey>,
        /// The master key it binds.
        master_key: MasterKey,
        /// When it was made, in milliseconds.
        ts: i64,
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
    /// The last check of every account, for [`IdentityEvent::ContactChanged`]
    /// and [`FakeIdentity::confirm_contact`].
    last_checks: HashMap<UserId, Checked>,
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

/// What is remembered for a root ID.
struct Remembered {
    /// The original account, which the chain came from.
    account: UserId,
    chain: KnownChain,
    /// The accepted master key: the first one seen, or the last one the user
    /// confirmed.
    master_key: MasterKey,
    /// The latest `ts` of a valid declaration with the accepted master key;
    /// `None` when it is known only from a peer record.
    ts: Option<i64>,
}

impl Remembered {
    /// How `master_key`, bound by a valid declaration made at `ts`, compares
    /// with the accepted one.
    fn binding(&self, comparison: ChainComparison, master_key: &MasterKey, ts: i64) -> MasterKeyBinding {
        if self.master_key == *master_key {
            MasterKeyBinding::Accepted
        } else if comparison == ChainComparison::Extended || self.ts.is_none_or(|accepted| ts > accepted) {
            MasterKeyBinding::Changed
        } else {
            MasterKeyBinding::Replayed
        }
    }
}

enum KnownChain {
    /// A chain from a valid declaration, root key first.
    Keys(Vec<IdentityPublicKey>),
    /// Only the end, from a peer record.
    End(ChainEnd),
}

impl KnownChain {
    fn end(&self) -> ChainEnd {
        match self {
            Self::Keys(keys) => chain_end(keys),
            Self::End(end) => end.clone(),
        }
    }

    fn length(&self) -> u32 {
        match self {
            Self::Keys(keys) => (keys.len() - 1) as u32,
            Self::End(end) => end.length,
        }
    }

    fn compare(&self, presented: &[IdentityPublicKey]) -> ChainComparison {
        match self {
            Self::Keys(known) if presented == known.as_slice() => ChainComparison::Same,
            Self::Keys(known) if presented.starts_with(known) => ChainComparison::Extended,
            Self::Keys(known) if known.starts_with(presented) => ChainComparison::Shorter,
            Self::Keys(_) => ChainComparison::Forked,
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

/// The last check of an account.
#[derive(Clone)]
struct Checked {
    check: IdentityCheck,
    /// The chain and `ts` of its declaration, when that was valid.
    declared: Option<(Vec<IdentityPublicKey>, i64)>,
}

impl FakeIdentity {
    /// The provider of the device `client` (both gateways of one device, for
    /// example a `FakeMatrixClient`) on `network`.
    pub fn new<C>(network: &FakeIdentityNetwork, client: Arc<C>, clock: Arc<dyn Clock>, rng: Arc<dyn Rng>) -> Self
    where
        C: MatrixGateway + CryptoGateway + 'static,
    {
        Self::with_gateways(network, client.clone(), client, clock, rng)
    }

    /// The provider of a device whose gateways are separate objects, for
    /// example a crypto gateway that also shows the accounts of a second
    /// [`FakeMatrix`](crate::matrix::FakeMatrix), which does not federate.
    pub fn with_gateways(
        network: &FakeIdentityNetwork,
        matrix: Arc<dyn MatrixGateway>,
        crypto: Arc<dyn CryptoGateway>,
        clock: Arc<dyn Clock>,
        rng: Arc<dyn Rng>,
    ) -> Self {
        Self {
            network: network.clone(),
            matrix,
            crypto,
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

    fn current_key(&self) -> Result<IdentityPublicKey> {
        let device = self.lock();
        let own = device.own.as_ref().ok_or_else(no_key_identity)?;
        Ok(own.identity().current_key)
    }

    /// Rotates the key of this device's key identity: a new seed and key at
    /// the end of the chain. When this device published a declaration, it
    /// publishes one for the new chain. Sends no rotation notice, and leaves
    /// cross-signing as it is: for the reset that comes with a rotation,
    /// change the master key first (`FakeMatrix::replace_identity`).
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

    /// The user confirms the changed identity of `user` after its last
    /// check, as `SecurityApi` will: the master key it uses becomes the
    /// accepted one and, for a key identity, `user` becomes the original
    /// account of its root ID, with the chain of its declaration. Sends
    /// [`IdentityEvent::ContactConfirmed`].
    ///
    /// Fails with `NotFound` when `user` was not checked or has no master
    /// key, and with `InvalidInput` when the last check of a key identity
    /// found nothing that can be confirmed: a declaration that fails, a
    /// shorter or forked chain, an old declaration shown again, or no
    /// declaration although a chain is remembered.
    pub fn confirm_contact(&self, user: &UserId) -> Result<()> {
        let mut device = self.lock();
        let Checked { mut check, declared } = device
            .last_checks
            .get(user)
            .cloned()
            .ok_or_else(|| not_found("the contact was not checked"))?;
        let master_key = check
            .master_key
            .clone()
            .ok_or_else(|| not_found("the contact has no master key"))?;
        let mut confirmed_end = None;
        if let (Some(root), Some(key_identity)) = (root_id_of(user), check.key_identity.as_mut()) {
            match (&mut key_identity.declaration, &declared) {
                (
                    DeclarationStatus::Valid {
                        chain,
                        master_key: binding,
                        ..
                    },
                    Some((keys, ts)),
                ) if chain.is_trusted() && *binding != MasterKeyBinding::Replayed => {
                    *binding = MasterKeyBinding::Accepted;
                    let end = chain_end(keys);
                    device.memory.insert(
                        root.to_owned(),
                        Remembered {
                            account: user.clone(),
                            chain: KnownChain::Keys(keys.clone()),
                            master_key: master_key.clone(),
                            ts: Some(*ts),
                        },
                    );
                    key_identity.remembered = Some(end.clone());
                    key_identity.remembered_from = Some(user.clone());
                    confirmed_end = Some(end);
                }
                (DeclarationStatus::Missing, _) if key_identity.remembered.is_none() => {}
                _ => {
                    return Err(UsirError::new(
                        ErrorKind::InvalidInput,
                        client_codes::INVALID_INPUT,
                        "the declaration does not hold, so there is nothing to confirm",
                    ));
                }
            }
        }
        // The next check compares with the confirmed state.
        device.last_checks.insert(user.clone(), Checked { check, declared });
        device.subscribers.send(&IdentityEvent::ContactConfirmed {
            user_id: user.clone(),
            master_key,
            chain_end: confirmed_end,
        });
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
        self.lock().memory.get(root).map(|known| known.chain.end())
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

    /// One account's check, without checking another account first.
    async fn check_account(&self, user: &UserId) -> Result<IdentityCheck> {
        let peer = self.crypto.peer_cross_signing(user).await?;
        let mut device = self.lock();
        let (key_identity, declared) = match root_id_of(user) {
            Some(root) => {
                let (check, declared) = self.check_declaration(&mut device, user, root, peer.master_key.as_ref());
                (Some(check), declared)
            }
            None => (None, None),
        };
        let check = IdentityCheck {
            user_id: user.clone(),
            master_key: peer.master_key,
            verified: peer.verified,
            key_identity,
        };
        let last = device.last_checks.insert(
            user.clone(),
            Checked {
                check: check.clone(),
                declared,
            },
        );
        if last.is_some_and(|last| differs(&last.check, &check)) {
            device.subscribers.send(&IdentityEvent::ContactChanged(check.clone()));
        }
        Ok(check)
    }

    fn check_declaration(
        &self,
        device: &mut Device,
        user: &UserId,
        root: &str,
        master_key: Option<&MasterKey>,
    ) -> (KeyIdentityCheck, Option<(Vec<IdentityPublicKey>, i64)>) {
        let mut declared = None;
        let declaration = match self.network.declaration(user) {
            None => DeclarationStatus::Missing,
            Some(FakeDeclaration::Invalid { reason }) => DeclarationStatus::Invalid { reason },
            Some(FakeDeclaration::Signed {
                user_id,
                chain,
                master_key: bound,
                ts,
            }) => match declaration_fault(user, root, master_key, &user_id, &chain, &bound, ts) {
                Some(reason) => DeclarationStatus::Invalid { reason: reason.into() },
                None => {
                    let status = compare_and_remember(device, user, root, &chain, &bound, ts);
                    declared = Some((chain, ts));
                    status
                }
            },
        };
        let known = device.memory.get(root);
        let check = KeyIdentityCheck {
            declaration,
            remembered: known.map(|known| known.chain.end()),
            remembered_from: known.map(|known| known.account.clone()),
        };
        (check, declared)
    }
}

/// Compares a valid declaration of `user` with what is remembered for
/// `root`, and remembers a new, the same or an extended chain when `user` is
/// the original account. A changed master key is remembered only once the
/// user confirms it.
fn compare_and_remember(
    device: &mut Device,
    user: &UserId,
    root: &str,
    chain: &[IdentityPublicKey],
    master_key: &MasterKey,
    ts: i64,
) -> DeclarationStatus {
    let presented = chain_end(chain);
    let Some(known) = device.memory.get_mut(root) else {
        device.memory.insert(
            root.to_owned(),
            Remembered {
                account: user.clone(),
                chain: KnownChain::Keys(chain.to_vec()),
                master_key: master_key.clone(),
                ts: Some(ts),
            },
        );
        return DeclarationStatus::Valid {
            chain: ChainComparison::New,
            presented,
            master_key: MasterKeyBinding::Accepted,
        };
    };
    let comparison = known.chain.compare(chain);
    let binding = known.binding(comparison, master_key, ts);
    if known.account == *user && comparison.is_trusted() {
        known.chain = KnownChain::Keys(chain.to_vec());
        if binding == MasterKeyBinding::Accepted {
            known.ts = Some(known.ts.map_or(ts, |accepted| accepted.max(ts)));
        }
    }
    DeclarationStatus::Valid {
        chain: comparison,
        presented,
        master_key: binding,
    }
}

/// The reason code of the first check a signed declaration fails, in the
/// order of `identity.md`, for the faults the fake can show.
fn declaration_fault(
    user: &UserId,
    root: &str,
    master_key: Option<&MasterKey>,
    named: &UserId,
    chain: &[IdentityPublicKey],
    bound: &MasterKey,
    ts: i64,
) -> Option<&'static str> {
    let repeats = chain.iter().enumerate().any(|(i, key)| chain[..i].contains(key));
    if chain.is_empty() || !(0..=MAX_SAFE_INTEGER).contains(&ts) {
        Some("malformed")
    } else if chain.len() > MAX_ROTATIONS + 1 {
        Some("chain_too_long")
    } else if named != user {
        Some("user_id_mismatch")
    } else if fake_root_id(&chain[0]).as_deref() != Some(root) {
        Some("root_key_mismatch")
    } else if repeats {
        Some("chain_repeats_key")
    } else if master_key != Some(bound) {
        Some("master_key_mismatch")
    } else {
        None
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
        check_server_name(server_name)?;
        let key = self.current_key()?;
        Ok(signed(
            &key,
            json!({
                "v": 1,
                "ctx": KEY_LOGIN_CTX,
                "server_name": server_name,
                "challenge": b64url(challenge),
                "ts": self.clock.now().as_millis(),
            }),
        ))
    }

    async fn sign_key_reauth(&self, server_name: &str, reauth_id: &[u8; 32], purpose: &str) -> Result<Value> {
        check_server_name(server_name)?;
        if !REAUTH_PURPOSES.contains(&purpose) {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                client_codes::INVALID_INPUT,
                "not a purpose of a second verification",
            ));
        }
        let key = self.current_key()?;
        Ok(signed(
            &key,
            json!({
                "v": 1,
                "ctx": KEY_REAUTH_CTX,
                "server_name": server_name,
                "reauth_id": b64url(reauth_id),
                "purpose": purpose,
                "ts": self.clock.now().as_millis(),
            }),
        ))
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
        // Later than the declaration it replaces, so that contacts can tell
        // an old one shown again.
        let now = self.clock.now().as_millis();
        let ts = match self.network.declaration(&account) {
            Some(FakeDeclaration::Signed { ts: previous, .. }) => now.max(previous.saturating_add(1)),
            _ => now,
        };
        self.network.set_declaration(
            &account,
            Some(FakeDeclaration::Signed {
                user_id,
                chain,
                master_key,
                ts,
            }),
        );
        if let Some(own) = self.lock().own.as_mut() {
            own.published = true;
        }
        Ok(())
    }

    async fn check_contact(&self, user: &UserId) -> Result<IdentityCheck> {
        if let Some(root) = root_id_of(user) {
            let original = self.lock().memory.get(root).map(|known| known.account.clone());
            if let Some(original) = original.filter(|original| original != user) {
                // The original account first, so that its longer chain
                // counts. When it cannot be checked, the memory stays.
                self.check_account(&original).await.ok();
            }
        }
        self.check_account(user).await
    }

    async fn remember_chain_end(&self, user: &UserId, end: &ChainEnd, master_key: &MasterKey) -> Result<()> {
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
            .is_some_and(|known| known.chain.length() >= end.length);
        if !longer_known {
            device.memory.insert(
                root.to_owned(),
                Remembered {
                    account: user.clone(),
                    chain: KnownChain::End(end.clone()),
                    master_key: master_key.clone(),
                    ts: None,
                },
            );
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
/// carries a signature by `key`. For fakes of the server side. The signature
/// of a second verification never passes.
pub fn key_login_is_signed_by(key: &IdentityPublicKey, object: &Value) -> bool {
    is_signed_by(key, object, KEY_LOGIN_CTX)
}

/// Whether `object`, made by [`IdentityProvider::sign_key_reauth`] of a fake,
/// carries a signature by `key`. For fakes of the server side, which also
/// compare `reauth_id` and `purpose` with what they started. A key-login
/// signature never passes.
pub fn key_reauth_is_signed_by(key: &IdentityPublicKey, object: &Value) -> bool {
    is_signed_by(key, object, KEY_REAUTH_CTX)
}

fn is_signed_by(key: &IdentityPublicKey, object: &Value, ctx: &str) -> bool {
    let Some(sig) = object.get("sig").and_then(Value::as_str) else {
        return false;
    };
    let mut unsigned = object.clone();
    if let Some(fields) = unsigned.as_object_mut() {
        fields.remove("sig");
    }
    unsigned.get("ctx").and_then(Value::as_str) == Some(ctx) && fake_signature(key, &unsigned) == sig
}

fn signed(key: &IdentityPublicKey, mut object: Value) -> Value {
    let sig = fake_signature(key, &object);
    object["sig"] = Value::String(sig);
    object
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
/// key, declaration, master-key binding, remembered chain or original
/// account. A second look at the same valid declaration (`New`, then `Same`)
/// and the verified flag do not count.
fn differs(last: &IdentityCheck, now: &IdentityCheck) -> bool {
    type KeySubstance<'a> = (String, Option<&'a ChainEnd>, Option<&'a UserId>);
    fn substance(check: &IdentityCheck) -> (Option<&MasterKey>, Option<KeySubstance<'_>>) {
        let key_identity = check.key_identity.as_ref().map(|k| {
            let declaration = match &k.declaration {
                DeclarationStatus::Missing => "missing".to_owned(),
                DeclarationStatus::Invalid { reason } => format!("invalid {reason}"),
                DeclarationStatus::Valid {
                    presented, master_key, ..
                } => {
                    format!("valid {} {} {master_key:?}", presented.length, presented.key)
                }
            };
            (declaration, k.remembered.as_ref(), k.remembered_from.as_ref())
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
