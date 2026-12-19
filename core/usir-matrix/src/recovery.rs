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
//!
//! Every multi-step change can be repeated after a failure at any step: a
//! secret first gets its copy under the new key next to the old ones, then
//! the new key becomes the default, and only then are the descriptions of
//! the keys that nothing else uses emptied and the old copies removed. A key
//! rotation (C7 `identity.md`) takes these as separate steps
//! ([`Recovery::add_key`], [`Recovery::set_default`],
//! [`Recovery::remove_others`]), with others between them.
//!
//! The room keys of the key backup come back through the SDK's download of
//! one room's keys, which imports them as backed up in the version they
//! came from ([`Recovery::restore_room_keys`]). Other versions are deleted
//! once this device has uploaded its room keys to the current one, by
//! asking for each lower version number, because the Matrix API lists none
//! ([`Recovery::delete_other_backups`]).

use std::collections::BTreeSet;

use futures::lock::Mutex as AsyncMutex;
use futures::{FutureExt, StreamExt};
use matrix_sdk::Client;
use matrix_sdk::HttpError;
use matrix_sdk::encryption::backups::futures::SteadyStateError;
use matrix_sdk::ruma::api::client::backup::{delete_backup_version, get_backup_info, get_latest_backup_info};
use matrix_sdk::ruma::api::error::ErrorKind as RumaErrorKind;
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::events::secret_storage::key::{
    SecretStorageEncryptionAlgorithm, SecretStorageKeyEventContent, SecretStorageV1AesHmacSha2Properties,
};
use matrix_sdk::ruma::events::{EventContentFromType, GlobalAccountDataEventType};
use matrix_sdk::ruma::serde::{Base64, Raw};
use matrix_sdk::ruma::{OwnedRoomId, OwnedUserId};
use matrix_sdk_base::EncryptionState;
use matrix_sdk_base::crypto::olm::PrivateCrossSigningIdentity;
use matrix_sdk_base::crypto::secret_storage::{AesHmacSha2EncryptedData, DecodeError, SecretStorageKey};
use matrix_sdk_base::crypto::store::DynCryptoStore;
use matrix_sdk_base::crypto::store::types::BackupDecryptionKey;
use matrix_sdk_base::crypto::types::{
    BackupSecrets, CrossSigningSecrets, MegolmBackupV1Curve25519AesSha2Secrets, RoomKeyBackupInfo, SecretsBundle,
};
use matrix_sdk_base::crypto::{OwnUserIdentityData, UserIdentityData};
use serde_json::{Map, Value, json};
use usir_types::crypto::{RecoveryOutcome, RecoverySecret, RecoveryState, SECRET_NAMES_EVENT_TYPE, is_secret_name};
use usir_types::error::codes as client_codes;
use usir_types::matrix::codes;
use usir_types::{ErrorKind, Result, SecretBytes, UsirError};
use zeroize::Zeroizing;

use crate::error::{http_error, sdk};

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

const DEFAULT_KEY: &str = "m.secret_storage.default_key";
const KEY_PREFIX: &str = "m.secret_storage.key.";
const MASTER: &str = "m.cross_signing.master";
const SELF_SIGNING: &str = "m.cross_signing.self_signing";
const USER_SIGNING: &str = "m.cross_signing.user_signing";
const CROSS_SIGNING: [&str; 3] = [MASTER, SELF_SIGNING, USER_SIGNING];
const BACKUP: &str = "m.megolm_backup.v1";
/// The largest value of one of the app's own secrets.
const MAX_SECRET_BYTES: usize = 64 * 1024;

/// Secrets by name with their values, for storing under a key.
type Values = Vec<(String, Zeroizing<Vec<u8>>)>;

