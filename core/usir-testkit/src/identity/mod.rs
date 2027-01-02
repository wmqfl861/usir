// SPDX-License-Identifier: AGPL-3.0-only

//! The fake [`IdentityProvider`] (WP4).
//!
//! [`FakeIdentityNetwork`] stands for what the servers hold for every
//! account: the identity declaration in its profile and its secret storage.
//! Each [`FakeIdentity`] is the provider of one device. It
//! reads master keys and the verified flag from the [`CryptoGateway`] and its
//! own account from the [`MatrixGateway`] session of the same device, usually
//! one [`FakeMatrixClient`](crate::matrix::FakeMatrixClient).
//!
//! Behaves like the real provider (`identity.md`):
//!
//! - the key identity of a device, and signatures for the server in its
//!   account ID; the seed apart from the rest, as nobody can read it while
//!   the phone is locked;
//! - a declaration published only by a device logged in to the key
//!   identity's account that holds the private keys of the account's master
//!   key, dated to the start of the day (UTC) and later than every
//!   declaration the device made before and the one of the same chain in the
//!   profile, read back after writing; the device's own check of its
//!   declaration, which remembers the master keys that somebody with a
//!   retired key holds too and has none of those declared again;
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
//! - the secret storage of a key identity as account data: every secret is
//!   under one key, the one that its current seed's passphrase opens
//!   ([`FakeStorageKey`]), and the server keeps all it was ever given and
//!   can show an earlier value again, or none, but never one under another
//!   key or name;
//! - after a rotation, a declaration only of a master key whose private key
//!   this device reads under its current seed's key, where only what was
//!   made after the reset is ever written: until cross-signing is reset,
//!   and while the server hides the secret, signing one fails with
//!   `CROSS_SIGNING_NOT_RESET`. A device writes the declaration it signed
//!   last again without it, while that one still fits;
//! - until then no new record key either, and a device that makes the
//!   rotation counts no user signature made with its old keys;
//! - the same root ID on another account, only recognised, after checking
//!   the accounts it is known from again;
//! - a profile that cannot be fetched is an error, not a missing declaration;
//! - the record key, created in one place, and kept on the device for the
//!   current key it was made or read under: one from before a rotation
//!   counts as none. A key identity's device reads it from secret storage
//!   itself; one of a regular account keeps what it got from the secret
//!   storage of the [`CryptoGateway`] with the recovery key or password.
//!   Sealing that only opens for the same account, room, purpose and record
//!   key, with the results of [`Unsealed`];
//! - the notice that this account has replaced its key, once its profile shows
//!   that, and what the notice of a contact changes ([`FakeIdentity::hear`]);
//! - the events.
//!
//! Not cryptography, and not the C7 formats: keys are random bytes, the root
//! ID has the right shape but is not the SHA-256 derivation of
//! `account-id.md`, signatures and sealing use SipHash, and mnemonics use the
//! BIP-39 word lists with a simpler checksum, so the fake reads only
//! mnemonics it made. Test the formats against `usir-security` and the test
//! vectors.
//!
//! Besides the interface, the fakes have controls only tests use. A device
//! rotates its key in the steps of `identity.md`, "更换密钥的做法":
//! [`FakeIdentity::rotate_key`] (steps 1 to 4), the reset of cross-signing
//! with the [`CryptoGateway`] and [`FakeIdentity::store_cross_signing_keys`]
//! right after it, publishing, [`IdentityProvider::set_up_record_key`], and
//! [`FakeIdentity::finish_rotation`]. Another device gets the key identity
//! with its chain ([`FakeIdentity::copy_key_identity_from`]) or takes both
//! from its mnemonic and the servers
//! ([`FakeIdentity::restore_rotated_key_identity`]). Devices change
//! ([`FakeIdentity::devices_changed`]), and this device cannot open the
//! account's secret storage ([`FakeIdentity::set_storage_opens`]). The phone
//! is locked ([`FakeIdentity::set_locked`]), or has lost its seed
//! ([`FakeIdentity::lose_seed`]) or all of its key identity
//! ([`FakeIdentity::make_key_identity_unreadable`]).
//!
//! And what a dishonest or unreachable server could do: replace, remove or
//! show again a declaration ([`FakeIdentityNetwork::set_declaration`]), not
//! keep one that was written ([`FakeIdentityNetwork::keep_declarations`]),
//! not answer ([`FakeIdentityNetwork::set_reachable`]), and hide, spoil or
//! show again a secret ([`FakeIdentityNetwork::show_secret`]). Whoever holds
//! an old seed also writes under its key
//! ([`FakeIdentityNetwork::write_secret`]); another device of the account
//! replaces the record key ([`FakeIdentityNetwork::reset_record_key`]).
//!
//! The secret storage of key identities is the fake's own, apart from the
//! one of [`FakeMatrix`](crate::matrix::FakeMatrix), and knows nothing of
//! key backups. The two become one when C2 has the steps of a rotation
//! (WP3). And a new record key is not sent to the account's other devices:
//! they take it from secret storage.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hasher};
use std::sync::{Arc, Mutex, MutexGuard};

use async_trait::async_trait;
use ed25519_dalek::{Signature, VerifyingKey};
use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use usir_types::canonical_json;
use usir_types::crypto::{OwnCrossSigning, RecoveryPassphrase, RecoverySecret, RecoveryState};
use usir_types::error::codes as client_codes;
use usir_types::identity::{
    AccountKind, ChainComparison, ChainEnd, DeclarationStatus, IdentityCheck, IdentityEvent, IdentityProvider,
    IdentityPublicKey, IdentityVerdict, KeyIdentityCheck, KnownAccounts, MAX_ROTATIONS, MasterKeyBinding, Mnemonic,
    MnemonicLanguage, NewKeyIdentity, OwnDeclaration, OwnKeyIdentity, ROTATION_NOTICE, ReauthPurpose, RecordOutcome,
    RecordedIdentity, RotationNotice, ScannedIdentity, ShownIdentity, Unsealed, codes,
};
use usir_types::matrix::{ToDeviceEvent, codes as matrix_codes};
use usir_types::secret_store::codes as store_codes;
use usir_types::{
    Clock, CryptoGateway, ErrorKind, MasterKey, MatrixGateway, Result, Rng, RoomId, SecretBytes, UserId, UsirError,
};

use crate::broadcast::Subscribers;

pub mod conformance;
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
const KEY_ROTATION_CTX: &str = "usir:key-rotation:v1";
const KEY_ROTATION_PROOF_CTX: &str = "usir:key-rotation-proof:v1";
const SEALED_FORMAT: &str = "usir-sealed-v1";
const SEALED_PREFIX: &str = "usir-sealed-v";
const SEALED_FIELDS: [&str; 5] = ["v", "format", "kid", "nonce", "ciphertext"];
const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;
/// The most levels of objects and arrays in canonical JSON (signing.md).
const MAX_DEPTH: usize = 128;
const DAY_MS: i64 = 86_400_000;
/// The secret of Matrix secret storage that holds the record key of a
/// regular account.
const RECORD_KEY_SECRET: &str = "org.usir.record_key";

/// A declaration in a profile, as the fake checks it. As JSON, it is what the
/// notice of a fake has in the place of the declaration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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

impl FakeDeclaration {
    /// The chain, and the master key that it names, when this checks out in
    /// the profile of `user`, whatever master key that is.
    fn sound(&self, user: &UserId) -> Option<Shown> {
        let Self::Signed {
            user_id,
            chain,
            master_key,
            master_signed,
            ts,
        } = self
        else {
            return None;
        };
        let root = root_id_of(user)?;
        let named = Some(master_key);
        let fault = declaration_fault(user, root, named, user_id, chain, master_key, *master_signed, *ts);
        fault.is_none().then(|| (chain.clone(), master_key.clone()))
    }

    /// Its `ts`, when the current key of `chain` signed it for `user`,
    /// whatever master key it names.
    fn ts_in(&self, user: &UserId, chain: &[IdentityPublicKey]) -> Option<i64> {
        match self {
            Self::Signed {
                user_id,
                chain: declared,
                ts,
                ..
            } if user_id == user && declared == chain => Some(*ts),
            _ => None,
        }
    }

    /// The content of the notice with which `user` tells a contact that this
    /// is its declaration now ([`ROTATION_NOTICE`]), as a fake reads it.
    pub fn to_notice(&self, user: &UserId) -> Value {
        json!({ "v": 1, "user_id": user, "declaration": self })
    }
}

/// A key of a key identity's secret storage: the one that the passphrase
/// opens which the seed of this identity key derives (`identity.md`,
/// "更换密钥的做法").
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FakeStorageKey(pub IdentityPublicKey);

/// A secret that the fake keeps in secret storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FakeSecretName {
    /// `m.cross_signing.master`. Stands for all three private cross-signing
    /// keys, which are written together.
    MasterKey,
    /// `org.usir.record_key`.
    RecordKey,
    /// `org.usir.identity_chain`.
    IdentityChain,
    /// `org.usir.key_rotation`, the transition secret of a rotation. The
    /// fake keeps only its chain: the old key backups are C2's.
    KeyRotation,
}

impl FakeSecretName {
    /// Every name.
    pub const ALL: [Self; 4] = [Self::MasterKey, Self::RecordKey, Self::IdentityChain, Self::KeyRotation];
}

/// The value of a secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeSecret {
    /// The private key of this master key.
    MasterKey(MasterKey),
    /// A record key and the master key it goes with (`sealed-record.md`).
    RecordKey {
        /// The record key.
        key: [u8; KEY_BYTES],
        /// The account's master key when it was made.
        master_key: MasterKey,
    },
    /// The keys of a rotation chain, root key first. Stands for the chain of
    /// signed rotation statements that both secrets of a rotation hold.
    Chain(Vec<IdentityPublicKey>),
    /// Something that does not decrypt or does not read as the secret:
    /// counts as none.
    Unreadable,
    /// The secret in a later version of its format, from a newer version of
    /// the app: counts as none as well, but is not written over or deleted.
    Newer,
}

