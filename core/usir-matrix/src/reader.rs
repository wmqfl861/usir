// SPDX-License-Identifier: AGPL-3.0-only

//! [`MatrixReader`]: one message for a notification, read beside the app's
//! own client.
//!
//! A push names a room and an event. The iOS notification extension and the
//! background service of Android fetch that event and decrypt it with the room
//! keys of the app, whose client may be running at the same time in another
//! process, or may have been ended long ago.
//!
//! # It changes nothing
//!
//! [`MatrixReader`] opens the SDK's stores and writes nothing into them
//! ([`ReadOnlyCryptoStore`]). Most messages come with a room key that this
//! device already has. The first ones of a new room key do not: the key waits
//! on the server as a to-device message until the next sync. The reader asks
//! for the waiting to-device messages from where the app's last sync ended,
//! decrypts them with a copy of the Olm sessions in memory, takes the room
//! keys and forgets the rest. It never stores the token of that answer, so the
//! server keeps every message for the app, and it never stores a changed Olm
//! session or that it saw a message, so the app decrypts each message as if
//! for the first time. That matters: some of them carry what only the app can
//! handle, such as the settings of a private chat or a contact's new key.
//!
//! The server hands out at most 100 to-device messages at once and deletes
//! those before the token of the next request, so the reader never asks for
//! a second batch. A room key behind the first 100 stays unknown until the
//! app syncs, and the caller shows a notification without the content.
//!
//! It also sends nothing: what the SDK's crypto machine would send after a
//! sync, such as new one-time keys, waits for the app, and so does the renewal
//! of an access token.
//!
//! # Only stores of its own version
//!
//! The SDK changes its stores to the form of its own version when it opens
//! them. That is the app's to do, not that of a process with little time and
//! memory, so the reader first looks at [`crate::store_version`].

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use matrix_sdk::deserialized_responses::{TimelineEvent, UnableToDecryptInfo};
use matrix_sdk::reqwest::{self, Response, redirect};
use matrix_sdk::ruma::api::client::sync::sync_events::DeviceLists;
use matrix_sdk::ruma::events::AnyToDeviceEvent;
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{DeviceId, OwnedDeviceId, OwnedRoomId, OwnedUserId, RoomId, TransactionId, UserId};
use matrix_sdk::{SqliteCryptoStore, SqliteStateStore, SqliteStoreConfig};
use matrix_sdk_base::cross_process_lock::CrossProcessLockGeneration;
use matrix_sdk_base::crypto::olm::{
    Curve25519PublicKey, InboundGroupSession, OlmMessageHash, OutboundGroupSession, PrivateCrossSigningIdentity,
    SenderDataType,
};
use matrix_sdk_base::crypto::store::types::{
    BackupKeys, Changes, DehydratedDeviceKey, PendingChanges, RoomKeyCounts, RoomKeyWithheldEntry,
    RoomPendingKeyBundleDetails, RoomSettings, StoredRoomKeyBundleData, TrackedUser,
};
use matrix_sdk_base::crypto::store::{CryptoStore, CryptoStoreError, DynCryptoStore, IntoCryptoStore};
use matrix_sdk_base::crypto::types::events::room::encrypted::EncryptedEvent;
use matrix_sdk_base::crypto::{
    Account, DecryptionSettings, DeviceData, EncryptionSyncChanges, GossipRequest, OlmMachine, OlmMachineBuilder,
    RoomEventDecryptionResult, SecretInfo, Session, TrustRequirement, UserIdentityData,
};
use matrix_sdk_base::store::{StateStore, StateStoreDataKey, StateStoreDataValue};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use usir_types::error::codes;
use usir_types::matrix::{EventReader, KeyRule, RoomEvent, Session as AccountSession};
use usir_types::{ErrorKind, EventId, Result as UsirResult, RoomId as RoomIdent, UsirError};
use zeroize::Zeroizing;