/// The server's current key backup version (`GET /room_keys/version`).
struct CurrentBackup {
    version: String,
    info: RoomKeyBackupInfo,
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

/// The highest current key backup version below which
/// [`Recovery::delete_other_backups`] asks for every version: a request
/// each.
const MAX_BACKUP_VERSION: u64 = 1000;

/// How many upload rounds [`Recovery::delete_other_backups`] waits for: room
/// keys that arrive during one need the next.
const UPLOAD_ROUNDS: usize = 3;

/// The number of key backup version `version` as Synapse writes it, a
/// decimal number from 1 without a sign or leading zeros, when it is at
/// most [`MAX_BACKUP_VERSION`].
fn backup_number(version: &str) -> Option<u64> {
    let number: u64 = version.parse().ok()?;
    (number.to_string() == version && (1..=MAX_BACKUP_VERSION).contains(&number)).then_some(number)
}

/// The server answered 404 `M_NOT_FOUND`: there is no such version.
fn not_found(err: &HttpError) -> bool {
    err.client_api_error_kind() == Some(&RumaErrorKind::NotFound)
}

fn store_error(step: &str, err: impl std::fmt::Display) -> UsirError {
    UsirError::internal(format!("{step}: {err}"))
}

/// Runs `f`, which derives a key, on a blocking thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| store_error("derive the secret storage key", e))
}

// -- account data -------------------------------------------------------------

