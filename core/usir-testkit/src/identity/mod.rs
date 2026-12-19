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
//! Behaves like the real provider (`identity.md`):
//!
//! - the key identity of a device, and signatures for the server in its
//!   account ID;
//! - a declaration published only by a device logged in to the key
//!   identity's account that holds the private keys of the account's master
//!   key, dated to the start of the day (UTC) and later than every
//!   declaration the device made before and the one of the same chain in the
//!   profile, read back after writing; the device's own check of its
//!   declaration;
//! - the checks of a contact's declaration in the order and with the reason
//!   codes of `identity.md`, for the faults the fake can show;
//! - what is remembered: per root ID the accepted chain and where it came
//!   from, the longest extension seen but not confirmed and whether two
//!   extensions went different ways; per account the accepted master key and
//!   `ts`. It changes only at the first sight of a root ID, when the user
//!   confirms what was shown, after verifying in person, and from peer
//!   records, which win over a first sight but not over a confirmation;
//! - declarations signed by the master key too (`master_sig`), so that
//!   whoever holds only keys of the chain cannot bind the account's real
//!   master key;
//! - master keys verified in person, shown as `verified` and
//!   `verified_in_person` while the account uses them, which is the only
//!   way past an unbound key identity; the chain counts only when the
//!   declaration ends with the current key scanned, which for an unbound key
//!   identity is kept for the first declaration seen later;
//! - after a rotation, a declaration only of a master key this device can
//!   vouch for: one that `org.usir.identity_chain` records with the current
//!   chain, or recorded when the device read it, or one the device made
//!   itself, as the new keys of setting up or resetting cross-signing on it
//!   (not keys taken back from secret storage). A secret that is
//!   missing, does not read, has no master key yet, or records another
//!   master key or chain vouches for nothing, so a phone restored with the
//!   new mnemonic resets cross-signing first; a vouch read once stays when
//!   the secret goes;
//! - a device that finds its own declaration `NotReset` while it is not
//!   making a rotation itself holds peer records back until it has finished
//!   the rotation with a new record key: sealing, unsealing, remembering
//!   peer records and setting up the record key fail with
//!   `ROTATION_UNFINISHED`, and what it remembered from peer records before
//!   is forgotten;
//! - the same root ID on another account, only recognised, after checking
//!   the accounts it is known from again;
//! - a profile that cannot be fetched is an error, not a missing declaration;
//! - the record key, created in one place, and sealing that only opens for
//!   the same account, room, purpose and record key, with the results of
//!   [`Unsealed`];
//! - the events.
//!
//! Not cryptography, and not the C7 formats: keys are random bytes, the root
//! ID has the right shape but is not the SHA-256 derivation of
//! `account-id.md`, signatures and sealing use SipHash, and mnemonics use the
//! BIP-39 word lists with a simpler checksum, so the fake reads only
//! mnemonics it made. Test the formats against `usir-security` and the test
//! vectors.
//!
//! Besides the interface, the fakes have controls only tests use: a device
//! rotates its key ([`FakeIdentity::rotate_key`]), another device gets the
//! key identity with its chain ([`FakeIdentity::copy_key_identity_from`]),
//! a device reset cross-signing for its chain
//! ([`FakeIdentity::record_cross_signing_reset`]), a device replaced the
//! record key at the end of a rotation ([`FakeIdentity::replace_record_key`]),
//! devices change
//! ([`FakeIdentity::devices_changed`]), this device cannot open the
//! account's secret storage ([`FakeIdentity::set_record_key_available`]);
//! and what a dishonest or unreachable server could do: replace, remove or
//! show again a declaration ([`FakeIdentityNetwork::set_declaration`]), not
//! keep one that was written ([`FakeIdentityNetwork::keep_declarations`]),
//! not answer ([`FakeIdentityNetwork::set_reachable`]), replace the record
//! key ([`FakeIdentityNetwork::reset_record_key`]), and delete or spoil
//! `org.usir.identity_chain` ([`FakeIdentityNetwork::set_identity_chain`]).
//!
//! A device that resets cross-signing itself is, for now, the client that
//! `FakeMatrix::replace_identity` returns: it holds the new private keys.
//! Restoring or copying the key identity there and recording the reset
//! makes it Alice's new device. Once the fake Matrix server can reset
//! cross-signing for a device of the account (WP3), a rotation does it
//! itself.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hasher};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde_json::{Value, json};
use usir_types::error::codes as client_codes;
use usir_types::identity::{
    AccountKind, ChainComparison, ChainEnd, DeclarationStatus, IdentityCheck, IdentityEvent, IdentityProvider,
    IdentityPublicKey, IdentityVerdict, KeyIdentityCheck, KnownAccounts, MAX_ROTATIONS, MasterKeyBinding, Mnemonic,
    MnemonicLanguage, NewKeyIdentity, OwnDeclaration, OwnKeyIdentity, ReauthPurpose, RecordOutcome, RecordedIdentity,
    ScannedIdentity, ShownIdentity, Unsealed, codes,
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
const KEY_ID_BYTES: usize = 8;
const ROOT_ID_CHARS: usize = 32;
const REGULAR_ID_CHARS: usize = 16;
/// The most accounts remembered for one root ID; the oldest goes first.
const MAX_ACCOUNTS: usize = 8;
const KEY_LOGIN_CTX: &str = "usir:key-login:v1";
const KEY_REAUTH_CTX: &str = "usir:key-reauth:v1";
const SEALED_FORMAT: &str = "usir-sealed-v1";
const SEALED_PREFIX: &str = "usir-sealed-v";
const SEALED_FIELDS: [&str; 5] = ["v", "format", "kid", "nonce", "ciphertext"];
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;
/// The most levels of objects and arrays in canonical JSON (signing.md).
const MAX_DEPTH: usize = 128;
const DAY_MS: i64 = 86_400_000;

/// A declaration in a profile, as the fake checks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeDeclaration {
    /// A declaration signed with the keys of `chain`: the rotation chain,
    /// root key first, the master key it binds, and when it was made; and
    /// by that master key too when `master_signed` (`master_sig`). It
    /// checks out when it is in the profile of `user_id`, the root key
    /// derives that account, no key of the chain repeats, the master key
    /// signed it and the account uses this master key. Only whoever holds the
    /// keys of the chain can make one, and only whoever also holds the
    /// master key's private key one that `master_signed`, so a test that
    /// puts one into a profile stands for that person.
    Signed {
        /// The account the declaration names.
        user_id: UserId,
        /// The keys of the chain, root key first.
        chain: Vec<IdentityPublicKey>,
        /// The master key it binds.
        master_key: MasterKey,
        /// The master key signed it (`master_sig`).
        master_signed: bool,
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

/// The secret `org.usir.identity_chain` of a key identity's account
/// (`identity.md`, "更换密钥的做法"), as the fake keeps it in the account's
/// secret storage. The server keeps it as account data, so it can delete it
/// or put something else there ([`FakeIdentityNetwork::set_identity_chain`]);
/// it cannot write a value that decrypts under a key it does not hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeIdentityChain {
    /// What the app writes: the keys of the chain, root key first, and the
    /// master key declared with it, `None` from the rotation that made the
    /// chain until cross-signing is reset for it.
    Kept {
        /// The keys of the chain, root key first.
        chain: Vec<IdentityPublicKey>,
        /// The master key declared with the chain, if any yet.
        master_key: Option<MasterKey>,
    },
    /// Something that does not decrypt or does not read as the secret.
    Unreadable,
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
    /// Servers whose profiles cannot be fetched.
    unreachable: HashSet<String>,
    /// Accounts whose server drops the declarations written.
    dropping: HashSet<UserId>,
    /// The secret `org.usir.identity_chain` of each key identity's account.
    identity_chains: HashMap<UserId, FakeIdentityChain>,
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

    /// Whether the server of `user` keeps the declarations written to its
    /// profile; it does by default. One that does not answers the write but
    /// leaves the profile as it was.
    pub fn keep_declarations(&self, user: &UserId, keep: bool) {
        let mut network = self.lock();
        if keep {
            network.dropping.remove(user);
        } else {
            network.dropping.insert(user.clone());
        }
    }

    /// Whether the profiles of the accounts on `server_name` can be fetched;
    /// they can by default.
    pub fn set_reachable(&self, server_name: &str, reachable: bool) {
        let mut network = self.lock();
        if reachable {
            network.unreachable.remove(server_name);
        } else {
            network.unreachable.insert(server_name.to_owned());
        }
    }

    /// Replaces the record key in the secret storage of `user`, as a
    /// rotation or a reset of secret storage on another device does: the
    /// records sealed before are sealed with another key.
    pub fn reset_record_key(&self, user: &UserId, rng: &dyn Rng) {
        let mut key = [0u8; KEY_BYTES];
        rng.fill_bytes(&mut key);
        self.lock().record_keys.insert(user.clone(), key);
    }

    /// Whether the secret storage of `user` holds a record key.
    pub fn has_record_key(&self, user: &UserId) -> bool {
        self.lock().record_keys.contains_key(user)
    }

    /// The secret `org.usir.identity_chain` in the secret storage of `user`.
    pub fn identity_chain(&self, user: &UserId) -> Option<FakeIdentityChain> {
        self.lock().identity_chains.get(user).cloned()
    }

    /// Puts `secret` in place of `org.usir.identity_chain` in the secret
    /// storage of `user`, or deletes it with `None`, as a dishonest server
    /// can: it is account data. Only [`FakeIdentityChain::Unreadable`], an
    /// earlier value, or a value of an earlier key of the secret storage
    /// stands for what the server alone can put there.
    pub fn set_identity_chain(&self, user: &UserId, secret: Option<FakeIdentityChain>) {
        let mut network = self.lock();
        match secret {
            Some(secret) => network.identity_chains.insert(user.clone(), secret),
            None => network.identity_chains.remove(user),
        };
    }

    /// The declaration in the profile of `user`, as a device fetches it.
    fn fetch(&self, user: &UserId) -> Result<Option<FakeDeclaration>> {
        let network = self.lock();
        if user
            .server_name()
            .is_some_and(|server| network.unreachable.contains(server))
        {
            return Err(UsirError::new(
                ErrorKind::Network,
                client_codes::NETWORK,
                "the profile's server could not be reached",
            ));
        }
        Ok(network.declarations.get(user).cloned())
    }

    fn write(&self, user: &UserId, declaration: FakeDeclaration) {
        let mut network = self.lock();
        if !network.dropping.contains(user) {
            network.declarations.insert(user.clone(), declaration);
        }
    }

    /// A device of the key identity `user` writes `org.usir.identity_chain`:
    /// its chain and the master key declared with it, if any yet.
    fn keep_identity_chain(&self, user: &UserId, chain: &[IdentityPublicKey], master_key: Option<&MasterKey>) {
        self.lock().identity_chains.insert(
            user.clone(),
            FakeIdentityChain::Kept {
                chain: chain.to_vec(),
                master_key: master_key.cloned(),
            },
        );
    }

    /// Whether `org.usir.identity_chain` of `user` records `chain` with
    /// `master_key`: then the master key was made once the chain had this
    /// length. Anything else (no secret, one that does not read, no master
    /// key yet, another master key or another chain) vouches for nothing.
    fn vouches_for(&self, user: &UserId, chain: &[IdentityPublicKey], master_key: &MasterKey) -> bool {
        match self.lock().identity_chains.get(user) {
            Some(FakeIdentityChain::Kept {
                chain: kept,
                master_key: Some(declared),
            }) => kept == chain && declared == master_key,
            _ => false,
        }
    }

    fn record_key(&self, user: &UserId) -> Option<[u8; KEY_BYTES]> {
        self.lock().record_keys.get(user).copied()
    }

    /// Writes `kept`, else a new key, when the account has none.
    fn create_record_key(&self, user: &UserId, kept: Option<[u8; KEY_BYTES]>, rng: &dyn Rng) {
        self.lock().record_keys.entry(user.clone()).or_insert_with(|| {
            kept.unwrap_or_else(|| {
                let mut key = [0u8; KEY_BYTES];
                rng.fill_bytes(&mut key);
                key
            })
        });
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
    roots: HashMap<String, RootMemory>,
    /// The last check of every account.
    last_checks: HashMap<UserId, Checked>,
    /// The master key of every account the user verified in person, while
    /// the account uses it.
    in_person: HashMap<UserId, MasterKey>,
    /// Per root ID of an unbound key identity verified in person, the
    /// current key scanned, until a declaration is seen.
    scanned: HashMap<String, Scan>,
    /// Whether this device can open the account's current secret storage.
    record_key_available: bool,
    /// The record key this device kept, from the last time it could.
    kept_record_key: Option<[u8; KEY_BYTES]>,
    subscribers: Subscribers<IdentityEvent>,
}

struct Own {
    user_id: UserId,
    /// One seed per key of the chain, root first.
    seeds: Vec<[u8; SEED_BYTES]>,
    /// The `ts` of the last declaration this device signed.
    last_ts: Option<i64>,
    /// A chain and a master key this device knows were made for each other
    /// (`identity.md`, "发布身份声明", condition 4): it set up or reset
    /// cross-signing on that chain itself, or it read
    /// `org.usir.identity_chain` recording them. It vouches for the master
    /// key with that chain without the secret, also once the server deleted
    /// it or the next rotation's step 2 moved it under the new key. Never
    /// copied to another device.
    vouched: Option<(Vec<IdentityPublicKey>, MasterKey)>,
    /// This device is making a rotation of its own, from its first step
    /// ([`FakeIdentity::rotate_key`]) until its new record key is in place
    /// ([`FakeIdentity::replace_record_key`]): `NotReset` means going on
    /// with step 5 here, not finishing another device's rotation.
    rotating: bool,
    /// Peer records are held back (`identity.md`, the `not_reset` row):
    /// this device found `NotReset` while it was not making a rotation
    /// itself and has not replaced the record key since. Until then
    /// `seal`, `unseal`, `remember_peer_record` and `set_up_record_key`
    /// fail with `ROTATION_UNFINISHED`.
    records_held: bool,
}

/// The current key scanned in person from an unbound key identity, and the
/// master key scanned with it.
struct Scan {
    key: IdentityPublicKey,
    master_key: MasterKey,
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

    fn server_name(&self) -> &str {
        self.user_id
            .server_name()
            .expect("a key identity's account ID has a server name")
    }
}

/// Where something remembered came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// The first sight of the root ID on this device.
    FirstSight,
    /// A peer record written at `updated_ts`.
    Record { updated_ts: i64 },
    /// The user confirmed it on this device.
    Confirmed,
    /// The user verified it in person on this device.
    InPerson,
}

impl Source {
    /// Whether a peer record written at `updated_ts` that disagrees replaces
    /// what came from here.
    fn yields_to_record(self, updated_ts: i64) -> bool {
        match self {
            Self::FirstSight => true,
            Self::Record { updated_ts: earlier } => updated_ts > earlier,
            Self::Confirmed | Self::InPerson => false,
        }
    }
}

/// What is remembered for a root ID.
struct RootMemory {
    /// The accepted chain.
    chain: KnownChain,
    chain_from: Source,
    /// The longest extension of the accepted chain seen but not confirmed.
    pending: Option<Vec<IdentityPublicKey>>,
    /// Two extensions seen went different ways: a key signed two different
    /// rotations. Only verifying in person ends it.
    disputed: bool,
    /// The accounts the root ID is known from, oldest first.
    accounts: Vec<AccountMemory>,
    /// A peer record added to what is remembered here or changed it, a `ts`
    /// included: all of it is forgotten when this device holds peer records
    /// back, since the record may have been sealed with the record key from
    /// before a rotation. A confirmation later does not clear it.
    from_record: bool,
}

impl RootMemory {
    fn new(chain: KnownChain, from: Source) -> Self {
        Self {
            chain,
            chain_from: from,
            pending: None,
            disputed: false,
            accounts: Vec::new(),
            from_record: matches!(from, Source::Record { .. }),
        }
    }

    fn account(&self, user: &UserId) -> Option<&AccountMemory> {
        self.accounts.iter().find(|account| account.user == *user)
    }

    fn set_account(&mut self, user: &UserId, master_key: &MasterKey, ts: i64, from: Source) {
        self.accounts.retain(|account| account.user != *user);
        if self.accounts.len() == MAX_ACCOUNTS {
            self.accounts.remove(0);
        }
        self.accounts.push(AccountMemory {
            user: user.clone(),
            master_key: master_key.clone(),
            ts,
            from,
        });
    }

    /// Accepts `chain` from `from`, keeping only a pending extension that
    /// still extends it.
    fn accept(&mut self, chain: &[IdentityPublicKey], from: Source) {
        self.chain = KnownChain::Keys(chain.to_vec());
        self.chain_from = from;
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| !(pending.len() > chain.len() && pending.starts_with(chain)))
        {
            self.pending = None;
        }
    }

    /// Compares a presented chain with the accepted chain and the pending
    /// extension, and says what seeing it changes.
    fn compare(&self, presented: &[IdentityPublicKey]) -> (ChainComparison, Option<Effect>) {
        let base = self.chain.compare(presented);
        if matches!(base, ChainComparison::Shorter | ChainComparison::Forked) {
            return (base, None);
        }
        if self.disputed {
            return (ChainComparison::Forked, None);
        }
        match &self.pending {
            Some(pending) if pending.len() > presented.len() && pending.starts_with(presented) => {
                (ChainComparison::Shorter, None)
            }
            Some(pending) if presented.starts_with(pending) => {
                let longer = presented.len() > pending.len();
                (base, longer.then(|| Effect::Seen(presented.to_vec())))
            }
            Some(_) => (ChainComparison::Forked, Some(Effect::Dispute)),
            None if base == ChainComparison::Extended => (base, Some(Effect::Seen(presented.to_vec()))),
            None => (base, None),
        }
    }
}