use crate::client::{MatrixConfig, not_shown, parse_event, parse_room, parse_user};
use crate::convert::{self, Senders};
use crate::key_rules::shows;
use crate::store_version;

/// How long the server may take for one answer. The system ends an iOS
/// notification extension after about 30 seconds, and the reader asks at most
/// twice.
const PATIENCE: Duration = Duration::from_secs(10);

/// The most bytes of an answer with one event. The event itself has at most
/// 65,536; the server may add to it, above all a later edit.
const MOST_OF_AN_EVENT: usize = 512 * 1024;

/// The most bytes of an answer with up to 100 to-device messages. One that
/// carries a room key has about 2,000.
const MOST_WAITING: usize = 2 * 1024 * 1024;

/// The SDK's crypto store without its writes: room keys that would be saved
/// are kept in memory, everything else is dropped.
struct ReadOnlyCryptoStore {
    inner: Arc<DynCryptoStore>,
    received: Mutex<HashMap<(OwnedRoomId, String), InboundGroupSession>>,
}

impl ReadOnlyCryptoStore {
    fn received(&self) -> MutexGuard<'_, HashMap<(OwnedRoomId, String), InboundGroupSession>> {
        self.received.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn keep(&self, sessions: Vec<InboundGroupSession>) {
        let mut received = self.received();
        for session in sessions {
            let key = (session.room_id().to_owned(), session.session_id().to_owned());
            received.insert(key, session);
        }
    }
}

impl fmt::Debug for ReadOnlyCryptoStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadOnlyCryptoStore").finish_non_exhaustive()
    }
}

#[async_trait_crate::async_trait]
impl CryptoStore for ReadOnlyCryptoStore {
    type Error = CryptoStoreError;

    // What the machine would store.

    /// Keeps the room keys, for the event that is about to be decrypted.
    async fn save_changes(&self, changes: Changes) -> Result<(), Self::Error> {
        self.keep(changes.inbound_group_sessions);
        Ok(())
    }

    async fn save_pending_changes(&self, _changes: PendingChanges) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn save_inbound_group_sessions(
        &self,
        sessions: Vec<InboundGroupSession>,
        _backed_up_to_version: Option<&str>,
    ) -> Result<(), Self::Error> {
        self.keep(sessions);
        Ok(())
    }