/// The secret storage of a key identity. It is account data: the server
/// keeps everything it was ever given and shows what it likes of it, but a
/// ciphertext is bound to its key and its name.
#[derive(Clone, Default)]
struct Storage {
    /// The default key.
    default: Option<FakeStorageKey>,
    /// What the server shows.
    shown: HashMap<(FakeStorageKey, FakeSecretName), FakeSecret>,
    /// Everything that was written, oldest first.
    written: Vec<(FakeStorageKey, FakeSecretName, FakeSecret)>,
}

impl Storage {
    fn write(&mut self, key: &FakeStorageKey, name: FakeSecretName, secret: FakeSecret) {
        self.default.get_or_insert_with(|| key.clone());
        self.written.push((key.clone(), name, secret.clone()));
        self.shown.insert((key.clone(), name), secret);
    }
}

/// The profiles of every account and the secret storage of every key
/// identity, shared by all
/// [`FakeIdentity`]s of a test. Clones are the same network.
#[derive(Clone, Default)]
pub struct FakeIdentityNetwork {
    inner: Arc<Mutex<Network>>,
}

#[derive(Clone, Default)]
struct Network {
    declarations: HashMap<UserId, FakeDeclaration>,
    storage: HashMap<UserId, Storage>,
    /// Servers whose profiles cannot be fetched.
    unreachable: HashSet<String>,
    /// Accounts whose server drops the declarations written.
    dropping: HashSet<UserId>,
}

impl FakeIdentityNetwork {
    /// An empty network.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Network> {
        #[cfg_attr(not(test), expect(unused_mut))]
        let mut network = self.inner.lock().expect("fake identity network lock");
        #[cfg(test)]
        tests::walk::server_turn(&mut network);
        network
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

    /// Replaces the record key under the default key of the secret storage
    /// of the key identity `user`, whose master key is `master_key`, as
    /// setting it up on another device does that found none: the records
    /// sealed before are sealed with another key.
    ///
    /// # Panics
    ///
    /// When no device of `user` has set up secret storage.
    pub fn reset_record_key(&self, user: &UserId, master_key: &MasterKey, rng: &dyn Rng) {
        let mut key = [0u8; KEY_BYTES];
        rng.fill_bytes(&mut key);
        let master_key = master_key.clone();
        let mut network = self.lock();
        let storage = network.storage.entry(user.clone()).or_default();
        let default = storage.default.clone().expect("the account has secret storage");
        storage.write(
            &default,
            FakeSecretName::RecordKey,
            FakeSecret::RecordKey { key, master_key },
        );
    }

    /// Whether `user` has secret storage.
    fn has_storage(&self, user: &UserId) -> bool {
        self.lock()
            .storage
            .get(user)
            .is_some_and(|storage| storage.default.is_some())
    }

    /// Whether `key` is the default key of the secret storage of `user`, or
    /// becomes it with the first secret.
    fn is_default_key(&self, user: &UserId, key: &FakeStorageKey) -> bool {
        self.lock()
            .storage
            .get(user)
            .and_then(|storage| storage.default.as_ref())
            .is_none_or(|default| default == key)
    }

    /// Whether the secret storage of `user` shows a record key under its
    /// default key.
    pub fn has_record_key(&self, user: &UserId) -> bool {
        self.lock()
            .storage
            .get(user)
            .and_then(|storage| Some((storage, storage.default.clone()?)))
            .is_some_and(|(storage, default)| storage.shown.contains_key(&(default, FakeSecretName::RecordKey)))
    }

    /// What the server shows of the secret `name` under `key` in the secret
    /// storage of `user`.
    pub fn secret(&self, user: &UserId, key: &FakeStorageKey, name: FakeSecretName) -> Option<FakeSecret> {
        self.lock().storage.get(user)?.shown.get(&(key.clone(), name)).cloned()
    }

    /// Everything that was ever written into the secret storage of `user`,
    /// oldest first: the server keeps it, whatever was deleted since.
    pub fn written_secrets(&self, user: &UserId) -> Vec<(FakeStorageKey, FakeSecretName, FakeSecret)> {
        self.lock()
            .storage
            .get(user)
            .map(|storage| storage.written.clone())
            .unwrap_or_default()
    }

    /// The server shows `secret` as the secret `name` under `key` in the
    /// secret storage of `user`, or none, whatever was written last.
    ///
    /// # Panics
    ///
    /// When `secret` is a value that was never written under this key and
    /// name: the server cannot make a ciphertext that decrypts there.
    pub fn show_secret(&self, user: &UserId, key: &FakeStorageKey, name: FakeSecretName, secret: Option<FakeSecret>) {
        let mut network = self.lock();
        let storage = network.storage.entry(user.clone()).or_default();
        match secret {
            None => {
                storage.shown.remove(&(key.clone(), name));
            }
            Some(secret) => {
                let entry = (key.clone(), name, secret);
                assert!(
                    entry.2 == FakeSecret::Unreadable || storage.written.contains(&entry),
                    "the server cannot make this secret: {entry:?}"
                );
                storage.shown.insert((entry.0, name), entry.2);
            }
        }
    }

    /// Someone who opens `key` writes the secret `name` under it in the
    /// secret storage of `user`: a device of the account, or whoever holds
    /// the seed, also an old one.
    pub fn write_secret(&self, user: &UserId, key: &FakeStorageKey, name: FakeSecretName, secret: FakeSecret) {
        self.lock()
            .storage
            .entry(user.clone())
            .or_default()
            .write(key, name, secret);
    }