/// The master key and `ts` accepted for an account.
struct AccountMemory {
    user: UserId,
    master_key: MasterKey,
    ts: i64,
    from: Source,
}

impl AccountMemory {
    /// How `master_key`, bound by a valid declaration made at `ts` whose
    /// chain compares as `comparison`, compares with the accepted one.
    fn binding(&self, comparison: ChainComparison, master_key: &MasterKey, ts: i64) -> MasterKeyBinding {
        if self.master_key == *master_key {
            MasterKeyBinding::Accepted
        } else if comparison == ChainComparison::Extended || ts > self.ts {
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
    /// The number of rotations.
    fn length(&self) -> u32 {
        match self {
            Self::Keys(keys) => (keys.len() - 1) as u32,
            Self::End(end) => end.length,
        }
    }

    fn end(&self) -> ChainEnd {
        match self {
            Self::Keys(keys) => chain_end(keys),
            Self::End(end) => end.clone(),
        }
    }

    /// The comparison of `identity.md` and the test vectors: `Same`,
    /// `Extended`, `Shorter` or `Forked`.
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

    /// Whether the chain has `end.key` after `end.length` rotations, as far
    /// as it can tell: a longer end alone cannot say, and counts.
    fn agrees_with(&self, end: &ChainEnd) -> bool {
        match self {
            Self::Keys(keys) => keys.get(end.length as usize) == Some(&end.key),
            Self::End(known) => known.length > end.length || *known == *end,
        }
    }
}

/// What seeing a valid declaration changes in what is remembered.
enum Effect {
    /// The first sight of the root ID.
    FirstSight {
        chain: Vec<IdentityPublicKey>,
        master_key: MasterKey,
        ts: i64,
    },
    /// A longer extension of the accepted chain, not confirmed.
    Seen(Vec<IdentityPublicKey>),
    /// An extension that goes another way than the one seen before.
    Dispute,
    /// The first declaration after an unbound key identity was verified in
    /// person: what is remembered from the current key scanned.
    FromScan(RootMemory),
}

/// What a check fetched, to read it again against what is remembered now.
#[derive(Clone)]
struct Fetched {
    master_key: Option<MasterKey>,
    verified: bool,
    declaration: Option<FakeDeclaration>,
    /// The accounts the root ID was known from could all be checked first.
    others_rechecked: bool,
}

/// The last check of an account.
#[derive(Clone)]
struct Checked {
    fetched: Fetched,
    check: IdentityCheck,
}

impl Device {
    /// Holds peer records back on a device that found `NotReset` while it
    /// was not making a rotation itself (`identity.md`, the `not_reset`
    /// row): until it has replaced the record key it reads and writes no
    /// record, and what it remembered from peer records is forgotten, since
    /// the record key it read them with may be the one from before the
    /// rotation. The accounts checked before are read again against what is
    /// remembered now, with `ContactChanged` where that changes a check.
    fn hold_peer_records(&mut self) {
        let Some(own) = self.own.as_mut() else {
            return;
        };
        if own.rotating || own.records_held {
            return;
        }
        own.records_held = true;
        let forgotten: Vec<String> = self
            .roots
            .iter()
            .filter(|(_, memory)| memory.from_record)
            .map(|(root, _)| root.clone())
            .collect();
        for root in &forgotten {
            self.roots.remove(root);
        }
        let affected: Vec<UserId> = self
            .last_checks
            .keys()
            .filter(|user| root_id_of(user).is_some_and(|root| forgotten.iter().any(|gone| gone == root)))
            .cloned()
            .collect();
        for user in affected {
            let fetched = self.last_checks[&user].fetched.clone();
            let check = self.reread(&user, &fetched);
            self.record_check(&user, fetched, check);
        }
    }

    /// The declaration of `fetched` for `user`, against what is remembered
    /// now, and what seeing it changes.
    fn declaration_status(&self, user: &UserId, root: &str, fetched: &Fetched) -> (DeclarationStatus, Option<Effect>) {
        let (chain, bound, ts) = match &fetched.declaration {
            None => return (DeclarationStatus::Missing, None),
            Some(FakeDeclaration::Invalid { reason }) => {
                return (DeclarationStatus::Invalid { reason: reason.clone() }, None);
            }
            Some(FakeDeclaration::Signed {
                user_id,
                chain,
                master_key,
                master_signed,
                ts,
            }) => {
                let fault = declaration_fault(
                    user,
                    root,
                    fetched.master_key.as_ref(),
                    user_id,
                    chain,
                    master_key,
                    *master_signed,
                    *ts,
                );
                if let Some(reason) = fault {
                    return (DeclarationStatus::Invalid { reason: reason.into() }, None);
                }
                (chain, master_key, *ts)
            }
        };
        let presented = chain_end(chain);
        if let (None, Some(scan)) = (self.roots.get(root), self.scanned.get(root)) {
            return from_scan(user, scan, chain, bound, ts);
        }
        let Some(memory) = self.roots.get(root) else {
            let effect = Effect::FirstSight {
                chain: chain.clone(),
                master_key: bound.clone(),
                ts,
            };
            let status = DeclarationStatus::Valid {
                chain: ChainComparison::New,
                presented,
                ts,
                master_key: MasterKeyBinding::New,
            };
            return (status, Some(effect));
        };
        let (comparison, effect) = memory.compare(chain);
        let binding = memory
            .account(user)
            .map_or(MasterKeyBinding::New, |account| account.binding(comparison, bound, ts));
        let status = DeclarationStatus::Valid {
            chain: comparison,
            presented,
            ts,
            master_key: binding,
        };
        (status, effect)
    }

    fn apply(&mut self, user: &UserId, root: &str, effect: Effect) {
        match effect {
            Effect::FirstSight { chain, master_key, ts } => {
                let mut memory = RootMemory::new(KnownChain::Keys(chain), Source::FirstSight);
                memory.set_account(user, &master_key, ts, Source::FirstSight);
                self.roots.insert(root.to_owned(), memory);
            }
            Effect::FromScan(memory) => {
                self.roots.insert(root.to_owned(), memory);
                self.scanned.remove(root);
            }
            Effect::Seen(chain) => {
                if let Some(memory) = self.roots.get_mut(root) {
                    memory.pending = Some(chain);
                }
            }
            Effect::Dispute => {
                if let Some(memory) = self.roots.get_mut(root) {
                    memory.disputed = true;
                }
            }
        }
    }

    /// The check of `user` from `fetched` and `declaration`, with what is
    /// remembered now.
    fn finish(&self, user: &UserId, fetched: &Fetched, declaration: Option<DeclarationStatus>) -> IdentityCheck {
        let kind = account_kind(user);
        let key_identity = declaration.map(|declaration| {
            let memory = root_id_of(user).and_then(|root| self.roots.get(root));
            let accounts = match memory {
                None => KnownAccounts::None,
                Some(memory) => {
                    let known: Vec<UserId> = memory.accounts.iter().map(|account| account.user.clone()).collect();
                    if known.contains(user) {
                        KnownAccounts::This {
                            others: known.into_iter().filter(|other| other != user).collect(),
                        }
                    } else {
                        KnownAccounts::Others {
                            accounts: known,
                            rechecked: fetched.others_rechecked,
                        }
                    }
                }
            };
            KeyIdentityCheck {
                declaration,
                remembered: memory.map(|memory| memory.chain.end()),
                accounts,
            }
        });
        let in_person = fetched
            .master_key
            .as_ref()
            .is_some_and(|master_key| self.in_person.get(user) == Some(master_key));
        IdentityCheck {
            user_id: user.clone(),
            kind,
            master_key: fetched.master_key.clone(),
            verified: fetched.verified || in_person,
            verified_in_person: in_person,
            key_identity,
        }
    }

    /// The check of `user` from `fetched`, read against what is remembered
    /// now without changing it.
    fn reread(&self, user: &UserId, fetched: &Fetched) -> IdentityCheck {
        let declaration = root_id_of(user).map(|root| self.declaration_status(user, root, fetched).0);
        self.finish(user, fetched, declaration)
    }

    /// Stores `check` as the last check of `user` and sends
    /// `ContactChanged` when it differs from the one before.
    fn record_check(&mut self, user: &UserId, fetched: Fetched, check: IdentityCheck) {
        let last = self.last_checks.insert(
            user.clone(),
            Checked {
                fetched,
                check: check.clone(),
            },
        );
        if last.is_some_and(|last| differs(&last.check, &check)) {
            self.subscribers.send(&IdentityEvent::ContactChanged(check));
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
                roots: HashMap::new(),
                last_checks: HashMap::new(),
                in_person: HashMap::new(),
                scanned: HashMap::new(),
                record_key_available: true,
                kept_record_key: None,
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

    /// The key identity's account and chain, when the logged-in account is
    /// it.
    fn own_session(&self) -> Result<(UserId, Vec<IdentityPublicKey>, Option<i64>)> {
        let (user_id, chain, last_ts) = {
            let device = self.lock();
            let own = device.own.as_ref().ok_or_else(no_key_identity)?;
            (own.user_id.clone(), own.keys(), own.last_ts)
        };
        if self.session_user()? != user_id {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::OTHER_ACCOUNT,
                "logged in to another account than the key identity's",
            ));
        }
        Ok((user_id, chain, last_ts))
    }

    /// Rotates the key of this device's key identity: a new seed and key at
    /// the end of the chain, written into `org.usir.identity_chain` without
    /// a master key (step 2 of "更换密钥的做法"). Publishes nothing and
    /// leaves cross-signing as it is: the app resets cross-signing first, so
    /// until then [`IdentityProvider::check_own_declaration`] says
    /// [`OwnDeclaration::NotReset`] and publishing fails. For the reset, copy
    /// the key identity ([`FakeIdentity::copy_key_identity_from`]) to the
    /// device that `FakeMatrix::replace_identity` returns, which holds new
    /// keys, record the reset there ([`FakeIdentity::record_cross_signing_reset`])
    /// and publish there. Sends no rotation notice.
    pub async fn rotate_key(&self, language: MnemonicLanguage) -> Result<NewKeyIdentity> {
        let mut seed = [0u8; SEED_BYTES];
        self.rng.fill_bytes(&mut seed);
        let mut device = self.lock();
        let own = device.own.as_mut().ok_or_else(no_key_identity)?;
        own.seeds.push(seed);
        own.rotating = true;
        self.network.keep_identity_chain(&own.user_id, &own.keys(), None);
        Ok(NewKeyIdentity {
            identity: own.identity(),
            mnemonic: mnemonic_of(&seed, language),
        })
    }

    /// Test control: this device gets the key identity of `other` with its
    /// whole chain and the `ts` of its last declaration, as restoring it
    /// from a key file, a backup, `org.usir.identity_chain` or the
    /// declaration of the current key will. Replaces any key identity this
    /// device holds. A device restored so did not set up or reset
    /// cross-signing itself: after a rotation it declares only a master key
    /// that `org.usir.identity_chain` records with its chain, or recorded
    /// when this device read it. Nor is it making a rotation: when its own
    /// check says `NotReset`, it finishes the rotation, holding peer records
    /// back until then.
    pub fn copy_key_identity_from(&self, other: &FakeIdentity) {
        let own = other.lock().own.as_ref().map(|own| Own {
            user_id: own.user_id.clone(),
            seeds: own.seeds.clone(),
            last_ts: own.last_ts,
            vouched: None,
            rotating: false,
            records_held: false,
        });
        self.lock().own = own;
    }

    /// Test control: this device set up or reset cross-signing for the key
    /// identity's current chain, as step 5 of a rotation does, and holds the
    /// new keys: the account's master key is then one it made itself on
    /// this chain, which it writes into `org.usir.identity_chain` before it
    /// publishes. In the fake the device that resets is the one that
    /// `FakeMatrix::replace_identity` returns (see the module docs): copy
    /// the key identity there first.
    ///
    /// Fails like [`IdentityProvider::publish_declaration`] without a key
    /// identity, when logged in to another account, without cross-signing,
    /// or when this device does not hold the account's master key.
    pub async fn record_cross_signing_reset(&self) -> Result<()> {
        let (user_id, chain, _) = self.own_session()?;
        let master_key = self.held_master_key().await?;
        if let Some(own) = self.lock().own.as_mut() {
            own.vouched = Some((chain.clone(), master_key.clone()));
        }
        self.network.keep_identity_chain(&user_id, &chain, Some(&master_key));
        Ok(())
    }

    /// Test control: this device writes a new record key into the account's
    /// secret storage in place of the one there, and keeps it, as step 5 of
    /// a rotation does once cross-signing is reset: the records sealed
    /// before read as [`Unsealed::Unreadable`] here. The fake models no step
    /// after it, so this ends the rotation: a device that was making it, or
    /// finishing one it found unfinished ([`OwnDeclaration::NotReset`]),
    /// reads and writes peer records again.
    ///
    /// Fails like [`IdentityProvider::publish_declaration`] without a key
    /// identity, when logged in to another account, without cross-signing
    /// and when this device does not hold the account's master key; and
    /// with [`codes::CROSS_SIGNING_NOT_RESET`] while nothing vouches for the
    /// master key: the reset comes first.
    pub async fn replace_record_key(&self) -> Result<()> {
        let (user_id, chain, _) = self.own_session()?;
        let master_key = self.held_master_key().await?;
        if !self.may_declare(&user_id, &chain, &master_key) {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::CROSS_SIGNING_NOT_RESET,
                "the record key is replaced once cross-signing is reset",
            ));
        }
        let mut key = [0u8; KEY_BYTES];
        self.rng.fill_bytes(&mut key);
        self.network.lock().record_keys.insert(user_id, key);
        let mut device = self.lock();
        device.kept_record_key = Some(key);
        if let Some(own) = device.own.as_mut() {
            own.rotating = false;
            own.records_held = false;
        }
        Ok(())
    }

