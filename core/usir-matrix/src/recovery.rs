// SPDX-License-Identifier: AGPL-3.0-only

//! Secret storage (Matrix `m.secret_storage`) and recovery: the secret
//! storage methods of [`usir_types::CryptoGateway`].
//!
//! The account data is read and written here rather than through
//! matrix-sdk's `SecretStore`, for three reasons:
//! - each key description is fetched once and checked before anything is
//!   derived from the secret, while `SecretStorage::open_secret_store`
//!   fetches it again itself: a server could pass a check of ours and then
//!   hand the SDK a huge iteration count;
//! - a secret is written with its copy under one key only, where the SDK's
//!   `put_secret` keeps the copies under every other key;
//! - a recovery key the caller already has can become a new secret storage
//!   key, while the SDK makes only random ones.
//!
//! The cryptography is the SDK's `SecretStorageKey`: PBKDF2, the check value
//! of a key description, AES-CTR and HMAC-SHA-256. PBKDF2 runs on Tokio's
//! blocking threads.
//!
//! Restoring keys goes through the SDK's import of a secrets bundle (the one
//! of logging in with a QR code), which trusts what it is given, so the keys
//! are first compared with the account's current public keys on the server.
//! Whenever this device takes private cross-signing keys, it forgets which of
//! the account's devices it trusted by itself, and takes no backup key from
//! them meanwhile ([`Recovery::take_keys`]).
//!
//! Every multi-step change can be repeated after a failure at any step: a
//! secret first gets its copy under the new key next to the old ones, then
//! the new key becomes the default, and only then are the descriptions of
//! the keys that nothing else uses emptied and the old copies removed. A key
//! rotation (C7 `identity.md`) works the other way round, as no old value may
//! be under the new key; its steps are in [`crate::rotation`].
//!
//! The room keys of the key backup come back through the SDK's download of
//! one room's keys, which imports them as backed up in the version they
//! came from ([`Recovery::restore_room_keys`]). It has only the key that this
//! device goes on with, so with any other they are read here
//! ([`Recovery::restore_room_keys_with`]).

use std::collections::BTreeSet;
use std::slice;
use std::time::Duration;

use futures::lock::Mutex as AsyncMutex;
use futures::{FutureExt, StreamExt};
use matrix_sdk::Client;
use matrix_sdk::HttpError;
use matrix_sdk::encryption::BundleImportError;
use matrix_sdk::encryption::backups::futures::SteadyStateError;
use matrix_sdk::encryption::identities::ManualVerifyError;
use matrix_sdk::ruma::api::client::backup::{get_backup_info, get_latest_backup_info};
use matrix_sdk::ruma::api::client::keys::get_keys;
use matrix_sdk::ruma::api::error::ErrorKind as RumaErrorKind;
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::events::secret_storage::key::{
    SecretStorageEncryptionAlgorithm, SecretStorageKeyEventContent, SecretStorageV1AesHmacSha2Properties,
};
use matrix_sdk::ruma::events::{EventContentFromType, GlobalAccountDataEventType};
use matrix_sdk::ruma::serde::{Base64, Raw};
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};
use matrix_sdk_base::crypto::olm::PrivateCrossSigningIdentity;
use matrix_sdk_base::crypto::secret_storage::{AesHmacSha2EncryptedData, DecodeError, SecretStorageKey};
use matrix_sdk_base::crypto::store::DynCryptoStore;
use matrix_sdk_base::crypto::store::types::BackupDecryptionKey;
use matrix_sdk_base::crypto::types::{
    BackupSecrets, CrossSigningSecrets, MegolmBackupV1Curve25519AesSha2Secrets, RoomKeyBackupInfo, SecretsBundle,
};
use matrix_sdk_base::crypto::{LocalTrust, OwnUserIdentityData, UserIdentityData};
use matrix_sdk_base::{BaseClient, EncryptionState};
use serde_json::{Map, Value, json};
use usir_types::clock::timeout;
use usir_types::crypto::{
    CrossSigningKeys, EARLIER_KEY_BACKUPS, KeyBackupKey, KeyDerivation, OwnCrossSigning, PrivateKeys,
    RECOVERY_NOTE_EVENT_TYPE, RecoveryKey, RecoveryKeyCheck, RecoveryNote, RecoveryOutcome, RecoverySecret,
    RecoveryState, SECRET_NAMES_EVENT_TYPE, Tried, is_secret_name,
};
use usir_types::error::codes as client_codes;
use usir_types::key_rotation::KEY_ROTATION_SECRET;
use usir_types::matrix::codes;
use usir_types::{Clock, ErrorKind, MasterKey, Result, SecretBytes, UsirError};
use zeroize::Zeroizing;

use crate::error::{http_error, sdk, stores_error};
use crate::held::{self, HeldIdentities};
use crate::key_rules::{master_key_of, vouches_for};
use crate::pause::{self, RotationPause};
use crate::reset::PendingReset;
use crate::room_keys;
use crate::rotation::SessionIds;
use crate::stores::HandedOut;

/// The only encryption algorithm of secret storage keys.
const ALGORITHM: &str = "m.secret_storage.v1.aes-hmac-sha2";
/// The passphrase keys the app opens (C7 `identity.md`): PBKDF2 with
/// HMAC-SHA-512, at most 1000000 iterations, 256 bits, a salt of at most
/// 256 bytes. The SDK sets keys up with 500000 iterations and a salt of 32
/// characters, which a unit test below checks.
const PBKDF2: &str = "m.pbkdf2";
const MAX_PBKDF2_ITERATIONS: u64 = 1_000_000;
const PBKDF2_BITS: u64 = 256;
const MAX_SALT_BYTES: usize = 256;
/// The lengths of the check value of a key.
const IV_BYTES: usize = 16;
const MAC_BYTES: usize = 32;

const DEFAULT_KEY: &str = "m.secret_storage.default_key";
pub(crate) const KEY_PREFIX: &str = "m.secret_storage.key.";
const MASTER: &str = "m.cross_signing.master";
const SELF_SIGNING: &str = "m.cross_signing.self_signing";
const USER_SIGNING: &str = "m.cross_signing.user_signing";
const CROSS_SIGNING: [&str; 3] = [MASTER, SELF_SIGNING, USER_SIGNING];
pub(crate) const BACKUP: &str = "m.megolm_backup.v1";
/// The largest value of one of the app's own secrets.
const MAX_SECRET_BYTES: usize = 64 * 1024;

/// Secrets by name with their values, for storing under a key.
type Values = Vec<(String, Zeroizing<Vec<u8>>)>;

/// The server's current key backup version (`GET /room_keys/version`).
pub(crate) struct CurrentBackup {
    pub(crate) version: String,
    pub(crate) info: RoomKeyBackupInfo,
    /// How many room keys it holds.
    count: u64,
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

pub(crate) fn incomplete(what: &str) -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::RECOVERY_INCOMPLETE,
        format!("secret storage has no readable {what} under the default key"),
    )
}

pub(crate) fn keys_missing() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::CROSS_SIGNING_KEYS_MISSING,
        "this device does not hold the account's current private cross-signing keys",
    )
}

