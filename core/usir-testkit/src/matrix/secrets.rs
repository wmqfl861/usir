// SPDX-License-Identifier: AGPL-3.0-only

//! Secret storage and the key backup of [`FakeMatrix`](super::FakeMatrix):
//! the account data and the steps of the real client in `usir-matrix`
//! (`src/recovery.rs`), with made-up cryptography.
//!
//! The account data has the shapes of the real one, so that the
//! conformance cases read and change it alike on both sides: the default
//! key (`m.secret_storage.default_key`), key descriptions
//! (`m.secret_storage.key.<ID>`, with `algorithm`, `iv`, `mac` and, for a
//! passphrase, `passphrase`), and each secret with its copies by key ID
//! (`{"encrypted": {"<ID>": {"iv", "ciphertext", "mac"}}}`). Recovery keys
//! are written as Matrix writes them: base58 of a prefix, the key and a
//! parity byte, in groups of four characters. SipHash stands in for PBKDF2,
//! AES and HMAC: checked like the real ones, but no protection at all. The
//! private cross-signing keys are made up from the public master key, so
//! that a recovery tells the account's current keys from others.
//!
//! The key backup has versions numbered per account 1, 2, 3 and so on, as
//! Synapse numbers them, never the same number twice; the highest version
//! the server still has is the current one. A device uploads the sessions
//! it holds and does not count as backed up when it syncs, as the real
//! client does after a sync, to the version it uploads to: the one it
//! started, or that of the key it restored when it uploaded nowhere; a copy
//! from an earlier message index replaces the one there. The server takes
//! uploads only for the current version; for another the device stops, as
//! the real client does, until it restores the key again. Deleting the
//! other versions uploads first, as the real client waits for its upload.
//! A restore gives a device the sessions of the rooms it knows from its
//! syncs, from the version whose key it holds while the server has it,
//! counting them as backed up but not as seen used (the history invites go
//! by that).

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use serde_json::{Map, Value, json};
use usir_types::crypto::{
    RecoveryKey, RecoveryOutcome, RecoverySecret, RecoveryState, SECRET_NAMES_EVENT_TYPE, is_secret_name,
};
use usir_types::error::codes as client_codes;
use usir_types::matrix::codes;
use usir_types::{DeviceId, ErrorKind, MasterKey, Result, RoomId, SecretBytes, UserId, UsirError};

use super::conformance::KeyBackupVersion;
use super::{Server, unknown_token};

const ALGORITHM: &str = "m.secret_storage.v1.aes-hmac-sha2";
const PBKDF2: &str = "m.pbkdf2";
/// What new passphrase keys are set up with.
const PBKDF2_ITERATIONS: u64 = 500_000;
/// What passphrase keys are opened with (C7 `identity.md`): at most this
/// many iterations, 256 bits, a salt of at most 256 bytes.
const MAX_PBKDF2_ITERATIONS: u64 = 1_000_000;
const PBKDF2_BITS: u64 = 256;
const MAX_SALT_BYTES: usize = 256;

const DEFAULT_KEY: &str = "m.secret_storage.default_key";
const KEY_PREFIX: &str = "m.secret_storage.key.";
const MASTER: &str = "m.cross_signing.master";
const SELF_SIGNING: &str = "m.cross_signing.self_signing";
const USER_SIGNING: &str = "m.cross_signing.user_signing";
const CROSS_SIGNING: [&str; 3] = [MASTER, SELF_SIGNING, USER_SIGNING];
const BACKUP: &str = "m.megolm_backup.v1";
const MAX_SECRET_BYTES: usize = 64 * 1024;

/// The first two bytes of a recovery key (Matrix spec, "Key representation").
const RECOVERY_KEY_PREFIX: [u8; 2] = [0x8b, 0x01];
const BASE58: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

/// The highest current version below which the real client asks for every
/// version to delete it: higher ones it does not delete
/// (`usir-matrix/src/recovery.rs`).
const MAX_BACKUP_VERSION: u64 = 1000;

/// The key backup of an account.
#[derive(Default)]
pub(super) struct KeyBackups {
    /// The versions the server has, by number; the highest is the current
    /// one.
    versions: BTreeMap<u64, KeyBackup>,
    /// The highest number given so far, also to a deleted version.
    last: u64,
}

impl KeyBackups {
    /// The current version and its number.
    fn current(&self) -> Option<(u64, &KeyBackup)> {
        self.versions.last_key_value().map(|(number, backup)| (*number, backup))
    }
}

/// One version of an account's key backup.
pub(super) struct KeyBackup {
    /// Made up from the private key ([`backup_public_key`]).
    public_key: String,
    /// The room keys uploaded to it: each session by its room and position
    /// in the room's sessions, with the first message index of the copy.
    room_keys: BTreeMap<(RoomId, usize), u32>,
}

/// The key of a key backup version that a device backs up to.
pub(super) struct BackupKey {
    version: u64,
    private_key: String,
}

fn wrong() -> UsirError {
    UsirError::new(
        ErrorKind::InvalidInput,
        codes::RECOVERY_SECRET_WRONG,
        "the secret does not open the secret storage key",
    )
}

fn malformed() -> UsirError {
    UsirError::new(
        ErrorKind::InvalidInput,
        codes::RECOVERY_KEY_MALFORMED,
        "not a recovery key",
    )
}

fn rejected(what: &str) -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::RECOVERY_PARAMS_REJECTED,
        format!("the secret storage key has an unacceptable {what}"),
    )
}

fn disabled() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::RECOVERY_DISABLED,
        "the account has no secret storage",
    )
}

fn incomplete(what: &str) -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::RECOVERY_INCOMPLETE,
        format!("secret storage has no readable {what} under the default key"),
    )
}

fn keys_missing() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_KEYS_MISSING,
        "this device does not hold the account's current private cross-signing keys",
    )
}

fn mismatch() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_MISMATCH,
        "the stored cross-signing keys are not the account's current ones",
    )
}

fn no_backup() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        client_codes::M_NOT_FOUND,
        "the account has no key backup",
    )
}

fn backup_key_missing() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "this device does not hold the key of the current key backup version",
    )
}