    /// The keys of this device's rotation chain, root key first; empty
    /// without a key identity. For tests that publish an older chain.
    pub fn chain(&self) -> Vec<IdentityPublicKey> {
        self.lock().own.as_ref().map(Own::keys).unwrap_or_default()
    }

    /// The devices of `user` changed: sends [`IdentityEvent::DevicesChanged`].
    pub fn devices_changed(&self, user: &UserId) {
        let event = IdentityEvent::DevicesChanged { user_id: user.clone() };
        self.lock().subscribers.send(&event);
    }

    /// Whether this device can open the account's current secret storage,
    /// and so has its record key; it can by default, as after a recovery.
    /// Without it, a device that kept no record key fails to seal and
    /// unseal with [`codes::RECORD_KEY_PENDING`] while the account has one;
    /// one that kept a record key uses it, and reads a record of another
    /// key as [`Unsealed::OtherRecordKey`].
    pub fn set_record_key_available(&self, available: bool) {
        self.lock().record_key_available = available;
    }

    /// The end of the chain accepted for the root ID of `user`.
    pub fn remembered(&self, user: &UserId) -> Option<ChainEnd> {
        let root = root_id_of(user)?;
        self.lock().roots.get(root).map(|memory| memory.chain.end())
    }

    /// The record key to use (`sealed-record.md`): the one in the account's
    /// secret storage when this device can open it, which it then keeps
    /// (`true`); else the one it kept, which may be out of date (`false`).
    fn record_key(&self) -> Result<(UserId, [u8; KEY_BYTES], bool)> {
        let user = self.session_user()?;
        self.records_not_held()?;
        let current = self.network.record_key(&user).ok_or_else(|| {
            UsirError::new(
                ErrorKind::NotFound,
                codes::NO_RECORD_KEY,
                "the account has no record key",
            )
        })?;
        let mut device = self.lock();
        if device.record_key_available {
            device.kept_record_key = Some(current);
            return Ok((user, current, true));
        }
        let kept = device.kept_record_key.ok_or_else(|| {
            UsirError::new(
                ErrorKind::NotFound,
                codes::RECORD_KEY_PENDING,
                "this device has not received the record key yet",
            )
        })?;
        Ok((user, kept, false))
    }