    /// The same as a device of the account does it: encrypted with the
    /// default key `key` only, so that nothing is shown under another key
    /// any more.
    fn replace_secret(&self, user: &UserId, key: &FakeStorageKey, name: FakeSecretName, secret: FakeSecret) {
        let mut network = self.lock();
        let storage = network.storage.entry(user.clone()).or_default();
        storage.shown.retain(|(_, shown), _| *shown != name);
        storage.write(key, name, secret);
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

    /// Makes `key` the default key of the secret storage of `user`.
    fn set_default_key(&self, user: &UserId, key: &FakeStorageKey) {
        self.lock().storage.entry(user.clone()).or_default().default = Some(key.clone());
    }

    /// Deletes from the secret storage of `user` what is shown under other
    /// keys than `key`, and the transition secret unless a newer version of
    /// the app wrote it.
    fn clean_up_storage(&self, user: &UserId, key: &FakeStorageKey) {
        if let Some(storage) = self.lock().storage.get_mut(user) {
            storage.shown.retain(|(shown, name), secret| {
                shown == key && (*name != FakeSecretName::KeyRotation || *secret == FakeSecret::Newer)
            });
        }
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
    /// Something is stored as the key identity that cannot be read: `own`
    /// is `None` then.
    unreadable: Option<Unreadable>,
    /// Nobody can read the seed of `own` any more.
    seed_lost: bool,
    /// The phone is locked: nobody can read a seed, or store one.
    locked: bool,
    /// The account's master keys whose private keys somebody with a retired
    /// key holds too.
    shared: HashSet<MasterKey>,
    /// What is remembered for every root ID.
    roots: HashMap<String, RootMemory>,
    /// The last check of every account.
    last_checks: HashMap<UserId, Checked>,
    /// The master key of every account the user verified in person, while
    /// the account uses it.
    in_person: HashMap<UserId, MasterKey>,
    /// The master key the user confirmed last or verified in person, and
    /// which of the two, of every account that is no key identity, whatever
    /// it uses now.
    accepted: HashMap<UserId, (MasterKey, Source)>,
    /// Per root ID of an unbound key identity verified in person, the
    /// current key scanned, until a declaration is seen.
    scanned: HashMap<String, Scan>,
    /// What the user scanned last of an account in person and did not fit,
    /// until a scan fits, the user confirms what the account shows, or it
    /// shows this.
    mismatches: HashMap<UserId, ScannedIdentity>,
    /// Whether this device's seed opens the account's current secret
    /// storage.
    storage_opens: bool,
    /// The record key this device kept, from the last time it could.
    kept_record_key: Option<KeptRecordKey>,
    /// The user was asked to update the app because of the record key.
    record_key_update_needed: bool,
    /// The current key, when it replaced another one and the profile showed
    /// its declaration at the last look.
    declared: Option<IdentityPublicKey>,
    /// Whose user signatures count, as it was when this was locked.
    signer: Option<Signer>,
    subscribers: Subscribers<IdentityEvent>,
    /// Test control: the next `confirm_contact` fails with this, and changes
    /// nothing ([`FakeIdentity::fail_next_confirm`]).
    fail_next_confirm: Option<UsirError>,
}

/// Why what a device stores as its key identity cannot be read.
#[derive(Clone, Copy)]
enum Unreadable {
    /// It is broken.
    Broken,
    /// A later version of the app wrote it.
    Newer,
}

impl Unreadable {
    fn error(self) -> UsirError {
        let (kind, code, message) = match self {
            Self::Broken => (
                ErrorKind::Internal,
                codes::KEY_IDENTITY_UNREADABLE,
                "the stored key identity cannot be read",
            ),
            Self::Newer => (
                ErrorKind::Unsupported,
                codes::KEY_IDENTITY_NEWER,
                "a later version of the app stored the key identity",
            ),
        };
        UsirError::new(kind, code, message)
    }
}

#[derive(Clone)]
struct Own {
    user_id: UserId,
    /// The public keys of the chain, root key first.
    chain: Vec<IdentityPublicKey>,
    /// The seed of the current key, the last one of the chain.
    seed: [u8; SEED_BYTES],
    /// The last declaration this device signed, written again as it is while
    /// it still fits.
    last_signed: Option<FakeDeclaration>,
    /// The latest `ts` of the declarations that it has had as that, and of how
    /// many keys their chain is.
    latest_ts: Option<(usize, i64)>,
    /// This device made the last rotation and has not put new cross-signing
    /// keys in place since ([`FakeIdentity::store_cross_signing_keys`]):
    /// those it holds are the old ones, which whoever holds the old seed has
    /// too.
    old_cross_signing: bool,
}

/// The chain of a declaration, and the master key that it names.
type Shown = (Vec<IdentityPublicKey>, MasterKey);

/// The key identity of the logged-in account, as it was at one moment.
struct OwnSession {
    user_id: UserId,
    chain: Vec<IdentityPublicKey>,
    last_signed: Option<FakeDeclaration>,
    /// Of its chain.
    latest_ts: Option<i64>,
}

impl OwnSession {
    /// The declaration this device signed last, when it still fits: it is
    /// of the current chain and binds `master_key`, the account's, which
    /// this device holds.
    fn fitting(&self, master_key: &MasterKey) -> Option<&FakeDeclaration> {
        self.last_signed.as_ref().filter(|last| {
            matches!(last, FakeDeclaration::Signed { chain, master_key: bound, .. }
                if *chain == self.chain && bound == master_key)
        })
    }
}

/// A record key in the local archive and what it belongs to
/// (`sealed-record.md`). For anything else it counts as none.
#[derive(Clone)]
struct KeptRecordKey {
    owner: RecordKeyOwner,
    key: [u8; KEY_BYTES],
}

/// The account a record key belongs to and the keys of it that it goes with.
#[derive(Clone, PartialEq, Eq)]
struct RecordKeyOwner {
    user: UserId,
    /// The account's master key, whose private keys this device holds: it
    /// changes when the account resets its cryptographic identity.
    master_key: MasterKey,
    /// The current key, on the device of a key identity: it changes with a
    /// rotation, before cross-signing is reset.
    current_key: Option<IdentityPublicKey>,
}

/// The logged-in account, as far as its record key goes.
struct RecordKeyAccount {
    user: UserId,
    /// The current key of this device's key identity, when that is the
    /// account: its seed opens secret storage.
    current_key: Option<IdentityPublicKey>,
    /// The account's master key, when this device holds its private keys.
    master_key: Option<MasterKey>,
}

impl RecordKeyAccount {
    fn owner(&self) -> Option<RecordKeyOwner> {
        Some(RecordKeyOwner {
            user: self.user.clone(),
            master_key: self.master_key.clone()?,
            current_key: self.current_key.clone(),
        })
    }
}

/// What secret storage holds as the record key.
enum StoredRecordKey {
    Key {
        key: [u8; KEY_BYTES],
        master_key: MasterKey,
    },
    /// A newer version of the app wrote it.
    Newer,
    None,
}

/// The record key to seal and open with.
struct RecordKey {
    user: UserId,
    key: [u8; KEY_BYTES],
    /// It is the one in the account's current secret storage; otherwise it
    /// may be out of date.
    current: bool,
}

/// The current key scanned in person from an unbound key identity, and the
/// master key scanned with it.
struct Scan {
    key: IdentityPublicKey,
    master_key: MasterKey,
}

impl Own {
    fn new(user_id: UserId, chain: Vec<IdentityPublicKey>, seed: [u8; SEED_BYTES]) -> Self {
        Self {
            user_id,
            chain,
            seed,
            last_signed: None,
            latest_ts: None,
            old_cross_signing: false,
        }
    }

    fn current_key(&self) -> &IdentityPublicKey {
        self.chain.last().expect("a chain starts with its root key")
    }

    /// Keeps `declaration` as the one that this device signed last.
    fn keep(&mut self, declaration: Option<FakeDeclaration>) {
        let ts = declaration.as_ref();
        let ts = ts.and_then(|new| new.ts_in(&self.user_id, &self.chain));
        self.latest_ts = self.latest_ts().max(ts).map(|ts| (self.chain.len(), ts));
        self.last_signed = declaration;
    }

    /// A chain only grows, so its length says which one it is.
    fn latest_ts(&self) -> Option<i64> {
        let latest = self.latest_ts.filter(|(keys, _)| *keys == self.chain.len());
        latest.map(|(_, ts)| ts)
    }

    fn identity(&self) -> OwnKeyIdentity {
        OwnKeyIdentity {
            user_id: self.user_id.clone(),
            root_key: self.chain[0].clone(),
            current_key: self.current_key().clone(),
            rotations: (self.chain.len() - 1) as u32,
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

    /// Where the same comes from when it is accepted once more, `from`
    /// there: what was verified in person stays so.
    fn accepted_again(self, from: Self) -> Self {
        match self {
            Self::InPerson => self,
            _ => from,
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
}

impl RootMemory {
    fn new(chain: KnownChain, from: Source) -> Self {
        Self {
            chain,
            chain_from: from,
            pending: None,
            disputed: false,
            accounts: Vec::new(),
        }
    }

    fn account(&self, user: &UserId) -> Option<&AccountMemory> {
        self.accounts.iter().find(|account| account.user == *user)
    }

    fn set_account(&mut self, user: &UserId, master_key: &MasterKey, ts: i64, from: Source) {
        let from = match self.account(user) {
            Some(known) if known.master_key == *master_key => known.from.accepted_again(from),
            _ => from,
        };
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
        self.chain_from = match self.chain.compare(chain) {
            ChainComparison::Same => self.chain_from.accepted_again(from),
            _ => from,
        };
        self.chain = KnownChain::Keys(chain.to_vec());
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

/// The identity of the logged-in account whose private keys this device
/// holds, which its user signatures are from: the master key and, for a key
/// identity, the current key.
type Signer = (MasterKey, Option<IdentityPublicKey>);

/// What a check fetched, to read it again against what is remembered now.
#[derive(Clone)]
struct Fetched {
    master_key: Option<MasterKey>,
    /// Who signed it with the logged-in account's user-signing key.
    verified_by: Option<Signer>,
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

/// The chain and the `ts` of a valid declaration.
type Declared = (Vec<IdentityPublicKey>, i64);

/// The declaration of `fetched`, when `check` says that it is valid.
fn declared(check: &IdentityCheck, fetched: &Fetched) -> Option<Declared> {
    match &fetched.declaration {
        Some(FakeDeclaration::Signed { chain, ts, .. }) if valid_status(check) => Some((chain.clone(), *ts)),
        _ => None,
    }
}

impl Device {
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
        let not_as_scanned = self.fits_scan(user, fetched, declaration.as_ref()) == Some(false);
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
            .is_some_and(|master_key| self.in_person.get(user) == Some(master_key))
            && !not_as_scanned;
        // Between a rotation and the reset of cross-signing, whoever holds
        // the old seed signs users with this device's keys too.
        let signatures_count = !self.own.as_ref().is_some_and(|own| own.old_cross_signing);
        // And after a reset, those of the identity from before are void.
        let signed = fetched.verified_by.is_some() && fetched.verified_by == self.signer;
        IdentityCheck {
            user_id: user.clone(),
            kind,
            master_key: fetched.master_key.clone(),
            verified: (signed && signatures_count) || in_person,
            verified_in_person: in_person,
            accepted: self.accepted.get(user).map(|(master_key, _)| master_key.clone()),
            accepted_in_person: self.accepted_from(user) == Some(Source::InPerson),
            not_as_scanned,
            key_identity,
        }
    }

    /// Whether the account shows what the user scanned and did not fit then.
    /// `None` when there is nothing like that, or when the master key fits
    /// and there is no valid declaration to tell the rest.
    fn fits_scan(&self, user: &UserId, fetched: &Fetched, declaration: Option<&DeclarationStatus>) -> Option<bool> {
        let scanned = self.mismatches.get(user)?;
        if fetched.master_key.as_ref() != Some(&scanned.master_key) {
            return Some(false);
        }
        match (&scanned.current_key, declaration) {
            (None, _) => Some(true),
            (Some(key), Some(DeclarationStatus::Valid { presented, .. })) => Some(presented.key == *key),
            (Some(_), _) => None,
        }
    }

    /// Where what a check of `user` compares with came from.
    fn accepted_from(&self, user: &UserId) -> Option<Source> {
        let Some(root) = root_id_of(user) else {
            return self.accepted.get(user).map(|(_, from)| *from);
        };
        if self.scanned.contains_key(root) {
            return Some(Source::InPerson);
        }
        let memory = self.roots.get(root)?;
        Some(memory.account(user).map_or(memory.chain_from, |account| account.from))
    }

    /// The check of `user` from `fetched`, read against what is remembered
    /// now without changing it.
    fn reread(&self, user: &UserId, fetched: &Fetched) -> IdentityCheck {
        let declaration = root_id_of(user).map(|root| self.declaration_status(user, root, fetched).0);
        self.finish(user, fetched, declaration)
    }

    /// The key identity this device holds, unless what it stores cannot be
    /// read. Not for its seed: that is [`Self::own_with_seed`].
    fn stored_own(&self) -> Result<Option<&Own>> {
        match self.unreadable {
            None => Ok(self.own.as_ref()),
            Some(why) => Err(why.error()),
        }
    }

    /// The same with its seed, which nobody reads while the phone is locked.
    fn own_with_seed(&self) -> Result<Option<&Own>> {
        let own = self.stored_own()?;
        if own.is_some() {
            self.check_unlocked()?;
            if self.seed_lost {
                return Err(Unreadable::Broken.error());
            }
        }
        Ok(own)
    }

    fn check_unlocked(&self) -> Result<()> {
        if self.locked {
            let kind = ErrorKind::Unavailable;
            return Err(UsirError::new(kind, store_codes::LOCKED, "the phone is locked"));
        }
        Ok(())
    }

    /// Stores `own` in place of what there is, or removes that.
    fn store(&mut self, own: Option<Own>) {
        self.own = own;
        self.unreadable = None;
        self.seed_lost = false;
    }

    /// The user accepts what the account shows: the chain and `ts` of a key
    /// identity's valid declaration, with `master_key`, or that alone for any
    /// other account.
    fn accept(&mut self, user: &UserId, master_key: &MasterKey, declared: Option<&Declared>, from: Source) {
        if let Some(root) = root_id_of(user) {
            let Some((chain, ts)) = declared else { return };
            let memory = self
                .roots
                .entry(root.to_owned())
                .or_insert_with(|| RootMemory::new(KnownChain::Keys(chain.clone()), from));
            memory.accept(chain, from);
            memory.set_account(user, master_key, *ts, from);
            self.scanned.remove(root);
            return;
        }
        let from = match self.accepted.get(user) {
            Some((known, earlier)) if known == master_key => earlier.accepted_again(from),
            _ => from,
        };
        self.accepted.insert(user.clone(), (master_key.clone(), from));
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
                unreadable: None,
                seed_lost: false,
                locked: false,
                shared: HashSet::new(),
                roots: HashMap::new(),
                last_checks: HashMap::new(),
                in_person: HashMap::new(),
                accepted: HashMap::new(),
                scanned: HashMap::new(),
                mismatches: HashMap::new(),
                storage_opens: true,
                kept_record_key: None,
                record_key_update_needed: false,
                declared: None,
                signer: None,
                subscribers: Subscribers::new(),
                fail_next_confirm: None,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Device> {
        self.state.lock().expect("fake identity lock")
    }

    /// Test control: the next [`IdentityProvider::confirm_contact`] fails with
    /// `error`, as when the phone has no space to save the confirmation, and
    /// changes nothing.
    pub fn fail_next_confirm(&self, error: UsirError) {
        self.lock().fail_next_confirm = Some(error);
    }

    fn session_user(&self) -> Result<UserId> {
        self.matrix
            .session()
            .map(|session| session.user_id)
            .ok_or_else(|| UsirError::new(ErrorKind::Unauthorized, client_codes::NO_SESSION, "not logged in"))
    }

    /// The key identity's account and chain, when the logged-in account is
    /// it.
    fn own_session(&self) -> Result<OwnSession> {
        let own = {
            let device = self.lock();
            let own = device.stored_own()?.ok_or_else(no_key_identity)?;
            OwnSession {
                user_id: own.user_id.clone(),
                chain: own.chain.clone(),
                last_signed: own.last_signed.clone(),
                latest_ts: own.latest_ts(),
            }
        };
        if self.session_user()? != own.user_id {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::OTHER_ACCOUNT,
                "logged in to another account than the key identity's",
            ));
        }
        Ok(own)
    }

    /// Steps 1 to 4 of a rotation (`identity.md`, "更换密钥的做法"), which
    /// the server accepts: a new seed and key at the end of the chain, the
    /// chain in the transition secret `org.usir.key_rotation` under the new
    /// seed's key, and that key the default. Nothing else is written there,
    /// and nothing changes under the old seed's key.
    ///
    /// Publishes nothing and leaves cross-signing as it is: until this
    /// device has reset it and called
    /// [`FakeIdentity::store_cross_signing_keys`],
    /// [`IdentityProvider::check_own_declaration`] says
    /// [`OwnDeclaration::NotReset`], publishing and setting up a record key
    /// fail, no user signature counts, and there is no notice for the
    /// contacts.
    pub async fn rotate_key(&self, language: MnemonicLanguage) -> Result<NewKeyIdentity> {
        // The app stored the cross-signing keys under the root seed's key
        // when it set them up.
        self.store_first_cross_signing_keys().await;
        let mut seed = [0u8; SEED_BYTES];
        self.rng.fill_bytes(&mut seed);
        let key = public_key(&seed);
        let mut device = self.lock();
        // The old key signs the rotation.
        device.own_with_seed()?;
        let own = device.own.as_mut().ok_or_else(no_key_identity)?;
        own.chain.push(key.clone());
        own.seed = seed;
        own.old_cross_signing = true;
        let storage_key = FakeStorageKey(key);
        self.network.write_secret(
            &own.user_id,
            &storage_key,
            FakeSecretName::KeyRotation,
            FakeSecret::Chain(own.chain.clone()),
        );
        self.network.set_default_key(&own.user_id, &storage_key);
        Ok(NewKeyIdentity {
            identity: own.identity(),
            mnemonic: mnemonic_of(&seed, language),
        })
    }

    /// The first part of step 5 of a rotation, after this device reset
    /// cross-signing, and again when it was interrupted since: its new
    /// private keys go into secret storage under the key that the current
    /// seed's passphrase opens, and nothing else does. `made` is the master
    /// key that the reset made, which the app wrote down before anything
    /// was sent to the server. In the app C2 does both in one call.
    ///
    /// Fails like [`IdentityProvider::publish_declaration`] without a key
    /// identity, when logged in to another account, without cross-signing
    /// and when this device does not hold the account's master key; and with
    /// [`codes::CROSS_SIGNING_NOT_RESET`] when that is another one than
    /// `made`. This device may have got it from one left on the old key, so
    /// the app resets cross-signing again.
    pub async fn store_cross_signing_keys(&self, made: &MasterKey) -> Result<()> {
        let OwnSession { user_id, chain, .. } = self.own_session()?;
        let master_key = self.held_master_key().await?;
        if master_key != *made {
            return Err(not_reset("this device's reset made another master key"));
        }
        let storage_key = seed_key(&chain);
        self.network.write_secret(
            &user_id,
            &storage_key,
            FakeSecretName::MasterKey,
            FakeSecret::MasterKey(master_key),
        );
        if let Some(own) = self.lock().own.as_mut() {
            own.old_cross_signing = false;
        }
        Ok(())
    }

    /// The last part of step 5 of a rotation: deletes the account's secrets
    /// under other keys than the current seed's, and the transition secret.
    /// The server keeps what was written.
    ///
    /// Fails like [`IdentityProvider::publish_declaration`] without a key
    /// identity and when logged in to another account.
    pub fn finish_rotation(&self) -> Result<()> {
        let own = self.own_session()?;
        self.network.clean_up_storage(&own.user_id, &seed_key(&own.chain));
        Ok(())
    }

    /// Restores the key identity of the logged-in account from the mnemonic
    /// of its current key, also one that was rotated: what
    /// [`IdentityProvider::restore_key_identity`] will do once it takes an
    /// account ID. The chain comes from the first of these that has it
    /// (`identity.md`, "更换密钥的做法"): `org.usir.identity_chain` and
    /// `org.usir.key_rotation` under the key that this seed's passphrase
    /// opens, and the declaration in the profile when this key signed it.
    /// `None` when none has: then the app asks for the key file or a backup.
    /// Sends [`IdentityEvent::UpdateNeeded`] when a newer version of the app
    /// wrote one of the two secrets.
    ///
    /// Restores only the key identity: cross-signing comes from C2, and this
    /// device is not one that makes a rotation.
    ///
    /// Fails like [`IdentityProvider::restore_key_identity`], and with
    /// `Unauthorized` before login.
    pub fn restore_rotated_key_identity(&self, mnemonic: &str) -> Result<Option<OwnKeyIdentity>> {
        let user_id = self.session_user()?;
        let seed = parse_mnemonic(mnemonic)?;
        let key = public_key(&seed);
        {
            let device = self.lock();
            if device.stored_own()?.is_some() {
                return Err(key_identity_exists());
            }
            device.check_unlocked()?;
        }
        let storage_key = FakeStorageKey(key.clone());
        let stored = [FakeSecretName::IdentityChain, FakeSecretName::KeyRotation]
            .into_iter()
            .filter_map(|name| match self.network.secret(&user_id, &storage_key, name) {
                Some(FakeSecret::Chain(chain)) => Some(chain),
                Some(FakeSecret::Newer) => {
                    self.lock().subscribers.send(&IdentityEvent::UpdateNeeded);
                    None
                }
                _ => None,
            })
            // The root key derives the account ID and needs none of them.
            .chain([vec![key.clone()]])
            .find(|chain| leads_to(&user_id, chain, &key));
        let chain = match stored {
            Some(chain) => Some(chain),
            // Only the current key signs a declaration that ends with it, and
            // its chain counts whatever master key it binds.
            None => match self.network.fetch(&user_id)? {
                Some(FakeDeclaration::Signed {
                    user_id: named, chain, ..
                }) if named == user_id && leads_to(&user_id, &chain, &key) => Some(chain),
                _ => None,
            },
        };
        Ok(chain.map(|chain| {
            let own = Own::new(user_id, chain, seed);
            let identity = own.identity();
            self.lock().store(Some(own));
            identity
        }))
    }

    /// Test control: this device gets the key identity of `other` with its
    /// whole chain, the declaration it signed last and the time of the latest
    /// that it has had, as restoring it from a backup will. Replaces any key
    /// identity this device holds. It is not one that makes a rotation,
    /// whatever `other` is.
    pub fn copy_key_identity_from(&self, other: &FakeIdentity) {
        let own = other.lock().own.as_ref().map(|own| Own {
            last_signed: own.last_signed.clone(),
            latest_ts: own.latest_ts,
            ..Own::new(own.user_id.clone(), own.chain.clone(), own.seed)
        });
        self.lock().store(own);
    }

    /// Test control: what this device stores as its key identity cannot be
    /// read any more; with `newer`, because a later version of the app wrote
    /// it.
    pub fn make_key_identity_unreadable(&self, newer: bool) {
        let mut device = self.lock();
        device.own = None;
        device.unreadable = Some(if newer { Unreadable::Newer } else { Unreadable::Broken });
    }

    /// Test control: nobody can read the seed of this device's key identity
    /// any more, as when the phone's hardware has lost the key to it.
    pub fn lose_seed(&self) {
        self.lock().seed_lost = true;
    }

    /// Test control: the phone is locked from now on, or unlocked. Everything
    /// that needs the seed, and storing one, fails with
    /// [`LOCKED`](store_codes::LOCKED) while it is locked.
    pub fn set_locked(&self, locked: bool) {
        self.lock().locked = locked;
    }

    /// The keys of this device's rotation chain, root key first; empty
    /// without a key identity. For tests that publish an older chain.
    pub fn chain(&self) -> Vec<IdentityPublicKey> {
        self.lock()
            .own
            .as_ref()
            .map(|own| own.chain.clone())
            .unwrap_or_default()
    }

    /// The devices of `user` changed: sends [`IdentityEvent::DevicesChanged`].
    pub fn devices_changed(&self, user: &UserId) {
        let event = IdentityEvent::DevicesChanged { user_id: user.clone() };
        self.lock().subscribers.send(&event);
    }

    /// Takes a message that came to this device, as the app passes every one
    /// on to the provider: the notice of a contact that it has replaced its
    /// key ([`ROTATION_NOTICE`]) changes what is remembered, and every other
    /// message nothing.
    ///
    /// Only the notice of an account that is remembered, about itself, with a
    /// declaration that checks out whatever master key it names, and only when
    /// it says something new. Then the last check counts as that of a contact
    /// who is making a new identity until the next one, unless it was a
    /// warning or the notice makes it one, and
    /// [`IdentityEvent::DevicesChanged`] asks for that.
    pub async fn hear(&self, event: &ToDeviceEvent) -> Result<()> {
        let (user, content) = (&event.sender, &event.content);
        let is_notice = event.event_type == ROTATION_NOTICE
            && content["v"].as_u64().is_some_and(|version| version >= 1)
            && content["user_id"] == user.as_str();
        let declaration = FakeDeclaration::deserialize(&content["declaration"]).ok();
        let declaration = declaration.filter(|_| is_notice);
        let Some((chain, _)) = declaration.and_then(|declaration| declaration.sound(user)) else {
            return Ok(());
        };
        let root = root_id_of(user).expect("a key identity has declared itself");
        let mut device = self.remembering().await?;
        let last = device.last_checks.get(user).cloned();
        let was_warning = last
            .as_ref()
            .is_some_and(|last| device.reread(user, &last.fetched).verdict() == IdentityVerdict::Warning);
        let memory = device.roots.get(root).filter(|memory| memory.account(user).is_some());
        let Some(effect) = memory.and_then(|memory| memory.compare(&chain).1) else {
            return Ok(());
        };
        let is_dispute = matches!(effect, Effect::Dispute);
        device.apply(user, root, effect);
        if let Some(Checked { mut fetched, .. }) = last {
            if !was_warning && !is_dispute {
                let reason = "master_key_mismatch".to_owned();
                fetched.declaration = Some(FakeDeclaration::Invalid { reason });
            }
            let check = device.reread(user, &fetched);
            device.record_check(user, fetched, check);
        }
        let event = IdentityEvent::DevicesChanged { user_id: user.clone() };
        device.subscribers.send(&event);
        Ok(())
    }

    /// The profile of `own` has just been found to show its declaration, or
    /// not to. Says so when there is a notice for the contacts from now on.
    fn note_declared(&self, own: &OwnSession, is_published: bool) {
        let declared = own.chain.last().filter(|_| is_published && own.chain.len() > 1);
        let mut device = self.lock();
        let before = std::mem::replace(&mut device.declared, declared.cloned());
        if device.declared.is_some() && device.declared != before {
            device.subscribers.send(&IdentityEvent::RotationDeclared);
        }
    }

    /// Whether the seed of this device's key identity opens the account's
    /// current secret storage; it does by default. Not when another device
    /// rotated the key. Then a device that kept no record key fails to seal
    /// and unseal with [`codes::RECORD_KEY_PENDING`], and one that kept a
    /// record key uses it, and reads a record of another key as
    /// [`Unsealed::OtherRecordKey`].
    pub fn set_storage_opens(&self, opens: bool) {
        self.lock().storage_opens = opens;
    }

    /// The end of the chain accepted for the root ID of `user`.
    pub fn remembered(&self, user: &UserId) -> Option<ChainEnd> {
        let root = root_id_of(user)?;
        self.lock().roots.get(root).map(|memory| memory.chain.end())
    }

    /// The logged-in account and the keys of it that its record key goes
    /// with. By what this device keeps itself: a server can show another
    /// master key.
    async fn record_key_account(&self) -> Result<RecordKeyAccount> {
        let user = self.session_user()?;
        let current_key = if root_id_of(&user).is_some() {
            let device = self.lock();
            let own = device.stored_own()?.filter(|own| own.user_id == user);
            own.map(|own| own.current_key().clone())
        } else {
            // For any other account it does not matter what is stored.
            None
        };
        let master_key = self.crypto.held_master_key().await?;
        Ok(RecordKeyAccount {
            user,
            current_key,
            master_key,
        })
    }

    /// The record key this device kept, when it belongs to `owner`.
    fn kept_record_key(&self, owner: &RecordKeyOwner) -> Option<[u8; KEY_BYTES]> {
        self.lock()
            .kept_record_key
            .as_ref()
            .filter(|kept| kept.owner == *owner)
            .map(|kept| kept.key)
    }

    /// Keeps `key` for `owner`. Answers whether the one kept before was
    /// another, or none.
    fn keep_record_key(&self, owner: RecordKeyOwner, key: [u8; KEY_BYTES]) -> bool {
        if self.kept_record_key(&owner) == Some(key) {
            return false;
        }
        self.lock().kept_record_key = Some(KeptRecordKey { owner, key });
        true
    }

    fn send(&self, event: &IdentityEvent) {
        self.lock().subscribers.send(event);
    }

    /// The record key to use (`sealed-record.md`), once this device holds
    /// the private keys of the account's identity: for a key identity the
    /// one in the account's secret storage when this device's seed can be
    /// read and opens it, which it then keeps; else the one it kept.
    async fn record_key(&self) -> Result<RecordKey> {
        let account = self.record_key_account().await?;
        let user = account.user.clone();
        let Some(owner) = account.owner() else {
            let disabled = match account.current_key {
                Some(_) => !self.network.has_storage(&user),
                None => self.crypto.recovery_state().await? == RecoveryState::Disabled,
            };
            return Err(if disabled {
                no_record_key()
            } else {
                record_key_pending()
            });
        };
        let kept = self.kept_record_key(&owner);
        let mut failed = None;
        if account.current_key.is_some() {
            match self.stored_record_key(&account, None).await {
                Ok(StoredRecordKey::Key { key, master_key }) if master_key == owner.master_key => {
                    if self.keep_record_key(owner, key) {
                        self.send(&IdentityEvent::RecordKeyChanged);
                    }
                    let current = true;
                    return Ok(RecordKey { user, key, current });
                }
                Ok(StoredRecordKey::Key { .. } | StoredRecordKey::None) => return Err(no_record_key()),
                Ok(StoredRecordKey::Newer) => drop(self.record_key_of_a_newer_app()),
                Err(error) if error.code == matrix_codes::RECOVERY_DISABLED => return Err(no_record_key()),
                Err(error) if error.code == matrix_codes::RECOVERY_SECRET_WRONG => {}
                Err(error) => failed = Some(error),
            }
        }
        match kept {
            Some(key) => {
                let current = false;
                Ok(RecordKey { user, key, current })
            }
            None if let Some(error) = failed => Err(error),
            // It would have come together with the identity.
            None if account.current_key.is_none() => Err(no_record_key()),
            None => Err(record_key_pending()),
        }
    }

    /// The record key in the secret storage of the logged-in account,
    /// opened by this device's seed, or for a regular account by `recovery`.
    async fn stored_record_key(
        &self,
        account: &RecordKeyAccount,
        recovery: Option<&RecoverySecret>,
    ) -> Result<StoredRecordKey> {
        let Some(current_key) = &account.current_key else {
            let recovery = recovery
                .ok_or_else(|| UsirError::invalid_input("only a key identity's device opens secret storage itself"))?;
            let secret = self.crypto.secret(recovery, RECORD_KEY_SECRET).await?;
            return Ok(secret.map_or(StoredRecordKey::None, |secret| read_record_key(&secret)));
        };
        if recovery.is_none() {
            self.lock().own_with_seed()?;
        }
        if !self.lock().storage_opens {
            return Err(storage_closed());
        }
        if !self.network.has_storage(&account.user) {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                matrix_codes::RECOVERY_DISABLED,
                "the account has no secret storage",
            ));
        }
        let storage_key = FakeStorageKey(current_key.clone());
        let secret = self
            .network
            .secret(&account.user, &storage_key, FakeSecretName::RecordKey);
        if secret.is_none() && !self.network.is_default_key(&account.user, &storage_key) {
            // The key was rotated on another device: this seed opens only
            // what is still there from before.
            return Err(storage_closed());
        }
        Ok(match secret {
            Some(FakeSecret::RecordKey { key, master_key }) => StoredRecordKey::Key { key, master_key },
            Some(FakeSecret::Newer) => StoredRecordKey::Newer,
            _ => StoredRecordKey::None,
        })
    }

    /// Keeps the record key of `account` that secret storage holds. `false`
    /// when it holds none, or one from before the account reset its
    /// identity.
    async fn take_stored_record_key(
        &self,
        account: &RecordKeyAccount,
        recovery: Option<&RecoverySecret>,
    ) -> Result<bool> {
        let (key, master_key) = match self.stored_record_key(account, recovery).await? {
            StoredRecordKey::Key { key, master_key } => (key, master_key),
            StoredRecordKey::Newer => return Err(self.record_key_of_a_newer_app()),
            StoredRecordKey::None => return Ok(false),
        };
        let owner = account.owner().ok_or_else(cross_signing_not_held)?;
        if master_key != owner.master_key {
            return Ok(false);
        }
        if self.keep_record_key(owner, key) {
            self.send(&IdentityEvent::RecordKeyChanged);
        }
        Ok(true)
    }

    /// A newer version of the app wrote the record key in secret storage:
    /// this one waits, and asks for an update once.
    fn record_key_of_a_newer_app(&self) -> UsirError {
        let mut device = self.lock();
        if !std::mem::replace(&mut device.record_key_update_needed, true) {
            device.subscribers.send(&IdentityEvent::UpdateNeeded);
        }
        record_key_pending()
    }

    /// Before any rotation: puts the cross-signing keys that this device
    /// holds into secret storage under the root seed's key, where the app
    /// stores them when it sets them up. Does nothing when it holds none.
    async fn store_first_cross_signing_keys(&self) {
        let Ok(OwnSession { user_id, chain, .. }) = self.own_session() else {
            return;
        };
        let Ok(master_key) = self.held_master_key().await else {
            return;
        };
        let storage_key = seed_key(&chain);
        let secret = FakeSecret::MasterKey(master_key);
        if chain.len() == 1
            && self
                .network
                .secret(&user_id, &storage_key, FakeSecretName::MasterKey)
                .as_ref()
                != Some(&secret)
        {
            self.network
                .write_secret(&user_id, &storage_key, FakeSecretName::MasterKey, secret);
        }
    }

    /// The account's master key, when this device holds its private keys
    /// and is signed by it; the errors of
    /// [`IdentityProvider::publish_declaration`] otherwise.
    async fn held_master_key(&self) -> Result<MasterKey> {
        held(&self.crypto.own_cross_signing().await?)
    }

    /// The chain of the declaration in the own profile, when that checks
    /// out, and the master key it names, which may be another than the
    /// account's; and what the check of the own declaration says when
    /// somebody else signed it.
    fn shown_declaration(
        &self,
        own: &OwnSession,
        cross_signing: &OwnCrossSigning,
    ) -> Result<(Option<Shown>, Option<OwnDeclaration>)> {
        let OwnSession { user_id, chain, .. } = own;
        let shown = self.network.fetch(user_id)?;
        let shown = shown.and_then(|shown| shown.sound(user_id));
        let master_key = cross_signing.master_key.as_ref();
        let others = shown.as_ref().and_then(|(declared, bound)| {
            if declared.len() > chain.len() && declared.starts_with(chain) {
                return Some(OwnDeclaration::Leaked);
            }
            (!chain.starts_with(declared)).then(|| OwnDeclaration::Foreign {
                names_master_key: master_key == Some(bound),
            })
        });
        let shared = OwnDeclaration::Foreign { names_master_key: true };
        if let Some(master_key) = master_key
            && others != Some(OwnDeclaration::Leaked)
        {
            let mut device = self.lock();
            if others == Some(shared) {
                device.shared.insert(master_key.clone());
            }
            if device.shared.contains(master_key) {
                return Ok((shown, Some(shared)));
            }
        }
        Ok((shown, others))
    }

    /// What the check of the declaration of `own` finds.
    async fn look_at_own_declaration(&self, own: &OwnSession) -> Result<OwnDeclaration> {
        let OwnSession { user_id, chain, .. } = own;
        let cross_signing = self.crypto.own_cross_signing().await?;
        let (declared, others) = self.shown_declaration(own, &cross_signing)?;
        // First what someone else signed: publishing covers it up.
        if let Some(others) = others {
            return Ok(others);
        }
        let Some(master_key) = cross_signing.master_key.clone() else {
            return Ok(OwnDeclaration::NoCrossSigning);
        };
        if !holds(&cross_signing) {
            return Ok(OwnDeclaration::NotHeld);
        }
        // Only this key identity's devices sign a declaration of their
        // current chain, and none with a master key from before it.
        if declared.is_some_and(|(declared, bound)| declared == *chain && bound == master_key) {
            if own.fitting(&master_key).is_none()
                && let Some(kept) = self.lock().own.as_mut()
            {
                // Another phone has signed it.
                kept.keep(self.network.fetch(user_id)?);
            }
            return Ok(OwnDeclaration::Published);
        }
        if chain.len() > 1 && own.fitting(&master_key).is_none() {
            self.lock().own_with_seed()?;
            if !self.may_declare(user_id, chain, &master_key) {
                return Ok(OwnDeclaration::NotReset);
            }
        }
        Ok(OwnDeclaration::Outdated)
    }

    /// Condition 4 of "发布身份声明" (`identity.md`): once the key was
    /// rotated, a master key is declared only when its private key can be
    /// read in secret storage under the key that the current seed's
    /// passphrase opens. Nothing from before the rotation was ever written
    /// there, so it was made once the chain had this length. Read each time:
    /// a private key that this device holds says nothing, since halfway
    /// through a rotation it is the old one.
    fn may_declare(&self, user: &UserId, chain: &[IdentityPublicKey], master_key: &MasterKey) -> bool {
        chain.len() <= 1
            || self.network.secret(user, &seed_key(chain), FakeSecretName::MasterKey)
                == Some(FakeSecret::MasterKey(master_key.clone()))
    }

    /// Whose user signatures count on this device now.
    async fn signer(&self) -> Result<Option<Signer>> {
        if self.matrix.session().is_none() {
            return Ok(None);
        }
        let account = self.record_key_account().await?;
        Ok(account.master_key.map(|master_key| (master_key, account.current_key)))
    }

    /// What this device remembers, to read it with who signs users now.
    async fn remembering(&self) -> Result<MutexGuard<'_, Device>> {
        let signer = self.signer().await?;
        let mut device = self.lock();
        device.signer = signer;
        Ok(device)
    }

    /// Fetches what a check of `user` needs.
    async fn fetch(&self, user: &UserId, others_rechecked: bool) -> Result<Fetched> {
        let signer = self.signer().await?;
        let peer = self.crypto.fetch_peer_cross_signing(user).await?;
        let declaration = match root_id_of(user) {
            Some(_) => self.network.fetch(user)?,
            None => None,
        };
        Ok(Fetched {
            master_key: peer.master_key,
            verified_by: signer.filter(|_| peer.verified),
            declaration,
            others_rechecked,
        })
    }

    /// One account's check, without checking other accounts first.
    async fn check_account(&self, user: &UserId, others_rechecked: bool) -> Result<IdentityCheck> {
        let fetched = self.fetch(user, others_rechecked).await?;
        let mut device = self.remembering().await?;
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
        let mut check = device.finish(user, &fetched, declaration.clone());
        let fits = device.fits_scan(user, &fetched, declaration.as_ref()) == Some(true);
        if let Some(master_key) = &fetched.master_key
            && fits
            && check.verdict() == IdentityVerdict::NoObjection
        {
            // It shows what the user scanned now, and that is what they
            // accepted: a server cannot make them forget it by showing it
            // once.
            device.accept(user, master_key, declared(&check, &fetched).as_ref(), Source::InPerson);
            device.mismatches.remove(user);
            check = device.finish(user, &fetched, declaration);
        }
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

    /// The `ts` of the newest declaration of its current chain that this key
    /// identity made: the later of this device's memory and the declaration in
    /// the profile (the real provider verifies its signatures). Only the
    /// current key signs a declaration of the chain, so whoever holds a
    /// retired key cannot move it.
    fn previous_ts(&self, own: &OwnSession) -> Result<Option<i64>> {
        let published = self.network.fetch(&own.user_id)?;
        let published = published.and_then(|published| published.ts_in(&own.user_id, &own.chain));
        Ok(own.latest_ts.max(published))
    }

    /// Signs a new declaration of the current chain that binds `master_key`,
    /// which this device holds, and keeps it.
    async fn sign_declaration(&self, own: &OwnSession, master_key: MasterKey) -> Result<FakeDeclaration> {
        let OwnSession { user_id, chain, .. } = own;
        self.lock().own_with_seed()?;
        if !self.may_declare(user_id, chain, &master_key) {
            return Err(not_reset(
                "the master key's private key is not under the current seed's key",
            ));
        }
        self.store_first_cross_signing_keys().await;
        // Later than every declaration this key identity made, so that
        // contacts can tell an old one shown again, and dated to the day, so
        // that it does not tell when the key was rotated.
        let now = self.clock.now().as_millis();
        let today = now - now.rem_euclid(DAY_MS);
        let ts = match self.previous_ts(own)? {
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
        // A phone restored with the mnemonic takes its chain from there.
        let storage_key = seed_key(chain);
        let secret = FakeSecret::Chain(chain.clone());
        let name = FakeSecretName::IdentityChain;
        match self.network.secret(user_id, &storage_key, name) {
            _ if chain.len() == 1 => {}
            Some(FakeSecret::Newer) => self.lock().subscribers.send(&IdentityEvent::UpdateNeeded),
            Some(stored) if stored == secret => {}
            _ => self.network.write_secret(user_id, &storage_key, name, secret),
        }
        let declaration = FakeDeclaration::Signed {
            user_id: user_id.clone(),
            chain: chain.clone(),
            master_key,
            master_signed: true,
            ts,
        };
        if let Some(own) = self.lock().own.as_mut() {
            own.keep(Some(declaration.clone()));
        }
        Ok(declaration)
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
fn holds(own: &OwnCrossSigning) -> bool {
    own.has_private_keys && own.device_signed
}

/// The account's master key when this device [`holds`] it.
fn held(own: &OwnCrossSigning) -> Result<MasterKey> {
    let Some(master_key) = &own.master_key else {
        return Err(UsirError::new(
            ErrorKind::Conflict,
            codes::NO_CROSS_SIGNING,
            "cross-signing is not set up",
        ));
    };
    match holds(own) {
        true => Ok(master_key.clone()),
        false => Err(cross_signing_not_held()),
    }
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
    } else if root_id_of_key(&chain[0]).as_deref() != Some(root) {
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
        if device.stored_own()?.is_some() {
            return Err(key_identity_exists());
        }
        let mut seed = [0u8; SEED_BYTES];
        self.rng.fill_bytes(&mut seed);
        let own = Own::new(user_id_of(&seed, server_name), vec![public_key(&seed)], seed);
        let identity = own.identity();
        device.check_unlocked()?;
        device.store(Some(own));
        Ok(NewKeyIdentity {
            identity,
            mnemonic: mnemonic_of(&seed, language),
        })
    }

    async fn restore_key_identity(&self, mnemonic: &str, server_name: &str) -> Result<OwnKeyIdentity> {
        check_server_name(server_name)?;
        let seed = parse_mnemonic(mnemonic)?;
        let mut device = self.lock();
        match device.stored_own()? {
            Some(own) if own.server_name() == server_name && own.seed == seed => {
                let identity = own.identity();
                device.check_unlocked()?;
                device.seed_lost = false;
                Ok(identity)
            }
            Some(_) => Err(key_identity_exists()),
            None => {
                device.check_unlocked()?;
                let own = Own::new(user_id_of(&seed, server_name), vec![public_key(&seed)], seed);
                let identity = own.identity();
                device.store(Some(own));
                Ok(identity)
            }
        }
    }

    async fn own_key_identity(&self) -> Result<Option<OwnKeyIdentity>> {
        Ok(self.lock().stored_own()?.map(Own::identity))
    }

    async fn recovery_secret(&self) -> Result<RecoverySecret> {
        let device = self.lock();
        let own = device.own_with_seed()?.ok_or_else(no_key_identity)?;
        let passphrase = b64url(&expand(&[b"usir:recovery:v1", &own.seed], KEY_BYTES));
        RecoveryPassphrase::new(passphrase).map(RecoverySecret::Passphrase)
    }

    async fn forget_key_identity(&self) -> Result<()> {
        let session = self.matrix.session().map(|session| session.user_id);
        let mut device = self.lock();
        if device
            .stored_own()?
            .is_some_and(|own| session.as_ref() == Some(&own.user_id))
        {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::KEY_IDENTITY_IN_USE,
                "logged in to the key identity's account",
            ));
        }
        device.store(None);
        Ok(())
    }

    async fn discard_unreadable_key_identity(&self) -> Result<()> {
        let mut device = self.lock();
        let is_here = device.own_with_seed().map(|own| own.is_some());
        match is_here {
            Ok(true) => Err(key_identity_exists()),
            Ok(false) => Ok(()),
            Err(error) if error.code == codes::KEY_IDENTITY_UNREADABLE => {
                device.store(None);
                Ok(())
            }
            Err(error) => Err(error),
        }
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
        let own = self.own_session()?;
        let cross_signing = self.crypto.own_cross_signing().await?;
        if self.shown_declaration(&own, &cross_signing)?.1.is_some() {
            self.note_declared(&own, false);
        }
        let master_key = held(&cross_signing)?;
        if self.lock().shared.contains(&master_key) {
            return Err(not_reset("somebody with a retired key holds the master key too"));
        }
        let declaration = match own.fitting(&master_key) {
            Some(last) => last.clone(),
            None => self.sign_declaration(&own, master_key).await?,
        };
        self.network.write(&own.user_id, declaration.clone());
        if self.network.fetch(&own.user_id)? != Some(declaration) {
            return Err(UsirError::new(
                ErrorKind::Unavailable,
                codes::DECLARATION_NOT_KEPT,
                "the profile does not show the declaration written",
            ));
        }
        self.note_declared(&own, true);
        Ok(())
    }

    async fn check_own_declaration(&self) -> Result<OwnDeclaration> {
        let own = self.own_session()?;
        let found = self.look_at_own_declaration(&own).await?;
        self.note_declared(&own, found == OwnDeclaration::Published);
        Ok(found)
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
        // warning, is said so. Read once all were checked: what one shows
        // changes how the others read.
        let mut rechecked = true;
        for other in &others {
            rechecked &= self.check_account(other, true).await.is_ok();
        }
        for other in &others {
            let counts = self
                .last_check(other)
                .await?
                .is_some_and(|check| valid_status(&check) && check.verdict() != IdentityVerdict::Warning);
            rechecked &= counts;
        }
        self.check_account(user, rechecked).await
    }

    async fn last_check(&self, user: &UserId) -> Result<Option<IdentityCheck>> {
        let device = self.remembering().await?;
        Ok(device
            .last_checks
            .get(user)
            .map(|checked| device.reread(user, &checked.fetched)))
    }

    async fn confirm_contact(&self, user: &UserId, shown: &ShownIdentity) -> Result<IdentityCheck> {
        let mut device = self.remembering().await?;
        if let Some(error) = device.fail_next_confirm.take() {
            return Err(error);
        }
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
        let declared = declared(&check, &fetched);
        device.accept(user, &master_key, declared.as_ref(), Source::Confirmed);
        device.mismatches.remove(user);
        if check.not_as_scanned {
            device.in_person.remove(user);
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
        self.check_account(user, true).await?;
        let mut device = self.remembering().await?;
        let (fetched, check) = self.last_reread(&device, user)?;
        let declared = declared(&check, &fetched);
        let is_unbound = check.verdict() == IdentityVerdict::Unbound;
        let mismatch = match (&scanned.current_key, &declared) {
            _ if check.master_key.as_ref() != Some(master_key) => Some("the account uses another master key"),
            // Only the chain that ends with the key on the contact's phone:
            // whoever holds a retired key can sign another one.
            (Some(key), Some((chain, _))) if chain.last() != Some(key) => {
                Some("the declaration ends with another key than the one scanned")
            }
            (Some(_), None) if fetched.declaration.is_some() => Some("the declaration fails"),
            (Some(_), None) if !is_unbound => Some("the declaration is missing although the root ID is known"),
            _ => None,
        };
        if let Some(why) = mismatch {
            device.mismatches.insert(user.clone(), scanned.clone());
            let now = device.reread(user, &fetched);
            device.record_check(user, fetched, now);
            return Err(UsirError::new(ErrorKind::Conflict, codes::IN_PERSON_MISMATCH, why));
        }
        device.accept(user, master_key, declared.as_ref(), Source::InPerson);
        if let (Some(root), Some(key)) = (root, &scanned.current_key) {
            if let Some(memory) = device.roots.get_mut(root) {
                memory.pending = None;
                memory.disputed = false;
            } else {
                // Nothing binds the master key and nothing is remembered: the
                // master key is verified, and the current key is kept for the
                // first declaration seen later.
                let (key, master_key) = (key.clone(), master_key.clone());
                device.scanned.insert(root.to_owned(), Scan { key, master_key });
            }
        }
        device.in_person.insert(user.clone(), master_key.clone());
        device.mismatches.remove(user);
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
        if b64url_decode(record.chain_end.key.as_str()).is_none_or(|key| key.len() != KEY_BYTES) {
            return Err(UsirError::invalid_input("the chain end is not a key"));
        }
        let from = Source::Record {
            updated_ts: record.updated_ts,
        };
        let mut device = self.remembering().await?;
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
                let account = match memory.account(user) {
                    None => {
                        memory.set_account(user, &record.master_key, record.declaration_ts, from);
                        RecordOutcome::Added
                    }
                    Some(known) if known.master_key == record.master_key => {
                        let (ts, from) = (known.ts.max(record.declaration_ts), known.from);
                        memory.set_account(user, &record.master_key, ts, from);
                        RecordOutcome::Agreed
                    }
                    Some(known) if known.from.yields_to_record(record.updated_ts) => {
                        memory.set_account(user, &record.master_key, record.declaration_ts, from);
                        RecordOutcome::Replaced
                    }
                    Some(_) => RecordOutcome::Kept,
                };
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

    async fn set_up_record_key(&self, recovery: Option<&RecoverySecret>) -> Result<()> {
        let account = self.record_key_account().await?;
        if account.current_key.is_some() {
            self.lock().own_with_seed()?;
        }
        if self.take_stored_record_key(&account, recovery).await? {
            return Ok(());
        }
        let chain = match account.current_key {
            Some(_) => self.chain(),
            None => Vec::new(),
        };
        let rotated = chain.len() > 1;
        let owner = account.owner().ok_or_else(|| {
            if rotated {
                not_reset("a new record key comes after the reset")
            } else {
                cross_signing_not_held()
            }
        })?;
        if rotated && !self.may_declare(&owner.user, &chain, &owner.master_key) {
            return Err(not_reset("a new record key comes after the reset"));
        }
        if let Some(current_key) = &owner.current_key
            && !self
                .network
                .is_default_key(&owner.user, &FakeStorageKey(current_key.clone()))
        {
            return Err(storage_closed());
        }
        let kept = self.kept_record_key(&owner);
        let key = kept.unwrap_or_else(|| {
            let mut key = [0u8; KEY_BYTES];
            self.rng.fill_bytes(&mut key);
            key
        });
        self.keep_record_key(owner.clone(), key);
        let master_key = owner.master_key;
        match (owner.current_key, recovery) {
            (Some(current_key), _) => self.network.replace_secret(
                &owner.user,
                &FakeStorageKey(current_key),
                FakeSecretName::RecordKey,
                FakeSecret::RecordKey { key, master_key },
            ),
            (None, Some(recovery)) => {
                let secret = record_key_secret(&key, &master_key);
                let stored = self.crypto.set_secret(recovery, RECORD_KEY_SECRET, &secret).await;
                if let Err(error) = stored {
                    if kept.is_none() && error.code == matrix_codes::RECOVERY_SECRET_WRONG {
                        // No other device can have it.
                        self.lock().kept_record_key = None;
                    }
                    return Err(error);
                }
            }
            (None, None) => unreachable!("reading secret storage needs a recovery secret"),
        }
        // Also for a key that was kept before: the app may have stopped
        // between keeping a new one and storing it.
        self.send(&IdentityEvent::RecordKeyChanged);
        Ok(())
    }

    async fn receive_record_key(&self, recovery: &RecoverySecret) -> Result<()> {
        let account = self.record_key_account().await?;
        if self.take_stored_record_key(&account, Some(recovery)).await? {
            return Ok(());
        }
        Err(no_record_key())
    }

    async fn record_key_id(&self) -> Result<Option<String>> {
        let owner = self.record_key_account().await?.owner();
        let kept = owner.and_then(|owner| self.kept_record_key(&owner));
        Ok(kept.map(|key| b64url(&key_id(&key))))
    }

    async fn seal(&self, ctx: &str, room: &RoomId, record: &Value) -> Result<Value> {
        if record.get("room_id").and_then(Value::as_str) != Some(room.as_str()) || !within_limits(record) {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                client_codes::INVALID_INPUT,
                "a record is an object with the room's room_id, in canonical JSON",
            ));
        }
        let RecordKey { user, key, .. } = self.record_key().await?;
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
        let RecordKey { user, key, current } = self.record_key().await?;
        Ok(match open(&key, &user, ctx, room, sealed) {
            // Step 5 with the key of the current secret storage: a record of
            // another key is one nobody can read.
            Unsealed::OtherRecordKey if current => Unsealed::Unreadable,
            unsealed => unsealed,
        })
    }

    async fn rotation_notice(&self) -> Result<Option<RotationNotice>> {
        let Some(declared) = self.lock().declared.clone() else {
            return Ok(None);
        };
        let own = self.own_session()?;
        // The key may have been replaced once more since.
        let last = own.last_signed.filter(|_| own.chain.last() == Some(&declared));
        Ok(last.map(|declaration| RotationNotice {
            rotations: chain_end(&own.chain).length,
            content: declaration.to_notice(&own.user_id),
        }))
    }

    fn subscribe(&self) -> BoxStream<'static, IdentityEvent> {
        self.lock().subscribers.subscribe([])
    }
}

impl FakeIdentity {
    /// The server name and current key that signatures use.
    fn signing_key(&self) -> Result<(String, IdentityPublicKey)> {
        let device = self.lock();
        let own = device.own_with_seed()?.ok_or_else(no_key_identity)?;
        Ok((own.server_name().to_owned(), own.identity().current_key))
    }
}

/// The key of secret storage that the seed of the last key of `chain` opens.
fn seed_key(chain: &[IdentityPublicKey]) -> FakeStorageKey {
    FakeStorageKey(chain.last().expect("a chain starts with its root key").clone())
}

/// Whether `chain` leads from the root key of the key identity `user` to
/// `current`: the checks of its rotation statements that the fake can show.
fn leads_to(user: &UserId, chain: &[IdentityPublicKey], current: &IdentityPublicKey) -> bool {
    let repeats = chain.iter().enumerate().any(|(i, key)| chain[..i].contains(key));
    chain.last() == Some(current)
        && chain.len() <= MAX_ROTATIONS as usize + 1
        && !repeats
        && root_id_of_key(&chain[0]).as_deref() == root_id_of(user)
}

fn not_reset(message: &str) -> UsirError {
    UsirError::new(ErrorKind::Conflict, codes::CROSS_SIGNING_NOT_RESET, message)
}

/// Whether the declaration of `check` is valid.
fn valid_status(check: &IdentityCheck) -> bool {
    matches!(
        check.key_identity.as_ref().map(|k| &k.declaration),
        Some(DeclarationStatus::Valid { .. })
    )
}

/// Whether `object`, made by [`IdentityProvider::sign_key_login`], carries a
/// signature by `key`: one of a fake or a real one. For fakes of the server
/// side. The signature of a second verification never passes.
pub fn key_login_is_signed_by(key: &IdentityPublicKey, object: &Value) -> bool {
    is_signed_by(key, object, KEY_LOGIN_CTX)
}

/// Whether `object`, made by [`IdentityProvider::sign_key_reauth`], carries a
/// signature by `key`: one of a fake or a real one. For fakes of the server
/// side, which also compare `reauth_id` and `purpose` with what they started.
/// A key-login signature never passes.
pub fn key_reauth_is_signed_by(key: &IdentityPublicKey, object: &Value) -> bool {
    is_signed_by(key, object, KEY_REAUTH_CTX)
}

/// Whether `proof` (`identity.md`, "持有证明") is signed by `new`, and the
/// rotation in it by `previous`: fakes or real keys. For fakes of the server
/// side, which look at the rest of it themselves.
pub(crate) fn rotation_proof_is_signed(proof: &Value, previous: &IdentityPublicKey, new: &IdentityPublicKey) -> bool {
    is_signed_by(new, proof, KEY_ROTATION_PROOF_CTX) && is_signed_by(previous, &proof["rotation"], KEY_ROTATION_CTX)
}

fn is_signed_by(key: &IdentityPublicKey, object: &Value, ctx: &str) -> bool {
    let Some(sig) = object.get("sig").and_then(Value::as_str) else {
        return false;
    };
    let mut unsigned = object.clone();
    if let Some(fields) = unsigned.as_object_mut() {
        fields.remove("sig");
    }
    unsigned.get("ctx").and_then(Value::as_str) == Some(ctx)
        && (fake_signature(key, &unsigned) == sig || is_real_signature(key, &unsigned, sig))
}

/// Whether `sig` is a signature of `unsigned` as `signing.md` has it: by a
/// real key, on a phone whose server is a fake.
fn is_real_signature(key: &IdentityPublicKey, unsigned: &Value, sig: &str) -> bool {
    let key = b64url_decode(key.as_str()).and_then(|key| VerifyingKey::try_from(&key[..]).ok());
    let sig = b64url_decode(sig).and_then(|sig| Signature::from_slice(&sig).ok());
    let signed = canonical_json::parse(&unsigned.to_string()).and_then(|object| object.to_canonical());
    match (key, sig, signed) {
        (Some(key), Some(sig), Ok(signed)) => key.verify_strict(signed.as_bytes(), &sig).is_ok(),
        _ => false,
    }
}

pub(crate) fn signed(key: &IdentityPublicKey, mut object: Value) -> Value {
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
/// master key, declaration, verdict, remembered chain or known accounts, or
/// that it does not fit what was scanned. A second look at the same valid
/// declaration (`New`, then `Same`) and the verified flag do not count.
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
        let scanned = check.not_as_scanned;
        (
            check.kind,
            check.master_key.as_ref(),
            check.verdict(),
            scanned,
            key_identity,
        )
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

fn no_record_key() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::NO_RECORD_KEY,
        "the account has no record key",
    )
}

fn record_key_pending() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        codes::RECORD_KEY_PENDING,
        "this device has not received the record key yet",
    )
}

fn storage_closed() -> UsirError {
    UsirError::new(
        ErrorKind::InvalidInput,
        matrix_codes::RECOVERY_SECRET_WRONG,
        "the seed does not open secret storage",
    )
}

fn cross_signing_not_held() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_NOT_HELD,
        "this device does not hold the account's cross-signing keys",
    )
}