/// As [`backup_key_missing`], for a restore, which also takes an earlier
/// version.
fn restorable_key_missing() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "this device does not hold the key of a key backup version the server still has",
    )
}

/// As [`backup_key_missing`], for a restore with the key of an earlier
/// version while the current one holds room keys, which it would not read.
fn current_backup_unread() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "this device holds the key of an earlier key backup version only, and the current one holds room keys",
    )
}

fn not_synced() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::NOT_SYNCED,
        "this device has not completed a sync: it knows no rooms yet",
    )
}

fn upload_stopped() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::BACKUP_UPLOAD_STOPPED,
        "this device does not upload to the current key backup version",
    )
}

/// What an upload of a device's room keys to the key backup came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Upload {
    /// Nothing is left to upload: every session counts as backed up.
    Done,
    /// The upload failed, as on a network error ([`FakeMatrix::fail_next_key_upload`](super::FakeMatrix::fail_next_key_upload)).
    Failed,
    /// The device uploads nowhere: it never did, or the server refused its
    /// version, which is not the current one.
    Stopped,
}

/// Whether to try the next key after `error`: the secret does not open the
/// key, or the app does not open keys like it.
fn try_next(error: &UsirError) -> bool {
    error.code == codes::RECOVERY_SECRET_WRONG || error.code == codes::RECOVERY_PARAMS_REJECTED
}

/// A name of the app's secrets and a value it may have.
fn check_app_secret(name: &str, value: &SecretBytes) -> Result<()> {
    check_secret_name(name)?;
    if value.len() > MAX_SECRET_BYTES || std::str::from_utf8(value.expose()).is_err() {
        return Err(UsirError::new(
            ErrorKind::InvalidInput,
            client_codes::INVALID_INPUT,
            "a secret is UTF-8 text of at most 64 KiB",
        ));
    }
    Ok(())
}

fn check_secret_name(name: &str) -> Result<()> {
    if is_secret_name(name) {
        Ok(())
    } else {
        Err(UsirError::new(
            ErrorKind::InvalidInput,
            client_codes::INVALID_INPUT,
            "not a name of the app's secrets",
        ))
    }
}

// -- made-up cryptography -------------------------------------------------------

/// 32 bytes made from `parts` with SipHash: the fake's stand-in for every
/// key derivation, cipher and MAC.
fn digest(parts: &[&[u8]]) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (block, chunk) in out.chunks_mut(8).enumerate() {
        let mut hasher = DefaultHasher::new();
        block.hash(&mut hasher);
        parts.hash(&mut hasher);
        chunk.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    out
}

/// `data` XOR a key stream made from `material`, `name` and `iv`.
fn xor_stream(material: &[u8; 32], name: &str, iv: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (block, chunk) in data.chunks(32).enumerate() {
        let block = u64::try_from(block).unwrap_or(u64::MAX).to_le_bytes();
        let stream = digest(&[b"stream", material, name.as_bytes(), iv, &block]);
        out.extend(chunk.iter().zip(stream).map(|(byte, key)| byte ^ key));
    }
    out
}

fn b64(bytes: &[u8]) -> String {
    STANDARD_NO_PAD.encode(bytes)
}

/// Standard base64, with or without padding, as the real client reads it.
fn unb64(text: &str) -> Option<Vec<u8>> {
    STANDARD_NO_PAD.decode(text.trim_end_matches('=')).ok()
}

/// The key of a passphrase with `salt`, in place of PBKDF2.
fn passphrase_material(salt: &str, passphrase: &str) -> [u8; 32] {
    digest(&[b"pbkdf2", salt.as_bytes(), passphrase.as_bytes()])
}

/// The check value of a key description: in place of the MAC of 32 zero
/// bytes encrypted under the empty name.
fn check_value(material: &[u8; 32], iv: &[u8]) -> [u8; 32] {
    digest(&[b"check", material, iv])
}

/// The private cross-signing key `name` of the identity with `master_key`.
fn private_key(master_key: &MasterKey, name: &str) -> String {
    b64(&digest(&[b"private", master_key.as_str().as_bytes(), name.as_bytes()]))
}

/// The public key of the backup key `private_key`.
fn backup_public_key(private_key: &str) -> String {
    b64(&digest(&[b"backup public", private_key.as_bytes()]))
}

fn base58_encode(bytes: &[u8]) -> String {
    // Base-58 digits of the big-endian number, least significant first.
    let mut digits: Vec<u8> = Vec::new();
    for &byte in bytes {
        let mut carry = u32::from(byte);
        for digit in &mut digits {
            carry += u32::from(*digit) << 8;
            *digit = u8::try_from(carry % 58).expect("below 58");
            carry /= 58;
        }
        while carry > 0 {
            digits.push(u8::try_from(carry % 58).expect("below 58"));
            carry /= 58;
        }
    }
    let zeros = bytes.iter().take_while(|byte| **byte == 0).count();
    std::iter::repeat_n('1', zeros)
        .chain(digits.iter().rev().map(|digit| char::from(BASE58[usize::from(*digit)])))
        .collect()
}

fn base58_decode(text: &str) -> Option<Vec<u8>> {
    // Bytes of the big-endian number, least significant first.
    let mut bytes: Vec<u8> = Vec::new();
    for c in text.bytes() {
        let mut carry = u32::try_from(BASE58.iter().position(|digit| *digit == c)?).ok()?;
        for byte in &mut bytes {
            carry += u32::from(*byte) * 58;
            *byte = (carry & 0xff) as u8;
            carry >>= 8;
        }
        while carry > 0 {
            bytes.push((carry & 0xff) as u8);
            carry >>= 8;
        }
    }
    let zeros = text.bytes().take_while(|c| *c == b'1').count();
    Some(std::iter::repeat_n(0, zeros).chain(bytes.into_iter().rev()).collect())
}