    /// Fails with [`codes::ROTATION_UNFINISHED`] while this device holds
    /// peer records back (see [`Device::hold_peer_records`]).
    fn records_not_held(&self) -> Result<()> {
        if self.lock().own.as_ref().is_some_and(|own| own.records_held) {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::ROTATION_UNFINISHED,
                "this device finishes a rotation: no record until its new record key is in place",
            ));
        }
        Ok(())
    }

    /// The account's master key, when this device holds its private keys
    /// and is signed by it; the errors of
    /// [`IdentityProvider::publish_declaration`] otherwise.
    async fn held_master_key(&self) -> Result<MasterKey> {
        let cross_signing = self.crypto.own_cross_signing().await?;
        let master_key = cross_signing.master_key.clone().ok_or_else(|| {
            UsirError::new(
                ErrorKind::Conflict,
                codes::NO_CROSS_SIGNING,
                "cross-signing is not set up",
            )
        })?;
        if !holds(&cross_signing) {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::CROSS_SIGNING_NOT_HELD,
                "this device does not hold the account's cross-signing keys",
            ));
        }
        Ok(master_key)
    }

    /// Condition 4 of "发布身份声明" (`identity.md`): once the key was
    /// rotated, this device declares `master_key` with `chain` only when it
    /// knows that the master key was made once the chain had this length:
    /// `org.usir.identity_chain` records this chain with this master key, it
    /// did when this device read it, or this device made the master key
    /// itself, as the new keys of setting up or resetting cross-signing on
    /// this chain (in the fake, [`FakeIdentity::record_cross_signing_reset`]
    /// on a device holding the new keys). A
    /// secret that is missing, does not read, has no master key yet, or
    /// records another master key or chain vouches for nothing: the server
    /// can delete or replace it, and the private key of an older master key
    /// is under the old seed's key, which whoever holds that seed opens. A
    /// vouch read once stays: the master key did not change when the secret
    /// went. The root key alone needs no secret. Not vouching is the check's
    /// `NotReset`, which on a device not making a rotation itself holds
    /// peer records back ([`Device::hold_peer_records`]).
    fn may_declare(&self, user: &UserId, chain: &[IdentityPublicKey], master_key: &MasterKey) -> bool {
        if chain.len() <= 1 {
            return true;
        }
        let known = self
            .lock()
            .own
            .as_ref()
            .and_then(|own| own.vouched.as_ref())
            .is_some_and(|(keys, key)| keys == chain && key == master_key);
        if known {
            return true;
        }
        let vouched = self.network.vouches_for(user, chain, master_key);
        let mut device = self.lock();
        if !vouched {
            device.hold_peer_records();
            return false;
        }
        if let Some(own) = device.own.as_mut() {
            own.vouched = Some((chain.to_vec(), master_key.clone()));
        }
        true
    }

    /// Fetches what a check of `user` needs.
    async fn fetch(&self, user: &UserId, others_rechecked: bool) -> Result<Fetched> {
        let peer = self.crypto.peer_cross_signing(user).await?;
        let declaration = match root_id_of(user) {
            Some(_) => self.network.fetch(user)?,
            None => None,
        };
        Ok(Fetched {
            master_key: peer.master_key,
            verified: peer.verified,
            declaration,
            others_rechecked,
        })
    }

    /// One account's check, without checking other accounts first.
    async fn check_account(&self, user: &UserId, others_rechecked: bool) -> Result<IdentityCheck> {
        let fetched = self.fetch(user, others_rechecked).await?;
        let mut device = self.lock();
        // A verification in person is of one master key.
        if device
            .in_person
            .get(user)
            .is_some_and(|verified| fetched.master_key.as_ref() != Some(verified))
        {
            device.in_person.remove(user);
        }
        let declaration = root_id_of(user).map(|root| {
            let (status, effect) = device.declaration_status(user, root, &fetched);
            if let Some(effect) = effect {
                device.apply(user, root, effect);
            }
            status
        });
        let check = device.finish(user, &fetched, declaration);
        device.record_check(user, fetched, check.clone());
        Ok(check)
    }

    /// The last fetch of `user`, read again against what is remembered now.
    fn last_reread(&self, device: &Device, user: &UserId) -> Result<(Fetched, IdentityCheck)> {
        let checked = device
            .last_checks
            .get(user)
            .ok_or_else(|| not_found("the contact was not checked"))?;
        Ok((checked.fetched.clone(), device.reread(user, &checked.fetched)))
    }

    /// The `ts` of the newest declaration this key identity made: the later
    /// of this device's memory and the declaration in the profile when it is
    /// one of this device's current chain (the real provider verifies its
    /// signatures). Only the current key signs a declaration of the chain, so
    /// whoever holds a retired key cannot move it.
    fn previous_ts(&self, user: &UserId, chain: &[IdentityPublicKey], last_ts: Option<i64>) -> Result<Option<i64>> {
        let published = match self.network.fetch(user)? {
            Some(FakeDeclaration::Signed {
                user_id,
                chain: declared,
                ts,
                ..
            }) if user_id == *user && declared == chain => Some(ts),
            _ => None,
        };
        Ok(last_ts.max(published))
    }
}

