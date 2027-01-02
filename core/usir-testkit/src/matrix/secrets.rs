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
//! master keys are real, so that whoever checks a signature of one checks a
//! real one. The other private cross-signing keys are made up from the public
//! master key: a recovery tells the account's current keys from others.
//!
//! The key backup has versions numbered per account 1, 2, 3 and so on, as
//! Synapse numbers them, never the same number twice; the highest version
//! the server still has is the current one. A device uploads the sessions
//! it holds and does not count as backed up when it syncs, as the real
//! client does after a sync, to the version it uploads to: the one it
//! started, or that of the key it took last; a copy from an earlier message
//! index replaces the one there. The server takes uploads only for the
//! current version; for another the device stops, as the real client does,
//! until it takes a key again. A restore gives a device the sessions of the
//! rooms it knows from its syncs, from the version whose key it holds while
//! the server has it, counting them as backed up but not as seen used (the
//! history invites go by that).
//!
//! A key rotation (C7 `identity.md`) goes in the steps of the real client
//! (`src/rotation.rs`), with the same transition secret. While it pauses a
//! device ([`RotationPause`], kept with the device as the real client keeps
//! it in its store), that device uploads only to the version it started
//! during the pause. Its end restores the versions that the transition secret
//! lists as if from a file, so that their sessions go to the current version
//! before the old ones are deleted.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use ed25519_dalek::SigningKey;
use serde_json::{Map, Value, json};
use usir_types::canonical_json;
use usir_types::crypto::{
    CrossSigningKeys, EARLIER_KEY_BACKUPS, KeyBackupKey, KeyDerivation, KeyRotationChain, KeyRotationPrepared,
    OldKeyBackups, PrivateKeys, RECOVERY_NOTE_EVENT_TYPE, RecoveryKey, RecoveryKeyCheck, RecoveryNote, RecoveryOutcome,
    RecoveryPassphrase, RecoverySecret, RecoveryState, RoomKeysImported, SECRET_NAMES_EVENT_TYPE, Tried,
    is_secret_name,
};
use usir_types::error::codes as client_codes;
use usir_types::key_rotation::{
    KEY_ROTATION_SECRET, RotatedBackup, StoredTransition, TransitionSecret, newest_backups,
};
use usir_types::matrix::codes;
use usir_types::{DeviceId, ErrorKind, EventId, MasterKey, Result, RoomId, SecretBytes, UserId, UsirError};

use super::conformance::KeyBackupVersion;
use super::{Device, MEGOLM, Server, base64_unpadded, fake_public_key, not_found, unknown_token};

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

/// The private keys that a device gives another one it has verified
/// (`verification.rs`).
pub(super) struct GivenKeys {
    /// Master, self-signing, user-signing.
    cross_signing: Vec<String>,
    /// The key of the key backup, whichever version it belongs to.
    backup: Option<String>,
}

/// The pause of a key rotation on a device, with what the real client
/// remembers of it (`src/pause.rs`).
#[derive(Default)]
pub(super) struct RotationPause {
    /// The master key that the last reset of cross-signing started during the
    /// pause made.
    reset: Option<MasterKey>,
    /// The key backup version that the device started during the pause: the
    /// only one it uploads to.
    backup: Option<u64>,
}

impl Device {
    /// Whether room keys may go to key backup version `version`.
    fn takes_uploads(&self, version: u64) -> bool {
        self.pause.as_ref().is_none_or(|pause| pause.backup == Some(version))
    }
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

fn no_such_backup() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        client_codes::M_NOT_FOUND,
        "no key backup version of that number",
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

/// As [`backup_key_missing`], for a restore with what secret storage holds.
fn stored_key_missing() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "this opens no key of a key backup version the server still has",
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

/// What a pause holds back.
pub(super) fn under_way() -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        codes::KEY_ROTATION_UNDER_WAY,
        "a key rotation pauses this device",
    )
}

fn newer() -> UsirError {
    UsirError::new(
        ErrorKind::Unsupported,
        codes::KEY_ROTATION_NEWER,
        "a newer app started a key rotation to this secret",
    )
}

fn not_kept(what: &str) -> UsirError {
    UsirError::new(
        ErrorKind::Unavailable,
        codes::SECRET_NOT_KEPT,
        format!("the server does not show {what} just written to secret storage"),
    )
}