/// `key` as Matrix shows a recovery key: the prefix, the key and a parity
/// byte in base58, in groups of four characters.
fn encode_recovery_key(key: &[u8; 32]) -> String {
    let mut bytes = RECOVERY_KEY_PREFIX.to_vec();
    bytes.extend_from_slice(key);
    bytes.push(bytes.iter().fold(0, |parity, byte| parity ^ byte));
    let text = base58_encode(&bytes);
    let groups: Vec<&str> = text
        .as_bytes()
        .chunks(4)
        .map(|group| std::str::from_utf8(group).expect("base58 is ASCII"))
        .collect();
    groups.join(" ")
}

/// The key of a recovery key, whitespace ignored.
fn decode_recovery_key(key: &RecoveryKey) -> Result<[u8; 32]> {
    let compact: String = key.expose().chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base58_decode(&compact).ok_or_else(malformed)?;
    if bytes.len() != 35 || bytes[..2] != RECOVERY_KEY_PREFIX || bytes.iter().fold(0, |parity, byte| parity ^ byte) != 0
    {
        return Err(malformed());
    }
    Ok(bytes[2..34].try_into().expect("32 bytes"))
}

/// Refuses a description with parameters the app does not open, as the
/// real client does before it derives anything.
fn check_description(content: &Value) -> Result<()> {
    let object = content.as_object().ok_or_else(|| rejected("format"))?;
    if object.get("algorithm").and_then(Value::as_str) != Some(ALGORITHM) {
        return Err(rejected("algorithm"));
    }
    let (Some(iv), Some(mac)) = (
        object.get("iv").and_then(Value::as_str),
        object.get("mac").and_then(Value::as_str),
    ) else {
        return Err(rejected("check value"));
    };
    if let Some(passphrase) = object.get("passphrase") {
        let passphrase = passphrase.as_object().ok_or_else(|| rejected("passphrase format"))?;
        if passphrase.get("algorithm").and_then(Value::as_str) != Some(PBKDF2) {
            return Err(rejected("key derivation"));
        }
        if !passphrase
            .get("iterations")
            .and_then(Value::as_u64)
            .is_some_and(|iterations| (1..=MAX_PBKDF2_ITERATIONS).contains(&iterations))
        {
            return Err(rejected("iteration count"));
        }
        if passphrase
            .get("bits")
            .is_some_and(|bits| bits.as_u64() != Some(PBKDF2_BITS))
        {
            return Err(rejected("key length"));
        }
        if !passphrase
            .get("salt")
            .and_then(Value::as_str)
            .is_some_and(|salt| salt.len() <= MAX_SALT_BYTES)
        {
            return Err(rejected("salt"));
        }
    }
    // The real client parses the check value as base64.
    if unb64(iv).is_none() || unb64(mac).is_none() {
        return Err(rejected("format"));
    }
    Ok(())
}

/// An opened secret storage key.
struct Vault {
    id: String,
    material: [u8; 32],
}

impl Vault {
    fn encrypt(&self, name: &str, value: &[u8]) -> Value {
        let iv = &digest(&[b"iv", &self.material, name.as_bytes(), value])[..16];
        let ciphertext = xor_stream(&self.material, name, iv, value);
        let mac = digest(&[b"mac", &self.material, name.as_bytes(), iv, &ciphertext]);
        json!({ "iv": b64(iv), "ciphertext": b64(&ciphertext), "mac": b64(&mac) })
    }

    /// The value of secret `name` from its copy under this key in `copies`;
    /// `None` when there is no copy under it.
    fn decrypt(&self, name: &str, copies: &Map<String, Value>) -> Result<Option<Vec<u8>>> {
        let Some(copy) = copies.get(&self.id) else {
            return Ok(None);
        };
        let field = |field: &str| copy.get(field).and_then(Value::as_str).and_then(unb64);
        let (Some(iv), Some(ciphertext), Some(mac)) = (field("iv"), field("ciphertext"), field("mac")) else {
            return Err(incomplete(name));
        };
        if mac != digest(&[b"mac", &self.material, name.as_bytes(), &iv, &ciphertext]) {
            return Err(incomplete(name));
        }
        Ok(Some(xor_stream(&self.material, name, &iv, &ciphertext)))
    }
}

/// Opens key `id` of the checked `description` with `secret`.
fn open_key(id: &str, description: &Value, secret: &RecoverySecret) -> Result<Vault> {
    let material = match secret {
        RecoverySecret::Passphrase(passphrase) => {
            let Some(salt) = description["passphrase"]["salt"].as_str() else {
                return Err(wrong());
            };
            passphrase_material(salt, passphrase.expose())
        }
        RecoverySecret::Key(key) => decode_recovery_key(key)?,
    };
    let field = |field: &str| description[field].as_str().and_then(unb64).unwrap_or_default();
    let (iv, mac) = (field("iv"), field("mac"));
    if iv.len() != 16 || mac.len() != 32 {
        return Err(rejected("check value"));
    }
    if mac != check_value(&material, &iv) {
        return Err(wrong());
    }
    Ok(Vault {
        id: id.to_owned(),
        material,
    })
}

// -- the account data -----------------------------------------------------------

impl Server {
    pub(super) fn global_account_data(&self, user: &UserId, event_type: &str) -> Option<&Value> {
        self.accounts.get(user)?.account_data.get(event_type)
    }

    pub(super) fn set_global_account_data(&mut self, user: &UserId, event_type: &str, content: Option<Value>) {
        let data = &mut self.accounts.entry(user.clone()).or_default().account_data;
        match content {
            Some(content) => data.insert(event_type.to_owned(), content),
            None => data.remove(event_type),
        };
    }

    fn put(&mut self, user: &UserId, event_type: &str, content: Value) {
        self.set_global_account_data(user, event_type, Some(content));
    }

    fn default_key_id(&self, user: &UserId) -> Option<String> {
        self.global_account_data(user, DEFAULT_KEY)?["key"]
            .as_str()
            .map(str::to_owned)
    }

    /// The description of key `key_id`, checked; `None` when there is none
    /// or it was emptied.
    fn description(&self, user: &UserId, key_id: &str) -> Result<Option<Value>> {
        let Some(content) = self.global_account_data(user, &format!("{KEY_PREFIX}{key_id}")) else {
            return Ok(None);
        };
        if content.as_object().is_some_and(Map::is_empty) {
            return Ok(None);
        }
        check_description(content)?;
        Ok(Some(content.clone()))
    }