/// The first valid declaration of a root ID after its unbound key identity
/// was verified in person, compared with the current key scanned: ending
/// with it, the chain is remembered; with it earlier in the chain, the chain
/// up to it is remembered and the rest is an extension to confirm; without
/// it, the declaration is forked and nothing is remembered.
fn from_scan(
    user: &UserId,
    scan: &Scan,
    chain: &[IdentityPublicKey],
    bound: &MasterKey,
    ts: i64,
) -> (DeclarationStatus, Option<Effect>) {
    let presented = chain_end(chain);
    let Some(position) = chain.iter().position(|key| *key == scan.key) else {
        let status = DeclarationStatus::Valid {
            chain: ChainComparison::Forked,
            presented,
            ts,
            master_key: MasterKeyBinding::New,
        };
        return (status, None);
    };
    let mut memory = RootMemory::new(KnownChain::Keys(chain[..=position].to_vec()), Source::InPerson);
    let accepted_ts = if position + 1 == chain.len() && *bound == scan.master_key {
        ts
    } else {
        0
    };
    memory.set_account(user, &scan.master_key, accepted_ts, Source::InPerson);
    let (comparison, seen) = memory.compare(chain);
    let binding = memory
        .account(user)
        .map_or(MasterKeyBinding::New, |account| account.binding(comparison, bound, ts));
    if let Some(Effect::Seen(longer)) = seen {
        memory.pending = Some(longer);
    }
    let status = DeclarationStatus::Valid {
        chain: comparison,
        presented,
        ts,
        master_key: binding,
    };
    (status, Some(Effect::FromScan(memory)))
}