    async fn mark_inbound_group_sessions_as_backed_up(
        &self,
        _backup_version: &str,
        _room_and_session_ids: &[(&RoomId, &str)],
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn reset_backup_state(&self) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn delete_dehydrated_device_pickle_key(&self) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn save_tracked_users(&self, _users: &[(&UserId, bool)]) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn delete_outgoing_secret_requests(&self, _request_id: &TransactionId) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn delete_secrets_from_inbox(&self, _secret_name: &SecretName) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn set_custom_value(&self, _key: &str, _value: Vec<u8>) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn remove_custom_value(&self, _key: &str) -> Result<(), Self::Error> {
        Ok(())
    }

    /// Nothing here needs a lock, since nothing is written.
    async fn try_take_leased_lock(
        &self,
        _lease_duration_ms: u32,
        _key: &str,
        _holder: &str,
    ) -> Result<Option<CrossProcessLockGeneration>, Self::Error> {
        Ok(None)
    }

    async fn delete_next_batch_token(&self) -> Result<(), Self::Error> {
        Ok(())
    }

    // What it reads.

    async fn get_inbound_group_session(
        &self,
        room_id: &RoomId,
        session_id: &str,
    ) -> Result<Option<InboundGroupSession>, Self::Error> {
        let received = self
            .received()
            .get(&(room_id.to_owned(), session_id.to_owned()))
            .cloned();
        match received {
            Some(session) => Ok(Some(session)),
            None => self.inner.get_inbound_group_session(room_id, session_id).await,
        }
    }

    /// None: the reader never asks for the devices of an account, and the
    /// members of all encrypted rooms can be tens of thousands.
    async fn load_tracked_users(&self) -> Result<Vec<TrackedUser>, Self::Error> {
        Ok(Vec::new())
    }

    async fn load_account(&self) -> Result<Option<Account>, Self::Error> {
        self.inner.load_account().await
    }

    async fn load_identity(&self) -> Result<Option<PrivateCrossSigningIdentity>, Self::Error> {
        self.inner.load_identity().await
    }

    async fn get_sessions(&self, sender_key: &str) -> Result<Option<Vec<Session>>, Self::Error> {
        self.inner.get_sessions(sender_key).await
    }

    async fn get_withheld_info(
        &self,
        room_id: &RoomId,
        session_id: &str,
    ) -> Result<Option<RoomKeyWithheldEntry>, Self::Error> {
        self.inner.get_withheld_info(room_id, session_id).await
    }

    async fn get_withheld_sessions_by_room_id(
        &self,
        room_id: &RoomId,
    ) -> Result<Vec<RoomKeyWithheldEntry>, Self::Error> {
        self.inner.get_withheld_sessions_by_room_id(room_id).await
    }

    async fn get_inbound_group_sessions(&self) -> Result<Vec<InboundGroupSession>, Self::Error> {
        self.inner.get_inbound_group_sessions().await
    }

    async fn inbound_group_session_counts(&self, backup_version: Option<&str>) -> Result<RoomKeyCounts, Self::Error> {
        self.inner.inbound_group_session_counts(backup_version).await
    }

    async fn get_inbound_group_sessions_by_room_id(
        &self,
        room_id: &RoomId,
    ) -> Result<Vec<InboundGroupSession>, Self::Error> {
        self.inner.get_inbound_group_sessions_by_room_id(room_id).await
    }

    async fn get_inbound_group_sessions_for_device_batch(
        &self,
        curve_key: Curve25519PublicKey,
        sender_data_type: SenderDataType,
        after_session_id: Option<String>,
        limit: usize,
    ) -> Result<Vec<InboundGroupSession>, Self::Error> {
        self.inner
            .get_inbound_group_sessions_for_device_batch(curve_key, sender_data_type, after_session_id, limit)
            .await
    }

    async fn inbound_group_sessions_for_backup(
        &self,
        backup_version: &str,
        limit: usize,
    ) -> Result<Vec<InboundGroupSession>, Self::Error> {
        self.inner
            .inbound_group_sessions_for_backup(backup_version, limit)
            .await
    }

    async fn load_backup_keys(&self) -> Result<BackupKeys, Self::Error> {
        self.inner.load_backup_keys().await
    }

    async fn load_dehydrated_device_pickle_key(&self) -> Result<Option<DehydratedDeviceKey>, Self::Error> {
        self.inner.load_dehydrated_device_pickle_key().await
    }

    async fn get_outbound_group_session(&self, room_id: &RoomId) -> Result<Option<OutboundGroupSession>, Self::Error> {
        self.inner.get_outbound_group_session(room_id).await
    }

    async fn get_device(&self, user_id: &UserId, device_id: &DeviceId) -> Result<Option<DeviceData>, Self::Error> {
        self.inner.get_device(user_id, device_id).await
    }

    async fn get_user_devices(&self, user_id: &UserId) -> Result<HashMap<OwnedDeviceId, DeviceData>, Self::Error> {
        self.inner.get_user_devices(user_id).await
    }

    async fn get_own_device(&self) -> Result<DeviceData, Self::Error> {
        self.inner.get_own_device().await
    }

    async fn get_user_identity(&self, user_id: &UserId) -> Result<Option<UserIdentityData>, Self::Error> {
        self.inner.get_user_identity(user_id).await
    }

    async fn is_message_known(&self, message_hash: &OlmMessageHash) -> Result<bool, Self::Error> {
        self.inner.is_message_known(message_hash).await
    }

    async fn get_outgoing_secret_requests(
        &self,
        request_id: &TransactionId,
    ) -> Result<Option<GossipRequest>, Self::Error> {
        self.inner.get_outgoing_secret_requests(request_id).await
    }

    async fn get_secret_request_by_info(&self, secret_info: &SecretInfo) -> Result<Option<GossipRequest>, Self::Error> {
        self.inner.get_secret_request_by_info(secret_info).await
    }

    async fn get_unsent_secret_requests(&self) -> Result<Vec<GossipRequest>, Self::Error> {
        self.inner.get_unsent_secret_requests().await
    }

    async fn get_secrets_from_inbox(&self, secret_name: &SecretName) -> Result<Vec<Zeroizing<String>>, Self::Error> {
        self.inner.get_secrets_from_inbox(secret_name).await
    }

    async fn get_room_settings(&self, room_id: &RoomId) -> Result<Option<RoomSettings>, Self::Error> {
        self.inner.get_room_settings(room_id).await
    }

    async fn get_received_room_key_bundle_data(
        &self,
        room_id: &RoomId,
        user_id: &UserId,
    ) -> Result<Option<StoredRoomKeyBundleData>, Self::Error> {
        self.inner.get_received_room_key_bundle_data(room_id, user_id).await
    }

    async fn get_pending_key_bundle_details_for_room(
        &self,
        room_id: &RoomId,
    ) -> Result<Option<RoomPendingKeyBundleDetails>, Self::Error> {
        self.inner.get_pending_key_bundle_details_for_room(room_id).await
    }

    async fn get_all_rooms_pending_key_bundles(&self) -> Result<Vec<RoomPendingKeyBundleDetails>, Self::Error> {
        self.inner.get_all_rooms_pending_key_bundles().await
    }

    async fn has_downloaded_all_room_keys(&self, room_id: &RoomId) -> Result<bool, Self::Error> {
        self.inner.has_downloaded_all_room_keys(room_id).await
    }

    async fn get_custom_value(&self, key: &str) -> Result<Option<Vec<u8>>, Self::Error> {
        self.inner.get_custom_value(key).await
    }

    async fn next_batch_token(&self) -> Result<Option<String>, Self::Error> {
        self.inner.next_batch_token().await
    }

    async fn close(&self) -> Result<(), Self::Error> {
        self.inner.close().await
    }

    async fn reopen(&self) -> Result<(), Self::Error> {
        self.inner.reopen().await
    }

    async fn get_size(&self) -> Result<Option<usize>, Self::Error> {
        self.inner.get_size().await
    }
}

/// Reads single events for notifications; see the module documentation.
pub struct MatrixReader {
    http: reqwest::Client,
    homeserver_url: String,
    access_token: String,
    user_id: OwnedUserId,
    device_id: OwnedDeviceId,
    stores: SqliteStoreConfig,
    crypto: Arc<DynCryptoStore>,
}

impl MatrixReader {
    /// Opens the crypto store that a [`crate::MatrixClient`] with `config` and
    /// `store_key` keeps for the device of `session`. Makes no request.
    ///
    /// Fails with `Conflict` while the app has to open its stores first, after
    /// an update for example, and with `Unauthorized` when they are not those
    /// of this device.
    pub async fn open(config: &MatrixConfig, store_key: &[u8; 32], session: &AccountSession) -> UsirResult<Self> {
        if !store_version::is_ours(&config.store_dir) {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::INVALID_INPUT,
                "the app has not opened its stores with this version yet",
            ));
        }
        let user_id = parse_user(&session.user_id)?;
        let device_id: OwnedDeviceId = session.device_id.as_str().into();
        let stores = SqliteStoreConfig::with_low_memory_config(&config.store_dir)
            .key(Some(store_key))
            // The app does this when it opens them.
            .optimize(false);
        let disk = SqliteCryptoStore::open_with_config(&stores)
            .await
            .map_err(|e| UsirError::internal(format!("open the crypto store: {e}")))?;
        let crypto = ReadOnlyCryptoStore {
            inner: disk.into_crypto_store(),
            received: Mutex::default(),
        }
        .into_crypto_store();
        // For a store without an account the crypto machine makes a new one,
        // which could read nothing.
        let account = crypto
            .load_account()
            .await
            .map_err(|e| UsirError::internal(format!("read the keys of this device: {e}")))?;
        if account.is_none_or(|account| account.user_id != user_id || account.device_id != device_id) {
            return Err(UsirError::no_session());
        }
        let http = reqwest::Client::builder()
            .timeout(PATIENCE)
            .redirect(redirect::Policy::none())
            .build()
            .map_err(|e| UsirError::internal(format!("set up HTTP: {e}")))?;
        Ok(Self {
            http,
            homeserver_url: config.homeserver_url.clone(),
            access_token: session.access_token.clone(),
            user_id,
            device_id,
            stores,
            crypto,
        })
    }

    /// A crypto machine with the keys of this device as the app stored them.
    /// A new one for every use: it changes its keys in memory as it decrypts,
    /// and the server hands out the same messages again the next time.
    async fn machine(&self) -> UsirResult<OlmMachine> {
        OlmMachineBuilder::new(&self.user_id, &self.device_id)
            .with_crypto_store(Arc::clone(&self.crypto))
            .build()
            .await
            .map_err(|e| UsirError::internal(format!("open the crypto machine: {e}")))
    }

    /// Whether this device has the room key `session_id` of `room`.
    async fn has_key(&self, room: &RoomId, session_id: &str) -> UsirResult<bool> {
        let session = self
            .crypto
            .get_inbound_group_session(room, session_id)
            .await
            .map_err(|e| UsirError::internal(format!("read the room key: {e}")))?;
        Ok(session.is_some())
    }

    /// Takes the room keys among the to-device messages that wait for the
    /// app's next sync, and leaves the messages there.
    async fn receive_waiting(&self) -> UsirResult<()> {
        let state = SqliteStateStore::open_with_config(&self.stores)
            .await
            .map_err(|e| UsirError::internal(format!("open the state store: {e}")))?;
        let since = state
            .get_kv_data(StateStoreDataKey::SyncToken)
            .await
            .map_err(|e| UsirError::internal(format!("read the sync token: {e}")))?
            .and_then(StateStoreDataValue::into_sync_token);
        // The first sync is long, and it is the app's.
        let Some(since) = since else {
            return Ok(());
        };
        let query = [
            ("since", since.as_str()),
            ("timeout", "0"),
            ("set_presence", "offline"),
            (
                "filter",
                r#"{"room":{"rooms":[]},"presence":{"types":[]},"account_data":{"types":[]}}"#,
            ),
        ];
        let waiting: Waiting = self.get(&["sync"], &query, MOST_WAITING).await?;
        let changes = EncryptionSyncChanges {
            to_device_events: waiting.to_device.events,
            changed_devices: &DeviceLists::default(),
            one_time_keys_counts: &BTreeMap::new(),
            unused_fallback_keys: None,
            next_batch_token: None,
        };
        self.machine()
            .await?
            .receive_sync_changes(changes, &settings())
            .await
            .map_err(|e| UsirError::internal(format!("read the waiting messages: {e}")))?;
        Ok(())
    }

    /// Asks the server's client API. Reads at most `most` bytes of the answer.
    async fn get<T: DeserializeOwned>(&self, path: &[&str], query: &[(&str, &str)], most: usize) -> UsirResult<T> {
        let step = path[0];
        let no_address = || UsirError::invalid_input("not the address of a homeserver");
        let mut url = reqwest::Url::parse(&self.homeserver_url).map_err(|_| no_address())?;
        url.path_segments_mut()
            .map_err(|()| no_address())?
            .pop_if_empty()
            .extend(["_matrix", "client", "v3"])
            .extend(path);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let request = self.http.get(url).bearer_auth(&self.access_token);
        let response = request.send().await.map_err(|e| failed(step, &e))?;
        let status = response.status().as_u16();
        let body = body(step, response, most).await?;
        if status != 200 {
            let fields: Map<String, Value> = serde_json::from_slice(&body).unwrap_or_default();
            return Err(UsirError::from_answer(step, status, &fields));
        }
        serde_json::from_slice(&body).map_err(|_| unreadable(step))
    }
}