fn is_default() -> UsirError {
    UsirError::invalid_input("the new secret opens the default secret storage key already")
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
    /// The pause of a key rotation holds the room keys back.
    HeldBack,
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

/// The transition secret in `copies` under the key of `vault`; `None` when
/// there is none. One that cannot be decrypted is as good as malformed.
fn transition(vault: &Vault, copies: &Map<String, Value>) -> Option<StoredTransition> {
    match vault.decrypt(KEY_ROTATION_SECRET, copies) {
        Ok(None) => None,
        Ok(Some(text)) => Some(StoredTransition::read(&text)),
        Err(_) => Some(StoredTransition::Malformed),
    }
}

/// The key backups that a readable transition secret lists.
fn backups_of(transition: Option<StoredTransition>) -> Vec<RotatedBackup> {
    match transition {
        Some(StoredTransition::Read(secret)) => secret.into_backups(),
        _ => Vec::new(),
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

/// The check value of a key description: in place of the MAC of 32 zero
/// bytes encrypted under the empty name.
fn check_value(material: &[u8; 32], iv: &[u8]) -> [u8; 32] {
    digest(&[b"check", material, iv])
}

/// The master key whose private key is `private`.
fn public_master_key(private: &[u8; 32]) -> MasterKey {
    MasterKey::new(b64(SigningKey::from_bytes(private).verifying_key().as_bytes()))
}

/// The private cross-signing key `name` of the identity with `master_key`,
/// other than its master key.
fn private_key(master_key: &MasterKey, name: &str) -> String {
    b64(&digest(&[b"private", master_key.as_str().as_bytes(), name.as_bytes()]))
}

/// Whether `key` is the private cross-signing key `name` of the identity with
/// `master_key`.
fn is_private_key_of(master_key: &MasterKey, name: &str, key: &str) -> bool {
    if name != MASTER {
        return private_key(master_key, name) == key;
    }
    let private = unb64(key).and_then(|private| private.try_into().ok());
    private.is_some_and(|private| public_master_key(&private) == *master_key)
}

/// Whether `keys` (master, self-signing, user-signing) are the private keys
/// of the identity with `master_key`.
fn are_private_keys_of(master_key: &MasterKey, keys: &[String]) -> bool {
    let mut keys = CROSS_SIGNING.iter().zip(keys);
    keys.all(|(name, key)| is_private_key_of(master_key, name, key))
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

pub(super) fn is_recovery_key(text: &str) -> bool {
    decode_recovery_key(text).is_ok()
}

/// The key of a recovery key, whitespace ignored.
fn decode_recovery_key(text: &str) -> Result<[u8; 32]> {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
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
    /// The key itself, which opens the same without a passphrase.
    fn recovery_key(&self) -> RecoveryKey {
        RecoveryKey::new(encode_recovery_key(&self.material))
    }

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

/// Opens key `id` of the checked `description` with `material`.
fn open_with(id: &str, description: &Value, material: [u8; 32]) -> Result<Vault> {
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

/// By what a device knows the key of the checked `description` again. `None`
/// when its check value has not the length of one, so that nothing opens it.
fn check_of(description: &Value) -> Option<RecoveryKeyCheck> {
    let (iv, mac) = (
        unb64(description["iv"].as_str()?)?,
        unb64(description["mac"].as_str()?)?,
    );
    if iv.len() != 16 || mac.len() != 32 {
        return None;
    }
    let derivation = description.get("passphrase").and_then(|info| {
        Some(KeyDerivation {
            salt: info["salt"].as_str()?.to_owned(),
            iterations: info["iterations"].as_u64()?,
        })
    });
    Some(RecoveryKeyCheck {
        iv: b64(&iv),
        mac: b64(&mac),
        passphrase: derivation,
    })
}

// -- the account data -----------------------------------------------------------

/// The room, the session and the first message index of a room key in the
/// format of the Matrix key export; `None` for anything else, a key under
/// the ID of another session among it.
fn read_room_key(room_key: &Value) -> Option<(RoomId, String, u32)> {
    if room_key["algorithm"] != MEGOLM {
        return None;
    }
    let session_key = STANDARD_NO_PAD.decode(room_key["session_key"].as_str()?).ok()?;
    let index = session_key
        .get(1..5)
        .filter(|_| session_key.len() == 165 && session_key[0] == 1)?;
    let session_id = base64_unpadded(&session_key[133..]);
    if room_key["session_id"].as_str()? != session_id {
        return None;
    }
    Some((
        RoomId::new(room_key["room_id"].as_str()?),
        session_id,
        u32::from_be_bytes(index.try_into().ok()?),
    ))
}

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

    /// A device of `user` writes `event_type`; lost when a test said so
    /// ([`FakeMatrix::lose_account_data_writes`](super::FakeMatrix::lose_account_data_writes)).
    pub(super) fn put(&mut self, user: &UserId, event_type: &str, content: Value) -> Result<()> {
        self.write(user)?;
        let lost = self
            .accounts
            .get_mut(user)
            .and_then(|account| account.lost_writes.get_mut(event_type))
            .filter(|left| **left > 0);
        match lost {
            Some(left) => *left -= 1,
            None => self.set_global_account_data(user, event_type, Some(content)),
        }
        Ok(())
    }

    /// A device of `user` is about to write account data, or to make or delete
    /// a key backup. Fails when a test has the connection break here
    /// ([`FakeMatrix::break_after_writes`](super::FakeMatrix::break_after_writes)).
    fn write(&mut self, user: &UserId) -> Result<()> {
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        if account.writes_left.take_if(|left| *left == 0).is_some() {
            return Err(UsirError::network("the connection broke"));
        }
        account.writes_left = account.writes_left.map(|left| left - 1);
        Ok(())
    }

    pub(super) fn default_key_id(&self, user: &UserId) -> Option<String> {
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

    fn put_copies(&mut self, user: &UserId, name: &str, copies: Map<String, Value>) -> Result<()> {
        self.put(user, name, json!({ "encrypted": copies }))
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

    /// The default key, then every key that a secret has a copy under, the
    /// transition secret of a key rotation among them.
    fn all_keys(&self, user: &UserId) -> Vec<String> {
        let mut names = self.all_secret_names(user);
        names.push(KEY_ROTATION_SECRET.to_owned());
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        self.candidates(user, &names)
    }

    /// The copies of secret `name`, with the keys to try on them, as the
    /// real client does: those that they are under, the default key first,
    /// and the default key last when none is under it.
    fn readers(&self, user: &UserId, name: &str) -> (Vec<String>, Map<String, Value>) {
        let copies = self.copies(user, name);
        let mut keys: Vec<String> = copies.keys().cloned().collect();
        if let Some(default) = self.default_key_id(user) {
            match keys.iter().position(|key_id| *key_id == default) {
                Some(position) => keys[..=position].rotate_right(1),
                None => keys.push(default),
            }
        }
        (keys, copies)
    }

    /// The device that does the operation.
    fn own_device(&self, user: &UserId, device: &DeviceId) -> Result<&Device> {
        self.accounts
            .get(user)
            .and_then(|account| account.devices.get(device))
            .ok_or_else(unknown_token)
    }

    pub(super) fn own_device_mut(&mut self, user: &UserId, device: &DeviceId) -> Result<&mut Device> {
        self.accounts
            .get_mut(user)
            .and_then(|account| account.devices.get_mut(device))
            .ok_or_else(unknown_token)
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

    /// The key of a passphrase with `salt`, in place of PBKDF2.
    fn derive(&self, salt: &str, passphrase: &RecoveryPassphrase) -> [u8; 32] {
        self.derivations.set(self.derivations.get() + 1);
        digest(&[b"pbkdf2", salt.as_bytes(), passphrase.expose().as_bytes()])
    }

    /// Opens key `id` of the checked `description` with `secret`.
    fn open_key(&self, id: &str, description: &Value, secret: &RecoverySecret) -> Result<Vault> {
        let passphrase = match secret {
            RecoverySecret::Passphrase(passphrase) => passphrase,
            RecoverySecret::Key(key) => return open_with(id, description, decode_recovery_key(key.expose())?),
        };
        let Some(salt) = description["passphrase"]["salt"].as_str() else {
            return Err(wrong());
        };
        match passphrase.tried(&description.to_string()) {
            Some(Tried::Opens(key)) => return open_with(id, description, decode_recovery_key(key.expose())?),
            Some(Tried::Wrong) => return Err(wrong()),
            None => {}
        }
        let opened = open_with(id, description, self.derive(salt, passphrase));
        let came = match &opened {
            Ok(vault) => Some(Tried::Opens(vault.recovery_key())),
            Err(error) => (error.code == codes::RECOVERY_SECRET_WRONG).then_some(Tried::Wrong),
        };
        if let Some(came) = came {
            passphrase.remember(description.to_string(), came);
        }
        opened
    }

    /// A new key made from `secret` and its description, which the account
    /// does not have yet.
    fn make_key(&mut self, secret: &RecoverySecret) -> Result<(Vault, Value)> {
        let (material, passphrase) = match secret {
            RecoverySecret::Passphrase(passphrase) => {
                let salt = self.random_text();
                let material = self.derive(&salt, passphrase);
                let info = json!({ "algorithm": PBKDF2, "salt": salt, "iterations": PBKDF2_ITERATIONS });
                (material, Some(info))
            }
            RecoverySecret::Key(key) => (decode_recovery_key(key.expose())?, None),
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
        let vault = Vault { id, material };
        if let RecoverySecret::Passphrase(passphrase) = secret {
            passphrase.remember(description.to_string(), Tried::Opens(vault.recovery_key()));
        }
        Ok((vault, description))
    }

    /// A new key made from `secret`, with its description stored; not yet
    /// the default.
    fn create_key(&mut self, user: &UserId, secret: &RecoverySecret) -> Result<Vault> {
        let (vault, description) = self.make_key(secret)?;
        self.put(user, &format!("{KEY_PREFIX}{}", vault.id), description)?;
        Ok(vault)
    }

    pub(super) fn opens(&self, secret: &RecoverySecret, check: &RecoveryKeyCheck) -> Result<bool> {
        let mut description = json!({ "algorithm": ALGORITHM, "iv": check.iv, "mac": check.mac });
        if let Some(KeyDerivation { salt, iterations }) = &check.passphrase {
            description["passphrase"] = json!({ "algorithm": PBKDF2, "salt": salt, "iterations": iterations });
        }
        let opened = check_description(&description).and_then(|()| self.open_key("", &description, secret));
        match opened {
            Ok(_) => Ok(true),
            Err(error) if try_next(&error) => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(super) fn check_for(&mut self, secret: &RecoverySecret) -> Result<RecoveryKeyCheck> {
        let known = match secret {
            RecoverySecret::Passphrase(passphrase) => passphrase.opened(),
            RecoverySecret::Key(_) => None,
        };
        let description = match known {
            Some(known) => serde_json::from_str(&known).expect("a description is JSON"),
            None => self.make_key(secret)?.1,
        };
        check_of(&description).ok_or_else(|| rejected("check value"))
    }

    fn open_default(&self, user: &UserId, secret: &RecoverySecret) -> Result<Vault> {
        let key_id = self.default_key_id(user).ok_or_else(disabled)?;
        let description = self.description(user, &key_id)?.ok_or_else(disabled)?;
        self.open_key(&key_id, &description, secret)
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
                Ok(Some(description)) => self.open_key(key_id, &description, secret),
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
        (*held == master_key).then(|| self.private_keys_of(held)).flatten()
    }

    /// The private keys (master, self-signing, user-signing) of the identity
    /// `master_key`, which a device holds.
    fn private_keys_of(&self, master_key: &MasterKey) -> Option<Vec<String>> {
        // Every identity that a device holds was made by one.
        let master = self.master_keys.get(master_key)?;
        let key_of = |name: &&str| match *name {
            MASTER => b64(master),
            name => private_key(master_key, name),
        };
        Some(CROSS_SIGNING.iter().map(key_of).collect())
    }

    /// The master key of a new identity, which a device makes.
    pub(super) fn new_master_key(&mut self) -> MasterKey {
        let n = self.next();
        let private = digest(&[b"master key", self.name.as_bytes(), &n.to_le_bytes()]);
        let master_key = public_master_key(&private);
        self.master_keys.insert(master_key.clone(), private);
        master_key
    }

    /// The three private cross-signing keys under `vault`, whoever they
    /// belong to.
    fn stored_cross_signing_keys(&self, user: &UserId, vault: &Vault) -> Result<Vec<String>> {
        CROSS_SIGNING
            .iter()
            .map(|name| {
                let value = vault
                    .decrypt(name, &self.copies(user, name))?
                    .ok_or_else(|| incomplete(name))?;
                String::from_utf8(value).map_err(|_| incomplete(name))
            })
            .collect()
    }

    /// Whether `keys` (master, self-signing, user-signing) are the account's
    /// current ones.
    fn are_current(&self, user: &UserId, keys: &[String]) -> bool {
        self.master_key(user)
            .is_some_and(|master_key| are_private_keys_of(&master_key, keys))
    }

    /// Whether the server shows an identity of `user` that the account has
    /// replaced, as far as `device` knows.
    fn shows_replaced(&self, user: &UserId, device: &DeviceId) -> bool {
        let knows = |master_key| {
            self.own_device(user, device)
                .is_ok_and(|device| device.knows_replaced(&master_key))
        };
        self.master_key(user).is_some_and(knows)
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
    fn store(&mut self, user: &UserId, vault: &Vault, name: &str, value: &[u8]) -> Result<()> {
        let mut only = Map::new();
        only.insert(vault.id.clone(), vault.encrypt(name, value));
        self.put_copies(user, name, only)
    }

    /// Adds a copy of each of `values` under `target`, next to the copies
    /// the secret has.
    fn add_copies(&mut self, user: &UserId, target: &Vault, values: &[(String, Vec<u8>)]) -> Result<()> {
        for (name, value) in values {
            let mut copies = self.copies(user, name);
            copies.insert(target.id.clone(), target.encrypt(name, value));
            self.put_copies(user, name, copies)?;
        }
        Ok(())
    }

    /// Makes `target` the default key with `values` stored under it alone,
    /// then empties the descriptions of keys that no secret has a copy
    /// under any more: the steps of the real client, in its order.
    fn rekey(&mut self, user: &UserId, target: &Vault, values: &[(String, Vec<u8>)]) -> Result<()> {
        self.add_copies(user, target, values)?;
        let earlier: BTreeSet<String> = self.default_key_id(user).into_iter().collect();
        self.put(user, DEFAULT_KEY, json!({ "key": target.id }))?;
        let rewritten: BTreeSet<String> = values.iter().map(|(name, _)| name.clone()).collect();
        self.trim(user, target, &rewritten, earlier)
    }

    /// Leaves each secret of `names`, which all have a copy under `vault`,
    /// with that copy alone, after emptying the descriptions of the keys of
    /// their other copies and of `stale` that no other secret uses: the
    /// real client's order.
    fn trim(
        &mut self,
        user: &UserId,
        vault: &Vault,
        names: &BTreeSet<String>,
        mut stale: BTreeSet<String>,
    ) -> Result<()> {
        let mut trimmed = Vec::new();
        // What a key rotation has not finished with keeps its key.
        let mut kept: BTreeSet<String> = self.copies(user, KEY_ROTATION_SECRET).keys().cloned().collect();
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
            self.put(user, &format!("{KEY_PREFIX}{key_id}"), json!({}))?;
        }
        for (name, mut copies) in trimmed {
            if copies.len() == 1 {
                continue;
            }
            if let Some(copy) = copies.remove(&vault.id) {
                let mut only = Map::new();
                only.insert(vault.id.clone(), copy);
                self.put_copies(user, &name, only)?;
            }
        }
        Ok(())
    }

    // -- the operations -------------------------------------------------------------

    pub(super) fn generate_recovery_key(&mut self) -> RecoveryKey {
        RecoveryKey::new(encode_recovery_key(&self.random_bytes()))
    }

    /// The default key with its description, if the app can use it.
    fn usable_default_key(&self, user: &UserId) -> Option<(String, Value)> {
        let key_id = self.default_key_id(user)?;
        let description = self.description(user, &key_id).ok()??;
        Some((key_id, description))
    }

    pub(super) fn default_recovery_key(&self, user: &UserId) -> Option<RecoveryKeyCheck> {
        self.usable_default_key(user)
            .and_then(|(_, description)| check_of(&description))
    }

    pub(super) fn recovery_note(&self, user: &UserId) -> Option<RecoveryNote> {
        let noted = self.global_account_data(user, RECOVERY_NOTE_EVENT_TYPE)?;
        serde_json::from_value(noted.clone()).ok()
    }

    pub(super) fn set_recovery_note(&mut self, user: &UserId, note: &RecoveryNote) -> Result<()> {
        self.put(user, RECOVERY_NOTE_EVENT_TYPE, json!(note))
    }

    pub(super) fn recovery_state(&self, user: &UserId, device: &DeviceId) -> RecoveryState {
        let Some((key_id, _)) = self.usable_default_key(user) else {
            return RecoveryState::Disabled;
        };
        let has = |name| self.copies(user, name).contains_key(&key_id);
        if !CROSS_SIGNING.into_iter().all(has) {
            return RecoveryState::Incomplete;
        }
        let account = self.accounts.get(user);
        let has_backup = account.is_some_and(|account| account.key_backups.current().is_some());
        let backs_up = self.held_backup_key(user, device).is_some();
        if !has_backup || !backs_up && self.held_cross_signing_keys(user, device).is_some() || !has(BACKUP) {
            return RecoveryState::WithoutKeyBackup;
        }
        RecoveryState::Enabled
    }

    pub(super) fn enable_recovery(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        secret: &RecoverySecret,
    ) -> Result<RecoveryKey> {
        self.check_not_paused(user, device)?;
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
        self.rekey(user, &target, &values)?;
        Ok(target.recovery_key())
    }

    pub(super) fn recover(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        secret: &RecoverySecret,
    ) -> Result<RecoveryOutcome> {
        // Not only the default key, as in the real client.
        let mut names = CROSS_SIGNING.to_vec();
        names.push(KEY_ROTATION_SECRET);
        let candidates = self.candidates(user, &names);
        let vault = self.open_first(user, &candidates, secret)?;
        let keys = self.stored_cross_signing_keys(user, &vault)?;
        // An unreadable backup key leaves only the key backup out.
        let stored_backup = vault.decrypt(BACKUP, &self.copies(user, BACKUP)).unwrap_or(None);
        let backup_key = stored_backup.and_then(|stored| String::from_utf8(stored).ok());
        self.take_current(user, device, &keys, backup_key.as_slice())
    }

    /// Takes `keys`, the private cross-signing keys, when they are the
    /// account's current ones, with the first of `backup_keys` that is the
    /// key of the current key backup version.
    fn take_current(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        keys: &[String],
        backup_keys: &[String],
    ) -> Result<RecoveryOutcome> {
        let master_key = self
            .master_key(user)
            .filter(|_| self.are_current(user, keys) && !self.shows_replaced(user, device))
            .ok_or_else(mismatch)?;
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        let backup = account.key_backups.current().and_then(|(version, current)| {
            let fits = |key: &&String| backup_public_key(key) == current.public_key;
            let private_key = backup_keys.iter().find(fits)?.clone();
            Some(BackupKey { version, private_key })
        });
        let outcome = if backup.is_some() {
            RecoveryOutcome::Complete
        } else {
            RecoveryOutcome::WithoutKeyBackup
        };
        let device = account.devices.get_mut(device).ok_or_else(unknown_token)?;
        device.hold_identity(master_key);
        if let Some(backup) = backup {
            // As the real client: nothing counts as backed up in another
            // version than the one the device backed up to.
            if device.backup_key.as_ref().map(|held| held.version) != Some(backup.version) {
                device.backed_up.clear();
            }
            device.uploading = Some(backup.version);
            device.backup_key = Some(backup);
        }
        Ok(outcome)
    }

    // -- the keys of a backup file ------------------------------------------------------

    /// Also for a device whose login is over: it has what it had then.
    pub(super) fn export_private_keys(&self, user: &UserId, device: &DeviceId) -> Result<PrivateKeys> {
        let stored = self.accounts.get(user).and_then(|account| account.stored(device));
        let stored = stored.ok_or_else(unknown_token)?;
        if stored.pause.is_some() {
            return Err(under_way());
        }
        let secret = |text: &str| SecretBytes::new(text.as_bytes().to_vec());
        let cross_signing = match &stored.private_keys {
            Some(held) if stored.is_out => self.private_keys_of(held),
            _ => self.held_cross_signing_keys(user, device),
        };
        let key_backup = stored.backup_key.as_ref();
        Ok(PrivateKeys {
            cross_signing: cross_signing.map(|keys| CrossSigningKeys {
                master: secret(&keys[0]),
                self_signing: secret(&keys[1]),
                user_signing: secret(&keys[2]),
            }),
            key_backup: key_backup.map(|held| KeyBackupKey {
                version: held.version.to_string(),
                key: secret(&held.private_key),
            }),
        })
    }

    pub(super) fn import_private_keys(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        keys: &PrivateKeys,
    ) -> Result<RecoveryOutcome> {
        self.check_not_paused(user, device)?;
        let text = |secret: &SecretBytes| String::from_utf8(secret.expose().to_vec()).ok();
        let cross_signing = match &keys.cross_signing {
            Some(keys) => {
                let given: Vec<String> = [&keys.master, &keys.self_signing, &keys.user_signing]
                    .into_iter()
                    .map(|key| text(key).ok_or_else(mismatch))
                    .collect::<Result<_>>()?;
                // A file brings no other identity than the one held last.
                let last = self.own_device(user, device)?.held_identities.last();
                if last.is_some_and(|last| !are_private_keys_of(last, &given)) {
                    return Err(mismatch());
                }
                given
            }
            None => self.held_cross_signing_keys(user, device).ok_or_else(keys_missing)?,
        };
        let given = keys.key_backup.as_ref().and_then(|backup| text(&backup.key));
        // The one this device has already counts as well.
        let held = self.own_device(user, device)?.backup_key.as_ref();
        let held = held.map(|held| held.private_key.clone());
        let backup_keys: Vec<String> = given.into_iter().chain(held).collect();
        self.take_current(user, device, &cross_signing, &backup_keys)
    }

    /// The room keys that `holder` has, in the format of the Matrix key
    /// export. The keys of the sending device in it are made up.
    pub(super) fn export_room_keys(&self, holder: &(UserId, DeviceId)) -> Vec<Value> {
        let sender = base64_unpadded(&fake_public_key(0));
        let mut room_keys = Vec::new();
        for (room_id, room) in &self.rooms {
            for session in &room.sessions {
                let Some(first) = session.holders.get(holder) else {
                    continue;
                };
                room_keys.push(json!({
                    "algorithm": MEGOLM,
                    "room_id": room_id.as_str(),
                    "session_id": session.id(),
                    "session_key": base64_unpadded(&session.export(*first)),
                    "sender_key": sender,
                    "sender_claimed_keys": { "ed25519": sender },
                    "forwarding_curve25519_key_chain": [],
                }));
            }
        }
        room_keys
    }

    /// Gives `holder` those of `room_keys` that it lacks or has only from a
    /// later message on, as from a key backup: nobody vouches for them, and
    /// they do not count as seen used. A session that no device of this
    /// server made decrypts nothing, so it is not kept, and not counted.
    pub(super) fn import_room_keys(&mut self, holder: &(UserId, DeviceId), room_keys: &[Value]) -> RoomKeysImported {
        let mut imported = RoomKeysImported::default();
        for room_key in room_keys {
            let Some((room_id, session_id, first)) = read_room_key(room_key) else {
                imported.unreadable += 1;
                continue;
            };
            let room = self.rooms.get_mut(&room_id);
            let sessions = room.into_iter().flat_map(|room| room.sessions.iter_mut().enumerate());
            let session = sessions.into_iter().find(|(_, session)| session.id() == session_id);
            if let Some((position, session)) = session
                && session.holders.get(holder).is_none_or(|held| *held > first)
            {
                session.holders.insert(holder.clone(), first);
                imported.taken += 1;
                self.tell_of_keys(holder, &room_id, [position]);
            }
        }
        imported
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
        if held_cross_signing.is_none() && self.shows_replaced(user, device) {
            return Err(mismatch());
        }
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

    pub(super) fn change_recovery_secret(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        current: &RecoverySecret,
        new: &RecoverySecret,
    ) -> Result<()> {
        self.check_not_paused(user, device)?;
        let (target, values) = self.gather(user, device, current, new)?;
        let target = match target {
            Some(vault) => vault,
            None => self.create_key(user, new)?,
        };
        self.add_copies(user, &target, &values)?;
        self.check_complete(user, &target)?;
        self.put(user, DEFAULT_KEY, json!({ "key": target.id }))?;
        let readable: BTreeSet<String> = self
            .all_secret_names(user)
            .into_iter()
            .filter(|name| matches!(target.decrypt(name, &self.copies(user, name)), Ok(Some(_))))
            .collect();
        self.trim(user, &target, &readable, BTreeSet::new())?;
        Ok(())
    }

    /// Fails unless `target` holds a copy, which it decrypts, of every
    /// secret that the default key holds.
    fn check_complete(&self, user: &UserId, target: &Vault) -> Result<()> {
        let Some(default) = self.default_key_id(user).filter(|id| *id != target.id) else {
            return Ok(());
        };
        for name in self.all_secret_names(user) {
            let copies = self.copies(user, &name);
            if copies.contains_key(&default) && !matches!(target.decrypt(&name, &copies), Ok(Some(_))) {
                return Err(incomplete(&name));
            }
        }
        Ok(())
    }

    pub(super) fn set_default_recovery_key(&mut self, user: &UserId, new: &RecoverySecret) -> Result<()> {
        let target = self.open_first(user, &self.all_keys(user), new)?;
        self.put(user, DEFAULT_KEY, json!({ "key": target.id }))?;
        Ok(())
    }

    pub(super) fn opens_recovery_key(&self, user: &UserId, secret: &RecoverySecret) -> Result<bool> {
        Ok(self.opened_by(user, &self.all_keys(user), secret)?.is_some())
    }

    pub(super) fn create_default_recovery_key(
        &mut self,
        user: &UserId,
        secret: &RecoverySecret,
    ) -> Result<RecoveryKey> {
        let target = match self.opened_by(user, &self.all_keys(user), secret)? {
            Some(vault) => vault,
            None => self.create_key(user, secret)?,
        };
        self.put(user, DEFAULT_KEY, json!({ "key": target.id }))?;
        Ok(target.recovery_key())
    }

    // -- the verification of a device ----------------------------------------------------

    /// Fails unless `device` can ask the others for the account's private
    /// keys.
    pub(super) fn check_lacks_keys(&self, user: &UserId, device: &DeviceId) -> Result<()> {
        self.check_not_paused(user, device)?;
        if self.master_key(user).is_none() {
            return Err(not_found("the account has no cross-signing identity"));
        }
        if self.shows_replaced(user, device) {
            return Err(mismatch());
        }
        if self.held_cross_signing_keys(user, device).is_some() {
            return Err(UsirError::invalid_input("this device has the private keys already"));
        }
        Ok(())
    }

    /// What `device` can give another one: nothing while it does not hold the
    /// private keys of the account's identity, or a key rotation pauses it.
    pub(super) fn keys_to_give(&self, user: &UserId, device: &DeviceId) -> Option<GivenKeys> {
        self.check_not_paused(user, device).ok()?;
        let held = self.own_device(user, device).ok()?.backup_key.as_ref();
        Some(GivenKeys {
            cross_signing: self.held_cross_signing_keys(user, device)?,
            backup: held.map(|held| held.private_key.clone()),
        })
    }

    /// `device` takes `keys`, which another one has given it.
    pub(super) fn take_given_keys(&mut self, user: &UserId, device: &DeviceId, keys: &GivenKeys) -> Result<()> {
        self.check_not_paused(user, device)?;
        let taken = self.take_current(user, device, &keys.cross_signing, keys.backup.as_slice());
        taken.map(|_| ())
    }

    // -- a key rotation ---------------------------------------------------------------

    /// Whether a key rotation pauses `device`.
    pub(super) fn is_paused(&self, user: &UserId, device: &DeviceId) -> bool {
        self.own_device(user, device).is_ok_and(|device| device.pause.is_some())
    }

    pub(super) fn check_not_paused(&self, user: &UserId, device: &DeviceId) -> Result<()> {
        if self.is_paused(user, device) {
            return Err(under_way());
        }
        Ok(())
    }

    /// While a key rotation pauses `device`, fails until it holds the private
    /// keys of the account's identity and made them itself, in the last reset
    /// of cross-signing that it started since the pause began.
    fn check_reset_since_pause(&self, user: &UserId, device: &DeviceId) -> Result<()> {
        let Some(pause) = &self.own_device(user, device)?.pause else {
            return Ok(());
        };
        let from_the_reset = pause.reset.is_some() && self.master_key(user) == pause.reset;
        if from_the_reset && self.held_cross_signing_keys(user, device).is_some() {
            return Ok(());
        }
        Err(under_way())
    }

    /// Begins the pause, or keeps the one under way.
    pub(super) fn pause_for_key_rotation(&mut self, user: &UserId, device: &DeviceId) -> Result<()> {
        self.own_device_mut(user, device)?.pause.get_or_insert_default();
        Ok(())
    }

    /// Notes the master key that a reset of cross-signing has just made when a
    /// key rotation pauses `device`.
    pub(super) fn note_reset(&mut self, user: &UserId, device: &DeviceId, master_key: &MasterKey) -> Result<()> {
        if let Some(pause) = &mut self.own_device_mut(user, device)?.pause {
            pause.reset = Some(master_key.clone());
        }
        Ok(())
    }

    pub(super) fn resume_after_key_rotation(&mut self, user: &UserId, device: &DeviceId) -> Result<()> {
        self.own_device_mut(user, device)?.pause = None;
        Ok(())
    }

    /// Writes the transition secret under the key that `new` opens or makes,
    /// with the real client's checks and in its order.
    pub(super) fn prepare_key_rotation(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        current: &RecoverySecret,
        new: &RecoverySecret,
        chain: &canonical_json::Value,
    ) -> Result<KeyRotationPrepared> {
        TransitionSecret::new(chain, Vec::new())?;
        let default = self.default_key_id(user);
        let keys = self.all_keys(user);
        let target = self.opened_by(user, &keys, new)?;
        if target.as_ref().is_some_and(|vault| Some(&vault.id) == default.as_ref()) {
            return Err(is_default());
        }
        let transitions = self.copies(user, KEY_ROTATION_SECRET);
        let prepared = target.as_ref().and_then(|vault| transition(vault, &transitions));
        if matches!(prepared, Some(StoredTransition::Newer)) {
            return Err(newer());
        }

        let stored = self.copies(user, BACKUP);
        let mut sources = Vec::new();
        for key_id in &keys {
            let is_target = target.as_ref().is_some_and(|vault| vault.id == *key_id);
            if !is_target && (stored.contains_key(key_id) || transitions.contains_key(key_id)) {
                sources.extend(self.opened_by(user, std::slice::from_ref(key_id), current)?);
            }
        }
        let mut earlier = backups_of(prepared);
        for vault in &sources {
            earlier.extend(backups_of(transition(vault, &transitions)));
        }
        let (backups, unreadable_backup) = self.old_backups(user, device, &sources, &stored, earlier)?;
        let (backups, dropped_backups) = newest_backups(backups);

        let text = TransitionSecret::new(chain, backups)?.to_text();
        let target = match target {
            Some(vault) => vault,
            None => {
                let vault = self.create_key(user, new)?;
                if self.description(user, &vault.id)?.is_none() {
                    return Err(not_kept("the new key"));
                }
                vault
            }
        };
        for _ in 0..2 {
            let mut kept = self.copies(user, KEY_ROTATION_SECRET);
            kept.insert(target.id.clone(), target.encrypt(KEY_ROTATION_SECRET, text.as_bytes()));
            self.put_copies(user, KEY_ROTATION_SECRET, kept)?;
            let shown = target.decrypt(KEY_ROTATION_SECRET, &self.copies(user, KEY_ROTATION_SECRET));
            if matches!(shown, Ok(Some(shown)) if shown == text.as_bytes()) {
                return Ok(KeyRotationPrepared {
                    dropped_backups,
                    unreadable_backup,
                });
            }
        }
        Err(not_kept("the transition secret"))
    }

    /// The key backups with the keys that read them, newest first, and the
    /// current version when none of the keys is its own.
    fn old_backups(
        &self,
        user: &UserId,
        device: &DeviceId,
        sources: &[Vault],
        stored: &Map<String, Value>,
        earlier: Vec<RotatedBackup>,
    ) -> Result<(Vec<RotatedBackup>, Option<String>)> {
        let held = self.own_device(user, device)?.backup_key.as_ref();
        let current = self
            .accounts
            .get(user)
            .and_then(|account| account.key_backups.current());
        let rotated = |version: u64, key: &str| RotatedBackup {
            version: version.to_string(),
            key: key.to_owned().into(),
        };
        let mut found = Vec::new();
        let mut unreadable = None;
        if let Some((version, backup)) = current {
            let from_storage = sources
                .iter()
                .filter_map(|vault| String::from_utf8(vault.decrypt(BACKUP, stored).ok().flatten()?).ok());
            let from_earlier = earlier
                .iter()
                .filter(|earlier| earlier.version == version.to_string())
                .map(|earlier| earlier.key.to_string());
            let key = held
                .map(|held| held.private_key.clone())
                .into_iter()
                .chain(from_storage)
                .chain(from_earlier)
                .find(|key| backup_public_key(key) == backup.public_key);
            match key {
                Some(key) => found.push(rotated(version, &key)),
                None => unreadable = Some(version.to_string()),
            }
        }
        if let Some(held) = held.filter(|held| current.is_none_or(|(version, _)| version != held.version)) {
            found.push(rotated(held.version, &held.private_key));
        }
        found.extend(earlier);
        Ok((found, unreadable))
    }

    pub(super) fn key_rotation_chain(&self, user: &UserId, recovery: &RecoverySecret) -> Result<KeyRotationChain> {
        let (keys, transitions) = self.readers(user, KEY_ROTATION_SECRET);
        let vault = self.open_first(user, &keys, recovery)?;
        Ok(match transition(&vault, &transitions) {
            None => KeyRotationChain::Missing,
            Some(StoredTransition::Malformed) => KeyRotationChain::Malformed,
            Some(StoredTransition::Newer) => KeyRotationChain::Newer,
            Some(StoredTransition::Read(secret)) => KeyRotationChain::Chain(secret.chain().clone()),
        })
    }

    pub(super) fn abandon_key_rotation(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        new: &RecoverySecret,
    ) -> Result<()> {
        let target = self.opened_by(user, &self.all_keys(user), new)?;
        let default = self.default_key_id(user);
        if target.as_ref().is_some_and(|vault| Some(&vault.id) == default.as_ref()) {
            return Err(is_default());
        }
        self.resume_after_key_rotation(user, device)?;
        if let Some(vault) = target {
            self.put(user, &format!("{KEY_PREFIX}{}", vault.id), json!({}))?;
            let mut transitions = self.copies(user, KEY_ROTATION_SECRET);
            if transitions.remove(&vault.id).is_some() {
                self.put_copies(user, KEY_ROTATION_SECRET, transitions)?;
            }
        }
        Ok(())
    }

    pub(super) fn store_cross_signing_keys(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        recovery: &RecoverySecret,
        master_key: &MasterKey,
    ) -> Result<()> {
        let vault = self.open_default(user, recovery)?;
        if self.master_key(user).as_ref() != Some(master_key) {
            return Err(mismatch());
        }
        let held = self.held_cross_signing_keys(user, device).ok_or_else(keys_missing)?;
        // Left undone when the app stopped right after the upload.
        self.own_device_mut(user, device)?.signed = true;
        let values: Vec<(String, Vec<u8>)> = CROSS_SIGNING
            .iter()
            .zip(held)
            .map(|(name, key)| ((*name).to_owned(), key.into_bytes()))
            .collect();
        self.add_copies(user, &vault, &values)?;
        Ok(())
    }

    /// The end of a key rotation, with the real client's checks and in its
    /// order.
    pub(super) fn finish_key_rotation(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        recovery: &RecoverySecret,
    ) -> Result<OldKeyBackups> {
        let vault = self.open_default(user, recovery)?;
        let transition = transition(&vault, &self.copies(user, KEY_ROTATION_SECRET));
        let is_newer = matches!(transition, Some(StoredTransition::Newer));
        if self.held_cross_signing_keys(user, device).is_none() {
            return Err(keys_missing());
        }
        let current = self.held_backup(user, device)?;
        let listed = match &transition {
            Some(StoredTransition::Read(secret)) => secret.backups(),
            _ => &[],
        };
        let is_old = listed.iter().any(|backup| backup.version == current.to_string());
        if is_old || !self.own_device(user, device)?.takes_uploads(current) {
            return Err(backup_key_missing());
        }
        let stored = self.stored_cross_signing_keys(user, &vault)?;
        if !self.are_current(user, &stored) {
            return Err(incomplete("current cross-signing key"));
        }
        let stored = vault.decrypt(BACKUP, &self.copies(user, BACKUP))?;
        if stored != self.held_backup_key(user, device).map(String::into_bytes) {
            return Err(incomplete(BACKUP));
        }

        let versions = &self.accounts.get(user).ok_or_else(unknown_token)?.key_backups.versions;
        let mut to_restore = Vec::new();
        let mut left = Vec::new();
        for backup in listed {
            let number: Option<u64> = backup.version.parse().ok();
            let Some((number, there)) = number.and_then(|number| Some((number, versions.get(&number)?))) else {
                continue;
            };
            if backup_public_key(&backup.key) == there.public_key {
                to_restore.push(number);
            } else {
                left.push(backup.version.clone());
            }
        }
        if !to_restore.is_empty() && !self.own_device(user, device)?.stand.synced {
            return Err(not_synced());
        }
        let mut room_keys = 0;
        for version in &to_restore {
            // As if from a file: not backed up yet.
            let taken = self.take_room_keys(user, device, *version)?.len();
            room_keys += u64::try_from(taken).unwrap_or(u64::MAX);
        }
        match self.upload_room_keys(user, device) {
            Upload::Done => {}
            Upload::Failed => {
                return Err(UsirError::network(
                    "upload the room keys to the key backup: an upload failed",
                ));
            }
            Upload::Stopped => return Err(upload_stopped()),
            Upload::HeldBack => return Err(UsirError::internal("the room keys did not all reach the key backup")),
        }
        for version in &to_restore {
            self.write(user)?;
            let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
            account.key_backups.versions.remove(version);
        }

        self.forget_other_keys(user, &vault)?;
        if !is_newer && self.copies(user, KEY_ROTATION_SECRET).contains_key(&vault.id) {
            self.put_copies(user, KEY_ROTATION_SECRET, Map::new())?;
        }
        Ok(match transition {
            None => OldKeyBackups::Missing,
            Some(StoredTransition::Malformed) => OldKeyBackups::Malformed,
            Some(StoredTransition::Newer) => OldKeyBackups::Newer,
            Some(StoredTransition::Read(_)) => OldKeyBackups::Restored { room_keys, left },
        })
    }

    /// Leaves every secret with its copy under the key of `vault` alone, or
    /// with none, after emptying the descriptions of the other keys.
    fn forget_other_keys(&mut self, user: &UserId, vault: &Vault) -> Result<()> {
        let mut names = self.all_secret_names(user);
        names.push(KEY_ROTATION_SECRET.to_owned());
        let mut found = Vec::new();
        let mut others = BTreeSet::new();
        for name in names {
            let copies = self.copies(user, &name);
            let before = others.len();
            others.extend(copies.keys().filter(|id| **id != vault.id).cloned());
            if others.len() > before || copies.keys().any(|id| *id != vault.id) {
                found.push((name, copies));
            }
        }
        for key_id in &others {
            self.put(user, &format!("{KEY_PREFIX}{key_id}"), json!({}))?;
        }
        for (name, mut copies) in found {
            copies.retain(|key_id, _| *key_id == vault.id);
            self.put_copies(user, &name, copies)?;
        }
        Ok(())
    }

    /// A new version numbered after every earlier one, as Synapse does. Like
    /// the real client, first lets an upload to the version before run, and
    /// uploads the sessions of the device to the new one before its key takes
    /// the place of the other.
    pub(super) fn reset_key_backup(&mut self, user: &UserId, device: &DeviceId, secret: &RecoverySecret) -> Result<()> {
        self.check_reset_since_pause(user, device)?;
        let vault = self.open_default(user, secret)?;
        let _ = self.upload_room_keys(user, device);
        let n = self.next();
        let private_key = b64(&digest(&[b"backup key", &n.to_le_bytes()]));
        self.write(user)?;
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
        match &mut resetting.pause {
            Some(pause) => pause.backup = Some(version),
            None => drop(self.upload_room_keys(user, device)),
        }
        self.renew_room_keys(&(user.clone(), device.clone()));
        self.store(user, &vault, BACKUP, private_key.as_bytes())
    }

    /// Test control: another app of the account writes `text` as secret
    /// `name` under the key `key_id`, next to its copies under other keys.
    pub(super) fn write_secret(
        &mut self,
        user: &UserId,
        key_id: &str,
        recovery: &RecoverySecret,
        name: &str,
        text: &str,
    ) -> Result<()> {
        let description = self.description(user, key_id)?.ok_or_else(disabled)?;
        let vault = self.open_key(key_id, &description, recovery)?;
        let mut copies = self.copies(user, name);
        copies.insert(vault.id.clone(), vault.encrypt(name, text.as_bytes()));
        self.set_global_account_data(user, name, Some(json!({ "encrypted": copies })));
        Ok(())
    }

    /// Test control: the server shows key backup version `version` with
    /// another public key.
    pub(super) fn swap_backup_key(&mut self, user: &UserId, version: &str) -> Result<()> {
        let n = self.next();
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        let number: Option<u64> = version.parse().ok();
        let backup = number
            .and_then(|number| account.key_backups.versions.get_mut(&number))
            .ok_or_else(no_such_backup)?;
        backup.public_key = backup_public_key(&b64(&digest(&[b"swapped backup key", &n.to_le_bytes()])));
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

    /// The client of `device` starts: it uploads to the key backup version
    /// whose key it holds from now on, also when another one took over from
    /// the version it uploaded to before.
    pub(super) fn resume_key_uploads(&mut self, user: &UserId, device: &DeviceId) {
        let device = self
            .accounts
            .get_mut(user)
            .and_then(|account| account.devices.get_mut(device));
        if let Some(device) = device {
            device.uploading = device.backup_key.as_ref().map(|held| held.version);
        }
    }

    /// `device` uploads the sessions it holds and does not count as backed
    /// up, as the real client does after each sync, to the version it
    /// uploads to. A copy from an earlier message index replaces the one
    /// there. The server takes uploads only for the current version: for
    /// another the device stops uploading and counts nothing as backed up,
    /// as the real client does. While a key rotation pauses the device, only
    /// the version it started since takes any.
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
        if !uploader.takes_uploads(version) {
            return Upload::HeldBack;
        }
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
        if !self.own_device(user, device)?.stand.synced {
            return Err(not_synced());
        }
        let restored = self.take_room_keys(user, device, version)?;
        let count = u64::try_from(restored.len()).unwrap_or(u64::MAX);
        self.own_device_mut(user, device)?.backed_up.extend(restored);
        Ok(count)
    }

    /// The same with the keys that secret storage holds under those that
    /// `secret` opens. The sessions do not count as backed up.
    pub(super) fn restore_room_keys_with(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        secret: &RecoverySecret,
    ) -> Result<u64> {
        let account = self.accounts.get(user).ok_or_else(unknown_token)?;
        let (current, _) = account.key_backups.current().ok_or_else(no_backup)?;
        let stored = self.stored_backup_keys(user, secret)?;
        let versions = &self.accounts[user].key_backups.versions;
        let is_stored = |kept: &KeyBackup| stored.contains(&kept.public_key);
        let version = (current.saturating_sub(EARLIER_KEY_BACKUPS)..=current)
            .rev()
            .find(|version| versions.get(version).is_some_and(is_stored))
            .ok_or_else(stored_key_missing)?;
        if !self.own_device(user, device)?.stand.synced {
            return Err(not_synced());
        }
        let restored = self.take_room_keys(user, device, version)?;
        Ok(u64::try_from(restored.len()).unwrap_or(u64::MAX))
    }

    /// The public keys of the key backups whose private keys `secret` opens in
    /// secret storage.
    fn stored_backup_keys(&self, user: &UserId, secret: &RecoverySecret) -> Result<Vec<String>> {
        let copies = self.copies(user, BACKUP);
        let mut stored = Vec::new();
        for key_id in copies.keys() {
            let vault = self.opened_by(user, std::slice::from_ref(key_id), secret)?;
            let text = vault.and_then(|vault| vault.decrypt(BACKUP, &copies).ok()?);
            stored.extend(text.map(|text| backup_public_key(&String::from_utf8_lossy(&text))));
        }
        Ok(stored)
    }

    pub(super) fn opens_key_backup(&self, user: &UserId, version: &str, secret: &RecoverySecret) -> Result<bool> {
        let stored = self.stored_backup_keys(user, secret)?;
        let versions = &self.account(user)?.key_backups.versions;
        let kept = version.parse().ok().and_then(|number: u64| versions.get(&number));
        Ok(kept.is_some_and(|kept| stored.contains(&kept.public_key)))
    }

    /// Gives `device` the sessions of key backup version `version` that it
    /// lacks or has only from a later message index, in the rooms it knows
    /// from its syncs. They do not count as seen used. Answers them, with
    /// the first message index of each.
    fn take_room_keys(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        version: u64,
    ) -> Result<Vec<((RoomId, usize), u32)>> {
        let account = self.accounts.get(user).ok_or_else(unknown_token)?;
        let known = &account.devices.get(device).ok_or_else(unknown_token)?.known_rooms;
        let copies: Vec<((RoomId, usize), u32)> = account.key_backups.versions[&version]
            .room_keys
            .iter()
            .filter(|((room, _), _)| known.contains(room))
            .map(|(session, first)| (session.clone(), *first))
            .collect();
        let holder = (user.clone(), device.clone());
        let mut taken = Vec::new();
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
                    self.tell_of_keys(&holder, &room, [position]);
                    taken.push(((room, position), first));
                }
            }
        }
        Ok(taken)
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
            .ok_or_else(no_such_backup)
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

    pub(super) fn is_backed_up(&self, user: &UserId, version: &str, room: &RoomId, event: &EventId) -> Result<bool> {
        let backups = &self.account(user)?.key_backups;
        let Some(backup) = version
            .parse()
            .ok()
            .and_then(|number: u64| backups.versions.get(&number))
        else {
            return Ok(false);
        };
        let (_, megolm) = self.megolm_of(user, room, event)?;
        let first = backup.room_keys.get(&(room.clone(), megolm.session));
        Ok(first.is_some_and(|first| *first <= megolm.index))
    }

    pub(super) fn app_secret(&self, user: &UserId, secret: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        check_secret_name(name)?;
        // As in a recovery, not only the default key.
        let (keys, copies) = self.readers(user, name);
        let vault = self.open_first(user, &keys, secret)?;
        Ok(vault.decrypt(name, &copies)?.map(SecretBytes::new))
    }

    pub(super) fn set_app_secret(
        &mut self,
        user: &UserId,
        device: &DeviceId,
        secret: &RecoverySecret,
        name: &str,
        value: &SecretBytes,
    ) -> Result<()> {
        check_app_secret(name, value)?;
        self.check_reset_since_pause(user, device)?;
        let vault = self.open_default(user, secret)?;
        let mut names = self.app_secret_names(user);
        if !names.iter().any(|listed| listed == name) {
            names.push(name.to_owned());
            names.sort();
            self.put(user, SECRET_NAMES_EVENT_TYPE, json!({ "names": names }))?;
        }
        self.store(user, &vault, name, value.expose())
    }

    pub(super) fn master_secret(
        &self,
        user: &UserId,
        device: &DeviceId,
        secret: &RecoverySecret,
    ) -> Result<Option<SecretBytes>> {
        let (keys, copies) = self.readers(user, MASTER);
        let vault = self.open_first(user, &keys, secret)?;
        let Some(value) = vault.decrypt(MASTER, &copies)? else {
            return Ok(None);
        };
        let key = str::from_utf8(&value).unwrap_or_default();
        let current = self.master_key(user);
        let is_current = current.is_some_and(|master_key| is_private_key_of(&master_key, MASTER, key));
        if !is_current || self.shows_replaced(user, device) {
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
        assert_eq!(decode_recovery_key(&text.replace(' ', "\n")).unwrap(), [42; 32]);
        // One character more or less, or another one, breaks it.
        for typo in [format!("{text}A"), text[1..].to_owned(), text.replacen('E', "F", 1)] {
            let err = decode_recovery_key(&typo).unwrap_err();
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