/// Whether `master_key`'s private keys are on this device and have signed it.
fn holds(own: &usir_types::crypto::OwnCrossSigning) -> bool {
    own.has_private_keys && own.device_signed
}

/// The reason code of the first check a signed declaration fails, in the
/// order of `identity.md`, for the faults the fake can show.
#[allow(clippy::too_many_arguments)]
fn declaration_fault(
    user: &UserId,
    root: &str,
    master_key: Option<&MasterKey>,
    named: &UserId,
    chain: &[IdentityPublicKey],
    bound: &MasterKey,
    master_signed: bool,
    ts: i64,
) -> Option<&'static str> {
    let repeats = chain.iter().enumerate().any(|(i, key)| chain[..i].contains(key));
    if chain.is_empty() || !(0..=MAX_SAFE_INTEGER).contains(&ts) {
        Some("malformed")
    } else if chain.len() > MAX_ROTATIONS as usize + 1 {
        Some("chain_too_long")
    } else if named != user {
        Some("user_id_mismatch")
    } else if fake_root_id(&chain[0]).as_deref() != Some(root) {
        Some("root_key_mismatch")
    } else if repeats {
        Some("chain_repeats_key")
    } else if !master_signed {
        Some("bad_master_sig")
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
            last_ts: None,
            vouched: None,
            rotating: false,
            records_held: false,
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
                    last_ts: None,
                    vouched: None,
                    rotating: false,
                    records_held: false,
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
        let session = self.matrix.session().map(|session| session.user_id);
        let mut device = self.lock();
        if device
            .own
            .as_ref()
            .is_some_and(|own| session.as_ref() == Some(&own.user_id))
        {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::KEY_IDENTITY_IN_USE,
                "logged in to the key identity's account",
            ));
        }
        device.own = None;
        Ok(())
    }

    async fn sign_key_login(&self, challenge: &[u8; 32]) -> Result<Value> {
        let (server_name, key) = self.signing_key()?;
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

    async fn sign_key_reauth(&self, reauth_id: &[u8; 32], purpose: ReauthPurpose) -> Result<Value> {
        let (server_name, key) = self.signing_key()?;
        Ok(signed(
            &key,
            json!({
                "v": 1,
                "ctx": KEY_REAUTH_CTX,
                "server_name": server_name,
                "reauth_id": b64url(reauth_id),
                "purpose": purpose.as_str(),
                "ts": self.clock.now().as_millis(),
            }),
        ))
    }

    async fn publish_declaration(&self) -> Result<()> {
        let (user_id, chain, last_ts) = self.own_session()?;
        let master_key = self.held_master_key().await?;
        if !self.may_declare(&user_id, &chain, &master_key) {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::CROSS_SIGNING_NOT_RESET,
                "nothing vouches that the master key is newer than the chain: reset cross-signing first",
            ));
        }
        // Later than every declaration this key identity made, so that
        // contacts can tell an old one shown again, and dated to the day, so
        // that it does not tell when the key was rotated.
        let now = self.clock.now().as_millis();
        let today = now - now.rem_euclid(DAY_MS);
        let ts = match self.previous_ts(&user_id, &chain, last_ts)? {
            Some(previous) => today.max(previous.saturating_add(1)),
            None => today,
        };
        if ts > MAX_SAFE_INTEGER {
            return Err(UsirError::new(
                ErrorKind::Internal,
                client_codes::INTERNAL,
                "no later ts is left",
            ));
        }
        if let Some(own) = self.lock().own.as_mut() {
            own.last_ts = Some(ts);
        }
        // Signed by the master key too: from now on this master key is the
        // one of this chain, as org.usir.identity_chain records, and never
        // declared with a longer one.
        self.network.keep_identity_chain(&user_id, &chain, Some(&master_key));
        let declaration = FakeDeclaration::Signed {
            user_id: user_id.clone(),
            chain,
            master_key,
            master_signed: true,
            ts,
        };
        self.network.write(&user_id, declaration.clone());
        if self.network.fetch(&user_id)? != Some(declaration) {
            return Err(UsirError::new(
                ErrorKind::Unavailable,
                codes::DECLARATION_NOT_KEPT,
                "the profile does not show the declaration written",
            ));
        }
        Ok(())
    }

    async fn check_own_declaration(&self) -> Result<OwnDeclaration> {
        let (user_id, chain, _) = self.own_session()?;
        let cross_signing = self.crypto.own_cross_signing().await?;
        let Some(master_key) = cross_signing.master_key.clone() else {
            return Ok(OwnDeclaration::NoCrossSigning);
        };
        if !holds(&cross_signing) {
            return Ok(OwnDeclaration::NotHeld);
        }
        if !self.may_declare(&user_id, &chain, &master_key) {
            return Ok(OwnDeclaration::NotReset);
        }
        let root = root_id_of(&user_id).expect("the key identity's account");
        Ok(match self.network.fetch(&user_id)? {
            Some(FakeDeclaration::Signed {
                user_id: named,
                chain: declared,
                master_key: bound,
                master_signed,
                ts,
            }) if declaration_fault(
                &user_id,
                root,
                Some(&master_key),
                &named,
                &declared,
                &bound,
                master_signed,
                ts,
            )
            .is_none() =>
            {
                if declared == chain {
                    OwnDeclaration::Published
                } else if chain.starts_with(&declared) {
                    OwnDeclaration::Outdated
                } else if declared.starts_with(&chain) {
                    OwnDeclaration::Leaked
                } else {
                    OwnDeclaration::Foreign
                }
            }
            _ => OwnDeclaration::Outdated,
        })
    }

    async fn check_contact(&self, user: &UserId) -> Result<IdentityCheck> {
        let others: Vec<UserId> = match root_id_of(user) {
            Some(root) => self
                .lock()
                .roots
                .get(root)
                .filter(|memory| memory.account(user).is_none())
                .map(|memory| memory.accounts.iter().map(|account| account.user.clone()).collect())
                .unwrap_or_default(),
            None => Vec::new(),
        };
        // The accounts the root ID is known from first, so that a rotation
        // they show counts. One that cannot be checked, or whose check is a
        // warning, is said so.
        let mut rechecked = true;
        for other in &others {
            let counts = self
                .check_account(other, true)
                .await
                .is_ok_and(|check| valid_status(&check) && check.verdict() != IdentityVerdict::Warning);
            rechecked &= counts;
        }
        self.check_account(user, rechecked).await
    }

    async fn last_check(&self, user: &UserId) -> Result<Option<IdentityCheck>> {
        let device = self.lock();
        Ok(device
            .last_checks
            .get(user)
            .map(|checked| device.reread(user, &checked.fetched)))
    }

    async fn confirm_contact(&self, user: &UserId, shown: &ShownIdentity) -> Result<IdentityCheck> {
        let mut device = self.lock();
        let (fetched, check) = self.last_reread(&device, user)?;
        let master_key = check.master_key.clone().ok_or_else(|| {
            UsirError::new(
                ErrorKind::Conflict,
                codes::NOT_CONFIRMABLE,
                "the contact has no master key",
            )
        })?;
        if check.shown().as_ref() != Some(shown) {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::CHECK_CHANGED,
                "the last check found something else than what was shown",
            ));
        }
        if check.verdict() == IdentityVerdict::Warning {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::NOT_CONFIRMABLE,
                "a warning: only verifying in person ends it",
            ));
        }
        if check.verdict() == IdentityVerdict::Unbound {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::NOT_CONFIRMABLE,
                "nothing binds the master key: only verifying in person lets it through",
            ));
        }
        let declared = match &fetched.declaration {
            Some(FakeDeclaration::Signed { chain, ts, .. }) if valid_status(&check) => Some((chain.clone(), *ts)),
            _ => None,
        };
        if let (Some(root), Some((chain, ts))) = (root_id_of(user), &declared) {
            let memory = device
                .roots
                .entry(root.to_owned())
                .or_insert_with(|| RootMemory::new(KnownChain::Keys(chain.clone()), Source::Confirmed));
            memory.accept(chain, Source::Confirmed);
            memory.set_account(user, &master_key, *ts, Source::Confirmed);
            device.scanned.remove(root);
        }
        let now = device.reread(user, &fetched);
        device.last_checks.insert(
            user.clone(),
            Checked {
                fetched,
                check: now.clone(),
            },
        );
        device.subscribers.send(&IdentityEvent::ContactConfirmed {
            user_id: user.clone(),
            master_key,
            chain_end: declared.as_ref().map(|(chain, _)| chain_end(chain)),
            declaration_ts: declared.map(|(_, ts)| ts),
            in_person: false,
        });
        Ok(now)
    }

    async fn verify_in_person(&self, user: &UserId, scanned: &ScannedIdentity) -> Result<IdentityCheck> {
        let root = root_id_of(user);
        match (root, &scanned.current_key) {
            (Some(_), None) => {
                return Err(UsirError::invalid_input(
                    "a key identity's QR code carries its current key",
                ));
            }
            (None, Some(_)) => {
                return Err(UsirError::invalid_input(
                    "only a key identity's QR code carries a current key",
                ));
            }
            _ => {}
        }
        let master_key = &scanned.master_key;
        let check = self.check_account(user, true).await?;
        let mismatch = |message: &str| UsirError::new(ErrorKind::Conflict, codes::IN_PERSON_MISMATCH, message);
        if check.master_key.as_ref() != Some(master_key) {
            return Err(mismatch("the account uses another master key"));
        }
        let unbound = check.verdict() == IdentityVerdict::Unbound;
        let mut device = self.lock();
        let (fetched, _) = self.last_reread(&device, user)?;
        let mut declared = None;
        if let (Some(root), Some(current_key)) = (root, &scanned.current_key) {
            match &fetched.declaration {
                Some(FakeDeclaration::Signed { chain, ts, .. }) if valid_status(&check) => {
                    // Only the chain that ends with the key on the contact's
                    // phone: whoever holds a retired key can sign another one.
                    if chain.last() != Some(current_key) {
                        return Err(mismatch("the declaration ends with another key than the one scanned"));
                    }
                    let memory = device
                        .roots
                        .entry(root.to_owned())
                        .or_insert_with(|| RootMemory::new(KnownChain::Keys(chain.clone()), Source::InPerson));
                    memory.accept(chain, Source::InPerson);
                    memory.pending = None;
                    memory.disputed = false;
                    memory.set_account(user, master_key, *ts, Source::InPerson);
                    device.scanned.remove(root);
                    declared = Some((chain.clone(), *ts));
                }
                // Nothing binds the master key and nothing is remembered:
                // the master key is verified, and the current key is kept
                // for the first declaration seen later.
                None if unbound => {
                    device.scanned.insert(
                        root.to_owned(),
                        Scan {
                            key: current_key.clone(),
                            master_key: master_key.clone(),
                        },
                    );
                }
                None => return Err(mismatch("the declaration is missing although the root ID is known")),
                Some(_) => return Err(mismatch("the declaration fails")),
            }
        }
        device.in_person.insert(user.clone(), master_key.clone());
        let now = device.reread(user, &fetched);
        device.last_checks.insert(
            user.clone(),
            Checked {
                fetched,
                check: now.clone(),
            },
        );
        device.subscribers.send(&IdentityEvent::ContactConfirmed {
            user_id: user.clone(),
            master_key: master_key.clone(),
            chain_end: declared.as_ref().map(|(chain, _)| chain_end(chain)),
            declaration_ts: declared.map(|(_, ts)| ts),
            in_person: true,
        });
        Ok(now)
    }

    async fn remember_peer_record(&self, user: &UserId, record: &RecordedIdentity) -> Result<RecordOutcome> {
        let root = root_id_of(user).ok_or_else(|| UsirError::invalid_input("not a key identity"))?;
        if record.chain_end.length > MAX_ROTATIONS {
            return Err(UsirError::invalid_input("no chain is that long"));
        }
        self.records_not_held()?;
        let from = Source::Record {
            updated_ts: record.updated_ts,
        };
        let mut device = self.lock();
        let outcome = match device.roots.get_mut(root) {
            None => {
                let mut memory = RootMemory::new(KnownChain::End(record.chain_end.clone()), from);
                memory.set_account(user, &record.master_key, record.declaration_ts, from);
                device.roots.insert(root.to_owned(), memory);
                RecordOutcome::Added
            }
            Some(memory) => {
                let end = &record.chain_end;
                let length = end.length as usize;
                let agrees = memory.chain.agrees_with(end);
                let further = memory.chain.length() > end.length;
                let chain = if agrees && !further {
                    RecordOutcome::Agreed
                } else if memory.chain_from.yields_to_record(record.updated_ts) {
                    // The record's end is accepted. Keys seen beyond it that
                    // agree with it are an extension seen but not confirmed,
                    // as if the record had been read before the check.
                    let extends =
                        |pending: &Vec<IdentityPublicKey>| pending.len() > length + 1 && pending[length] == end.key;
                    let beyond = match &memory.chain {
                        KnownChain::Keys(keys) if agrees && further => Some(keys.clone()),
                        _ => None,
                    };
                    match beyond {
                        Some(keys) => {
                            memory.chain = KnownChain::Keys(keys[..=length].to_vec());
                            if !memory.pending.as_ref().is_some_and(extends) {
                                memory.pending = Some(keys);
                            }
                        }
                        None => {
                            memory.chain = KnownChain::End(end.clone());
                            if !memory.pending.as_ref().is_some_and(extends) {
                                memory.pending = None;
                            }
                        }
                    }
                    memory.chain_from = from;
                    RecordOutcome::Replaced
                } else {
                    RecordOutcome::Kept
                };
                // Whether the record changed what is remembered for the
                // account, a later ts included.
                let (account, changed) = match memory.account(user) {
                    None => {
                        memory.set_account(user, &record.master_key, record.declaration_ts, from);
                        (RecordOutcome::Added, true)
                    }
                    Some(known) if known.master_key == record.master_key => {
                        let later = record.declaration_ts > known.ts;
                        let (ts, from) = (known.ts.max(record.declaration_ts), known.from);
                        memory.set_account(user, &record.master_key, ts, from);
                        (RecordOutcome::Agreed, later)
                    }
                    Some(known) if known.from.yields_to_record(record.updated_ts) => {
                        memory.set_account(user, &record.master_key, record.declaration_ts, from);
                        (RecordOutcome::Replaced, true)
                    }
                    Some(_) => (RecordOutcome::Kept, false),
                };
                if changed || chain == RecordOutcome::Replaced {
                    memory.from_record = true;
                }
                [RecordOutcome::Replaced, RecordOutcome::Kept, RecordOutcome::Added]
                    .into_iter()
                    .find(|outcome| *outcome == chain || *outcome == account)
                    .unwrap_or(RecordOutcome::Agreed)
            }
        };
        if outcome == RecordOutcome::Replaced
            && let Some(checked) = device.last_checks.get(user).cloned()
        {
            let check = device.reread(user, &checked.fetched);
            device.record_check(user, checked.fetched, check);
        }
        Ok(outcome)
    }

    async fn set_up_record_key(&self) -> Result<()> {
        let user = self.session_user()?;
        // The record key this device kept may be the one from before a
        // rotation it is finishing: it would come back into secret storage.
        self.records_not_held()?;
        let kept = self.lock().kept_record_key;
        self.network.create_record_key(&user, kept, self.rng.as_ref());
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
        let (user, key, _) = self.record_key()?;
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
            "kid": b64url(&key_id(&key)),
            "nonce": b64url(&nonce),
            "ciphertext": b64url(&sealed),
        }))
    }

    async fn unseal(&self, ctx: &str, room: &RoomId, sealed: &Value) -> Result<Unsealed> {
        let (user, key, current) = self.record_key()?;
        Ok(match open(&key, &user, ctx, room, sealed) {
            // Step 5 with the key of the current secret storage: a record of
            // another key is one nobody can read.
            Unsealed::OtherRecordKey if current => Unsealed::Unreadable,
            unsealed => unsealed,
        })
    }

    fn subscribe(&self) -> BoxStream<'static, IdentityEvent> {
        self.lock().subscribers.subscribe([])
    }
}