pub(crate) fn mismatch() -> UsirError {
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

pub(crate) fn backup_key_missing() -> UsirError {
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

/// As [`backup_key_missing`], for a restore with the key that secret storage
/// has.
fn stored_key_missing() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        codes::BACKUP_KEY_MISSING,
        "the secret opens no key of a recent key backup version the server still has",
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

pub(crate) fn not_synced() -> UsirError {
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

/// How many upload rounds [`Recovery::wait_for_upload`] waits for: room keys
/// that arrive during one need the next.
const UPLOAD_ROUNDS: usize = 3;

/// How long a pause waits for the upload that is under way when it begins, and
/// a new version of the key backup for its first one.
const UPLOAD_WAIT: Duration = Duration::from_secs(10);

/// Waits until `upload` ends, however it does, and at most [`UPLOAD_WAIT`] on
/// `clock`: a server that never answers must not hold up what comes next. What
/// is left then goes on by itself.
async fn let_it_end(upload: impl Future, clock: Option<&dyn Clock>) {
    match clock {
        Some(clock) => drop(timeout(clock, UPLOAD_WAIT, upload).await),
        None => drop(upload.await),
    }
}

/// The server answered 404 `M_NOT_FOUND`: there is no such version.
pub(crate) fn not_found(err: &HttpError) -> bool {
    err.client_api_error_kind() == Some(&RumaErrorKind::NotFound)
}

/// As [`stores_error`] has it.
pub(crate) fn store_error(step: &str, err: impl std::error::Error + 'static) -> UsirError {
    stores_error(step, &err)
}

/// Runs `f`, which derives a key, on a blocking thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| store_error("derive the secret storage key", e))
}

// -- account data -------------------------------------------------------------

pub(crate) async fn get(client: &Client, event_type: &str) -> Result<Option<Value>> {
    let raw = client
        .account()
        .fetch_account_data(GlobalAccountDataEventType::from(event_type))
        .await
        .map_err(|e| sdk("read account data", e))?;
    raw.map(|raw| {
        serde_json::from_str(raw.json().get())
            .map_err(|_| UsirError::internal("the server sent account data that cannot be read"))
    })
    .transpose()
}

pub(crate) async fn put(client: &Client, event_type: &str, content: &Value) -> Result<()> {
    let raw = serde_json::value::to_raw_value(content).map_err(|e| store_error("write account data", e))?;
    client
        .account()
        .set_account_data_raw(GlobalAccountDataEventType::from(event_type), Raw::from_json(raw))
        .await
        .map_err(|e| sdk("write account data", e))?;
    Ok(())
}

/// What [`set_note`] wrote last, if it can be read.
pub(crate) async fn note(client: &Client) -> Result<Option<RecoveryNote>> {
    let noted = get(client, RECOVERY_NOTE_EVENT_TYPE).await?;
    Ok(noted.and_then(|note| serde_json::from_value(note).ok()))
}

pub(crate) async fn set_note(client: &Client, note: &RecoveryNote) -> Result<()> {
    put(client, RECOVERY_NOTE_EVENT_TYPE, &json!(note)).await
}

pub(crate) async fn default_key_id(client: &Client) -> Result<Option<String>> {
    Ok(get(client, DEFAULT_KEY)
        .await?
        .and_then(|content| content.get("key").and_then(Value::as_str).map(str::to_owned)))
}

async fn set_default_key(client: &Client, key_id: &str) -> Result<()> {
    put(client, DEFAULT_KEY, &json!({ "key": key_id })).await
}

/// The description of key `key_id`, checked; `None` when there is none or
/// it was emptied.
async fn description(client: &Client, key_id: &str) -> Result<Option<SecretStorageKeyEventContent>> {
    let Some(content) = get(client, &format!("{KEY_PREFIX}{key_id}")).await? else {
        return Ok(None);
    };
    if content.as_object().is_some_and(Map::is_empty) {
        return Ok(None);
    }
    read_description(key_id, &content).map(Some)
}

/// The description `content` of key `key_id`, checked.
fn read_description(key_id: &str, content: &Value) -> Result<SecretStorageKeyEventContent> {
    check_description(content)?;
    let raw = serde_json::value::to_raw_value(content).map_err(|e| store_error("read a key description", e))?;
    SecretStorageKeyEventContent::from_parts(&format!("{KEY_PREFIX}{key_id}"), &raw).map_err(|_| rejected("format"))
}

/// Refuses a description with parameters the app does not open, before the
/// SDK derives anything from a secret with them.
fn check_description(content: &Value) -> Result<()> {
    let object = content.as_object().ok_or_else(|| rejected("format"))?;
    if object.get("algorithm").and_then(Value::as_str) != Some(ALGORITHM) {
        return Err(rejected("algorithm"));
    }
    // Without its check value a description takes any secret.
    if !(object.get("iv").is_some_and(Value::is_string) && object.get("mac").is_some_and(Value::is_string)) {
        return Err(rejected("check value"));
    }
    let Some(passphrase) = object.get("passphrase") else {
        return Ok(());
    };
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
    match passphrase.get("salt").and_then(Value::as_str) {
        Some(salt) if salt.len() <= MAX_SALT_BYTES => Ok(()),
        _ => Err(rejected("salt")),
    }
}

/// The copies of secret `name`, by the ID of the key each is encrypted
/// with; empty when there is none.
pub(crate) async fn copies(client: &Client, name: &str) -> Result<Map<String, Value>> {
    Ok(get(client, name)
        .await?
        .and_then(|content| content.get("encrypted").and_then(Value::as_object).cloned())
        .unwrap_or_default())
}

pub(crate) async fn put_copies(client: &Client, name: &str, copies: Map<String, Value>) -> Result<()> {
    put(client, name, &json!({ "encrypted": copies })).await
}

/// The names of the app's own secrets as `org.usir.secret_names` lists
/// them, without names that are not the app's.
async fn app_secret_names(client: &Client) -> Result<Vec<String>> {
    let listed = get(client, SECRET_NAMES_EVENT_TYPE)
        .await?
        .and_then(|content| content.get("names").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    let names: BTreeSet<String> = listed
        .iter()
        .filter_map(Value::as_str)
        .filter(|name| is_secret_name(name))
        .map(str::to_owned)
        .collect();
    Ok(names.into_iter().collect())
}

/// Every secret a change of the default key re-encrypts.
pub(crate) async fn all_secret_names(client: &Client) -> Result<Vec<String>> {
    let mut names: Vec<String> = CROSS_SIGNING.iter().map(|name| (*name).to_owned()).collect();
    names.push(BACKUP.to_owned());
    names.extend(app_secret_names(client).await?);
    Ok(names)
}

/// The default key first, then the keys that the copies of `names` are
/// under, each once.
async fn candidates(client: &Client, names: &[&str]) -> Result<Vec<String>> {
    let mut ids: Vec<String> = default_key_id(client).await?.into_iter().collect();
    for name in names {
        for key_id in copies(client, name).await?.keys() {
            if !ids.contains(key_id) {
                ids.push(key_id.clone());
            }
        }
    }
    Ok(ids)
}

/// The copies of secret `name`, with the keys to try on them: those that they
/// are under, the default key first, and the default key last when none is
/// under it. So a secret that opens the default key as well as another one
/// reads what is under the other.
pub(crate) async fn readers(client: &Client, name: &str) -> Result<(Vec<String>, Map<String, Value>)> {
    let copies = copies(client, name).await?;
    let mut keys: Vec<String> = copies.keys().cloned().collect();
    if let Some(default) = default_key_id(client).await? {
        match keys.iter().position(|key_id| *key_id == default) {
            Some(position) => keys[..=position].rotate_right(1),
            None => keys.push(default),
        }
    }
    Ok((keys, copies))
}

/// Whether to try the next key after `error`: the secret does not open the
/// key, or the app does not open keys like it.
fn try_next(error: &UsirError) -> bool {
    error.code == codes::RECOVERY_SECRET_WRONG || error.code == codes::RECOVERY_PARAMS_REJECTED
}

/// A name of the app's secrets and a value it may have: UTF-8 text of at
/// most 64 KiB, as Matrix secrets are text.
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

// -- keys -----------------------------------------------------------------------

/// An opened secret storage key.
pub(crate) struct Vault {
    key: SecretStorageKey,
}

impl Vault {
    pub(crate) fn id(&self) -> &str {
        self.key.key_id()
    }

    /// The key itself, which opens the same without a derivation.
    fn recovery_key(&self) -> RecoveryKey {
        RecoveryKey::new(self.key.to_base58())
    }

    /// The description of the key, as it is stored. Only of a new key: one that
    /// a remembered recovery key opened lacks what makes it from a passphrase,
    /// and would take the way in from the account if it were stored.
    pub(crate) fn description(&self) -> Result<Value> {
        as_stored(self.key.event_content())
    }

    pub(crate) fn encrypt(&self, name: &str, value: &[u8]) -> Result<Value> {
        let data = self.key.encrypt(value.to_vec(), &SecretName::from(name));
        serde_json::to_value(&data).map_err(|e| store_error("encrypt a secret", e))
    }

    /// The value of secret `name` from its copy under this key in `copies`;
    /// `None` when there is no copy under it.
    pub(crate) fn decrypt(&self, name: &str, copies: &Map<String, Value>) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let Some(copy) = copies.get(self.id()) else {
            return Ok(None);
        };
        let data: AesHmacSha2EncryptedData = serde_json::from_value(copy.clone()).map_err(|_| incomplete(name))?;
        let value = self
            .key
            .decrypt(&data, &SecretName::from(name))
            .map_err(|_| incomplete(name))?;
        Ok(Some(Zeroizing::new(value)))
    }

    /// Writes `value` as the only copy of secret `name`.
    async fn store(&self, client: &Client, name: &str, value: &[u8]) -> Result<()> {
        let mut only = Map::new();
        only.insert(self.id().to_owned(), self.encrypt(name, value)?);
        put_copies(client, name, only).await
    }
}

/// The description `content` of a key, as it is stored.
fn as_stored(content: &SecretStorageKeyEventContent) -> Result<Value> {
    serde_json::to_value(content).map_err(|e| store_error("describe the key", e))
}

fn decode_error(err: &DecodeError, typed_key: bool) -> UsirError {
    match err {
        DecodeError::Mac(_) => wrong(),
        DecodeError::Prefix(..) | DecodeError::Parity(..) | DecodeError::Base58(_) | DecodeError::KeyLength(..) => {
            if typed_key {
                malformed()
            } else {
                wrong()
            }
        }
        _ => rejected("check value"),
    }
}

/// Opens the key of the checked `content` with `secret`.
async fn open_key(content: SecretStorageKeyEventContent, secret: &RecoverySecret) -> Result<Vault> {
    let passphrase = match secret {
        RecoverySecret::Passphrase(passphrase) => passphrase,
        RecoverySecret::Key(key) => return open_with_key(content, key),
    };
    if content.passphrase.is_none() {
        return Err(wrong());
    }
    let tried_on = as_stored(&content)?.to_string();
    match passphrase.tried(&tried_on) {
        Some(Tried::Opens(key)) => return open_with_key(content, &key),
        Some(Tried::Wrong) => return Err(wrong()),
        None => {}
    }
    let input = Zeroizing::new(passphrase.expose().to_owned());
    let opened = blocking(move || SecretStorageKey::from_account_data(&input, content)).await?;
    match opened.map_err(|e| decode_error(&e, false)) {
        Ok(key) => {
            let vault = Vault { key };
            passphrase.remember(tried_on, Tried::Opens(vault.recovery_key()));
            Ok(vault)
        }
        Err(error) => {
            if error.code == codes::RECOVERY_SECRET_WRONG {
                passphrase.remember(tried_on, Tried::Wrong);
            }
            Err(error)
        }
    }
}

/// Opens the key of the checked `content` with `key`, which is it: nothing is
/// derived.
fn open_with_key(mut content: SecretStorageKeyEventContent, key: &RecoveryKey) -> Result<Vault> {
    content.passphrase = None;
    let key = SecretStorageKey::from_account_data(key.expose(), content).map_err(|e| decode_error(&e, true))?;
    Ok(Vault { key })
}

/// By what a device knows the key of `content` again. `None` when its check
/// value has not the length of one, so that nothing opens it.
fn check_of(content: &SecretStorageKeyEventContent) -> Option<RecoveryKeyCheck> {
    let SecretStorageEncryptionAlgorithm::V1AesHmacSha2(properties) = &content.algorithm else {
        return None;
    };
    let (iv, mac) = (properties.iv.as_ref()?, properties.mac.as_ref()?);
    if (iv.as_bytes().len(), mac.as_bytes().len()) != (IV_BYTES, MAC_BYTES) {
        return None;
    }
    let derivation = content.passphrase.as_ref().map(|passphrase| KeyDerivation {
        salt: passphrase.salt.clone(),
        iterations: passphrase.iterations.into(),
    });
    Some(RecoveryKeyCheck {
        iv: iv.encode(),
        mac: mac.encode(),
        passphrase: derivation,
    })
}

/// Whether `secret` opens the key that `check` is of.
pub(crate) async fn opens(secret: &RecoverySecret, check: &RecoveryKeyCheck) -> Result<bool> {
    let mut content = json!({ "algorithm": ALGORITHM, "iv": check.iv, "mac": check.mac });
    if let Some(KeyDerivation { salt, iterations }) = &check.passphrase {
        content["passphrase"] = json!({ "algorithm": PBKDF2, "salt": salt, "iterations": iterations });
    }
    let opened = match read_description("", &content) {
        Ok(content) => open_key(content, secret).await,
        Err(error) => Err(error),
    };
    match opened {
        Ok(_) => Ok(true),
        Err(error) if try_next(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

/// By what to know `secret` again later: a key that it is remembered to open,
/// or else a new one that is stored nowhere.
pub(crate) async fn check_for(secret: &RecoverySecret) -> Result<RecoveryKeyCheck> {
    let known = match secret {
        RecoverySecret::Passphrase(passphrase) => passphrase.opened(),
        RecoverySecret::Key(_) => None,
    };
    let content = match known {
        Some(known) => {
            let known = serde_json::from_str(&known).map_err(|e| store_error("read a key description", e))?;
            read_description("", &known)?
        }
        None => make_key(secret).await?.key.event_content().clone(),
    };
    check_of(&content).ok_or_else(|| rejected("check value"))
}

/// The first of the keys `candidates` that `secret` opens. Otherwise the
/// error of the first key with a description, or `disabled` when none has
/// one; other errors than [`try_next`] ones end the search.
pub(crate) async fn open_first(client: &Client, candidates: &[String], secret: &RecoverySecret) -> Result<Vault> {
    let mut first_error = None;
    for key_id in candidates {
        let opened = match description(client, key_id).await {
            Ok(Some(content)) => open_key(content, secret).await,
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

/// Like [`open_first`], with `None` when no key opens.
pub(crate) async fn opened_by(
    client: &Client,
    candidates: &[String],
    secret: &RecoverySecret,
) -> Result<Option<Vault>> {
    match open_first(client, candidates, secret).await {
        Ok(vault) => Ok(Some(vault)),
        Err(e) if try_next(&e) || e.code == codes::RECOVERY_DISABLED => Ok(None),
        Err(e) => Err(e),
    }
}

/// A new key made from `secret`, which the account does not have yet.
async fn make_key(secret: &RecoverySecret) -> Result<Vault> {
    let key = match secret {
        RecoverySecret::Passphrase(passphrase) => {
            let input = Zeroizing::new(passphrase.expose().to_owned());
            blocking(move || SecretStorageKey::new_from_passphrase(&input)).await?
        }
        RecoverySecret::Key(key) => key_from_recovery_key(key.expose())?,
    };
    let vault = Vault { key };
    if let RecoverySecret::Passphrase(passphrase) = secret {
        passphrase.remember(vault.description()?.to_string(), Tried::Opens(vault.recovery_key()));
    }
    Ok(vault)
}

/// A new key made from `secret`, with its description uploaded; not yet the
/// default.
pub(crate) async fn create_key(client: &Client, secret: &RecoverySecret) -> Result<Vault> {
    let vault = make_key(secret).await?;
    put(client, &format!("{KEY_PREFIX}{}", vault.id()), &vault.description()?).await?;
    Ok(vault)
}

/// A new secret storage key that is `recovery_key`, with a new random ID.
fn key_from_recovery_key(recovery_key: &str) -> Result<SecretStorageKey> {
    let properties =
        |iv, mac| SecretStorageEncryptionAlgorithm::V1AesHmacSha2(SecretStorageV1AesHmacSha2Properties::new(iv, mac));
    // A random ID, made the SDK's way.
    let key_id = SecretStorageKey::new().key_id().to_owned();
    // Without a check value the SDK only decodes the key.
    let bare = SecretStorageKeyEventContent::new(key_id.clone(), properties(None, None));
    let unchecked = SecretStorageKey::from_account_data(recovery_key, bare).map_err(|e| decode_error(&e, true))?;
    // The check value (Matrix spec, `m.secret_storage.v1.aes-hmac-sha2`):
    // 32 zero bytes encrypted under the empty name.
    let check = unchecked.encrypt(vec![0; 32], &SecretName::from(""));
    let content = SecretStorageKeyEventContent::new(
        key_id,
        properties(
            Some(Base64::new(check.iv.to_vec())),
            Some(Base64::new(check.mac.to_vec())),
        ),
    );
    // The SDK checks the value against the key.
    SecretStorageKey::from_account_data(recovery_key, content).map_err(|e| decode_error(&e, true))
}

/// A new random recovery key, as Matrix shows it to people: base58 in groups
/// of four characters. What the client's own function gives, without a
/// client: the app shows a key to the user before anything is set up with it.
pub fn generate_recovery_key() -> Zeroizing<String> {
    Zeroizing::new(SecretStorageKey::new().to_base58())
}

/// Whether `text` is a recovery key: base58, white space aside, with the
/// prefix and the parity of one.
pub(crate) fn is_recovery_key(text: &str) -> bool {
    let nothing = SecretStorageV1AesHmacSha2Properties::new(None, None);
    let algorithm = SecretStorageEncryptionAlgorithm::V1AesHmacSha2(nothing);
    // Without a check value the SDK only decodes the key.
    let content = SecretStorageKeyEventContent::new(String::new(), algorithm);
    SecretStorageKey::from_account_data(text, content).is_ok()
}

// -- the operations -------------------------------------------------------------

/// Has matrix-sdk store the keys of `bundle` without a check, and back up to
/// the version of its backup key, if there is one and the server has it.
async fn import(client: &Client, bundle: &SecretsBundle) -> Result<()> {
    client
        .encryption()
        .import_secrets_bundle(bundle)
        .await
        .map_err(|e| match e {
            BundleImportError::DeviceKeys(e) => sdk("publish the imported keys", e),
            e @ BundleImportError::SecretImport(_) => store_error("import the keys", e),
        })
}

/// Whether `private` holds the three private keys of `public`.
async fn belongs_to(private: &PrivateCrossSigningIdentity, public: &OwnUserIdentityData) -> bool {
    private.master_public_key().await.as_ref() == Some(public.master_key())
        && private.self_signing_public_key().await.as_ref() == Some(public.self_signing_key())
        && private.user_signing_public_key().await.as_ref() == Some(public.user_signing_key())
}

/// The master key of `private`; `None` unless it has all three private keys.
async fn master_key_if_complete(private: &PrivateCrossSigningIdentity) -> Option<MasterKey> {
    if !private.status().await.is_complete() {
        return None;
    }
    let key = private.master_public_key().await?.get_first_key()?;
    Some(MasterKey::new(key.to_base64()))
}

/// The three private keys (master, self-signing, user-signing) of `private`
/// as secret storage holds them.
async fn private_texts(private: &PrivateCrossSigningIdentity) -> Option<Vec<Zeroizing<String>>> {
    let mut keys = Vec::with_capacity(3);
    for name in [
        SecretName::CrossSigningMasterKey,
        SecretName::CrossSigningSelfSigningKey,
        SecretName::CrossSigningUserSigningKey,
    ] {
        keys.push(Zeroizing::new(private.export_secret(&name).await?));
    }
    Some(keys)
}

/// The text of a secret; `None` when it is not UTF-8.
fn text(secret: &[u8]) -> Option<Zeroizing<String>> {
    let text = std::str::from_utf8(secret).ok()?;
    Some(Zeroizing::new(text.to_owned()))
}

/// The three private cross-signing keys that this device holds, those of the
/// account's current identity on the server.
pub(crate) struct HeldKeys {
    /// The identity they were compared with. The account's can be another one
    /// at any moment, so whatever else must fit the keys is compared with
    /// this one.
    public: OwnUserIdentityData,
    /// Master, self-signing, user-signing.
    private: Vec<Zeroizing<String>>,
}

impl HeldKeys {
    /// Whether `master_key` is theirs.
    fn have_master_key(&self, master_key: &MasterKey) -> bool {
        let key = self.public.master_key().get_first_key();
        key.is_some_and(|key| key.to_base64() == master_key.as_str())
    }
}

/// Secret storage of the logged-in account.
pub(crate) struct Recovery<'a> {
    pub(crate) client: &'a Client,
    /// The way to matrix-sdk's crypto machine, for what the client has no
    /// method for.
    pub(crate) base: &'a BaseClient,
    pub(crate) store: &'a DynCryptoStore,
    /// What `store` says is backed up is reset through this.
    pub(crate) handed_out: &'a HandedOut,
    pub(crate) pause: &'a RotationPause,
    pub(crate) held: &'a HeldIdentities,
    pub(crate) user: OwnedUserId,
}

impl Recovery<'_> {
    /// Fails while a key rotation pauses this device.
    fn check_not_paused(&self) -> Result<()> {
        if self.pause.is_paused() {
            return Err(pause::under_way());
        }
        Ok(())
    }

    /// While a key rotation pauses this device, fails until a reset of
    /// cross-signing that this device started since the pause began is done:
    /// until then matrix-sdk trusts, and hands a new backup key to, the
    /// devices that the old self-signing key signed. Done means that the
    /// account's master key is the one made for the reset and that this
    /// device holds its private keys. Any less a server can feign: it can
    /// show a master key of its own or of someone else, and have an old
    /// phone that is still trusted here hand over the private keys.
    async fn check_reset_since_pause(&self) -> Result<()> {
        if !self.pause.is_paused() {
            return Ok(());
        }
        let held = self.held_cross_signing_keys().await?;
        let of_the_reset = self.pause.reset_master_key();
        if of_the_reset.is_some_and(|made| held.is_some_and(|held| held.have_master_key(&made))) {
            return Ok(());
        }
        Err(pause::under_way())
    }

    /// The default key, then every key that a secret has a copy under, the
    /// transition secret of a key rotation among them.
    pub(crate) async fn all_keys(&self) -> Result<Vec<String>> {
        let mut names = all_secret_names(self.client).await?;
        names.push(KEY_ROTATION_SECRET.to_owned());
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        candidates(self.client, &names).await
    }

    /// The default key, opened with `secret`.
    pub(crate) async fn open_default(&self, secret: &RecoverySecret) -> Result<Vault> {
        let key_id = default_key_id(self.client).await?.ok_or_else(disabled)?;
        let content = description(self.client, &key_id).await?.ok_or_else(disabled)?;
        open_key(content, secret).await
    }

    /// The account's public cross-signing keys, as this device last fetched
    /// them.
    pub(crate) async fn own_public_keys(&self) -> Result<Option<OwnUserIdentityData>> {
        let identity = self
            .store
            .get_user_identity(&self.user)
            .await
            .map_err(|e| store_error("read own identity", e))?;
        Ok(match identity {
            Some(UserIdentityData::Own(public)) => Some(public),
            _ => None,
        })
    }

    /// The account's master key, as this device last fetched it.
    pub(crate) async fn master_key(&self) -> Result<Option<MasterKey>> {
        Ok(self
            .own_public_keys()
            .await?
            .and_then(|public| public.master_key().get_first_key())
            .map(|key| MasterKey::new(key.to_base64())))
    }

    /// The private cross-signing keys in this device's store, whoever they
    /// belong to and however many there are.
    async fn own_private_keys(&self) -> Result<Option<PrivateCrossSigningIdentity>> {
        self.store
            .load_identity()
            .await
            .map_err(|e| store_error("read the private cross-signing keys", e))
    }

    /// The account's cross-signing on the server, which has the truth as
    /// another device may have set it up. All of the answer is about one
    /// reading of the account's identity: a sync can bring another one
    /// between two.
    pub(crate) async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        self.fetch_own_identity().await?;
        let public = self.own_public_keys().await?;
        let private = self.own_private_keys().await?;
        let device = match self.client.device_id() {
            Some(device) => self
                .store
                .get_device(&self.user, device)
                .await
                .map_err(|e| store_error("read own device", e))?,
            None => None,
        };
        let has_private_keys = match (&private, &public) {
            (Some(private), Some(public)) => belongs_to(private, public).await,
            _ => false,
        };
        let identity = public.map(UserIdentityData::Own);
        let master_key = identity.as_ref().and_then(master_key_of);
        if let Some(made) = master_key.as_ref().filter(|_| has_private_keys)
            && !held::load(self.store).await?.contains(made)
        {
            // matrix-sdk keeps the identity that this device makes before the
            // server has it, and the server may never have got it.
            let shown = self.shown_master_key().await?;
            if shown.as_ref() != Some(made) {
                return Ok(OwnCrossSigning {
                    master_key: shown,
                    has_private_keys: false,
                    device_signed: false,
                });
            }
            self.held.note(self.store, made).await?;
        }
        Ok(OwnCrossSigning {
            master_key,
            has_private_keys,
            device_signed: device
                .zip(identity)
                .is_some_and(|(device, identity)| vouches_for(&identity, device.as_device_keys())),
        })
    }

    /// Whether the public master key of `private` is the account's current
    /// one, as this device last fetched it.
    async fn is_current_master(&self, private: &PrivateCrossSigningIdentity) -> Result<bool> {
        let Some(public) = self.current_identity().await? else {
            return Ok(false);
        };
        Ok(private.master_public_key().await.as_ref() == Some(public.master_key()))
    }

    /// The master keys of the identities whose private keys this device has
    /// held, the last one at the end ([`crate::held`]).
    async fn held_master_keys(&self) -> Result<Vec<MasterKey>> {
        let mut keys = held::load(self.store).await?;
        if let Some(master_key) = self.stored_master_key().await?
            && !keys.contains(&master_key)
        {
            keys.push(master_key);
        }
        Ok(keys)
    }

    /// The master key of the private cross-signing keys in this device's
    /// store, if they are all there.
    async fn stored_master_key(&self) -> Result<Option<MasterKey>> {
        Ok(match self.own_private_keys().await? {
            Some(private) => master_key_if_complete(&private).await,
            None => None,
        })
    }

    /// Notes the identity whose private keys are in this device's store, for
    /// when matrix-sdk drops them because the server shows another one.
    pub(crate) async fn note_held_identity(&self) -> Result<()> {
        match self.stored_master_key().await? {
            Some(master_key) => self.held.note(self.store, &master_key).await,
            None => Ok(()),
        }
    }

    pub(crate) async fn last_held_master_key(&self) -> Result<Option<MasterKey>> {
        Ok(self.held_master_keys().await?.pop())
    }

    /// The account's identity, as this device last fetched it, unless this
    /// device knows that the account has replaced it: a server that shows it
    /// again would undo the reset.
    pub(crate) async fn current_identity(&self) -> Result<Option<OwnUserIdentityData>> {
        let public = self.own_public_keys().await?;
        let master_key = self.master_key().await?;
        let held = self.held_master_keys().await?;
        let replaced = master_key.is_some_and(|master_key| held::is_replaced(&held, &master_key));
        Ok(public.filter(|_| !replaced))
    }

    /// The account's master key in the answer of the server itself, whatever
    /// matrix-sdk makes of it.
    pub(crate) async fn shown_master_key(&self) -> Result<Option<MasterKey>> {
        let mut request = get_keys::v3::Request::new();
        request.device_keys.insert(self.user.clone(), Vec::new());
        let shown = self
            .client
            .send(request)
            .await
            .map_err(|e| http_error("look at the own identity", &e))?;
        let key = shown.master_keys.get(&self.user);
        let key = key.and_then(|key| key.deserialize().ok()).and_then(|key| {
            let key = key.keys.into_values().next()?;
            Some(MasterKey::new(key.trim_end_matches('=')))
        });
        Ok(key)
    }

    pub(crate) async fn fetch_own_identity(&self) -> Result<()> {
        self.client
            .encryption()
            .request_user_identity(&self.user)
            .await
            .map_err(|e| sdk("query own identity", e))?;
        Ok(())
    }

    /// The account's identity, as this device last fetched it, with its
    /// private keys, if this device holds all three.
    async fn held_identity(&self) -> Result<Option<(OwnUserIdentityData, PrivateCrossSigningIdentity)>> {
        let (Some(public), Some(private)) = (self.own_public_keys().await?, self.own_private_keys().await?) else {
            return Ok(None);
        };
        Ok(belongs_to(&private, &public).await.then_some((public, private)))
    }

    pub(crate) async fn held_master_key(&self) -> Result<Option<MasterKey>> {
        let held = self.held_identity().await?;
        Ok(held.and_then(|(public, _)| master_key_of(&UserIdentityData::Own(public))))
    }

    /// The private cross-signing keys this device holds, if it has all three
    /// and they are the account's current ones on the server.
    pub(crate) async fn held_cross_signing_keys(&self) -> Result<Option<HeldKeys>> {
        self.fetch_own_identity().await?;
        let Some((public, stored)) = self.held_identity().await? else {
            return Ok(None);
        };
        let private = private_texts(&stored).await;
        Ok(private.map(|private| HeldKeys { public, private }))
    }

    /// The three private cross-signing keys under `vault` (master,
    /// self-signing, user-signing), whoever they belong to.
    pub(crate) async fn stored_cross_signing_keys(&self, vault: &Vault) -> Result<Vec<Zeroizing<String>>> {
        let mut keys = Vec::with_capacity(3);
        for name in CROSS_SIGNING {
            let value = vault
                .decrypt(name, &copies(self.client, name).await?)?
                .ok_or_else(|| incomplete(name))?;
            let text = std::str::from_utf8(&value).map_err(|_| incomplete(name))?;
            keys.push(Zeroizing::new(text.to_owned()));
        }
        Ok(keys)
    }

    /// Whether `keys` (master, self-signing, user-signing) are the account's
    /// current ones, as this device last fetched them.
    async fn are_current(&self, keys: &[Zeroizing<String>]) -> Result<bool> {
        Ok(match self.current_identity().await? {
            Some(public) => self.belong_to(keys, &public).await,
            None => false,
        })
    }

    /// Whether `keys` (master, self-signing, user-signing) are the same as
    /// `held`, however they are written.
    pub(crate) async fn are_held(&self, keys: &[Zeroizing<String>], held: &HeldKeys) -> bool {
        self.belong_to(keys, &held.public).await
    }

    /// Whether `keys` (master, self-signing, user-signing) are the private
    /// keys of `public`.
    async fn belong_to(&self, keys: &[Zeroizing<String>], public: &OwnUserIdentityData) -> bool {
        match self.read_private_keys(keys).await {
            Some(private) => belongs_to(&private, public).await,
            None => false,
        }
    }

    /// `keys` (master, self-signing, user-signing), if they are private
    /// keys.
    async fn read_private_keys(&self, keys: &[Zeroizing<String>]) -> Option<PrivateCrossSigningIdentity> {
        let [master, self_signing, user_signing] = keys else {
            return None;
        };
        let private = PrivateCrossSigningIdentity::empty(&self.user);
        let read = private
            .import_secrets_unchecked(Some(master), Some(self_signing), Some(user_signing))
            .await;
        read.is_ok().then_some(private)
    }

    /// The master key of `keys` (master, self-signing, user-signing), if
    /// they are private keys.
    async fn master_key_of(&self, keys: &[Zeroizing<String>]) -> Option<MasterKey> {
        master_key_if_complete(&self.read_private_keys(keys).await?).await
    }

    /// The server's current key backup version; `None` without a key
    /// backup.
    pub(crate) async fn current_backup(&self) -> Result<Option<CurrentBackup>> {
        match self.client.send(get_latest_backup_info::v3::Request::new()).await {
            Ok(response) => {
                let info = response
                    .algorithm
                    .deserialize_as::<RoomKeyBackupInfo>()
                    .map_err(|_| UsirError::internal("the server sent a key backup that cannot be read"))?;
                Ok(Some(CurrentBackup {
                    version: response.version,
                    info,
                    count: response.count.into(),
                }))
            }
            Err(e) if e.client_api_error_kind() == Some(&RumaErrorKind::NotFound) => Ok(None),
            Err(e) => Err(http_error("read the key backup version", &e)),
        }
    }

    /// The backup key this device holds, if it is the key of `current`.
    pub(crate) async fn held_backup_key(&self, current: Option<&CurrentBackup>) -> Result<Option<Zeroizing<String>>> {
        let Some(current) = current else {
            return Ok(None);
        };
        let keys = self
            .store
            .load_backup_keys()
            .await
            .map_err(|e| store_error("read the backup key", e))?;
        Ok(match (keys.decryption_key, keys.backup_version) {
            (Some(key), Some(held)) if held == current.version && key.backup_key_matches(&current.info) => {
                Some(Zeroizing::new(key.to_base64()))
            }
            _ => None,
        })
    }

    /// The default key with its description; `None` without one that the app
    /// can use.
    async fn usable_default_key(&self) -> Result<Option<(String, SecretStorageKeyEventContent)>> {
        let Some(key_id) = default_key_id(self.client).await? else {
            return Ok(None);
        };
        match description(self.client, &key_id).await {
            Err(e) if e.code == codes::RECOVERY_PARAMS_REJECTED => Ok(None),
            description => Ok(description?.map(|description| (key_id, description))),
        }
    }

    /// By what a device knows the default key again; `None` without one that
    /// the app can use.
    pub(crate) async fn default_key_check(&self) -> Result<Option<RecoveryKeyCheck>> {
        let key = self.usable_default_key().await?;
        Ok(key.and_then(|(_, description)| check_of(&description)))
    }

    pub(crate) async fn state(&self) -> Result<RecoveryState> {
        let Some((key_id, _)) = self.usable_default_key().await? else {
            return Ok(RecoveryState::Disabled);
        };
        for name in CROSS_SIGNING {
            if !copies(self.client, name).await?.contains_key(&key_id) {
                return Ok(RecoveryState::Incomplete);
            }
        }
        let backup = self.current_backup().await?;
        let backs_up = self.held_backup_key(backup.as_ref()).await?.is_some();
        if backup.is_none()
            || !backs_up && self.held_identity().await?.is_some()
            || !copies(self.client, BACKUP).await?.contains_key(&key_id)
        {
            return Ok(RecoveryState::WithoutKeyBackup);
        }
        Ok(RecoveryState::Enabled)
    }

    pub(crate) async fn enable(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        self.check_not_paused()?;
        let held = self.held_cross_signing_keys().await?.ok_or_else(keys_missing)?;
        let mut values: Vec<(String, Zeroizing<Vec<u8>>)> = CROSS_SIGNING
            .iter()
            .zip(&held.private)
            .map(|(name, key)| ((*name).to_owned(), Zeroizing::new(key.as_bytes().to_vec())))
            .collect();
        let current = self.current_backup().await?;
        if let Some(key) = self.held_backup_key(current.as_ref()).await? {
            values.push((BACKUP.to_owned(), Zeroizing::new(key.as_bytes().to_vec())));
        }
        // A key that `secret` opens is the new key of an earlier run.
        let names = all_secret_names(self.client).await?;
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let candidates = candidates(self.client, &names).await?;
        let target = match opened_by(self.client, &candidates, secret).await? {
            Some(vault) => vault,
            None => create_key(self.client, secret).await?,
        };
        self.rekey(&target, &values).await?;
        Ok(target.recovery_key())
    }

    /// The values of every secret for the key that `new` opens: this
    /// device's current keys first (secret storage may hold older ones),
    /// then the copies under that key, then those under the key that
    /// `current` opens. With the key `new` opens, `None` when it opens none
    /// yet.
    async fn gather(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<(Option<Vault>, Values)> {
        let mut stored = Vec::new();
        for name in all_secret_names(self.client).await? {
            let copies = copies(self.client, &name).await?;
            stored.push((name, copies));
        }
        let names: Vec<&str> = stored.iter().map(|(name, _)| name.as_str()).collect();
        let candidates = candidates(self.client, &names).await?;
        // A key that `new` opens is the new key of an earlier run.
        let target = opened_by(self.client, &candidates, new).await?;
        // The key that `current` opens: the default, or an earlier key that
        // a secret still has a copy under.
        let others: Vec<String> = candidates
            .into_iter()
            .filter(|key_id| target.as_ref().is_none_or(|vault| vault.id() != key_id))
            .collect();
        let source = match (open_first(self.client, &others, current).await, &target) {
            (Ok(vault), _) => Some(vault),
            (Err(e), Some(_)) if try_next(&e) || e.code == codes::RECOVERY_DISABLED => None,
            (Err(e), _) => return Err(e),
        };

        let held_cross_signing = self.held_cross_signing_keys().await?;
        // Without them those in secret storage go under the new key as they
        // are, but not when the server shows an identity that the account has
        // replaced, together with the secret storage of that time.
        if held_cross_signing.is_none()
            && self.current_identity().await?.is_none()
            && self.master_key().await?.is_some()
        {
            return Err(mismatch());
        }
        let backup = self.current_backup().await?;
        let held_backup = self.held_backup_key(backup.as_ref()).await?;
        let mut values = Vec::new();
        for (name, copies) in &stored {
            let held = match name.as_str() {
                MASTER => held_cross_signing.as_ref().map(|held| held.private[0].clone()),
                SELF_SIGNING => held_cross_signing.as_ref().map(|held| held.private[1].clone()),
                USER_SIGNING => held_cross_signing.as_ref().map(|held| held.private[2].clone()),
                BACKUP => held_backup.clone(),
                _ => None,
            };
            let value = match held {
                Some(key) => Some(Zeroizing::new(key.as_bytes().to_vec())),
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

    pub(crate) async fn change(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<()> {
        self.check_not_paused()?;
        let (target, values) = self.gather(current, new).await?;
        let target = match target {
            Some(vault) => vault,
            None => create_key(self.client, new).await?,
        };
        self.add_copies(&target, &values).await?;
        self.check_complete(&target).await?;
        set_default_key(self.client, target.id()).await?;
        let mut readable = BTreeSet::new();
        for name in all_secret_names(self.client).await? {
            if matches!(target.decrypt(&name, &copies(self.client, &name).await?), Ok(Some(_))) {
                readable.insert(name);
            }
        }
        self.trim(&target, &readable, BTreeSet::new()).await
    }

    /// Fails unless `target` holds a copy, which it decrypts, of every
    /// secret that the default key holds.
    async fn check_complete(&self, target: &Vault) -> Result<()> {
        let Some(default) = default_key_id(self.client).await?.filter(|id| id != target.id()) else {
            return Ok(());
        };
        for name in all_secret_names(self.client).await? {
            let copies = copies(self.client, &name).await?;
            if copies.contains_key(&default) && !matches!(target.decrypt(&name, &copies), Ok(Some(_))) {
                return Err(incomplete(&name));
            }
        }
        Ok(())
    }

    /// Step 4 of a key rotation: the key that `new` opens becomes the
    /// default, whatever is under it.
    pub(crate) async fn set_default(&self, new: &RecoverySecret) -> Result<()> {
        let target = open_first(self.client, &self.all_keys().await?, new).await?;
        set_default_key(self.client, target.id()).await
    }

    /// Whether `secret` opens one of the account's keys.
    pub(crate) async fn opens_a_key(&self, secret: &RecoverySecret) -> Result<bool> {
        let opened = opened_by(self.client, &self.all_keys().await?, secret).await?;
        Ok(opened.is_some())
    }

    /// Makes the key that `secret` opens the default, or a new one made from
    /// it when it opens none.
    pub(crate) async fn create_default(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        let target = match opened_by(self.client, &self.all_keys().await?, secret).await? {
            Some(vault) => vault,
            None => create_key(self.client, secret).await?,
        };
        set_default_key(self.client, target.id()).await?;
        Ok(target.recovery_key())
    }

    /// Adds a copy of each of `values` under `target`, next to the copies
    /// the secret has.
    async fn add_copies(&self, target: &Vault, values: &Values) -> Result<()> {
        for (name, value) in values {
            let mut copies = copies(self.client, name).await?;
            copies.insert(target.id().to_owned(), target.encrypt(name, value)?);
            put_copies(self.client, name, copies).await?;
        }
        Ok(())
    }

    /// Makes `target` the default key with `values` stored under it alone,
    /// then empties the descriptions of keys that no secret has a copy
    /// under any more.
    async fn rekey(&self, target: &Vault, values: &Values) -> Result<()> {
        // Until the target is the default, the earlier key still opens
        // everything: the new copies go next to the old ones.
        self.add_copies(target, values).await?;
        let earlier: BTreeSet<String> = default_key_id(self.client).await?.into_iter().collect();
        set_default_key(self.client, target.id()).await?;
        let rewritten: BTreeSet<String> = values.iter().map(|(name, _)| name.clone()).collect();
        self.trim(target, &rewritten, earlier).await
    }

    /// Leaves each secret of `names`, which all have a copy under `vault`,
    /// with that copy alone. The keys their other copies are under, and
    /// those of `stale`, have their description emptied first, unless a
    /// secret outside `names` still has a copy under them: a run that
    /// stopped between the two finds the same keys again when it is
    /// repeated.
    async fn trim(&self, vault: &Vault, names: &BTreeSet<String>, mut stale: BTreeSet<String>) -> Result<()> {
        let mut trimmed = Vec::new();
        // What a key rotation has not finished with keeps its key.
        let mut kept: BTreeSet<String> = copies(self.client, KEY_ROTATION_SECRET)
            .await?
            .keys()
            .cloned()
            .collect();
        for name in all_secret_names(self.client).await? {
            let copies = copies(self.client, &name).await?;
            if names.contains(&name) {
                stale.extend(copies.keys().cloned());
                trimmed.push((name, copies));
            } else {
                kept.extend(copies.keys().cloned());
            }
        }
        stale.remove(vault.id());
        for key_id in stale.difference(&kept) {
            put(self.client, &format!("{KEY_PREFIX}{key_id}"), &json!({})).await?;
        }
        for (name, mut copies) in trimmed {
            if copies.len() == 1 {
                continue;
            }
            let copy = copies.remove(vault.id()).ok_or_else(|| incomplete(&name))?;
            let mut only = Map::new();
            only.insert(vault.id().to_owned(), copy);
            put_copies(self.client, &name, only).await?;
        }
        Ok(())
    }

    pub(crate) async fn recover(&self, secret: &RecoverySecret) -> Result<RecoveryOutcome> {
        // Not only the default key: a change of the secret that stopped
        // before its new key became the default left copies under the new
        // key, and a key rotation the transition secret (C7 `identity.md`).
        let mut names = CROSS_SIGNING.to_vec();
        names.push(KEY_ROTATION_SECRET);
        let candidates = candidates(self.client, &names).await?;
        let vault = open_first(self.client, &candidates, secret).await?;
        let keys = self.stored_cross_signing_keys(&vault).await?;
        // An unreadable backup key leaves only the key backup out.
        let stored_backup = vault
            .decrypt(BACKUP, &copies(self.client, BACKUP).await?)
            .unwrap_or(None);
        let backup_key = stored_backup.and_then(|stored| text(&stored));
        self.take_current(&keys, backup_key.as_slice()).await
    }

    /// The private keys of the account that this device holds, whoever has
    /// changed them on the server since it last looked.
    pub(crate) async fn export_private_keys(&self) -> Result<PrivateKeys> {
        self.check_not_paused()?;
        let secret = |text: &Zeroizing<String>| SecretBytes::new(text.as_bytes().to_vec());
        let cross_signing = match self.held_identity().await? {
            Some((_, private)) => private_texts(&private).await,
            None => None,
        };
        let cross_signing = cross_signing.map(|keys| CrossSigningKeys {
            master: secret(&keys[0]),
            self_signing: secret(&keys[1]),
            user_signing: secret(&keys[2]),
        });
        let held = self
            .store
            .load_backup_keys()
            .await
            .map_err(|e| store_error("read the backup key", e))?;
        let key_backup = held.decryption_key.zip(held.backup_version);
        Ok(PrivateKeys {
            cross_signing,
            key_backup: key_backup.map(|(key, version)| KeyBackupKey {
                version,
                key: secret(&Zeroizing::new(key.to_base64())),
            }),
        })
    }

    /// Takes the keys of a backup file, or of the account's other phone.
    pub(crate) async fn import_private_keys(&self, keys: &PrivateKeys) -> Result<RecoveryOutcome> {
        self.check_not_paused()?;
        let cross_signing = match &keys.cross_signing {
            Some(keys) => {
                let given: Vec<_> = [&keys.master, &keys.self_signing, &keys.user_signing]
                    .into_iter()
                    .map(|key| text(key.expose()).ok_or_else(mismatch))
                    .collect::<Result<_>>()?;
                self.check_same_identity(&given).await?;
                given
            }
            None => self.held_cross_signing_keys().await?.ok_or_else(keys_missing)?.private,
        };
        let given = keys.key_backup.as_ref().and_then(|backup| text(backup.key.expose()));
        // The one this device has already counts as well.
        let held = self
            .store
            .load_backup_keys()
            .await
            .map_err(|e| store_error("read the backup key", e))?;
        let held = held.decryption_key.map(|key| Zeroizing::new(key.to_base64()));
        let backup_keys: Vec<Zeroizing<String>> = given.into_iter().chain(held).collect();
        self.take_current(&cross_signing, &backup_keys).await
    }

    /// Takes the key of the current key backup, if another device of the
    /// account has sent it to this one, which holds the private keys.
    /// matrix-sdk does so when it arrives; when it cannot ask the server for
    /// the key backup at that moment, it leaves the key where it is until the
    /// app starts again.
    pub(crate) async fn take_sent_backup_key(&self) -> Result<()> {
        let sent = self.store.get_secrets_from_inbox(&SecretName::RecoveryKey).await;
        let sent = sent.map_err(|e| store_error("read the backup keys of other devices", e))?;
        if sent.is_empty() {
            return Ok(());
        }
        self.check_not_paused()?;
        let cross_signing = self.held_cross_signing_keys().await?.ok_or_else(keys_missing)?;
        self.take_current(&cross_signing.private, &sent).await.map(drop)
    }

    /// Fails unless `keys` (master, self-signing, user-signing), which come
    /// from a file, are those of the identity whose private keys this device
    /// held last, or it has held none yet. Asks no server: one that wants to
    /// undo a reset shows the identity of the user's own old file.
    ///
    /// Unlike a file, secret storage opens with what the user knows now, so
    /// [`Self::recover`] can bring a new identity from another phone.
    async fn check_same_identity(&self, keys: &[Zeroizing<String>]) -> Result<()> {
        match self.last_held_master_key().await? {
            Some(last) if self.master_key_of(keys).await.as_ref() != Some(&last) => Err(mismatch()),
            _ => Ok(()),
        }
    }

    /// Takes `keys`, the private cross-signing keys (master, self-signing,
    /// user-signing) that secret storage or a file holds, when they are the
    /// account's current ones on the server, with the first of `backup_keys`
    /// that is the key of its current key backup version.
    async fn take_current(
        &self,
        keys: &[Zeroizing<String>],
        backup_keys: &[Zeroizing<String>],
    ) -> Result<RecoveryOutcome> {
        // The import below trusts the keys: they must be the account's
        // current ones on the server, and not of an identity that this device
        // knows to be replaced.
        let master_key = self.master_key_of(keys).await.ok_or_else(mismatch)?;
        self.fetch_own_identity().await?;
        if !self.are_current(keys).await? {
            return Err(mismatch());
        }

        let backup = self.current_backup().await?.and_then(|current| {
            backup_keys
                .iter()
                .filter_map(|text| BackupDecryptionKey::from_base64(text).ok())
                .find(|key| key.backup_key_matches(&current.info))
                .map(|key| (key, current.version))
        });
        if let Some((_, version)) = &backup {
            let held = self
                .store
                .load_backup_keys()
                .await
                .map_err(|e| store_error("read the backup key", e))?;
            // The store's flag of a backed-up room key names no version, and
            // the import below keeps the flags: for another version than
            // this device backed up to they would claim room keys that are
            // not there, and a deletion would not wait for them (ADR 0010).
            // The upload to the earlier version has to end here as well:
            // matrix-sdk goes on with the version it has in memory.
            if held.backup_version.as_ref() != Some(version) {
                // First let the upload round end, whose answer would count
                // room keys as backed up. As in `reset_backup`, the start-up
                // task first.
                let encryption = self.client.encryption();
                encryption.wait_for_e2ee_initialization_tasks().await;
                let backups = encryption.backups();
                if backups.are_enabled().await {
                    let _ = backups.wait_for_steady_state().await;
                }
                self.stop_backup().await?;
            }
        }
        let backup = backup.map(|(key, backup_version)| {
            BackupSecrets::MegolmBackupV1Curve25519AesSha2(MegolmBackupV1Curve25519AesSha2Secrets {
                key,
                backup_version,
            })
        });
        let outcome = if backup.is_some() {
            RecoveryOutcome::Complete
        } else {
            RecoveryOutcome::WithoutKeyBackup
        };
        let bundle = SecretsBundle {
            cross_signing: CrossSigningSecrets {
                master_key: keys[0].to_string(),
                user_signing_key: keys[2].to_string(),
                self_signing_key: keys[1].to_string(),
            },
            backup,
        };
        self.take_keys(&bundle, &master_key).await?;
        self.fetch_own_identity().await?;
        Ok(outcome)
    }

    /// Takes the private cross-signing keys of `bundle`, those of
    /// `master_key` and the account's current ones on the server, instead of
    /// those this device had, with the backup key when there is one, and
    /// signs this device. Notes the identity first ([`crate::held`]), so that
    /// no stop in between lets the earlier one come back.
    ///
    /// matrix-sdk hands these keys to every device of the account that it
    /// trusts and that asks for them, and takes a backup key from it. So the
    /// trust that this device alone noted, by verifying another one under
    /// earlier keys, goes right before the new keys come, and what was noted
    /// meanwhile right after. Until the new keys are in place a device that
    /// the earlier ones signed still counts, so no backup key that another
    /// device sends is taken until then (C7 `identity.md`,
    /// "换私钥时清掉以前的信任").
    ///
    /// The keys this device holds already are taken in the same way, which
    /// makes up for a stop halfway: a device that the user verified under
    /// them has their signature and does not need the other trust.
    ///
    /// The keys of a reset without an answer go with that: they are in place
    /// now, or the account has others.
    pub(crate) async fn take_keys(&self, bundle: &SecretsBundle, master_key: &MasterKey) -> Result<()> {
        self.note_held_identity().await?;
        self.held.note(self.store, master_key).await?;
        self.distrust_other_devices().await?;
        let inbox = self.pause.close_inbox();
        import(self.client, bundle).await?;
        PendingReset::forget(self.store).await?;
        self.forget_earlier_trust().await?;
        drop(inbox);
        self.sign_this_device().await
    }

    /// Does what is left of [`Self::take_keys`], or of the upload of a new
    /// identity, when this device holds the account's private keys and the
    /// server does not have its signature.
    pub(crate) async fn finish_taking_keys(&self) -> Result<()> {
        self.forget_earlier_trust().await?;
        self.sign_this_device().await
    }

    /// Forgets what this device took from the account's other devices, or
    /// noted about them, under earlier cross-signing keys.
    async fn forget_earlier_trust(&self) -> Result<()> {
        self.distrust_other_devices().await?;
        self.empty_inbox().await
    }

    /// Forgets which other devices of the account this device trusts by
    /// itself, apart from cross-signing.
    async fn distrust_other_devices(&self) -> Result<()> {
        let devices = self
            .client
            .encryption()
            .get_user_devices(&self.user)
            .await
            .map_err(|e| store_error("read the account's devices", e))?;
        for device in devices.devices() {
            let own = Some(device.device_id()) == self.client.device_id();
            if !own && device.local_trust_state() == LocalTrust::Verified {
                device
                    .set_local_trust(LocalTrust::Unset)
                    .await
                    .map_err(|e| store_error("forget the trust in a device", e))?;
            }
        }
        Ok(())
    }

    /// Drops the backup keys that other devices of the account sent.
    /// matrix-sdk would switch to one of them as soon as the server shows the
    /// version it belongs to as the current one.
    async fn empty_inbox(&self) -> Result<()> {
        self.store
            .delete_secrets_from_inbox(&SecretName::RecoveryKey)
            .await
            .map_err(|e| store_error("drop the backup keys of other devices", e))
    }

    /// Signs this device with the self-signing key it holds.
    async fn sign_this_device(&self) -> Result<()> {
        let device = self
            .client
            .encryption()
            .get_own_device()
            .await
            .map_err(|e| store_error("read own device", e))?
            .ok_or_else(|| UsirError::internal("this device is not in its own store"))?;
        device.verify().await.map_err(|e| match e {
            ManualVerifyError::Http(http) => http_error("sign this device", &http),
            // No self-signing key, although it was imported just now.
            ManualVerifyError::Signature(e) => UsirError::internal(format!("sign this device: {e}")),
        })
    }

    /// Stores the three private cross-signing keys that this device holds,
    /// those of `master_key`, under the default key opened with `recovery`,
    /// next to the copies under other keys. Nothing else is stored.
    pub(crate) async fn store_cross_signing_keys(
        &self,
        recovery: &RecoverySecret,
        master_key: &MasterKey,
    ) -> Result<()> {
        let vault = self.open_default(recovery).await?;
        let held = self.held_cross_signing_keys().await?;
        let Some(held) = held.filter(|held| held.have_master_key(master_key)) else {
            return Err(match self.master_key().await? {
                Some(current) if current == *master_key => keys_missing(),
                _ => mismatch(),
            });
        };
        // Left undone when the app stopped right after the upload.
        self.forget_earlier_trust().await?;
        let device = self
            .client
            .encryption()
            .get_own_device()
            .await
            .map_err(|e| store_error("read own device", e))?;
        if !device.is_some_and(|device| device.is_cross_signed_by_owner()) {
            self.sign_this_device().await?;
        }
        let values: Values = CROSS_SIGNING
            .iter()
            .zip(&held.private)
            .map(|(name, key)| ((*name).to_owned(), Zeroizing::new(key.as_bytes().to_vec())))
            .collect();
        self.add_copies(&vault, &values).await
    }

    /// Waits until the upload to the key backup that is under way when a key
    /// rotation pauses this device ends ([`let_it_end`]): its room keys are
    /// from before the pause.
    ///
    /// No other upload begins during the pause: matrix-sdk asks the crypto
    /// store for the room keys to upload, and [`crate::stores`] has none for
    /// it. So there is nothing to wait for while the start-up task of
    /// matrix-sdk has not resumed the upload yet. The rounds of matrix-sdk
    /// run one after another, and this waits for one that begins now; it
    /// first sends again a request that failed before, which the crypto
    /// store is not asked about.
    pub(crate) async fn let_upload_end(&self, clock: Option<&dyn Clock>) {
        let backups = self.client.encryption().backups();
        let upload = async {
            for _ in 0..UPLOAD_ROUNDS {
                if !matches!(backups.wait_for_steady_state().await, Err(SteadyStateError::Lagged)) {
                    return;
                }
            }
        };
        let_it_end(upload, clock).await;
    }

    /// Starts another version of the key backup, and puts its key in the place
    /// of the one before, where `recovery` opens it. Until then that leads to
    /// the room keys which the new version does not have yet. So this first
    /// lets their upload end ([`let_it_end`]). What this device sends
    /// meanwhile is for nobody who has the key of the one before.
    pub(crate) async fn reset_backup(&self, recovery: &RecoverySecret, clock: Option<&dyn Clock>) -> Result<()> {
        self.check_reset_since_pause().await?;
        let vault = self.open_default(recovery).await?;
        let encryption = self.client.encryption();
        // Right after the session is restored the SDK's start-up task may
        // still resume the upload with the stored key, which would then
        // replace the new one in memory.
        encryption.wait_for_e2ee_initialization_tasks().await;
        let backups = encryption.backups();
        // An upload to the earlier version that the server answers once the
        // new version exists makes the SDK stop uploading, to the new version
        // too (ADR 0010): first let the upload to the earlier version catch
        // up. The SDK lets a round under way end, or runs one for the room
        // keys not uploaded there yet, which takes as long as their upload;
        // its upload state cannot tell whether a request is in flight. A
        // sync that ends just now can still start another round.
        if backups.are_enabled().await {
            let _ = backups.wait_for_steady_state().await;
        }
        // One that another device sent would replace the new key.
        self.empty_inbox().await?;
        backups
            .create()
            .await
            .map_err(|e| sdk("start a key backup version", e))?;
        let keys = self
            .store
            .load_backup_keys()
            .await
            .map_err(|e| store_error("read the backup key", e))?;
        let (Some(key), Some(version)) = (keys.decryption_key, keys.backup_version) else {
            return Err(UsirError::internal("the new backup key is missing"));
        };
        // A stop before this leaves a version that nothing is uploaded to.
        self.pause.allow_backup(self.store, &version).await?;
        room_keys::discard_outbound(self.client).await?;
        // In a key rotation the transition secret still leads to them.
        if !self.pause.is_paused() {
            let_it_end(self.wait_for_upload(&version), clock).await;
        }
        let text = Zeroizing::new(key.to_base64());
        vault.store(self.client, BACKUP, text.as_bytes()).await
    }

    /// The key backup version that this device holds the key of, when the
    /// server still has it: the current one, or an earlier one while the
    /// current one holds no room keys, as after a reset whose answer was
    /// lost (a version whose key no device holds). A restore only adds room
    /// keys, and the current version would give none then. Once it holds
    /// room keys, as after another device started it and uploaded to it,
    /// only its key will do: a restore from the earlier version would leave
    /// them unread, and the caller could not tell.
    async fn restorable_backup(&self) -> Result<String> {
        let current = self.current_backup().await?.ok_or_else(no_backup)?;
        let keys = self
            .store
            .load_backup_keys()
            .await
            .map_err(|e| store_error("read the backup key", e))?;
        let (Some(key), Some(held)) = (keys.decryption_key, keys.backup_version) else {
            return Err(restorable_key_missing());
        };
        let info = if held == current.version {
            current.info
        } else if current.count > 0 {
            return Err(current_backup_unread());
        } else {
            self.backup_info(&held).await?.ok_or_else(restorable_key_missing)?
        };
        if key.backup_key_matches(&info) {
            Ok(held)
        } else {
            Err(restorable_key_missing())
        }
    }

    /// What the server says of key backup version `version`; `None` when it
    /// has none, or nothing that can be read.
    async fn backup_info(&self, version: &str) -> Result<Option<RoomKeyBackupInfo>> {
        let request = get_backup_info::v3::Request::new(version.to_owned());
        match self.client.send(request).await {
            Ok(response) => Ok(response.algorithm.deserialize_as().ok()),
            Err(e) if not_found(&e) => Ok(None),
            Err(e) => Err(http_error("read the key backup version", &e)),
        }
    }

    /// The keys of a key backup that secret storage holds under those that
    /// `secret` opens. One that cannot be read counts as none, as in a
    /// recovery.
    async fn stored_backup_keys(&self, secret: &RecoverySecret) -> Result<Vec<BackupDecryptionKey>> {
        let copies = copies(self.client, BACKUP).await?;
        let mut stored = Vec::new();
        for key_id in copies.keys() {
            let vault = opened_by(self.client, slice::from_ref(key_id), secret).await?;
            let value = vault.and_then(|vault| vault.decrypt(BACKUP, &copies).ok()?);
            stored.extend(value.and_then(|value| BackupDecryptionKey::from_base64(&text(&value)?).ok()));
        }
        Ok(stored)
    }

    /// The key backup version that one of the keys `stored` belongs to, with
    /// that key: the `current` one, or else the last one before it, of at most
    /// [`EARLIER_KEY_BACKUPS`].
    async fn backup_of(
        &self,
        stored: &[BackupDecryptionKey],
        current: CurrentBackup,
    ) -> Result<Option<(String, BackupDecryptionKey)>> {
        let key_of = |info: &RoomKeyBackupInfo| stored.iter().find(|key| key.backup_key_matches(info)).cloned();
        if let Some(key) = key_of(&current.info) {
            return Ok(Some((current.version, key)));
        }
        // Synapse counts the versions up and never uses one again. The
        // specification leaves open what they look like: on a server that
        // names them otherwise there is no telling which one came before.
        let last = match current.version.parse::<u64>() {
            Ok(last) if !stored.is_empty() => last,
            _ => return Ok(None),
        };
        let first = last.saturating_sub(EARLIER_KEY_BACKUPS).max(1);
        for version in (first..last).rev().map(|version| version.to_string()) {
            let info = self.backup_info(&version).await?;
            if let Some(key) = info.as_ref().and_then(key_of) {
                return Ok(Some((version, key)));
            }
        }
        Ok(None)
    }

    /// Imports the room keys of the key backup version whose key secret
    /// storage has under one that `secret` opens ([`Self::backup_of`]), for the
    /// same rooms as [`Self::restore_room_keys`], and returns how many. This
    /// device goes on with the key and the version that it has, if any, and
    /// uploads them there.
    pub(crate) async fn restore_room_keys_with(&self, secret: &RecoverySecret, synced: bool) -> Result<u64> {
        let current = self.current_backup().await?.ok_or_else(no_backup)?;
        let stored = self.stored_backup_keys(secret).await?;
        let backup = self.backup_of(&stored, current).await?;
        let (version, key) = backup.ok_or_else(stored_key_missing)?;
        if !synced {
            return Err(not_synced());
        }
        self.take_room_keys(&version, &key, &mut SessionIds::new()).await
    }

    /// The server's current key backup version, which this device must
    /// hold the key of.
    pub(crate) async fn held_backup(&self) -> Result<CurrentBackup> {
        let current = self.current_backup().await?.ok_or_else(no_backup)?;
        if self.held_backup_key(Some(&current)).await?.is_none() {
            return Err(backup_key_missing());
        }
        Ok(current)
    }

    /// Every room that this device knows from its syncs, except those it
    /// knows to be unencrypted.
    pub(crate) fn rooms_with_room_keys(&self) -> Vec<OwnedRoomId> {
        let mut rooms: Vec<OwnedRoomId> = self
            .client
            .rooms()
            .iter()
            .filter(|room| !matches!(room.encryption_state(), EncryptionState::NotEncrypted))
            .map(|room| room.room_id().to_owned())
            .collect();
        rooms.sort();
        rooms
    }

    /// Imports the room keys of the key backup version whose key this device
    /// holds ([`Self::restorable_backup`]) for every room this device knows
    /// from its syncs but those it knows to be unencrypted; returns how many
    /// it imported. `synced` says whether this device has completed a sync:
    /// before that it knows no rooms, and 0 would read as having them all.
    ///
    /// The SDK downloads the keys of one room from the version whose key
    /// this device holds, checked here, and imports those it lacks or has
    /// only from a later message index, marked as backed up in that
    /// version. It reports what it imported only on a broadcast channel of
    /// its own, before the download returns. The only other downloads here
    /// are those of history invites (the download strategy is the SDK's
    /// default, manual), which hold `downloads` as each room's download here
    /// does, so what the channel holds after a download is that download's.
    pub(crate) async fn restore_room_keys(&self, downloads: &AsyncMutex<()>, synced: bool) -> Result<u64> {
        // The key errors first: they say what to do before a sync helps.
        self.restorable_backup().await?;
        if !synced {
            return Err(not_synced());
        }
        let backups = self.client.encryption().backups();
        let mut restored: usize = 0;
        for room in self.rooms_with_room_keys() {
            let _one_at_a_time = downloads.lock().await;
            let imported = backups.room_keys_for_room_stream(&room);
            let mut imported = std::pin::pin!(imported);
            backups
                .download_room_keys_for_room(&room)
                .await
                .map_err(|e| sdk("restore room keys from the key backup", e))?;
            loop {
                match imported.next().now_or_never() {
                    Some(Some(Ok(sessions))) => restored += sessions.values().map(BTreeSet::len).sum::<usize>(),
                    // A receiver that lagged behind: not with one download
                    // at a time.
                    Some(Some(Err(_))) => {}
                    _ => break,
                }
            }
        }
        Ok(u64::try_from(restored).unwrap_or(u64::MAX))
    }

    /// Ends the upload to the key backup on this device: matrix-sdk forgets
    /// the version it uploads to, and with it a request it would send again,
    /// and counts no room key as backed up any more. The key in the store and
    /// the version on the server stay as they are.
    ///
    /// Without this a device that has nothing left to upload when it takes
    /// the key of another version goes on with the earlier one: no request is
    /// refused, which would have ended it, and the next room key goes to a
    /// version that takes none any more.
    async fn stop_backup(&self) -> Result<()> {
        match self.base.olm_machine().await.as_ref() {
            Some(machine) => machine
                .backup_machine()
                .disable_backup()
                .await
                .map_err(|e| store_error("stop the upload of room keys", e)),
            None => self.reset_backup_state().await,
        }
    }

    /// Counts no room key of this device as backed up any more, so that the
    /// next upload round uploads them all.
    pub(crate) async fn reset_backup_state(&self) -> Result<()> {
        let reset = self.handed_out.reset_backup_state(self.store).await;
        reset.map_err(|e| store_error("reset the backup state", e))
    }

    /// Waits until this device has backed up every room key it has to key
    /// backup version `version`. An upload round of the SDK, which it
    /// otherwise starts after each sync, uploads all room keys not yet
    /// there, also those that arrive meanwhile; a round that starts just as
    /// another ends can answer at once, so this counts again after each.
    pub(crate) async fn wait_for_upload(&self, version: &str) -> Result<()> {
        let encryption = self.client.encryption();
        // Right after the session is restored the SDK's start-up task may
        // not have resumed the upload yet.
        encryption.wait_for_e2ee_initialization_tasks().await;
        let backups = encryption.backups();
        for round in 0..=UPLOAD_ROUNDS {
            let counts = self
                .store
                .inbound_group_session_counts(Some(version))
                .await
                .map_err(|e| store_error("count the room keys in the key backup", e))?;
            if counts.backed_up >= counts.total {
                return Ok(());
            }
            if round == UPLOAD_ROUNDS {
                break;
            }
            match backups.wait_for_steady_state().await {
                // Lagged: some progress of the round went unseen.
                Ok(()) | Err(SteadyStateError::Lagged) => {}
                // The SDK passes on no cause: the network, a refusal by the
                // server or the store.
                Err(SteadyStateError::Connection) => {
                    return Err(UsirError::network(
                        "upload the room keys to the key backup: an upload failed",
                    ));
                }
                Err(SteadyStateError::BackupDisabled) => {
                    // Another version became current meanwhile (the key
                    // errors), or the SDK stopped uploading although this
                    // device holds the key: it was uploading to an earlier
                    // version, which the server refused (ADR 0010).
                    self.held_backup().await?;
                    return Err(upload_stopped());
                }
            }
        }
        Err(UsirError::internal("the room keys did not all reach the key backup"))
    }

    pub(crate) async fn app_secret(&self, recovery: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        check_secret_name(name)?;
        // As in a recovery, not only the default key.
        let (keys, copies) = readers(self.client, name).await?;
        let vault = open_first(self.client, &keys, recovery).await?;
        let value = vault.decrypt(name, &copies)?;
        Ok(value.map(|value| SecretBytes::new(value.to_vec())))
    }

    pub(crate) async fn set_app_secret(
        &self,
        recovery: &RecoverySecret,
        name: &str,
        value: &SecretBytes,
    ) -> Result<()> {
        check_app_secret(name, value)?;
        self.check_reset_since_pause().await?;
        let vault = self.open_default(recovery).await?;
        let mut names = app_secret_names(self.client).await?;
        if !names.iter().any(|listed| listed == name) {
            names.push(name.to_owned());
            names.sort();
            put(self.client, SECRET_NAMES_EVENT_TYPE, &json!({ "names": names })).await?;
        }
        vault.store(self.client, name, value.expose()).await
    }

    /// The private master key in secret storage, if it is the account's
    /// current one.
    pub(crate) async fn master_secret(&self, recovery: &RecoverySecret) -> Result<Option<SecretBytes>> {
        let (keys, copies) = readers(self.client, MASTER).await?;
        let vault = open_first(self.client, &keys, recovery).await?;
        let Some(value) = vault.decrypt(MASTER, &copies)? else {
            return Ok(None);
        };
        let text = std::str::from_utf8(&value).map_err(|_| incomplete(MASTER))?;
        let candidate = PrivateCrossSigningIdentity::empty(&self.user);
        candidate
            .import_secrets_unchecked(Some(text), None, None)
            .await
            .map_err(|_| mismatch())?;
        self.fetch_own_identity().await?;
        if !self.is_current_master(&candidate).await? {
            return Err(mismatch());
        }
        Ok(Some(SecretBytes::new(value.to_vec())))
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk_base::crypto::store::CryptoStoreError;
    use rusqlite::ffi::{Error as SqliteError, SQLITE_FULL};
    use usir_types::archive::codes::STORAGE_FULL;
    use usir_types::crypto::RecoveryPassphrase;

    use super::*;

    /// Whoever could do without what was to be stored has to wait for it then.
    #[test]
    fn a_phone_without_space_says_so() {
        let full = rusqlite::Error::SqliteFailure(SqliteError::new(SQLITE_FULL), None);
        let error = store_error("import room keys", CryptoStoreError::backend(full));
        assert_eq!((error.kind, error.code.as_str()), (ErrorKind::Conflict, STORAGE_FULL));
    }

    fn description_with(passphrase: Value) -> Value {
        json!({ "algorithm": ALGORITHM, "iv": "AAAA", "mac": "AAAA", "passphrase": passphrase })
    }

    #[test]
    fn descriptions_with_the_app_parameters_pass() {
        let salt = "s".repeat(MAX_SALT_BYTES);
        for passphrase in [
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": 500_000 }),
            json!({ "algorithm": PBKDF2, "salt": salt, "iterations": 500_000, "bits": 256 }),
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": 1 }),
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": 1_000_000 }),
        ] {
            check_description(&description_with(passphrase)).unwrap();
        }
        check_description(&json!({ "algorithm": ALGORITHM, "iv": "AAAA", "mac": "AAAA" })).unwrap();
    }

    #[test]
    fn other_parameters_are_refused() {
        let salt = "s".repeat(MAX_SALT_BYTES + 1);
        for passphrase in [
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": 4_000_000_000_u64 }),
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": 1_000_001 }),
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": 0 }),
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": -1 }),
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": 500_000.0 }),
            json!({ "algorithm": PBKDF2, "salt": "abc" }),
            json!({ "algorithm": PBKDF2, "salt": "abc", "iterations": 500_000, "bits": 128 }),
            json!({ "algorithm": "org.example.scrypt", "salt": "abc", "iterations": 500_000 }),
            json!({ "algorithm": PBKDF2, "salt": salt, "iterations": 500_000 }),
            json!({ "algorithm": PBKDF2, "iterations": 500_000 }),
            Value::Null,
        ] {
            let err = check_description(&description_with(passphrase.clone())).unwrap_err();
            assert_eq!(err.code, codes::RECOVERY_PARAMS_REJECTED, "{passphrase}");
        }
        for content in [
            json!({ "algorithm": "m.secret_storage.v2", "iv": "AAAA", "mac": "AAAA" }),
            json!({ "algorithm": ALGORITHM, "mac": "AAAA" }),
            json!({ "algorithm": ALGORITHM, "iv": "AAAA" }),
            json!([]),
        ] {
            let err = check_description(&content).unwrap_err();
            assert_eq!(err.code, codes::RECOVERY_PARAMS_REJECTED, "{content}");
        }
    }

    #[test]
    fn recovery_keys_become_keys_with_their_check_value() {
        let text = generate_recovery_key();
        let key = key_from_recovery_key(&text).unwrap();
        // The same key opens the new description, also typed without spaces.
        let typed: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        SecretStorageKey::from_account_data(&typed, key.event_content().clone()).unwrap();
        let other = generate_recovery_key();
        let err = SecretStorageKey::from_account_data(&other, key.event_content().clone()).unwrap_err();
        assert_eq!(decode_error(&err, true).code, codes::RECOVERY_SECRET_WRONG);
        let err = key_from_recovery_key("not a recovery key").unwrap_err();
        assert_eq!(err.code, codes::RECOVERY_KEY_MALFORMED);
    }

    /// The parameters C7 sets keys up with are those of the SDK.
    #[test]
    fn the_sdk_sets_passphrase_keys_up_with_the_app_parameters() {
        let key = SecretStorageKey::new_from_passphrase("correct horse battery staple");
        let content = serde_json::to_value(key.event_content()).unwrap();
        let passphrase = &content["passphrase"];
        assert_eq!(passphrase["algorithm"], PBKDF2);
        assert_eq!(passphrase["iterations"], 500_000);
        assert!(passphrase.get("bits").is_none_or(|bits| *bits == PBKDF2_BITS));
        assert_eq!(passphrase["salt"].as_str().map(str::len), Some(32));
        check_description(&content).unwrap();
    }

    /// The keys of `contracts/testvectors/identity/storage-keys.json`, which
    /// another implementation has made.
    #[tokio::test]
    async fn secrets_open_the_keys_of_the_test_vectors() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../contracts/testvectors/identity/storage-keys.json"
        );
        let vectors: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let cases = vectors["opens"].as_array().unwrap();
        assert!(cases.len() > 9);
        for case in cases {
            let text = |name: &str| case[name].as_str().map(str::to_owned);
            let secret = match text("password") {
                Some(password) => RecoverySecret::Passphrase(RecoveryPassphrase::new(password).unwrap()),
                None => RecoverySecret::Key(RecoveryKey::new(text("recovery_key").unwrap())),
            };
            let key = serde_json::from_value(case["key"].clone()).unwrap();
            let opened = opens(&secret, &key).await.unwrap();
            assert_eq!(opened, case["opens"].as_bool().unwrap(), "{}", case["id"]);
        }
    }

    #[test]
    fn the_fake_writes_recovery_keys_like_the_sdk() {
        // The key of 32 bytes 42 as usir-testkit's fake server writes it.
        let fake = "EsTD WAEu MA9E 8kSz jP96 W6Zz hzKL MK87 WRss 7KeK JKnf PkjB";
        assert_eq!(key_from_recovery_key(fake).unwrap().to_base58(), fake);
    }
}