/// The value of the secret [`RECORD_KEY_SECRET`] of a regular account, as
/// `sealed-record.md` writes it: that of the real provider, apart from the
/// master key, which is whatever the gateway calls it.
fn record_key_secret(key: &[u8; KEY_BYTES], master_key: &MasterKey) -> SecretBytes {
    let secret = json!({ "v": 1, "record_key": b64url(key), "master_key": master_key.as_str() });
    SecretBytes::new(secret.to_string().into_bytes())
}

/// Reads [`record_key_secret`].
fn read_record_key(secret: &SecretBytes) -> StoredRecordKey {
    let read = || {
        let secret: Value = serde_json::from_slice(secret.expose()).ok()?;
        let fields = secret.as_object()?;
        let version = secret.get("v")?.as_i64()?;
        if version > 1 {
            return Some(StoredRecordKey::Newer);
        }
        if version != 1 || fields.len() != 3 {
            return None;
        }
        Some(StoredRecordKey::Key {
            key: b64url_decode(secret.get("record_key")?.as_str()?)?.try_into().ok()?,
            master_key: MasterKey::new(secret.get("master_key")?.as_str()?),
        })
    };
    read().unwrap_or(StoredRecordKey::None)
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

/// The account that a key identity with the root key `key` has on a server;
/// `None` when that is no key. For fakes of the server side.
pub fn account_of_key(key: &IdentityPublicKey, server_name: &str) -> Option<UserId> {
    let root = root_id_of_key(key)?;
    Some(UserId::new(format!("@k{root}:{server_name}")))
}

/// The root ID as `account-id.md` derives it, so that the account of a real
/// key has its real ID.
fn root_id_of_key(key: &IdentityPublicKey) -> Option<String> {
    let bytes = b64url_decode(key.as_str()).filter(|bytes| bytes.len() == KEY_BYTES)?;
    let digest = Sha256::new()
        .chain_update(b"usir:key-id:v1")
        .chain_update(bytes)
        .finalize();
    Some(base32_lower(&digest[..20]))
}

fn user_id_of(seed: &[u8; SEED_BYTES], server_name: &str) -> UserId {
    account_of_key(&public_key(seed), server_name).expect("a key")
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

pub(crate) fn base32_lower(bytes: &[u8]) -> String {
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