impl FakeIdentity {
    /// The server name and current key that signatures use.
    fn signing_key(&self) -> Result<(String, IdentityPublicKey)> {
        let device = self.lock();
        let own = device.own.as_ref().ok_or_else(no_key_identity)?;
        Ok((own.server_name().to_owned(), own.identity().current_key))
    }
}

/// Whether the declaration of `check` is valid.
fn valid_status(check: &IdentityCheck) -> bool {
    matches!(
        check.key_identity.as_ref().map(|k| &k.declaration),
        Some(DeclarationStatus::Valid { .. })
    )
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

fn open(key: &[u8; KEY_BYTES], user: &UserId, ctx: &str, room: &RoomId, sealed: &Value) -> Unsealed {
    // Step 1: an object within the limits of canonical JSON.
    if !sealed.is_object() || !within_limits(sealed) {
        return Unsealed::Unreadable;
    }
    // Step 2: a newer format, never rewritten.
    let version = sealed.get("v").and_then(Value::as_i64);
    let format = sealed.get("format").and_then(Value::as_str);
    if version.is_some_and(|v| v > 1) || format.is_some_and(|f| f.starts_with(SEALED_PREFIX) && f != SEALED_FORMAT) {
        return Unsealed::NewerFormat;
    }
    // Step 3: the fields of this version, the three of them strings, before
    // the key ID is looked at.
    let exact = sealed.as_object().is_some_and(|fields| {
        fields.len() == SEALED_FIELDS.len() && SEALED_FIELDS.iter().all(|f| fields.contains_key(*f))
    });
    let strings = ["kid", "nonce", "ciphertext"].iter().all(|f| sealed[*f].is_string());
    if version != Some(1) || format != Some(SEALED_FORMAT) || !exact || !strings {
        return Unsealed::Unreadable;
    }
    // The order of sealed-record.md: the key ID before the nonce and the ciphertext.
    let kid = sealed.get("kid").and_then(Value::as_str).and_then(b64url_decode);
    match kid {
        Some(kid) if kid.len() == KEY_ID_BYTES && kid != key_id(key) => return Unsealed::OtherRecordKey,
        Some(kid) if kid.len() == KEY_ID_BYTES => {}
        _ => return Unsealed::Unreadable,
    }
    open_payload(key, user, ctx, room, sealed).map_or(Unsealed::Unreadable, Unsealed::Record)
}

/// The fake's plaintext wraps the record in one more object, and serde_json
/// reads at most 127 levels: records nested deeper than 126 levels, far
/// beyond real ones, do not open here.
fn open_payload(key: &[u8; KEY_BYTES], user: &UserId, ctx: &str, room: &RoomId, sealed: &Value) -> Option<Value> {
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

/// Whether two checks of one account differ in substance: another kind,
/// master key, declaration, verdict, remembered chain or known accounts. A
/// second look at the same valid declaration (`New`, then `Same`) and the
/// verified flag do not count.
fn differs(last: &IdentityCheck, now: &IdentityCheck) -> bool {
    fn substance(check: &IdentityCheck) -> impl PartialEq + '_ {
        let key_identity = check.key_identity.as_ref().map(|k| {
            let declaration = match &k.declaration {
                DeclarationStatus::Missing => "missing".to_owned(),
                DeclarationStatus::Invalid { reason } => format!("invalid {reason}"),
                DeclarationStatus::Valid { presented, ts, .. } => {
                    format!("valid {} {} {ts}", presented.length, presented.key)
                }
            };
            (declaration, k.remembered.as_ref(), &k.accounts)
        });
        (check.kind, check.master_key.as_ref(), check.verdict(), key_identity)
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

/// A server name in lower case, as signatures name it.
fn check_server_name(server_name: &str) -> Result<()> {
    let valid = !server_name.is_empty()
        && server_name.len() <= 230
        && server_name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-:[]".contains(&b));
    if valid {
        Ok(())
    } else {
        Err(UsirError::new(
            ErrorKind::InvalidInput,
            client_codes::INVALID_INPUT,
            "not a server name in lower case",
        ))
    }
}

/// What the account ID of `user` says it is (`account-id.md`).
fn account_kind(user: &UserId) -> AccountKind {
    if root_id_of(user).is_some() {
        AccountKind::Key
    } else if localpart_of(user, "@u", REGULAR_ID_CHARS).is_some() {
        AccountKind::Regular
    } else {
        AccountKind::Other
    }
}

/// The `chars` characters of base32 after `prefix`, followed by a colon and
/// a server name.
fn localpart_of<'a>(user: &'a UserId, prefix: &str, chars: usize) -> Option<&'a str> {
    let rest = user.as_str().strip_prefix(prefix)?;
    let (id, server) = rest.split_once(':')?;
    let valid = id.len() == chars
        && id.bytes().all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
        && !server.is_empty();
    valid.then_some(id)
}

/// The 32 characters of a key identity's account ID (`@k<32>:<server>`).
fn root_id_of(user: &UserId) -> Option<&str> {
    localpart_of(user, "@k", ROOT_ID_CHARS)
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

/// The fake key identifier of a record key.
fn key_id(key: &[u8; KEY_BYTES]) -> Vec<u8> {
    expand(&[b"kid", key], KEY_ID_BYTES)
}

/// Whether `value` is within the limits of canonical JSON (signing.md):
/// integers within ±(2^53−1) and no floats, at most 128 levels of objects
/// and arrays. A `Value` holds no lone surrogates, and duplicate keys are
/// gone once parsed.
fn within_limits(value: &Value) -> bool {
    /// `level` is how many objects and arrays hold `value`.
    fn within(value: &Value, level: usize) -> bool {
        match value {
            Value::Number(n) => n
                .as_i64()
                .is_some_and(|n| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&n)),
            Value::Array(items) => level < MAX_DEPTH && items.iter().all(|item| within(item, level + 1)),
            Value::Object(fields) => level < MAX_DEPTH && fields.values().all(|item| within(item, level + 1)),
            Value::Null | Value::Bool(_) | Value::String(_) => true,
        }
    }
    within(value, 0)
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