#[async_trait]
impl EventReader for MatrixReader {
    async fn event(&self, room: &RoomIdent, event: &EventId, rule: &KeyRule) -> UsirResult<RoomEvent> {
        let room_id = parse_room(room)?;
        let event_id = parse_event(event)?;
        let path = ["rooms", room_id.as_str(), "event", event_id.as_str()];
        let raw: Box<RawValue> = self.get(&path, &[], MOST_OF_AN_EVENT).await?;
        let fields: EncryptedFields = serde_json::from_str(raw.get()).map_err(|_| unreadable("rooms"))?;
        let found = if fields.event_type == "m.room.encrypted" {
            // A redacted message does not say which key it had.
            if let Some(session_id) = &fields.content.session_id
                && !self.has_key(&room_id, session_id).await?
            {
                self.receive_waiting().await?;
            }
            let encrypted: Raw<EncryptedEvent> = Raw::from_json(raw);
            let outcome = self
                .machine()
                .await?
                .try_decrypt_room_event(&encrypted, &room_id, &settings())
                .await
                .map_err(|e| UsirError::internal(format!("decrypt the event: {e}")))?;
            match outcome {
                RoomEventDecryptionResult::Decrypted(decrypted) => TimelineEvent::from_decrypted(decrypted, None),
                RoomEventDecryptionResult::UnableToDecrypt(why) => cannot_decrypt(encrypted, why),
            }
        } else {
            TimelineEvent::from_plaintext(Raw::from_json(raw))
        };
        if convert::is_deleted(&found) {
            return Err(not_shown("the message was deleted"));
        }
        let senders = Senders::of(self.crypto.as_ref(), &[(&room_id, std::slice::from_ref(&found))], &[]).await?;
        let found = convert::room_event(&room_id, &found, &senders)
            .filter(|found| found.event_id == *event)
            .ok_or_else(|| unreadable("rooms"))?;
        if !shows(rule, &self.user_id, &found.sender) {
            return Err(not_shown("the event is not shown in this direct chat"));
        }
        Ok(found)
    }
}