    /// The copies of secret `name`, by the ID of the key each is encrypted
    /// with.
    fn copies(&self, user: &UserId, name: &str) -> Map<String, Value> {
        self.global_account_data(user, name)
            .and_then(|content| content["encrypted"].as_object())
            .cloned()
            .unwrap_or_default()
    }

    fn put_copies(&mut self, user: &UserId, name: &str, copies: Map<String, Value>) {
        self.put(user, name, json!({ "encrypted": copies }));
    }

    fn app_secret_names(&self, user: &UserId) -> Vec<String> {
        let names: BTreeSet<String> = self
            .global_account_data(user, SECRET_NAMES_EVENT_TYPE)
            .and_then(|content| content["names"].as_array())
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|name| is_secret_name(name))
            .map(str::to_owned)
            .collect();
        names.into_iter().collect()
    }

    fn all_secret_names(&self, user: &UserId) -> Vec<String> {
        let mut names: Vec<String> = CROSS_SIGNING.iter().map(|name| (*name).to_owned()).collect();
        names.push(BACKUP.to_owned());
        names.extend(self.app_secret_names(user));
        names
    }

    fn random_bytes(&mut self) -> [u8; 32] {
        let n = self.next();
        digest(&[b"random", &n.to_le_bytes()])
    }

    /// 32 letters and digits, like the key IDs and salts of the SDK.
    fn random_text(&mut self) -> String {
        const ALPHANUMERIC: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
        self.random_bytes()
            .iter()
            .map(|byte| char::from(ALPHANUMERIC[usize::from(*byte) % ALPHANUMERIC.len()]))
            .collect()
    }

    // -- keys ---------------------------------------------------------------------

    /// A new key made from `secret`, with its description stored; not yet
    /// the default.
    fn create_key(&mut self, user: &UserId, secret: &RecoverySecret) -> Result<Vault> {
        let (material, passphrase) = match secret {
            RecoverySecret::Passphrase(passphrase) => {
                let salt = self.random_text();
                let material = passphrase_material(&salt, passphrase.expose());
                let info = json!({ "algorithm": PBKDF2, "salt": salt, "iterations": PBKDF2_ITERATIONS });
                (material, Some(info))
            }
            RecoverySecret::Key(key) => (decode_recovery_key(key)?, None),
        };
        let id = self.random_text();
        let iv = self.random_bytes()[..16].to_vec();
        let mut description = json!({
            "algorithm": ALGORITHM,
            "iv": b64(&iv),
            "mac": b64(&check_value(&material, &iv)),
        });
        if let Some(info) = passphrase {
            description["passphrase"] = info;
        }
        self.put(user, &format!("{KEY_PREFIX}{id}"), description);
        Ok(Vault { id, material })
    }

    fn open_default(&self, user: &UserId, secret: &RecoverySecret) -> Result<Vault> {
        let key_id = self.default_key_id(user).ok_or_else(disabled)?;
        let description = self.description(user, &key_id)?.ok_or_else(disabled)?;
        open_key(&key_id, &description, secret)
    }

    /// The default key first, then the keys that the copies of `names` are
    /// under, each once.
    fn candidates(&self, user: &UserId, names: &[&str]) -> Vec<String> {
        let mut ids: Vec<String> = self.default_key_id(user).into_iter().collect();
        for name in names {
            for key_id in self.copies(user, name).keys() {
                if !ids.contains(key_id) {
                    ids.push(key_id.clone());
                }
            }
        }
        ids
    }

    /// The first of the keys `candidates` that `secret` opens. Otherwise the
    /// error of the first key with a description, or `disabled` when none
    /// has one; other errors than [`try_next`] ones end the search.
    fn open_first(&self, user: &UserId, candidates: &[String], secret: &RecoverySecret) -> Result<Vault> {
        let mut first_error = None;
        for key_id in candidates {
            let opened = match self.description(user, key_id) {
                Ok(Some(description)) => open_key(key_id, &description, secret),
                Ok(None) => continue,
                Err(e) => Err(e),
            };
            match opened {
                Ok(vault) => return Ok(vault),
                Err(e) if try_next(&e) => {
                    first_error.get_or_insert(e);
                }
                Err(e) => return Err(e),
            }
        }
        Err(first_error.unwrap_or_else(disabled))
    }

    /// Like [`Self::open_first`], with `None` when no key opens.
    fn opened_by(&self, user: &UserId, candidates: &[String], secret: &RecoverySecret) -> Result<Option<Vault>> {
        match self.open_first(user, candidates, secret) {
            Ok(vault) => Ok(Some(vault)),
            Err(e) if try_next(&e) || e.code == codes::RECOVERY_DISABLED => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The private cross-signing keys `device` holds (master, self-signing,
    /// user-signing), if they are the account's current ones.
    fn held_cross_signing_keys(&self, user: &UserId, device: &DeviceId) -> Option<Vec<String>> {
        let master_key = self.master_key(user)?;
        let held = self.accounts.get(user)?.devices.get(device)?.private_keys.as_ref()?;
        (*held == master_key).then(|| {
            CROSS_SIGNING
                .iter()
                .map(|name| private_key(&master_key, name))
                .collect()
        })
    }

    /// The backup key `device` holds, if it is the key of the current
    /// version.
    fn held_backup_key(&self, user: &UserId, device: &DeviceId) -> Option<String> {
        let account = self.accounts.get(user)?;
        let (version, current) = account.key_backups.current()?;
        let held = account.devices.get(device)?.backup_key.as_ref()?;
        (held.version == version && backup_public_key(&held.private_key) == current.public_key)
            .then(|| held.private_key.clone())
    }

    /// The number of the current key backup version, if `device` holds its
    /// key.
    fn held_backup_version(&self, user: &UserId, device: &DeviceId) -> Option<u64> {
        self.held_backup_key(user, device)?;
        Some(self.accounts.get(user)?.key_backups.current()?.0)
    }

    /// The number of the current key backup version, whose key `device`
    /// must hold, as the real client checks before a deletion.
    fn held_backup(&self, user: &UserId, device: &DeviceId) -> Result<u64> {
        let account = self.accounts.get(user).ok_or_else(unknown_token)?;
        if account.key_backups.current().is_none() {
            return Err(no_backup());
        }
        self.held_backup_version(user, device).ok_or_else(backup_key_missing)
    }

    /// Writes `value` as the only copy of secret `name`.
    fn store(&mut self, user: &UserId, vault: &Vault, name: &str, value: &[u8]) {
        let mut only = Map::new();
        only.insert(vault.id.clone(), vault.encrypt(name, value));
        self.put_copies(user, name, only);
    }

    /// Adds a copy of each of `values` under `target`, next to the copies
    /// the secret has.
    fn add_copies(&mut self, user: &UserId, target: &Vault, values: &[(String, Vec<u8>)]) {
        for (name, value) in values {
            let mut copies = self.copies(user, name);
            copies.insert(target.id.clone(), target.encrypt(name, value));
            self.put_copies(user, name, copies);
        }
    }

    /// Makes `target` the default key with `values` stored under it alone,
    /// then empties the descriptions of keys that no secret has a copy
    /// under any more: the steps of the real client, in its order.
    fn rekey(&mut self, user: &UserId, target: &Vault, values: &[(String, Vec<u8>)]) {
        self.add_copies(user, target, values);
        let earlier: BTreeSet<String> = self.default_key_id(user).into_iter().collect();
        self.put(user, DEFAULT_KEY, json!({ "key": target.id }));
        let rewritten: BTreeSet<String> = values.iter().map(|(name, _)| name.clone()).collect();
        self.trim(user, target, &rewritten, earlier);
    }

    /// Leaves each secret of `names`, which all have a copy under `vault`,
    /// with that copy alone, after emptying the descriptions of the keys of
    /// their other copies and of `stale` that no other secret uses: the
    /// real client's order.
    fn trim(&mut self, user: &UserId, vault: &Vault, names: &BTreeSet<String>, mut stale: BTreeSet<String>) {
        let mut trimmed = Vec::new();
        let mut kept = BTreeSet::new();
        for name in self.all_secret_names(user) {
            let copies = self.copies(user, &name);
            if names.contains(&name) {
                stale.extend(copies.keys().cloned());
                trimmed.push((name, copies));
            } else {
                kept.extend(copies.keys().cloned());
            }
        }
        stale.remove(&vault.id);
        for key_id in stale.difference(&kept) {
            self.put(user, &format!("{KEY_PREFIX}{key_id}"), json!({}));
        }
        for (name, mut copies) in trimmed {
            if copies.len() == 1 {
                continue;
            }
            if let Some(copy) = copies.remove(&vault.id) {
                let mut only = Map::new();
                only.insert(vault.id.clone(), copy);
                self.put_copies(user, &name, only);
            }
        }
    }

    // -- the operations -------------------------------------------------------------

    pub(super) fn generate_recovery_key(&mut self) -> RecoveryKey {
        RecoveryKey::new(encode_recovery_key(&self.random_bytes()))
    }

    pub(super) fn recovery_state(&self, user: &UserId) -> RecoveryState {
        let Some(key_id) = self.default_key_id(user) else {
            return RecoveryState::Disabled;
        };
        if !matches!(self.description(user, &key_id), Ok(Some(_))) {
            return RecoveryState::Disabled;
        }
        let mut needed: Vec<&str> = CROSS_SIGNING.to_vec();
        if self
            .accounts
            .get(user)
            .is_some_and(|account| account.key_backups.current().is_some())
        {
            needed.push(BACKUP);
        }
        if needed.iter().all(|name| self.copies(user, name).contains_key(&key_id)) {
            RecoveryState::Enabled
        } else {
            RecoveryState::Incomplete
        }
    }

    pub(super) fn enable_recovery(&mut self, user: &UserId, device: &DeviceId, secret: &RecoverySecret) -> Result<()> {
        let held = self.held_cross_signing_keys(user, device).ok_or_else(keys_missing)?;
        let mut values: Vec<(String, Vec<u8>)> = CROSS_SIGNING
            .iter()
            .zip(held)
            .map(|(name, key)| ((*name).to_owned(), key.into_bytes()))
            .collect();
        if let Some(key) = self.held_backup_key(user, device) {
            values.push((BACKUP.to_owned(), key.into_bytes()));
        }
        // A key that `secret` opens is the new key of an earlier run.
        let names = self.all_secret_names(user);
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let candidates = self.candidates(user, &names);
        let target = match self.opened_by(user, &candidates, secret)? {
            Some(vault) => vault,
            None => self.create_key(user, secret)?,
        };
        self.rekey(user, &target, &values);
        Ok(())
    }

    pub(super) fn recover(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        secret: &RecoverySecret,
    ) -> Result<RecoveryOutcome> {
        // Not only the default key, as in the real client.
        let candidates = self.candidates(user, &CROSS_SIGNING);
        let vault = self.open_first(user, &candidates, secret)?;
        let mut keys = Vec::with_capacity(3);
        for name in CROSS_SIGNING {
            let value = vault
                .decrypt(name, &self.copies(user, name))?
                .ok_or_else(|| incomplete(name))?;
            keys.push(String::from_utf8(value).map_err(|_| incomplete(name))?);
        }
        let master_key = self
            .master_key(user)
            .filter(|master_key| {
                CROSS_SIGNING
                    .iter()
                    .zip(&keys)
                    .all(|(name, key)| private_key(master_key, name) == *key)
            })
            .ok_or_else(mismatch)?;
        // An unreadable backup key leaves only the key backup out.
        let stored_backup = vault.decrypt(BACKUP, &self.copies(user, BACKUP)).unwrap_or(None);
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        let backup = match (account.key_backups.current(), stored_backup) {
            (Some((version, current)), Some(stored)) => String::from_utf8(stored)
                .ok()
                .filter(|key| backup_public_key(key) == current.public_key)
                .map(|private_key| BackupKey { version, private_key }),
            _ => None,
        };
        let outcome = if backup.is_some() {
            RecoveryOutcome::Complete
        } else {
            RecoveryOutcome::WithoutKeyBackup
        };
        let device = account.devices.get_mut(device).ok_or_else(unknown_token)?;
        device.private_keys = Some(master_key);
        device.signed = true;
        if let Some(backup) = backup {
            // As the real client: nothing counts as backed up in another
            // version than the one the device backed up to, and a device
            // that uploads nowhere starts with this one; one that uploads to
            // an earlier version goes on until the server refuses it.
            if device.backup_key.as_ref().map(|held| held.version) != Some(backup.version) {
                device.backed_up.clear();
            }
            device.uploading.get_or_insert(backup.version);
            device.backup_key = Some(backup);
        }
        Ok(outcome)
    }

    /// The values of every secret for the key that `new` opens, as the
    /// real client gathers them, with that key (`None` when `new` opens
    /// none yet).
    #[allow(clippy::type_complexity, reason = "one private helper, as in the real client")]
    fn gather(
        &self,
        user: &UserId,
        device: &DeviceId,
        current: &RecoverySecret,
        new: &RecoverySecret,
    ) -> Result<(Option<Vault>, Vec<(String, Vec<u8>)>)> {
        let stored: Vec<(String, Map<String, Value>)> = self
            .all_secret_names(user)
            .into_iter()
            .map(|name| {
                let copies = self.copies(user, &name);
                (name, copies)
            })
            .collect();
        let names: Vec<&str> = stored.iter().map(|(name, _)| name.as_str()).collect();
        let candidates = self.candidates(user, &names);
        // A key that `new` opens is the new key of an earlier run.
        let target = self.opened_by(user, &candidates, new)?;
        // The key that `current` opens: the default, or an earlier key that
        // a secret still has a copy under.
        let others: Vec<String> = candidates
            .into_iter()
            .filter(|key_id| target.as_ref().is_none_or(|vault| vault.id != *key_id))
            .collect();
        let source = match (self.open_first(user, &others, current), &target) {
            (Ok(vault), _) => Some(vault),
            (Err(e), Some(_)) if try_next(&e) || e.code == codes::RECOVERY_DISABLED => None,
            (Err(e), _) => return Err(e),
        };

        let held_cross_signing = self.held_cross_signing_keys(user, device);
        let held_backup = self.held_backup_key(user, device);
        let mut values = Vec::new();
        for (name, copies) in &stored {
            // This device's current keys first: secret storage may hold
            // older ones.
            let held = match name.as_str() {
                MASTER => held_cross_signing.as_ref().map(|keys| keys[0].clone()),
                SELF_SIGNING => held_cross_signing.as_ref().map(|keys| keys[1].clone()),
                USER_SIGNING => held_cross_signing.as_ref().map(|keys| keys[2].clone()),
                BACKUP => held_backup.clone(),
                _ => None,
            };
            let value = match held {
                Some(key) => Some(key.into_bytes()),
                None => {
                    let under_target = match &target {
                        Some(vault) => vault.decrypt(name, copies)?,
                        None => None,
                    };
                    match (under_target, &source) {
                        (Some(value), _) => Some(value),
                        (None, Some(vault)) => vault.decrypt(name, copies)?,
                        (None, None) => None,
                    }
                }
            };
            if let Some(value) = value {
                values.push((name.clone(), value));
            }
        }
        Ok((target, values))
    }

    pub(super) fn add_recovery_key(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        current: &RecoverySecret,
        new: &RecoverySecret,
    ) -> Result<()> {
        let (target, values) = self.gather(user, device, current, new)?;
        let target = match target {
            Some(vault) => vault,
            None => self.create_key(user, new)?,
        };
        self.add_copies(user, &target, &values);
        Ok(())
    }

    pub(super) fn set_default_recovery_key(&mut self, user: &UserId, new: &RecoverySecret) -> Result<()> {
        let names = self.all_secret_names(user);
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let candidates = self.candidates(user, &refs);
        let target = self.open_first(user, &candidates, new)?;
        if let Some(default) = self.default_key_id(user)
            && default != target.id
        {
            for name in &names {
                let copies = self.copies(user, name);
                if copies.contains_key(&default) && !matches!(target.decrypt(name, &copies), Ok(Some(_))) {
                    return Err(incomplete(name));
                }
            }
        }
        self.put(user, DEFAULT_KEY, json!({ "key": target.id }));
        Ok(())
    }

    pub(super) fn remove_other_recovery_keys(&mut self, user: &UserId, recovery: &RecoverySecret) -> Result<()> {
        let vault = self.open_default(user, recovery)?;
        let readable: BTreeSet<String> = self
            .all_secret_names(user)
            .into_iter()
            .filter(|name| matches!(vault.decrypt(name, &self.copies(user, name)), Ok(Some(_))))
            .collect();
        self.trim(user, &vault, &readable, BTreeSet::new());
        Ok(())
    }

    pub(super) fn change_recovery_secret(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        current: &RecoverySecret,
        new: &RecoverySecret,
    ) -> Result<()> {
        self.add_recovery_key(user, device, current, new)?;
        self.set_default_recovery_key(user, new)?;
        self.remove_other_recovery_keys(user, new)
    }

    /// A new version numbered after every earlier one, as Synapse does; the
    /// device uploads its sessions there from its next sync on. Like the
    /// real client, first lets an upload to the version before run.
    pub(super) fn reset_key_backup(&mut self, user: &UserId, device: &DeviceId, secret: &RecoverySecret) -> Result<()> {
        let vault = self.open_default(user, secret)?;
        let _ = self.upload_room_keys(user, device);
        let n = self.next();
        let private_key = b64(&digest(&[b"backup key", &n.to_le_bytes()]));
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        account.key_backups.last += 1;
        let version = account.key_backups.last;
        account.key_backups.versions.insert(
            version,
            KeyBackup {
                public_key: backup_public_key(&private_key),
                room_keys: BTreeMap::new(),
            },
        );
        let resetting = account.devices.get_mut(device).ok_or_else(unknown_token)?;
        resetting.backup_key = Some(BackupKey {
            version,
            private_key: private_key.clone(),
        });
        resetting.uploading = Some(version);
        resetting.backed_up.clear();
        self.store(user, &vault, BACKUP, private_key.as_bytes());
        Ok(())
    }

    /// Test control: the server gets a key backup version whose key no
    /// device holds, as a reset whose answer was lost leaves it.
    pub(super) fn add_key_backup(&mut self, user: &UserId) -> Result<String> {
        let n = self.next();
        let private_key = b64(&digest(&[b"lost backup key", &n.to_le_bytes()]));
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        account.key_backups.last += 1;
        let version = account.key_backups.last;
        account.key_backups.versions.insert(
            version,
            KeyBackup {
                public_key: backup_public_key(&private_key),
                room_keys: BTreeMap::new(),
            },
        );
        Ok(version.to_string())
    }

    /// `device` uploads the sessions it holds and does not count as backed
    /// up, as the real client does after each sync, to the version it
    /// uploads to. A copy from an earlier message index replaces the one
    /// there. The server takes uploads only for the current version: for
    /// another the device stops uploading and counts nothing as backed up,
    /// as the real client does.
    pub(super) fn upload_room_keys(&mut self, user: &UserId, device: &DeviceId) -> Upload {
        let holder = (user.clone(), device.clone());
        let Some(uploader) = self.accounts.get(user).and_then(|account| account.devices.get(device)) else {
            return Upload::Stopped;
        };
        let mut pending = Vec::new();
        for (room_id, room) in &self.rooms {
            for (position, session) in room.sessions.iter().enumerate() {
                let session_key = (room_id.clone(), position);
                if let Some(first) = session.holders.get(&holder)
                    && uploader.backed_up.get(&session_key) != Some(first)
                {
                    pending.push((session_key, *first));
                }
            }
        }
        if pending.is_empty() {
            return Upload::Done;
        }
        let Some(account) = self.accounts.get_mut(user) else {
            return Upload::Stopped;
        };
        let current = account.key_backups.current().map(|(number, _)| number);
        let Some(uploader) = account.devices.get_mut(device) else {
            return Upload::Stopped;
        };
        let Some(version) = uploader.uploading else {
            return Upload::Stopped;
        };
        if std::mem::take(&mut uploader.fail_next_upload) {
            return Upload::Failed;
        }
        let Some(backup) = account
            .key_backups
            .versions
            .get_mut(&version)
            .filter(|_| current == Some(version))
        else {
            uploader.uploading = None;
            uploader.backed_up.clear();
            return Upload::Stopped;
        };
        for (session, first) in pending {
            uploader.backed_up.insert(session.clone(), first);
            let copy = backup.room_keys.entry(session).or_insert(first);
            *copy = (*copy).min(first);
        }
        Upload::Done
    }

    /// The version whose key `device` holds, when the server still has it,
    /// as the real client checks before a restore: also an earlier version
    /// than the current one, while the current one holds no room keys.
    fn restorable_backup(&self, user: &UserId, device: &DeviceId) -> Result<u64> {
        let account = self.accounts.get(user).ok_or_else(unknown_token)?;
        let Some((current, current_backup)) = account.key_backups.current() else {
            return Err(no_backup());
        };
        let held = account
            .devices
            .get(device)
            .ok_or_else(unknown_token)?
            .backup_key
            .as_ref()
            .ok_or_else(restorable_key_missing)?;
        if held.version != current && !current_backup.room_keys.is_empty() {
            return Err(current_backup_unread());
        }
        account
            .key_backups
            .versions
            .get(&held.version)
            .filter(|backup| backup_public_key(&held.private_key) == backup.public_key)
            .map(|_| held.version)
            .ok_or_else(restorable_key_missing)
    }

    /// Gives `device` the sessions of the key backup version whose key it
    /// holds ([`Self::restorable_backup`]) that it lacks or has only from a
    /// later message index, in the rooms it knows from its syncs; returns
    /// how many. They count as backed up, and not as seen used. Like the
    /// real client, refuses before the device's first sync, after the key
    /// checks.
    pub(super) fn restore_room_keys(&mut self, user: &UserId, device: &DeviceId) -> Result<u64> {
        let version = self.restorable_backup(user, device)?;
        let account = self.accounts.get(user).ok_or_else(unknown_token)?;
        let restoring = account.devices.get(device).ok_or_else(unknown_token)?;
        if !restoring.synced {
            return Err(not_synced());
        }
        let known = &restoring.known_rooms;
        let copies: Vec<((RoomId, usize), u32)> = account.key_backups.versions[&version]
            .room_keys
            .iter()
            .filter(|((room, _), _)| known.contains(room))
            .map(|(session, first)| (session.clone(), *first))
            .collect();
        let holder = (user.clone(), device.clone());
        let mut restored = Vec::new();
        for ((room, position), first) in copies {
            let Some(session) = self
                .rooms
                .get_mut(&room)
                .and_then(|room| room.sessions.get_mut(position))
            else {
                continue;
            };
            match session.holders.get(&holder) {
                Some(held) if *held <= first => {}
                _ => {
                    session.holders.insert(holder.clone(), first);
                    restored.push(((room, position), first));
                }
            }
        }
        let count = u64::try_from(restored.len()).unwrap_or(u64::MAX);
        let restoring = self
            .accounts
            .get_mut(user)
            .and_then(|account| account.devices.get_mut(device))
            .ok_or_else(unknown_token)?;
        restoring.backed_up.extend(restored);
        Ok(count)
    }

    /// Deletes every key backup version but the current one, whose key
    /// `device` must hold, once its upload is done, with the real client's
    /// limit.
    pub(super) fn delete_other_key_backups(&mut self, user: &UserId, device: &DeviceId) -> Result<()> {
        let current = self.held_backup(user, device)?;
        match self.upload_room_keys(user, device) {
            Upload::Done => {}
            Upload::Failed => {
                return Err(UsirError::network(
                    "upload the room keys to the key backup: an upload failed",
                ));
            }
            Upload::Stopped => return Err(upload_stopped()),
        }
        if current > MAX_BACKUP_VERSION {
            return Err(UsirError::unsupported(
                "the key backup versions cannot be listed: the current one is not a number from 1 to 1000",
            ));
        }
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        account.key_backups.versions.retain(|version, _| *version == current);
        Ok(())
    }

    /// Deletes key backup version `version` of `user` with its room keys, as
    /// another client could; the highest version left is current then, as
    /// in Synapse.
    pub(super) fn delete_key_backup(&mut self, user: &UserId, version: &str) -> Result<()> {
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        version
            .parse::<u64>()
            .ok()
            .and_then(|number| account.key_backups.versions.remove(&number))
            .map(|_| ())
            .ok_or_else(|| {
                UsirError::new(
                    ErrorKind::NotFound,
                    client_codes::M_NOT_FOUND,
                    "no key backup version of that number",
                )
            })
    }

    /// Key backup version `version` of `user`, or the current one, as the
    /// server shows it.
    pub(super) fn key_backup(&self, user: &UserId, version: Option<&str>) -> Option<KeyBackupVersion> {
        let backups = &self.accounts.get(user)?.key_backups;
        let (number, backup) = match version {
            None => backups.current()?,
            Some(text) => {
                let number: u64 = text.parse().ok()?;
                (number, backups.versions.get(&number)?)
            }
        };
        Some(KeyBackupVersion {
            version: number.to_string(),
            count: u64::try_from(backup.room_keys.len()).unwrap_or(u64::MAX),
        })
    }

    pub(super) fn app_secret(&self, user: &UserId, secret: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        check_secret_name(name)?;
        // As in a recovery, not only the default key.
        let candidates = self.candidates(user, &[name]);
        let vault = self.open_first(user, &candidates, secret)?;
        Ok(vault.decrypt(name, &self.copies(user, name))?.map(SecretBytes::new))
    }

    pub(super) fn set_app_secret(
        &mut self,
        user: &UserId,
        secret: &RecoverySecret,
        name: &str,
        value: &SecretBytes,
    ) -> Result<()> {
        check_app_secret(name, value)?;
        let vault = self.open_default(user, secret)?;
        self.store_app_secret(user, &vault, name, value);
        Ok(())
    }

    pub(super) fn set_app_secret_under(
        &mut self,
        user: &UserId,
        secret: &RecoverySecret,
        name: &str,
        value: &SecretBytes,
    ) -> Result<()> {
        check_app_secret(name, value)?;
        let names = self.all_secret_names(user);
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let candidates = self.candidates(user, &refs);
        let vault = self.open_first(user, &candidates, secret)?;
        self.store_app_secret(user, &vault, name, value);
        Ok(())
    }

    fn store_app_secret(&mut self, user: &UserId, vault: &Vault, name: &str, value: &SecretBytes) {
        let mut names = self.app_secret_names(user);
        if !names.iter().any(|listed| listed == name) {
            names.push(name.to_owned());
            names.sort();
            self.put(user, SECRET_NAMES_EVENT_TYPE, json!({ "names": names }));
        }
        self.store(user, vault, name, value.expose());
    }

    pub(super) fn master_secret(&self, user: &UserId, secret: &RecoverySecret) -> Result<Option<SecretBytes>> {
        let candidates = self.candidates(user, &[MASTER]);
        let vault = self.open_first(user, &candidates, secret)?;
        let Some(value) = vault.decrypt(MASTER, &self.copies(user, MASTER))? else {
            return Ok(None);
        };
        let current = self.master_key(user).map(|master_key| private_key(&master_key, MASTER));
        if current.as_deref().map(str::as_bytes) != Some(value.as_slice()) {
            return Err(mismatch());
        }
        Ok(Some(SecretBytes::new(value)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base58_round_trips() {
        for bytes in [&[][..], &[0], &[0, 0, 1], &[255; 35], &[0x8b, 0x01, 7, 0, 9]] {
            assert_eq!(base58_decode(&base58_encode(bytes)).as_deref(), Some(bytes));
        }
        // The Bitcoin alphabet: "Hello World!" is the usual example.
        assert_eq!(base58_encode(b"Hello World!"), "2NEpo7TZRRrLZSi2U");
        assert_eq!(base58_decode("0OIl"), None);
    }

    #[test]
    fn recovery_keys_look_like_matrix_ones() {
        let text = encode_recovery_key(&[42; 32]);
        // Computed independently from the spec's description.
        assert_eq!(text, "EsTD WAEu MA9E 8kSz jP96 W6Zz hzKL MK87 WRss 7KeK JKnf PkjB");
        let groups: Vec<&str> = text.split(' ').collect();
        assert_eq!(groups.len(), 12, "{text}");
        assert!(groups.iter().all(|group| group.len() == 4), "{text}");
        assert!(text.starts_with("Es"), "{text}");
        let key = RecoveryKey::new(text.replace(' ', "\n"));
        assert_eq!(decode_recovery_key(&key).unwrap(), [42; 32]);
        // One character more or less, or another one, breaks it.
        for typo in [format!("{text}A"), text[1..].to_owned(), text.replacen('E', "F", 1)] {
            let err = decode_recovery_key(&RecoveryKey::new(typo)).unwrap_err();
            assert_eq!(err.code, codes::RECOVERY_KEY_MALFORMED);
        }
    }

    #[test]
    fn copies_open_only_with_their_key_and_name() {
        let vault = Vault {
            id: "A".to_owned(),
            material: [1; 32],
        };
        let mut copies = Map::new();
        copies.insert("A".to_owned(), vault.encrypt("org.usir.x", b"value"));
        assert_eq!(
            vault.decrypt("org.usir.x", &copies).unwrap().as_deref(),
            Some(&b"value"[..])
        );
        let err = vault.decrypt("org.usir.y", &copies).unwrap_err();
        assert_eq!(err.code, codes::RECOVERY_INCOMPLETE);
        let other = Vault {
            id: "A".to_owned(),
            material: [2; 32],
        };
        assert_eq!(
            other.decrypt("org.usir.x", &copies).unwrap_err().code,
            codes::RECOVERY_INCOMPLETE
        );
        let elsewhere = Vault {
            id: "B".to_owned(),
            material: [1; 32],
        };
        assert_eq!(elsewhere.decrypt("org.usir.x", &copies).unwrap(), None);
    }
}