async fn get(client: &Client, event_type: &str) -> Result<Option<Value>> {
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

async fn put(client: &Client, event_type: &str, content: &Value) -> Result<()> {
    let raw = serde_json::value::to_raw_value(content).map_err(|e| store_error("write account data", e))?;
    client
        .account()
        .set_account_data_raw(GlobalAccountDataEventType::from(event_type), Raw::from_json(raw))
        .await
        .map_err(|e| sdk("write account data", e))?;
    Ok(())
}

async fn default_key_id(client: &Client) -> Result<Option<String>> {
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
    let event_type = format!("{KEY_PREFIX}{key_id}");
    let Some(content) = get(client, &event_type).await? else {
        return Ok(None);
    };
    if content.as_object().is_some_and(Map::is_empty) {
        return Ok(None);
    }
    check_description(&content)?;
    let raw = serde_json::value::to_raw_value(&content).map_err(|e| store_error("read a key description", e))?;
    SecretStorageKeyEventContent::from_parts(&event_type, &raw)
        .map(Some)
        .map_err(|_| rejected("format"))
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
async fn copies(client: &Client, name: &str) -> Result<Map<String, Value>> {
    Ok(get(client, name)
        .await?
        .and_then(|content| content.get("encrypted").and_then(Value::as_object).cloned())
        .unwrap_or_default())
}

async fn put_copies(client: &Client, name: &str, copies: Map<String, Value>) -> Result<()> {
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
async fn all_secret_names(client: &Client) -> Result<Vec<String>> {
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
    fn id(&self) -> &str {
        self.key.key_id()
    }

    fn encrypt(&self, name: &str, value: &[u8]) -> Result<Value> {
        let data = self.key.encrypt(value.to_vec(), &SecretName::from(name));
        serde_json::to_value(&data).map_err(|e| store_error("encrypt a secret", e))
    }

    /// The value of secret `name` from its copy under this key in `copies`;
    /// `None` when there is no copy under it.
    fn decrypt(&self, name: &str, copies: &Map<String, Value>) -> Result<Option<Zeroizing<Vec<u8>>>> {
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
    let (input, content, typed_key) = match secret {
        RecoverySecret::Passphrase(passphrase) => {
            if content.passphrase.is_none() {
                return Err(wrong());
            }
            (Zeroizing::new(passphrase.expose().to_owned()), content, false)
        }
        RecoverySecret::Key(key) => {
            // Straight to the key: nothing is derived from a recovery key.
            let mut content = content;
            content.passphrase = None;
            (Zeroizing::new(key.expose().to_owned()), content, true)
        }
    };
    let key = blocking(move || SecretStorageKey::from_account_data(&input, content))
        .await?
        .map_err(|e| decode_error(&e, typed_key))?;
    Ok(Vault { key })
}

/// The first of the keys `candidates` that `secret` opens. Otherwise the
/// error of the first key with a description, or `disabled` when none has
/// one; other errors than [`try_next`] ones end the search.
async fn open_first(client: &Client, candidates: &[String], secret: &RecoverySecret) -> Result<Vault> {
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
async fn opened_by(client: &Client, candidates: &[String], secret: &RecoverySecret) -> Result<Option<Vault>> {
    match open_first(client, candidates, secret).await {
        Ok(vault) => Ok(Some(vault)),
        Err(e) if try_next(&e) || e.code == codes::RECOVERY_DISABLED => Ok(None),
        Err(e) => Err(e),
    }
}

/// A new key made from `secret`, with its description uploaded; not yet the
/// default.
async fn create_key(client: &Client, secret: &RecoverySecret) -> Result<Vault> {
    let key = match secret {
        RecoverySecret::Passphrase(passphrase) => {
            let input = Zeroizing::new(passphrase.expose().to_owned());
            blocking(move || SecretStorageKey::new_from_passphrase(&input)).await?
        }
        RecoverySecret::Key(key) => key_from_recovery_key(key.expose())?,
    };
    let vault = Vault { key };
    let content = serde_json::to_value(vault.key.event_content()).map_err(|e| store_error("describe the key", e))?;
    put(client, &format!("{KEY_PREFIX}{}", vault.id()), &content).await?;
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

/// A new random recovery key.
pub(crate) fn generate_recovery_key() -> Zeroizing<String> {
    Zeroizing::new(SecretStorageKey::new().to_base58())
}

// -- the operations -------------------------------------------------------------

/// Secret storage of the logged-in account.
pub(crate) struct Recovery<'a> {
    pub(crate) client: &'a Client,
    pub(crate) store: &'a DynCryptoStore,
    pub(crate) user: OwnedUserId,
}

impl Recovery<'_> {
    /// The default key, opened with `secret`.
    async fn open_default(&self, secret: &RecoverySecret) -> Result<Vault> {
        let key_id = default_key_id(self.client).await?.ok_or_else(disabled)?;
        let content = description(self.client, &key_id).await?.ok_or_else(disabled)?;
        open_key(content, secret).await
    }

    /// The account's public cross-signing keys, as this device last fetched
    /// them.
    async fn own_public_keys(&self) -> Result<Option<OwnUserIdentityData>> {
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

    /// Whether the public keys of `private` are the account's current ones,
    /// as this device last fetched them.
    pub(crate) async fn is_current(&self, private: &PrivateCrossSigningIdentity) -> Result<bool> {
        let Some(public) = self.own_public_keys().await? else {
            return Ok(false);
        };
        Ok(private.master_public_key().await.as_ref() == Some(public.master_key())
            && private.self_signing_public_key().await.as_ref() == Some(public.self_signing_key())
            && private.user_signing_public_key().await.as_ref() == Some(public.user_signing_key()))
    }

    /// Whether the public master key of `private` is the account's current
    /// one, as this device last fetched it.
    async fn is_current_master(&self, private: &PrivateCrossSigningIdentity) -> Result<bool> {
        let Some(public) = self.own_public_keys().await? else {
            return Ok(false);
        };
        Ok(private.master_public_key().await.as_ref() == Some(public.master_key()))
    }

    async fn fetch_own_identity(&self) -> Result<()> {
        self.client
            .encryption()
            .request_user_identity(&self.user)
            .await
            .map_err(|e| sdk("query own identity", e))?;
        Ok(())
    }

    /// The private cross-signing keys this device holds (master,
    /// self-signing, user-signing), if they are the account's current ones
    /// on the server.
    async fn held_cross_signing_keys(&self) -> Result<Option<Vec<Zeroizing<String>>>> {
        self.fetch_own_identity().await?;
        let private = self
            .store
            .load_identity()
            .await
            .map_err(|e| store_error("read the private cross-signing keys", e))?;
        let Some(private) = private else {
            return Ok(None);
        };
        if !self.is_current(&private).await? {
            return Ok(None);
        }
        let mut keys = Vec::with_capacity(3);
        for name in [
            SecretName::CrossSigningMasterKey,
            SecretName::CrossSigningSelfSigningKey,
            SecretName::CrossSigningUserSigningKey,
        ] {
            match private.export_secret(&name).await {
                Some(key) => keys.push(Zeroizing::new(key)),
                None => return Ok(None),
            }
        }
        Ok(Some(keys))
    }

    /// The server's current key backup version; `None` without a key
    /// backup.
    async fn current_backup(&self) -> Result<Option<CurrentBackup>> {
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
    async fn held_backup_key(&self, current: Option<&CurrentBackup>) -> Result<Option<Zeroizing<String>>> {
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

    pub(crate) async fn state(&self) -> Result<RecoveryState> {
        let Some(key_id) = default_key_id(self.client).await? else {
            return Ok(RecoveryState::Disabled);
        };
        match description(self.client, &key_id).await {
            Ok(Some(_)) => {}
            Ok(None) => return Ok(RecoveryState::Disabled),
            Err(e) if e.code == codes::RECOVERY_PARAMS_REJECTED => return Ok(RecoveryState::Disabled),
            Err(e) => return Err(e),
        }
        let mut needed: Vec<&str> = CROSS_SIGNING.to_vec();
        if self.current_backup().await?.is_some() {
            needed.push(BACKUP);
        }
        for name in needed {
            if !copies(self.client, name).await?.contains_key(&key_id) {
                return Ok(RecoveryState::Incomplete);
            }
        }
        Ok(RecoveryState::Enabled)
    }

    pub(crate) async fn enable(&self, secret: &RecoverySecret) -> Result<()> {
        let held = self.held_cross_signing_keys().await?.ok_or_else(keys_missing)?;
        let mut values: Vec<(String, Zeroizing<Vec<u8>>)> = CROSS_SIGNING
            .iter()
            .zip(held)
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
        self.rekey(&target, &values).await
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
        let backup = self.current_backup().await?;
        let held_backup = self.held_backup_key(backup.as_ref()).await?;
        let mut values = Vec::new();
        for (name, copies) in &stored {
            let held = match name.as_str() {
                MASTER => held_cross_signing.as_ref().map(|keys| keys[0].clone()),
                SELF_SIGNING => held_cross_signing.as_ref().map(|keys| keys[1].clone()),
                USER_SIGNING => held_cross_signing.as_ref().map(|keys| keys[2].clone()),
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

    /// Step 2 of a key rotation: a copy of every secret under the key that
    /// `new` opens or makes, next to the copies they have.
    pub(crate) async fn add_key(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<()> {
        let (target, values) = self.gather(current, new).await?;
        let target = match target {
            Some(vault) => vault,
            None => create_key(self.client, new).await?,
        };
        self.add_copies(&target, &values).await
    }

    /// Step 4: the key that `new` opens becomes the default, if it holds a
    /// copy, which it decrypts, of every secret the default holds.
    pub(crate) async fn set_default(&self, new: &RecoverySecret) -> Result<()> {
        let names = all_secret_names(self.client).await?;
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let candidates = candidates(self.client, &refs).await?;
        let target = open_first(self.client, &candidates, new).await?;
        if let Some(default) = default_key_id(self.client).await?
            && default != target.id()
        {
            for name in &names {
                let copies = copies(self.client, name).await?;
                if copies.contains_key(&default) && !matches!(target.decrypt(name, &copies), Ok(Some(_))) {
                    return Err(incomplete(name));
                }
            }
        }
        set_default_key(self.client, target.id()).await
    }

    /// The last change of a key rotation: the secrets that the default key,
    /// opened with `recovery`, holds a readable copy of lose their copies
    /// under other keys.
    pub(crate) async fn remove_others(&self, recovery: &RecoverySecret) -> Result<()> {
        let vault = self.open_default(recovery).await?;
        let mut readable = BTreeSet::new();
        for name in all_secret_names(self.client).await? {
            if matches!(vault.decrypt(&name, &copies(self.client, &name).await?), Ok(Some(_))) {
                readable.insert(name);
            }
        }
        self.trim(&vault, &readable, BTreeSet::new()).await
    }

    pub(crate) async fn change(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<()> {
        self.add_key(current, new).await?;
        self.set_default(new).await?;
        self.remove_others(new).await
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
        let mut kept = BTreeSet::new();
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
        // Not only the default key: a change in steps (C7 `identity.md`)
        // that stopped before its new key became the default left copies
        // under the new key, which the new secret opens.
        let candidates = candidates(self.client, &CROSS_SIGNING).await?;
        let vault = open_first(self.client, &candidates, secret).await?;
        let mut keys = Vec::with_capacity(3);
        for name in CROSS_SIGNING {
            let value = vault
                .decrypt(name, &copies(self.client, name).await?)?
                .ok_or_else(|| incomplete(name))?;
            let text = String::from_utf8(value.to_vec()).map_err(|_| incomplete(name))?;
            keys.push(Zeroizing::new(text));
        }
        // The import below trusts the keys: they must be the account's
        // current ones on the server.
        self.fetch_own_identity().await?;
        let candidate = PrivateCrossSigningIdentity::empty(&self.user);
        candidate
            .import_secrets_unchecked(Some(&keys[0]), Some(&keys[1]), Some(&keys[2]))
            .await
            .map_err(|_| mismatch())?;
        if !self.is_current(&candidate).await? {
            return Err(mismatch());
        }

        let current = self.current_backup().await?;
        // An unreadable backup key leaves only the key backup out.
        let stored_backup = vault
            .decrypt(BACKUP, &copies(self.client, BACKUP).await?)
            .unwrap_or(None);
        let backup = match (current, stored_backup) {
            (Some(current), Some(stored)) => std::str::from_utf8(&stored)
                .ok()
                .and_then(|text| BackupDecryptionKey::from_base64(text).ok())
                .filter(|key| key.backup_key_matches(&current.info))
                .map(|key| (key, current.version)),
            _ => None,
        };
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
            if held.backup_version.as_ref() != Some(version) {
                // The answer to an upload request under way would mark its
                // room keys as backed up again after the reset: first let
                // the round end. The version this device uploads to is not
                // the current one any more, so the server refuses every
                // request from now on; one with room keys in it stops the
                // upload, which the import below then resumes with this
                // version. As in `reset_backup`, the start-up task first.
                let encryption = self.client.encryption();
                encryption.wait_for_e2ee_initialization_tasks().await;
                let backups = encryption.backups();
                if backups.are_enabled().await {
                    let _ = backups.wait_for_steady_state().await;
                }
                self.store
                    .reset_backup_state()
                    .await
                    .map_err(|e| store_error("reset the backup state", e))?;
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
        let encryption = self.client.encryption();
        encryption
            .import_secrets_bundle(&bundle)
            .await
            .map_err(|e| store_error("import the keys", e))?;
        drop(bundle);
        // Signs this device with the restored self-signing key.
        let device = encryption
            .get_own_device()
            .await
            .map_err(|e| store_error("read own device", e))?
            .ok_or_else(|| UsirError::internal("this device is not in its own store"))?;
        device.verify().await.map_err(|e| store_error("sign this device", e))?;
        self.fetch_own_identity().await?;
        Ok(outcome)
    }

    pub(crate) async fn reset_backup(&self, recovery: &RecoverySecret) -> Result<()> {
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
        backups
            .create()
            .await
            .map_err(|e| sdk("start a key backup version", e))?;
        let keys = self
            .store
            .load_backup_keys()
            .await
            .map_err(|e| store_error("read the backup key", e))?;
        let key = keys
            .decryption_key
            .ok_or_else(|| UsirError::internal("the new backup key is missing"))?;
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
    /// them unread, the caller could not tell, and the rest of step 5 of a
    /// key rotation would delete them.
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
            match self.client.send(get_backup_info::v3::Request::new(held.clone())).await {
                Ok(response) => response
                    .algorithm
                    .deserialize_as::<RoomKeyBackupInfo>()
                    .map_err(|_| UsirError::internal("the server sent a key backup that cannot be read"))?,
                Err(e) if not_found(&e) => return Err(restorable_key_missing()),
                Err(e) => return Err(http_error("read the key backup version", &e)),
            }
        };
        if key.backup_key_matches(&info) {
            Ok(held)
        } else {
            Err(restorable_key_missing())
        }
    }

    /// The server's current key backup version, which this device must
    /// hold the key of.
    async fn held_backup(&self) -> Result<CurrentBackup> {
        let current = self.current_backup().await?.ok_or_else(no_backup)?;
        if self.held_backup_key(Some(&current)).await?.is_none() {
            return Err(backup_key_missing());
        }
        Ok(current)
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
        let mut rooms: Vec<OwnedRoomId> = self
            .client
            .rooms()
            .iter()
            .filter(|room| !matches!(room.encryption_state(), EncryptionState::NotEncrypted))
            .map(|room| room.room_id().to_owned())
            .collect();
        rooms.sort();
        let backups = self.client.encryption().backups();
        let mut restored: usize = 0;
        for room in rooms {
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

    /// Waits until this device has backed up every room key it has to key
    /// backup version `version`. An upload round of the SDK, which it
    /// otherwise starts after each sync, uploads all room keys not yet
    /// there, also those that arrive meanwhile; a round that starts just as
    /// another ends can answer at once, so this counts again after each.
    async fn wait_for_upload(&self, version: &str) -> Result<()> {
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

    /// Deletes the key backup versions below the current one that the
    /// server still has, newest first, once this device's room keys are all
    /// in the current one. Synapse numbers an account's versions 1, 2, 3
    /// and so on, and never gives a number twice: a version below the
    /// current one is either deleted already or deleted here.
    pub(crate) async fn delete_other_backups(&self) -> Result<()> {
        let version = self.held_backup().await?.version;
        // Also when nothing can be deleted: returning tells the caller that
        // the upload is done.
        self.wait_for_upload(&version).await?;
        let current = backup_number(&version).ok_or_else(|| {
            UsirError::unsupported(
                "the key backup versions cannot be listed: the current one is not a number from 1 to 1000",
            )
        })?;
        for number in (1..current).rev() {
            let older = number.to_string();
            match self.client.send(get_backup_info::v3::Request::new(older.clone())).await {
                Ok(_) => {}
                Err(e) if not_found(&e) => continue,
                Err(e) => return Err(http_error("read an earlier key backup version", &e)),
            }
            match self.client.send(delete_backup_version::v3::Request::new(older)).await {
                // Gone meanwhile counts as deleted.
                Ok(_) => {}
                Err(e) if not_found(&e) => {}
                Err(e) => return Err(http_error("delete an earlier key backup version", &e)),
            }
        }
        Ok(())
    }

    pub(crate) async fn app_secret(&self, recovery: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        check_secret_name(name)?;
        // As in a recovery, not only the default key.
        let candidates = candidates(self.client, &[name]).await?;
        let vault = open_first(self.client, &candidates, recovery).await?;
        let value = vault.decrypt(name, &copies(self.client, name).await?)?;
        Ok(value.map(|value| SecretBytes::new(value.to_vec())))
    }

    pub(crate) async fn set_app_secret(
        &self,
        recovery: &RecoverySecret,
        name: &str,
        value: &SecretBytes,
    ) -> Result<()> {
        check_app_secret(name, value)?;
        let vault = self.open_default(recovery).await?;
        self.store_app_secret(&vault, name, value).await
    }

    /// Like [`Self::set_app_secret`], under the first key that `recovery`
    /// opens of the default and the keys that any secret has copies under.
    pub(crate) async fn set_app_secret_under(
        &self,
        recovery: &RecoverySecret,
        name: &str,
        value: &SecretBytes,
    ) -> Result<()> {
        check_app_secret(name, value)?;
        let names = all_secret_names(self.client).await?;
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let candidates = candidates(self.client, &refs).await?;
        let vault = open_first(self.client, &candidates, recovery).await?;
        self.store_app_secret(&vault, name, value).await
    }

    /// Lists `name` in `org.usir.secret_names`, then writes `value` as its
    /// only copy, under `vault`.
    async fn store_app_secret(&self, vault: &Vault, name: &str, value: &SecretBytes) -> Result<()> {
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
        let candidates = candidates(self.client, &[MASTER]).await?;
        let vault = open_first(self.client, &candidates, recovery).await?;
        let Some(value) = vault.decrypt(MASTER, &copies(self.client, MASTER).await?)? else {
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
    use super::*;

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

    /// Only Synapse's version numbers, and only those below which a
    /// deletion asks for at most 999 versions.
    #[test]
    fn key_backup_versions_are_counted_from_one() {
        assert_eq!(backup_number("1"), Some(1));
        assert_eq!(backup_number("17"), Some(17));
        assert_eq!(backup_number("1000"), Some(MAX_BACKUP_VERSION));
        for version in [
            "0",
            "1001",
            "05",
            "+5",
            "-1",
            "5.0",
            " 5",
            "",
            "abc",
            "18446744073709551616",
        ] {
            assert_eq!(backup_number(version), None, "{version:?}");
        }
    }

    #[test]
    fn the_fake_writes_recovery_keys_like_the_sdk() {
        // The key of 32 bytes 42 as usir-testkit's fake server writes it.
        let fake = "EsTD WAEu MA9E 8kSz jP96 W6Zz hzKL MK87 WRss 7KeK JKnf PkjB";
        assert_eq!(key_from_recovery_key(fake).unwrap().to_base58(), fake);
    }
}