fn cannot_decrypt(event: Raw<EncryptedEvent>, why: UnableToDecryptInfo) -> TimelineEvent {
    TimelineEvent::from_utd(event.cast_unchecked(), why)
}

/// How the app's client decrypts, too.
fn settings() -> DecryptionSettings {
    DecryptionSettings {
        sender_device_trust_requirement: TrustRequirement::Untrusted,
    }
}

/// The body of `response`, which must not have more than `most` bytes.
async fn body(step: &str, mut response: Response, most: usize) -> UsirResult<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| failed(step, &e))? {
        if body.len() + chunk.len() > most {
            return Err(UsirError::internal(format!("{step}: the answer is too long")));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The error text can name the server, so it stays out.
fn failed(step: &str, err: &reqwest::Error) -> UsirError {
    UsirError::network(format!(
        "{step}: request failed (timeout: {}, connect: {})",
        err.is_timeout(),
        err.is_connect()
    ))
}

fn unreadable(step: &str) -> UsirError {
    UsirError::internal(format!("{step}: the server sent something that cannot be read"))
}

#[derive(Deserialize)]
struct EncryptedFields {
    #[serde(rename = "type")]
    event_type: String,
    #[serde(default)]
    content: EncryptedContent,
}

#[derive(Default, Deserialize)]
struct EncryptedContent {
    session_id: Option<String>,
}

/// What a sync without rooms brings.
#[derive(Deserialize)]
struct Waiting {
    #[serde(default)]
    to_device: ToDevice,
}

#[derive(Default, Deserialize)]
struct ToDevice {
    #[serde(default)]
    events: Vec<Raw<AnyToDeviceEvent>>,
}
