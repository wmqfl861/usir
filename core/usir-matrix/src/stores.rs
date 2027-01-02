// SPDX-License-Identifier: AGPL-3.0-only

//! The state store and the crypto store handed to matrix-sdk: the SDK's own
//! SQLite stores, wrapped so that the key recipient rules
//! ([`crate::key_rules`]) hold inside the SDK.
//!
//! Both wrappers pass every call through unchanged except these:
//! - [`KeyRuleStateStore`] narrows `get_user_ids`, the list of accounts a
//!   room key is shared with, to the recipients of the room's rule;
//! - [`KeyRuleStateStore`] stores the list of all members of a room, which
//!   the SDK asks the server for, without those of whom a sync has told in
//!   the meantime ([`crate::lists::Told`]);
//! - [`KeyRuleCryptoStore`] checks `save_changes` before it stores an
//!   outbound room key with to-device messages waiting to carry it, and
//!   refuses the save when one of those devices is not allowed, for which it
//!   reads the members of a community's space in the state store itself;
//! - [`KeyRuleCryptoStore`] answers `get_inbound_group_sessions_by_room_id`,
//!   which the SDK only uses to build the key bundle of a history invite,
//!   with the sessions [`crate::history`] lets through, and notes as used
//!   now the sessions it saves from a key bundle, never those from the key
//!   backup, and the room keys this device sends with;
//! - [`KeyRuleCryptoStore`] fails `get_user_identity` within a history
//!   invite that expects another identity of the invitee;
//! - [`KeyRuleCryptoStore`] answers `inbound_group_sessions_for_backup`, what
//!   the SDK is about to upload to the key backup, with nothing while a key
//!   rotation pauses this device ([`crate::pause`]), and then neither stores
//!   nor shows a backup key that another device of the account sent;
//! - [`KeyRuleCryptoStore`] marks a room key as backed up only while the copy
//!   it has is the one that was uploaded ([`HandedOut`]), and hands every
//!   room key out for upload as if its sender had given it to this device;
//! - [`KeyRuleCryptoStore`] leaves out of `save_inbound_group_sessions`, by
//!   which room keys come from a key backup, a key bundle or a file, those
//!   under the ID of another session ([`crate::room_keys::is_its_id`]);
//! - [`KeyRuleCryptoStore`] keeps the requests for the account's private keys
//!   out of `get_unsent_secret_requests`, what the SDK is about to send, until
//!   the other device can answer them ([`crate::verification`]);
//! - [`KeyRuleCryptoStore`] tells of every room key that it has stored, and
//!   of those from an account whose identity it has stored ([`Arrivals`]). It
//!   notes the peers of direct chats whose devices or identity it has stored
//!   anew or deleted ([`KeyRules::take_changed_peers`]);
//! - [`KeyRuleCryptoStore`] stores what a sync brings as a whole or not at all
//!   ([`crate::taking_in`]);
//! - [`KeyRuleCryptoStore`] notes the rooms of the room keys that it stores
//!   ([`KeyRooms`]);
//! - [`KeyRuleCryptoStore`] tells when the SDK has marked an account whose
//!   devices it has to ask for, and when it asks ([`Outdated`]).
//!
//! The SDK upgrade checklists in `docs/adr/0008-key-recipient-rules.md`,
//! `docs/adr/0009-history-key-bundles.md` and `docs/adr/0015-key-rotation.md`
//! list what to compare when the traits change.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use async_trait_crate::async_trait;
use futures::future;
use futures::lock::{Mutex as AsyncMutex, MutexGuard as AsyncMutexGuard};
use matrix_sdk::ruma::events::presence::PresenceEvent;
use matrix_sdk::ruma::events::receipt::{Receipt, ReceiptThread, ReceiptType};
use matrix_sdk::ruma::events::secret::request::SecretName;
use matrix_sdk::ruma::events::{
    AnyGlobalAccountDataEvent, AnyRoomAccountDataEvent, GlobalAccountDataEventType, RoomAccountDataEventType,
    StateEventType,
};
use matrix_sdk::ruma::profile::UserProfile;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{
    DeviceId, EventId, MilliSecondsSinceUnixEpoch, OwnedDeviceId, OwnedEventId, OwnedRoomId, OwnedTransactionId,
    OwnedUserId, RoomId, TransactionId, UserId,
};
use matrix_sdk_base::cross_process_lock::CrossProcessLockGeneration;
use matrix_sdk_base::crypto::olm::{
    Curve25519PublicKey, InboundGroupSession, OlmMessageHash, OutboundGroupSession, PickledInboundGroupSession,
    PrivateCrossSigningIdentity, SenderDataType,
};
use matrix_sdk_base::crypto::store::types::{
    BackupKeys, Changes, DehydratedDeviceKey, DeviceChanges, IdentityChanges, PendingChanges, RoomKeyCounts,
    RoomKeyWithheldEntry, RoomPendingKeyBundleDetails, RoomSettings, StoredRoomKeyBundleData, TrackedUser,
};
use matrix_sdk_base::crypto::store::{CryptoStore, CryptoStoreError, DynCryptoStore};
use matrix_sdk_base::crypto::{Account, DeviceData, GossipRequest, SecretInfo, Session, UserIdentityData};
use matrix_sdk_base::deserialized_responses::{DisplayName, RawAnySyncOrStrippedState};
use matrix_sdk_base::store::{
    ChildTransactionId, DependentQueuedRequest, DependentQueuedRequestKind, DynStateStore, QueueWedgeError,
    QueuedRequest, QueuedRequestKind, RoomLoadSettings, SentRequestKey, StateStore, StateStoreDataKey,
    StateStoreDataValue, StoredThreadSubscription,
};
use matrix_sdk_base::{MinimalRoomMemberEvent, RoomInfo, RoomMemberships, StateChanges, StoreError};
use zeroize::Zeroizing;

use crate::given_keys::GivenKeys;
use crate::history::{self, History};
use crate::key_rooms::KeyRooms;
use crate::key_rules::KeyRules;
use crate::lists::Told;
use crate::outdated::Outdated;
use crate::pause::RotationPause;
use crate::room_keys::{self, Arrivals, Keys};
use crate::taking_in;
use crate::verification::SecretRequests;

/// The SDK's state store with `get_user_ids` narrowed by the key rules, and
/// with whole lists of members that are no older than the last sync.
pub(crate) struct KeyRuleStateStore {
    pub(crate) inner: Arc<DynStateStore>,
    pub(crate) rules: Arc<KeyRules>,
    pub(crate) told: Arc<Told>,
}

impl fmt::Debug for KeyRuleStateStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyRuleStateStore").finish_non_exhaustive()
    }
}

#[async_trait]
impl StateStore for KeyRuleStateStore {
    type Error = StoreError;

    /// The accounts of `room_id` with one of `memberships`, narrowed to the
    /// recipients of the room's key rule. matrix-sdk shares room keys with
    /// the devices of exactly these accounts.
    async fn get_user_ids(
        &self,
        room_id: &RoomId,
        memberships: RoomMemberships,
    ) -> Result<Vec<OwnedUserId>, Self::Error> {
        let users = self.inner.get_user_ids(room_id, memberships).await?;
        self.rules.narrow(room_id, users, self.inner.as_ref()).await
    }

    async fn get_kv_data(&self, key: StateStoreDataKey<'_>) -> Result<Option<StateStoreDataValue>, Self::Error> {
        self.inner.get_kv_data(key).await
    }

    async fn set_kv_data(&self, key: StateStoreDataKey<'_>, value: StateStoreDataValue) -> Result<(), Self::Error> {
        self.inner.set_kv_data(key, value).await
    }

    async fn remove_kv_data(&self, key: StateStoreDataKey<'_>) -> Result<(), Self::Error> {
        self.inner.remove_kv_data(key).await
    }

    async fn save_changes(&self, changes: &StateChanges) -> Result<(), Self::Error> {
        self.told
            .save(&self.inner, changes, self.rules.own_user().as_deref())
            .await
    }

    async fn get_presence_event(&self, user_id: &UserId) -> Result<Option<Raw<PresenceEvent>>, Self::Error> {
        self.inner.get_presence_event(user_id).await
    }

    async fn get_presence_events(&self, user_ids: &[OwnedUserId]) -> Result<Vec<Raw<PresenceEvent>>, Self::Error> {
        self.inner.get_presence_events(user_ids).await
    }

    async fn get_state_event(
        &self,
        room_id: &RoomId,
        event_type: StateEventType,
        state_key: &str,
    ) -> Result<Option<RawAnySyncOrStrippedState>, Self::Error> {
        self.inner.get_state_event(room_id, event_type, state_key).await
    }

    async fn get_state_events(
        &self,
        room_id: &RoomId,
        event_type: StateEventType,
    ) -> Result<Vec<RawAnySyncOrStrippedState>, Self::Error> {
        self.inner.get_state_events(room_id, event_type).await
    }

    async fn get_state_events_for_keys(
        &self,
        room_id: &RoomId,
        event_type: StateEventType,
        state_keys: &[&str],
    ) -> Result<Vec<RawAnySyncOrStrippedState>, Self::Error> {
        self.inner
            .get_state_events_for_keys(room_id, event_type, state_keys)
            .await
    }

    async fn get_profile(
        &self,
        room_id: &RoomId,
        user_id: &UserId,
    ) -> Result<Option<MinimalRoomMemberEvent>, Self::Error> {
        self.inner.get_profile(room_id, user_id).await
    }

    async fn get_profiles<'a>(
        &self,
        room_id: &RoomId,
        user_ids: &'a [OwnedUserId],
    ) -> Result<BTreeMap<&'a UserId, MinimalRoomMemberEvent>, Self::Error> {
        self.inner.get_profiles(room_id, user_ids).await
    }

    async fn get_room_infos(&self, room_load_settings: &RoomLoadSettings) -> Result<Vec<RoomInfo>, Self::Error> {
        self.inner.get_room_infos(room_load_settings).await
    }

    async fn get_users_with_display_name(
        &self,
        room_id: &RoomId,
        display_name: &DisplayName,
    ) -> Result<BTreeSet<OwnedUserId>, Self::Error> {
        self.inner.get_users_with_display_name(room_id, display_name).await
    }

    async fn get_users_with_display_names<'a>(
        &self,
        room_id: &RoomId,
        display_names: &'a [DisplayName],
    ) -> Result<HashMap<&'a DisplayName, BTreeSet<OwnedUserId>>, Self::Error> {
        self.inner.get_users_with_display_names(room_id, display_names).await
    }

    async fn get_account_data_event(
        &self,
        event_type: GlobalAccountDataEventType,
    ) -> Result<Option<Raw<AnyGlobalAccountDataEvent>>, Self::Error> {
        self.inner.get_account_data_event(event_type).await
    }

    async fn get_room_account_data_event(
        &self,
        room_id: &RoomId,
        event_type: RoomAccountDataEventType,
    ) -> Result<Option<Raw<AnyRoomAccountDataEvent>>, Self::Error> {
        self.inner.get_room_account_data_event(room_id, event_type).await
    }

    async fn get_user_room_receipt_event(
        &self,
        room_id: &RoomId,
        receipt_type: ReceiptType,
        receipt_thread: &ReceiptThread,
        user_id: &UserId,
    ) -> Result<Option<(OwnedEventId, Receipt)>, Self::Error> {
        self.inner
            .get_user_room_receipt_event(room_id, receipt_type, receipt_thread, user_id)
            .await
    }

    async fn get_event_room_receipt_events(
        &self,
        room_id: &RoomId,
        receipt_type: ReceiptType,
        receipt_thread: &ReceiptThread,
        event_id: &EventId,
    ) -> Result<Vec<(OwnedUserId, Receipt)>, Self::Error> {
        self.inner
            .get_event_room_receipt_events(room_id, receipt_type, receipt_thread, event_id)
            .await
    }

    async fn get_custom_value(&self, key: &[u8]) -> Result<Option<Vec<u8>>, Self::Error> {
        self.inner.get_custom_value(key).await
    }

    async fn set_custom_value(&self, key: &[u8], value: Vec<u8>) -> Result<Option<Vec<u8>>, Self::Error> {
        self.inner.set_custom_value(key, value).await
    }

    async fn set_custom_value_no_read(&self, key: &[u8], value: Vec<u8>) -> Result<(), Self::Error> {
        self.inner.set_custom_value_no_read(key, value).await
    }

    async fn remove_custom_value(&self, key: &[u8]) -> Result<Option<Vec<u8>>, Self::Error> {
        self.inner.remove_custom_value(key).await
    }

    async fn remove_room(&self, room_id: &RoomId) -> Result<(), Self::Error> {
        self.inner.remove_room(room_id).await
    }

    async fn save_send_queue_request(
        &self,
        room_id: &RoomId,
        transaction_id: OwnedTransactionId,
        created_at: MilliSecondsSinceUnixEpoch,
        content: QueuedRequestKind,
        priority: usize,
    ) -> Result<(), Self::Error> {
        self.inner
            .save_send_queue_request(room_id, transaction_id, created_at, content, priority)
            .await
    }

    async fn update_send_queue_request(
        &self,
        room_id: &RoomId,
        transaction_id: &TransactionId,
        content: QueuedRequestKind,
    ) -> Result<bool, Self::Error> {
        self.inner
            .update_send_queue_request(room_id, transaction_id, content)
            .await
    }

    async fn remove_send_queue_request(
        &self,
        room_id: &RoomId,
        transaction_id: &TransactionId,
    ) -> Result<bool, Self::Error> {
        self.inner.remove_send_queue_request(room_id, transaction_id).await
    }

    async fn load_send_queue_requests(&self, room_id: &RoomId) -> Result<Vec<QueuedRequest>, Self::Error> {
        self.inner.load_send_queue_requests(room_id).await
    }

    async fn update_send_queue_request_status(
        &self,
        room_id: &RoomId,
        transaction_id: &TransactionId,
        error: Option<QueueWedgeError>,
    ) -> Result<(), Self::Error> {
        self.inner
            .update_send_queue_request_status(room_id, transaction_id, error)
            .await
    }

    async fn load_rooms_with_unsent_requests(&self) -> Result<Vec<OwnedRoomId>, Self::Error> {
        self.inner.load_rooms_with_unsent_requests().await
    }

    async fn save_dependent_queued_request(
        &self,
        room_id: &RoomId,
        parent_txn_id: &TransactionId,
        own_txn_id: ChildTransactionId,
        created_at: MilliSecondsSinceUnixEpoch,
        content: DependentQueuedRequestKind,
    ) -> Result<(), Self::Error> {
        self.inner
            .save_dependent_queued_request(room_id, parent_txn_id, own_txn_id, created_at, content)
            .await
    }

    async fn mark_dependent_queued_requests_as_ready(
        &self,
        room_id: &RoomId,
        parent_txn_id: &TransactionId,
        sent_parent_key: SentRequestKey,
    ) -> Result<usize, Self::Error> {
        self.inner
            .mark_dependent_queued_requests_as_ready(room_id, parent_txn_id, sent_parent_key)
            .await
    }

    async fn update_dependent_queued_request(
        &self,
        room_id: &RoomId,
        own_transaction_id: &ChildTransactionId,
        new_content: DependentQueuedRequestKind,
    ) -> Result<bool, Self::Error> {
        self.inner
            .update_dependent_queued_request(room_id, own_transaction_id, new_content)
            .await
    }

    async fn remove_dependent_queued_request(
        &self,
        room_id: &RoomId,
        own_txn_id: &ChildTransactionId,
    ) -> Result<bool, Self::Error> {
        self.inner.remove_dependent_queued_request(room_id, own_txn_id).await
    }

    async fn load_dependent_queued_requests(
        &self,
        room_id: &RoomId,
    ) -> Result<Vec<DependentQueuedRequest>, Self::Error> {
        self.inner.load_dependent_queued_requests(room_id).await
    }

    async fn upsert_thread_subscriptions(
        &self,
        updates: Vec<(&RoomId, &EventId, StoredThreadSubscription)>,
    ) -> Result<(), Self::Error> {
        self.inner.upsert_thread_subscriptions(updates).await
    }

    async fn remove_thread_subscription(&self, room: &RoomId, thread_id: &EventId) -> Result<(), Self::Error> {
        self.inner.remove_thread_subscription(room, thread_id).await
    }

    async fn load_thread_subscription(
        &self,
        room: &RoomId,
        thread_id: &EventId,
    ) -> Result<Option<StoredThreadSubscription>, Self::Error> {
        self.inner.load_thread_subscription(room, thread_id).await
    }

    async fn get_global_profile(&self, user_id: &UserId) -> Result<Option<UserProfile>, Self::Error> {
        self.inner.get_global_profile(user_id).await
    }

    async fn get_global_profiles<'a>(
        &self,
        user_ids: &'a [OwnedUserId],
    ) -> Result<BTreeMap<&'a UserId, UserProfile>, Self::Error> {
        self.inner.get_global_profiles(user_ids).await
    }

    async fn get_missing_global_profiles<'a>(
        &self,
        user_ids: &'a [OwnedUserId],
    ) -> Result<Vec<&'a UserId>, Self::Error> {
        self.inner.get_missing_global_profiles(user_ids).await
    }

    async fn close(&self) -> Result<(), Self::Error> {
        self.inner.close().await
    }

    async fn reopen(&self) -> Result<(), Self::Error> {
        self.inner.reopen().await
    }

    async fn optimize(&self) -> Result<(), Self::Error> {
        self.inner.optimize().await
    }

    async fn get_size(&self) -> Result<Option<usize>, Self::Error> {
        self.inner.get_size().await
    }
}

/// The sessions whose stored copy is the one that matrix-sdk was handed last
/// for the key backup, by their IDs.
///
/// When the server has taken an upload, matrix-sdk has its sessions marked as
/// backed up by their IDs alone. A better copy that came in while the upload
/// was under way, or before a failed one was sent again, as from an old key
/// backup at the end of a key rotation, would count as backed up although the
/// server has only the later one. So nothing but these is marked, and the
/// rest is uploaded again.
#[derive(Default)]
pub(crate) struct HandedOut(AsyncMutex<HashSet<String>>);

impl HandedOut {
    /// Before `sessions` are saved; nothing is handed out or marked until the
    /// answer is dropped.
    async fn saving(&self, sessions: &[InboundGroupSession]) -> AsyncMutexGuard<'_, HashSet<String>> {
        let mut handed_out = self.0.lock().await;
        for session in sessions {
            handed_out.remove(session.session_id());
        }
        handed_out
    }

    /// Marks no session of `store` as backed up any more, and none of those
    /// of an upload that is still under way when its answer comes.
    pub(crate) async fn reset_backup_state(&self, store: &DynCryptoStore) -> Result<(), CryptoStoreError> {
        let mut handed_out = self.0.lock().await;
        handed_out.clear();
        store.reset_backup_state().await
    }
}

/// `session` as if its sender had given it to this device. matrix-sdk uploads
/// an imported one with a `forwarded_count` of 1, and Synapse replaces a copy
/// by one with a lower count even if that starts at a later message: the copy
/// that a device got when it joined the conversation late would replace the
/// one restored from an old key backup.
async fn as_given_by_its_sender(session: InboundGroupSession) -> Result<InboundGroupSession, CryptoStoreError> {
    if !session.has_been_imported() {
        return Ok(session);
    }
    let session = PickledInboundGroupSession {
        imported: false,
        ..session.pickle().await
    };
    Ok(InboundGroupSession::from_pickle(session)?)
}

/// The SDK's crypto store with a last check of the key rules before an
/// outbound room key is stored to go out, the sessions of key bundles
/// narrowed by [`History`], the key backup held back by [`RotationPause`],
/// and [`HandedOut`].
pub(crate) struct KeyRuleCryptoStore {
    pub(crate) inner: Arc<DynCryptoStore>,
    /// The state store without its wrapper, for the key rules.
    pub(crate) state: Arc<DynStateStore>,
    pub(crate) rules: Arc<KeyRules>,
    pub(crate) history: Arc<History>,
    pub(crate) pause: Arc<RotationPause>,
    pub(crate) handed_out: Arc<HandedOut>,
    pub(crate) secret_requests: Arc<SecretRequests>,
    pub(crate) arrivals: Arc<Arrivals>,
    pub(crate) key_rooms: Arc<KeyRooms>,
    pub(crate) given_keys: GivenKeys,
    pub(crate) outdated: Arc<Outdated>,
}

impl KeyRuleCryptoStore {
    /// Notes `sessions` as used now, for later history invites: the
    /// sessions of a key bundle (their messages are older) and the room
    /// keys this device sends with.
    async fn note_used_now(&self, sessions: &[(OwnedRoomId, String)]) -> Result<(), CryptoStoreError> {
        let Some(now) = self.history.now() else {
            return Ok(());
        };
        for (room, session_id) in sessions {
            history::note_used(self.inner.as_ref(), room, session_id, now).await?;
        }
        Ok(())
    }

    /// The accounts that have other devices or another identity once `changes`
    /// is saved, or devices that show something else: also that their identity
    /// vouches for one now. Whoever is new to this device counts only as the
    /// peer of a direct chat: the thousands of people in a community all are
    /// when the account has just logged in.
    async fn changed_accounts(&self, changes: &Changes) -> Result<BTreeSet<OwnedUserId>, CryptoStoreError> {
        let DeviceChanges { new, changed, deleted } = &changes.devices;
        let mut others = BTreeSet::new();
        let mut users: BTreeSet<&UserId> = new_identities(&changes.identities).into_iter().collect();
        users.extend(new.iter().chain(deleted).map(DeviceData::user_id));
        if users.is_empty() && changed.is_empty() {
            return Ok(others);
        }
        let peers = self.rules.peers();
        for user in users {
            if peers.contains(user) || self.has_keys_of(user).await? {
                others.insert(user.to_owned());
            }
        }
        for device in changed {
            let user = device.user_id();
            if others.contains(user) {
                continue;
            }
            // matrix-sdk also saves one when only its own notes on it changed,
            // such as how often a session with it broke.
            let before = self.inner.get_device(user, device.device_id()).await?;
            if before.is_none_or(|before| before.as_device_keys() != device.as_device_keys()) {
                others.insert(user.to_owned());
            }
        }
        Ok(others)
    }

    /// Whether this device knows an identity or a device of `user` already.
    async fn has_keys_of(&self, user: &UserId) -> Result<bool, CryptoStoreError> {
        let has_identity = self.inner.get_user_identity(user).await?.is_some();
        Ok(has_identity || !self.inner.get_user_devices(user).await?.is_empty())
    }

    /// The room keys of which this device can say better whose they are once
    /// `identities` is saved: those from devices that it knows already.
    ///
    /// matrix-sdk looks at the sender of a room key again, and then stores the
    /// key once more, only when something about the device is new. A server can
    /// show a device before the identity that vouches for it: Synapse does for
    /// a moment after it has heard of an account of another server for the
    /// first time.
    async fn keys_with_new_identities(&self, identities: &IdentityChanges) -> Result<Keys, CryptoStoreError> {
        let mut sender_keys = Vec::new();
        for user in new_identities(identities) {
            let devices = self.inner.get_user_devices(user).await?;
            sender_keys.extend(devices.values().filter_map(DeviceData::curve25519_key));
        }
        let unsure = [SenderDataType::UnknownDevice, SenderDataType::DeviceInfo];
        let mut keys = Keys::new();
        for sender_key in sender_keys {
            let sessions = room_keys::of_device(self.inner.as_ref(), sender_key, &unsure).await?;
            keys.extend(room_keys::names(&sessions));
        }
        Ok(keys)
    }

    /// Saves `changes` unless one of its outbound room keys has to-device
    /// messages waiting for a device that the room's key rule does not
    /// allow. matrix-sdk stores an outbound room key together with the
    /// messages that carry it, and hands those messages out for sending only
    /// after this save; a refused save therefore sends nothing, and the SDK
    /// discards that room key. Sessions from a key bundle and the room keys
    /// this device sends with count as used now, and it notes whom these are
    /// for in channels. Backup keys that other devices sent are left out while
    /// none may be taken. Whoever wants to hear of room keys hears of the new
    /// ones and of those whose sender this device knows better now.
    async fn save(&self, mut changes: Changes) -> Result<(), CryptoStoreError> {
        let of_channels = self
            .rules
            .check_outbound(
                &changes.outbound_group_sessions,
                self.inner.as_ref(),
                self.state.as_ref(),
            )
            .await?;
        if let Some(now) = self.history.now() {
            for mut key in of_channels {
                if !self.given_keys.knows_all(&key).await {
                    let readers = self.rules.readers(key.session.room_id(), self.state.as_ref()).await;
                    key.users.extend(readers.map_err(CryptoStoreError::backend)?);
                }
                self.given_keys.note(self.inner.as_ref(), &key, now).await?;
            }
        }
        let mut used_now = bundled(&changes.inbound_group_sessions);
        used_now.extend(sending(&changes.outbound_group_sessions));
        if !self.pause.takes_secrets() {
            changes
                .secrets
                .retain(|secret| secret.secret_name != SecretName::RecoveryKey);
        }
        let mut keys = room_keys::names(&changes.inbound_group_sessions);
        keys.extend(self.keys_with_new_identities(&changes.identities).await?);
        let changed = self.changed_accounts(&changes).await?;
        self.key_rooms
            .note(self.inner.as_ref(), &changes.inbound_group_sessions)
            .await?;
        let saving = self.handed_out.saving(&changes.inbound_group_sessions).await;
        self.inner.save_changes(changes).await?;
        drop(saving);
        self.arrivals.tell(&keys);
        self.rules.note_changed(changed);
        self.note_used_now(&used_now).await
    }
}

/// Whose identity is new or another one once `identities` is saved.
fn new_identities(identities: &IdentityChanges) -> Vec<&UserId> {
    let IdentityChanges {
        new,
        changed,
        unchanged: _,
    } = identities;
    new.iter().chain(changed).map(UserIdentityData::user_id).collect()
}

/// Those of `sessions` that are under their own ID.
async fn under_their_own_id(sessions: Vec<InboundGroupSession>) -> Vec<InboundGroupSession> {
    let mut kept = Vec::with_capacity(sessions.len());
    for session in sessions {
        let export = session.export().await;
        if room_keys::is_its_id(session.session_id(), &export.session_key) {
            kept.push(session);
        }
    }
    kept
}

/// The room and session ID of each session that came in a key bundle
/// (MSC4268): the SDK sets `forwarder_data` only for those.
fn bundled<'a>(sessions: impl IntoIterator<Item = &'a InboundGroupSession>) -> Vec<(OwnedRoomId, String)> {
    sessions
        .into_iter()
        .filter(|session| session.forwarder_data.is_some())
        .map(|session| (session.room_id().to_owned(), session.session_id().to_owned()))
        .collect()
}

/// The room and session ID of each room key this device still sends with:
/// the SDK saves the outbound session after each message it encrypts, so
/// a message counts even before the device sees it come back in a sync.
fn sending(sessions: &[OutboundGroupSession]) -> Vec<(OwnedRoomId, String)> {
    sessions
        .iter()
        .filter(|session| !session.invalidated())
        .map(|session| (session.room_id().to_owned(), session.session_id().to_owned()))
        .collect()
}

impl fmt::Debug for KeyRuleCryptoStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyRuleCryptoStore").finish_non_exhaustive()
    }
}

#[async_trait]
impl CryptoStore for KeyRuleCryptoStore {
    type Error = CryptoStoreError;

    /// See [`KeyRuleCryptoStore::save`].
    async fn save_changes(&self, changes: Changes) -> Result<(), Self::Error> {
        taking_in::store(changes, |changes| self.save(changes)).await
    }

    async fn load_account(&self) -> Result<Option<Account>, Self::Error> {
        self.inner.load_account().await
    }

    async fn load_identity(&self) -> Result<Option<PrivateCrossSigningIdentity>, Self::Error> {
        self.inner.load_identity().await
    }

    async fn save_pending_changes(&self, changes: PendingChanges) -> Result<(), Self::Error> {
        self.inner.save_pending_changes(changes).await
    }

    /// Saves imported sessions, without those under the ID of another
    /// session; those from a key bundle count as used now.
    /// Sessions from the key backup come with the backup version: they
    /// count as used only once this device sees them used (ADR 0009). That
    /// covers a session from a key bundle that the backup gives an earlier
    /// message index: when the stored copy's sender data ranks above the
    /// backup copy's, the SDK keeps the stored session's data, the bundle's
    /// forwarder data with it, and takes only the backup's ratchet;
    /// otherwise the backup copy replaces it. The same goes for room keys
    /// from an old key backup or a file, which come without a version
    /// ([`history::importing`]).
    async fn save_inbound_group_sessions(
        &self,
        sessions: Vec<InboundGroupSession>,
        backed_up_to_version: Option<&str>,
    ) -> Result<(), Self::Error> {
        let sessions = under_their_own_id(sessions).await;
        let bundled = match backed_up_to_version {
            Some(_) => Vec::new(),
            None if history::is_importing() => Vec::new(),
            None => bundled(&sessions),
        };
        let stored = room_keys::names(&sessions);
        self.key_rooms.note(self.inner.as_ref(), &sessions).await?;
        let saving = self.handed_out.saving(&sessions).await;
        self.inner
            .save_inbound_group_sessions(sessions, backed_up_to_version)
            .await?;
        drop(saving);
        self.arrivals.tell(&stored);
        self.note_used_now(&bundled).await
    }

    async fn get_sessions(&self, sender_key: &str) -> Result<Option<Vec<Session>>, Self::Error> {
        taking_in::step(self.inner.get_sessions(sender_key)).await
    }

    async fn get_inbound_group_session(
        &self,
        room_id: &RoomId,
        session_id: &str,
    ) -> Result<Option<InboundGroupSession>, Self::Error> {
        taking_in::step(self.inner.get_inbound_group_session(room_id, session_id)).await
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

    /// Only the SDK's `build_room_key_bundle` asks for this (0.21): the
    /// sessions of a history invite in progress that this device saw used
    /// at or after its cutoff, and outside one none, so no bundle carries
    /// keys unless the caller asked for it.
    async fn get_inbound_group_sessions_by_room_id(
        &self,
        room_id: &RoomId,
    ) -> Result<Vec<InboundGroupSession>, Self::Error> {
        let Some(cutoff) = self.history.cutoff(room_id) else {
            return Ok(Vec::new());
        };
        let mut kept = Vec::new();
        for session in self.inner.get_inbound_group_sessions_by_room_id(room_id).await? {
            let seen = history::seen(self.inner.as_ref(), room_id, session.session_id()).await?;
            if seen.is_some_and(|seen| seen >= cutoff) {
                kept.push(session);
            }
        }
        Ok(kept)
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

    /// The room keys to upload to `backup_version` next, each as if its
    /// sender had given it to this device ([`as_given_by_its_sender`]); none
    /// while a key rotation holds them back from it, which ends the SDK's
    /// upload round.
    async fn inbound_group_sessions_for_backup(
        &self,
        backup_version: &str,
        limit: usize,
    ) -> Result<Vec<InboundGroupSession>, Self::Error> {
        let mut handed_out = self.handed_out.0.lock().await;
        let sessions = self
            .inner
            .inbound_group_sessions_for_backup(backup_version, limit)
            .await?;
        // Asked after the read: a pause that began meanwhile counts.
        if !self.pause.takes_uploads(backup_version) {
            return Ok(Vec::new());
        }
        handed_out.extend(sessions.iter().map(|session| session.session_id().to_owned()));
        drop(handed_out);
        future::try_join_all(sessions.into_iter().map(as_given_by_its_sender)).await
    }

    /// Marks those of the uploaded sessions whose stored copy is still the
    /// one that was handed out ([`HandedOut`]).
    async fn mark_inbound_group_sessions_as_backed_up(
        &self,
        backup_version: &str,
        room_and_session_ids: &[(&RoomId, &str)],
    ) -> Result<(), Self::Error> {
        let mut handed_out = self.handed_out.0.lock().await;
        let uploaded: Vec<(&RoomId, &str)> = room_and_session_ids
            .iter()
            .copied()
            .filter(|(_, session_id)| handed_out.remove(*session_id))
            .collect();
        if uploaded.is_empty() {
            return Ok(());
        }
        self.inner
            .mark_inbound_group_sessions_as_backed_up(backup_version, &uploaded)
            .await
    }

    async fn reset_backup_state(&self) -> Result<(), Self::Error> {
        self.handed_out.reset_backup_state(self.inner.as_ref()).await
    }

    async fn load_backup_keys(&self) -> Result<BackupKeys, Self::Error> {
        self.inner.load_backup_keys().await
    }

    async fn load_dehydrated_device_pickle_key(&self) -> Result<Option<DehydratedDeviceKey>, Self::Error> {
        self.inner.load_dehydrated_device_pickle_key().await
    }

    async fn delete_dehydrated_device_pickle_key(&self) -> Result<(), Self::Error> {
        self.inner.delete_dehydrated_device_pickle_key().await
    }

    async fn get_outbound_group_session(&self, room_id: &RoomId) -> Result<Option<OutboundGroupSession>, Self::Error> {
        self.inner.get_outbound_group_session(room_id).await
    }

    async fn load_tracked_users(&self) -> Result<Vec<TrackedUser>, Self::Error> {
        taking_in::step(self.inner.load_tracked_users()).await
    }

    async fn save_tracked_users(&self, users: &[(&UserId, bool)]) -> Result<(), Self::Error> {
        let saved = taking_in::step(self.inner.save_tracked_users(users)).await;
        // The SDK goes by what it has in memory, also when this failed.
        if users.iter().any(|(_, marked)| *marked) {
            self.outdated.marked();
        }
        saved
    }

    async fn get_device(&self, user_id: &UserId, device_id: &DeviceId) -> Result<Option<DeviceData>, Self::Error> {
        taking_in::step(self.inner.get_device(user_id, device_id)).await
    }

    async fn get_user_devices(&self, user_id: &UserId) -> Result<HashMap<OwnedDeviceId, DeviceData>, Self::Error> {
        taking_in::step(self.inner.get_user_devices(user_id)).await
    }

    async fn get_own_device(&self) -> Result<DeviceData, Self::Error> {
        taking_in::step(self.inner.get_own_device()).await
    }

    async fn get_user_identity(&self, user_id: &UserId) -> Result<Option<UserIdentityData>, Self::Error> {
        let identity = taking_in::step(self.inner.get_user_identity(user_id)).await?;
        history::check_invitee(user_id, identity.as_ref())?;
        Ok(identity)
    }

    async fn is_message_known(&self, message_hash: &OlmMessageHash) -> Result<bool, Self::Error> {
        taking_in::step(self.inner.is_message_known(message_hash)).await
    }

    async fn get_outgoing_secret_requests(
        &self,
        request_id: &TransactionId,
    ) -> Result<Option<GossipRequest>, Self::Error> {
        taking_in::step(self.inner.get_outgoing_secret_requests(request_id)).await
    }

    async fn get_secret_request_by_info(&self, secret_info: &SecretInfo) -> Result<Option<GossipRequest>, Self::Error> {
        taking_in::step(self.inner.get_secret_request_by_info(secret_info)).await
    }

    /// The requests for room keys that are still to be sent, and those for
    /// private keys of the account while they may go out. The SDK reads them
    /// right after it has made the questions for the devices of others.
    async fn get_unsent_secret_requests(&self) -> Result<Vec<GossipRequest>, Self::Error> {
        self.outdated.asked();
        let mut requests = self.inner.get_unsent_secret_requests().await?;
        if !self.secret_requests.may_go() {
            requests.retain(|request| matches!(request.info, SecretInfo::KeyRequest(_)));
        }
        Ok(requests)
    }

    async fn delete_outgoing_secret_requests(&self, request_id: &TransactionId) -> Result<(), Self::Error> {
        self.inner.delete_outgoing_secret_requests(request_id).await
    }

    /// The secrets called `secret_name` that other devices of the account
    /// sent; no backup key while none may be taken.
    async fn get_secrets_from_inbox(&self, secret_name: &SecretName) -> Result<Vec<Zeroizing<String>>, Self::Error> {
        if *secret_name == SecretName::RecoveryKey && !self.pause.takes_secrets() {
            return Ok(Vec::new());
        }
        self.inner.get_secrets_from_inbox(secret_name).await
    }

    async fn delete_secrets_from_inbox(&self, secret_name: &SecretName) -> Result<(), Self::Error> {
        self.inner.delete_secrets_from_inbox(secret_name).await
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

    async fn set_custom_value(&self, key: &str, value: Vec<u8>) -> Result<(), Self::Error> {
        self.inner.set_custom_value(key, value).await
    }

    async fn remove_custom_value(&self, key: &str) -> Result<(), Self::Error> {
        self.inner.remove_custom_value(key).await
    }

    async fn try_take_leased_lock(
        &self,
        lease_duration_ms: u32,
        key: &str,
        holder: &str,
    ) -> Result<Option<CrossProcessLockGeneration>, Self::Error> {
        self.inner.try_take_leased_lock(lease_duration_ms, key, holder).await
    }

    async fn next_batch_token(&self) -> Result<Option<String>, Self::Error> {
        self.inner.next_batch_token().await
    }

    async fn delete_next_batch_token(&self) -> Result<(), Self::Error> {
        self.inner.delete_next_batch_token().await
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

#[cfg(test)]
mod tests {
    use futures::{FutureExt, StreamExt, TryStreamExt};
    use matrix_sdk::ruma::api::client::backup::add_backup_keys;
    use matrix_sdk::ruma::api::client::keys::get_keys;
    use matrix_sdk::ruma::{device_id, owned_device_id, owned_room_id, owned_user_id, uint, user_id};
    use matrix_sdk::{SqliteCryptoStore, SqliteStoreConfig};
    use matrix_sdk_base::crypto::OlmMachineBuilder;
    use matrix_sdk_base::crypto::olm::{ExportedRoomKey, ForwarderData, KnownSenderData, SenderData};
    use matrix_sdk_base::crypto::store::types::{BackupDecryptionKey, SecretsInboxItem};
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};
    use matrix_sdk_base::crypto::types::{DeviceKeys, EventEncryptionAlgorithm};
    use matrix_sdk_base::crypto::vodozemac::Ed25519SecretKey;
    use matrix_sdk_base::crypto::vodozemac::megolm::{GroupSession, SessionConfig};
    use matrix_sdk_base::deserialized_responses::{VerificationLevel, VerificationState};
    use matrix_sdk_base::store::IntoStateStore;
    use usir_testkit::clock::ManualClock;
    use usir_types::matrix::KeyRule;
    use usir_types::{Clock, MasterKey, Timestamp};

    use super::*;
    use crate::key_rooms;
    use crate::key_rules::Recipients;
    use crate::key_rules::tests::{Published, published, raw};

    /// A session of `room` as it comes in a key bundle (MSC4268): with the
    /// forwarder's data.
    fn bundled_session(room: &RoomId) -> InboundGroupSession {
        let signing = Ed25519SecretKey::new();
        let forwarder = ForwarderData::SenderUnverified(KnownSenderData {
            user_id: owned_user_id!("@inviter:hs1.usir.test"),
            device_id: Some(owned_device_id!("INVITER")),
            master_key: Box::new(signing.public_key()),
        });
        InboundGroupSession::new(
            Curve25519PublicKey::from_bytes([7; 32]),
            signing.public_key(),
            room,
            &GroupSession::new(SessionConfig::version_1()).session_key(),
            SenderData::unknown(),
            Some(forwarder),
            EventEncryptionAlgorithm::MegolmV1AesSha2,
            None,
            true,
        )
        .expect("a session")
    }

    /// A crypto store on `inner` with no key rules.
    fn store_on(inner: &Arc<DynCryptoStore>, history: Arc<History>, pause: Arc<RotationPause>) -> KeyRuleCryptoStore {
        KeyRuleCryptoStore {
            inner: Arc::clone(inner),
            state: matrix_sdk_base::store::MemoryStore::new().into_state_store(),
            rules: Arc::default(),
            history,
            pause,
            handed_out: Arc::default(),
            secret_requests: Arc::default(),
            arrivals: Arc::default(),
            key_rooms: Arc::default(),
            outdated: Arc::default(),
            given_keys: GivenKeys::default(),
        }
    }

    /// A new session of `room` whose room key `phone` has sent.
    fn session_of(phone: &Published, room: &RoomId, sender: SenderData) -> InboundGroupSession {
        let keys: DeviceKeys = serde_json::from_value(phone.device.clone()).expect("the keys of a device");
        InboundGroupSession::new(
            phone.key(),
            keys.ed25519_key().expect("the key it signs with"),
            room,
            &GroupSession::new(SessionConfig::version_1()).session_key(),
            sender,
            None,
            EventEncryptionAlgorithm::MegolmV1AesSha2,
            None,
            false,
        )
        .expect("a session")
    }

    /// A server can show a device without the identity that vouches for it:
    /// Synapse does for a moment after it has heard of an account of another
    /// server for the first time. When the identity comes, nothing is new
    /// about the device, and then matrix-sdk does not look again at whose the
    /// room keys from there are.
    #[test]
    fn a_new_identity_says_whose_the_keys_from_its_devices_are() {
        usir_testkit::block_on(async {
            let inner = MemoryStore::new().into_crypto_store();
            let store = store_on(&inner, Arc::new(History::new(None)), Arc::default());
            let (rules, arrivals) = (Arc::clone(&store.rules), Arc::clone(&store.arrivals));
            let store = store.into_crypto_store();
            let alice = OlmMachineBuilder::new(user_id!("@alice:hs1.usir.test"), device_id!("PHONE"))
                .with_crypto_store(Arc::clone(&store))
                .build()
                .await
                .unwrap();
            let bob = user_id!("@bob:hs2.usir.test");
            let phone = published(bob, device_id!("BOBPHONE")).await;
            let shows = async |has_identity: bool| {
                let (request, _) = alice.query_keys_for_users([bob]);
                let mut answer = get_keys::v3::Response::new();
                let devices = [(owned_device_id!("BOBPHONE"), raw(&phone.device))].into();
                answer.device_keys.insert(bob.to_owned(), devices);
                if has_identity {
                    answer.master_keys.insert(bob.to_owned(), raw(&phone.master));
                    let self_signing = raw(&phone.self_signing);
                    answer.self_signing_keys.insert(bob.to_owned(), self_signing);
                }
                alice.mark_request_as_sent(&request, &answer).await.unwrap();
            };
            let chat = KeyRule::Direct {
                peer: usir_types::UserId::new(bob.as_str()),
                master_key: MasterKey::new(&phone.master_key),
            };
            let recipients = Recipients::Peer {
                peer: bob.to_owned(),
                master_key: phone.master_key.clone(),
            };
            rules.set(owned_room_id!("!chat:hs1.usir.test"), chat, Some(recipients));
            shows(false).await;
            assert_eq!(rules.take_changed_peers(), [bob.to_owned()].into());

            let room = owned_room_id!("!room:hs1.usir.test");
            let mut senders = vec![SenderData::unknown(); 120];
            let keys = serde_json::from_value(phone.device.clone()).unwrap();
            senders.push(SenderData::device_info(keys));
            let sessions = senders.into_iter().map(|sender| session_of(&phone, &room, sender));
            let sessions: Vec<_> = sessions.collect();
            let carols = published(user_id!("@carol:hs2.usir.test"), device_id!("CAROLPHONE")).await;
            let others = vec![session_of(&carols, &room, SenderData::unknown())];
            store.save_inbound_group_sessions(others, None).await.unwrap();
            store.save_inbound_group_sessions(sessions.clone(), None).await.unwrap();
            let mut told = arrivals.subscribe();
            let mut told = || {
                let told = std::iter::from_fn(|| told.next().now_or_never().flatten());
                told.flatten().map(|(_, key)| key.into_string()).collect::<Vec<_>>()
            };
            let whose = async |session: &InboundGroupSession| {
                let info = alice.get_session_encryption_info(&room, session.session_id(), bob);
                info.await.unwrap().verification_state.clone()
            };
            let named = VerificationState::Unverified(VerificationLevel::UnverifiedIdentity);

            shows(false).await;
            assert_eq!((told(), rules.take_changed_peers()), (Vec::new(), BTreeSet::new()));
            assert_ne!(whose(&sessions[0]).await, named);
            told();
            shows(true).await;
            let mut again = told();
            again.sort();
            let mut all: Vec<_> = sessions.iter().map(|session| session.session_id().to_owned()).collect();
            all.sort();
            assert_eq!(again, all);
            assert_eq!(rules.take_changed_peers(), [bob.to_owned()].into());
            for session in &sessions {
                assert_eq!(whose(session).await, named);
            }
            told();
            shows(true).await;
            assert_eq!((told(), rules.take_changed_peers()), (Vec::new(), BTreeSet::new()));
        });
    }

    /// A sync can bring it before the app says whom it has chats with. Of the
    /// others it counts only that they change, not that they are there.
    #[test]
    fn whoever_changed_before_a_rule_names_them_counts_from_then_on() {
        usir_testkit::block_on(async {
            let inner = MemoryStore::new().into_crypto_store();
            let store = store_on(&inner, Arc::new(History::new(None)), Arc::default());
            let rules = Arc::clone(&store.rules);
            let alice = OlmMachineBuilder::new(user_id!("@alice:hs1.usir.test"), device_id!("PHONE"))
                .with_crypto_store(store.into_crypto_store())
                .build()
                .await
                .unwrap();
            let bob = user_id!("@bob:hs2.usir.test");
            let first = published(bob, device_id!("FIRST")).await;
            let second = published(bob, device_id!("SECOND")).await;
            let shows = async |devices: &[&Published]| {
                let (request, _) = alice.query_keys_for_users([bob]);
                let mut answer = get_keys::v3::Response::new();
                let devices = devices.iter().map(|it| (it.device_id.clone(), raw(&it.device)));
                answer.device_keys.insert(bob.to_owned(), devices.collect());
                alice.mark_request_as_sent(&request, &answer).await.unwrap();
            };
            let names_bob = |room: &str| {
                let chat = KeyRule::Direct {
                    peer: usir_types::UserId::new(bob.as_str()),
                    master_key: MasterKey::new(&first.master_key),
                };
                let recipients = Recipients::Peer {
                    peer: bob.to_owned(),
                    master_key: first.master_key.clone(),
                };
                rules.set(room.try_into().unwrap(), chat, Some(recipients));
                rules.take_changed_peers().into_iter().collect::<Vec<_>>()
            };
            let chat = "!chat:hs1.usir.test";

            shows(&[&first]).await;
            assert_eq!(names_bob(chat), Vec::<OwnedUserId>::new());
            for now in [&[&first, &second][..], &[&second]] {
                rules.remove(chat.try_into().unwrap());
                shows(now).await;
                assert_eq!(rules.take_changed_peers(), BTreeSet::new());
                assert_eq!(names_bob(chat), [bob]);
                // Each time is told once, and only what has changed.
                assert_eq!(names_bob("!another:hs1.usir.test"), Vec::<OwnedUserId>::new());
                rules.remove("!another:hs1.usir.test".try_into().unwrap());
                rules.remove(chat.try_into().unwrap());
                shows(now).await;
                assert_eq!(names_bob(chat), Vec::<OwnedUserId>::new());
            }
        });
    }

    /// matrix-sdk keeps the session ID that came with a room key from a key
    /// backup, a key bundle or a file. A key under the ID of another session
    /// is left out: the real one could never replace it.
    #[test]
    fn room_keys_under_the_id_of_another_session_are_left_out() {
        usir_testkit::block_on(async {
            let inner = MemoryStore::new().into_crypto_store();
            let store = store_on(&inner, Arc::new(History::new(None)), Arc::default());
            let room = owned_room_id!("!room:hs1.usir.test");
            let real = bundled_session(&room);
            let mut other = bundled_session(&room).export().await;
            other.session_id = real.session_id().to_owned();
            let other = InboundGroupSession::try_from(&other).unwrap();
            assert_eq!(other.session_id(), real.session_id());

            for version in [None, Some("1")] {
                let sessions = vec![other.clone()];
                store.save_inbound_group_sessions(sessions, version).await.unwrap();
                assert_eq!(inner.get_inbound_group_sessions().await.unwrap().len(), 0);
            }
            let sessions = vec![real.clone(), other];
            store.save_inbound_group_sessions(sessions, None).await.unwrap();
            let kept = inner.get_inbound_group_sessions().await.unwrap();
            assert_eq!(kept.len(), 1);
            let key = |session: ExportedRoomKey| session.session_key.to_base64();
            assert_eq!(key(kept[0].export().await), key(real.export().await));
        });
    }

    /// The IDs of `sessions`.
    fn ids(sessions: &[InboundGroupSession]) -> BTreeSet<String> {
        let ids = sessions.iter().map(|session| session.session_id().to_owned());
        ids.collect()
    }

    /// The IDs of `room_keys`, which an export gave.
    fn exported_ids(room_keys: &[serde_json::Value]) -> Vec<String> {
        let id = |key: &serde_json::Value| key["session_id"].as_str().expect("an ID").to_owned();
        room_keys.iter().map(id).collect()
    }

    /// The rooms of room keys are noted whichever way matrix-sdk stores them,
    /// and the keys are read by that. When the store fails in the middle, the
    /// rest comes later.
    #[test]
    fn room_keys_are_read_room_by_room() {
        usir_testkit::block_on(async {
            let dir = tempfile::tempdir().unwrap();
            let config = SqliteStoreConfig::new(dir.path()).key(Some(&[7; 32]));
            let inner = SqliteCryptoStore::open_with_config(&config).await.unwrap();
            let inner = inner.into_crypto_store();
            let store = store_on(&inner, Arc::new(History::new(None)), Arc::default());
            let rooms =
                ["!a", "!b", "!c", "!d"].map(|room| OwnedRoomId::try_from(format!("{room}:hs1.usir.test")).unwrap());
            let sessions = [3, 0, 1, 0, 2].map(|room: usize| bundled_session(&rooms[room]));
            let all = ids(&sessions);

            let [synced, from_a_file, backed_up @ ..] = sessions;
            let changes = Changes {
                inbound_group_sessions: vec![synced],
                ..Changes::default()
            };
            store.save_changes(changes).await.unwrap();
            store
                .save_inbound_group_sessions(vec![from_a_file], None)
                .await
                .unwrap();
            store
                .save_inbound_group_sessions(backed_up.into(), Some("1"))
                .await
                .unwrap();
            assert_eq!(key_rooms::load(inner.as_ref()).await.unwrap(), rooms.into());

            let mut room_keys = room_keys::export_all(Arc::clone(&inner), Arc::default()).await.unwrap();
            let mut read = vec![room_keys.next().await.unwrap().unwrap()];
            inner.close().await.unwrap();
            let failed = loop {
                match room_keys.next().await.unwrap() {
                    Ok(room_key) => read.push(room_key),
                    Err(failed) => break failed,
                }
            };
            assert_eq!(read.len(), 2, "both of the first room: {failed:?}");
            room_keys.next().await.unwrap().unwrap_err();
            inner.reopen().await.unwrap();
            read.extend(room_keys.try_collect::<Vec<_>>().await.unwrap());
            let read = exported_ids(&read);
            assert_eq!((read.len(), BTreeSet::from_iter(read)), (5, all));
        });
    }

    /// Nobody noted the rooms in a store from before that. All of its keys are
    /// read at once one time.
    #[test]
    fn room_keys_from_before_the_note_are_read_as_well() {
        usir_testkit::block_on(async {
            let inner = MemoryStore::new().into_crypto_store();
            let store = store_on(&inner, Arc::new(History::new(None)), Arc::default());
            let rooms = [
                owned_room_id!("!old:hs1.usir.test"),
                owned_room_id!("!both:hs1.usir.test"),
            ];
            let before = [&rooms[0], &rooms[1]].map(|room| bundled_session(room));
            let after = [bundled_session(&rooms[1])];
            let all = &ids(&before) | &ids(&after);
            inner.save_inbound_group_sessions(before.into(), None).await.unwrap();
            store.save_inbound_group_sessions(after.into(), None).await.unwrap();
            assert_eq!(
                key_rooms::load(inner.as_ref()).await.unwrap(),
                [rooms[1].clone()].into()
            );

            for _ in 0..2 {
                let room_keys = room_keys::export_all(Arc::clone(&inner), Arc::clone(&store.key_rooms));
                let read = room_keys.await.unwrap().try_collect::<Vec<_>>().await.unwrap();
                let read = exported_ids(&read);
                assert_eq!((read.len(), BTreeSet::from_iter(read)), (3, all.clone()));
                assert_eq!(key_rooms::load(inner.as_ref()).await.unwrap(), rooms.clone().into());
            }
        });
    }

    /// Sessions saved with a backup version come from the key backup: even
    /// with a bundle's forwarder data, which a merge keeps when the stored
    /// copy ranks higher, they are not seen used until this device sees
    /// them used. The same goes for those imported from an old key backup
    /// at the end of a key rotation. Otherwise a bundled session counts as
    /// used now.
    #[test]
    fn sessions_from_the_key_backup_are_not_seen_used() {
        usir_testkit::block_on(async {
            let clock = Arc::new(ManualClock::new(Timestamp::from_millis(1_000)));
            let history = Arc::new(History::new(Some(clock.clone())));
            let inner = MemoryStore::new().into_crypto_store();
            let store = store_on(&inner, history, Arc::default());
            let room = owned_room_id!("!room:hs1.usir.test");

            let restored = bundled_session(&room);
            let restored_id = restored.session_id().to_owned();
            store
                .save_inbound_group_sessions(vec![restored], Some("1"))
                .await
                .expect("save from the key backup");
            assert_eq!(history::seen(&*inner, &room, &restored_id).await.unwrap(), None);

            let imported = bundled_session(&room);
            let imported_id = imported.session_id().to_owned();
            history::importing(store.save_inbound_group_sessions(vec![imported], None))
                .await
                .expect("import from an old key backup");
            assert_eq!(history::seen(&*inner, &room, &imported_id).await.unwrap(), None);

            let bundled = bundled_session(&room);
            let bundled_id = bundled.session_id().to_owned();
            store
                .save_inbound_group_sessions(vec![bundled], None)
                .await
                .expect("save from a key bundle");
            assert_eq!(
                history::seen(&*inner, &room, &bundled_id).await.unwrap(),
                Some(clock.now())
            );
        });
    }

    /// What matrix-sdk uploaded counts as backed up only while the store
    /// still has the same copy: when the session comes back from its first
    /// message on, while the later copy is on its way or before the failed
    /// upload of it goes out again, that copy goes up next. No copy says that
    /// it was imported, so Synapse replaces none by one that starts later.
    #[test]
    fn a_better_copy_is_uploaded_after_the_one_on_its_way() {
        usir_testkit::block_on(async {
            for failed_first in [false, true] {
                let inner = MemoryStore::new().into_crypto_store();
                let store = store_on(&inner, Arc::new(History::new(None)), Arc::default());
                let machine = OlmMachineBuilder::new(user_id!("@alice:hs1.usir.test"), device_id!("PHONE"))
                    .with_crypto_store(store.into_crypto_store())
                    .build()
                    .await
                    .unwrap();
                let backups = machine.backup_machine();
                let key = BackupDecryptionKey::new();
                let public_key = key.megolm_v1_public_key();
                public_key.set_version("2".to_owned());
                backups
                    .save_decryption_key(Some(key), Some("2".to_owned()))
                    .await
                    .unwrap();
                backups.enable_backup_v1(public_key).await.unwrap();

                let session = bundled_session(&owned_room_id!("!room:hs1.usir.test"));
                let restore = async |first_message| {
                    let copy = session.export_at_index(first_message).await;
                    let imported = machine.store().import_exported_room_keys(vec![copy], |_, _| {}).await;
                    assert_eq!(imported.unwrap().imported_count, 1);
                };
                // The next request, with the first message of its only copy
                // and how often that says it was forwarded.
                let upload = async || {
                    let (id, request) = backups.backup().await.unwrap()?;
                    let mut copies = request.rooms.values().flat_map(|room| room.sessions.values());
                    let copy = copies.next().unwrap().deserialize().unwrap();
                    assert!(copies.next().is_none());
                    Some((id, (copy.first_message_index, copy.forwarded_count)))
                };
                let answered = async |id: &TransactionId| {
                    let response = add_backup_keys::v3::Response::new("etag".to_owned(), uint!(1));
                    machine.mark_request_as_sent(id, &response).await.unwrap();
                };

                restore(5).await;
                let (mut on_its_way, copy) = upload().await.unwrap();
                assert_eq!(copy, (uint!(5), uint!(0)));
                restore(0).await;
                if failed_first {
                    let (again, copy) = upload().await.unwrap();
                    assert_eq!((&again, copy), (&on_its_way, (uint!(5), uint!(0))), "the same again");
                    on_its_way = again;
                }
                answered(&on_its_way).await;
                let (next, copy) = upload().await.expect("the better copy");
                assert_eq!(copy, (uint!(0), uint!(0)));
                answered(&next).await;
                assert!(upload().await.is_none(), "all is backed up");
            }
        });
    }

    /// While a key rotation pauses the device, matrix-sdk finds no room key
    /// to upload but for the key backup started since, and no backup key
    /// that another device sent; one that arrives then is not kept.
    #[test]
    fn a_pause_closes_the_old_key_backup_and_the_inbox() {
        usir_testkit::block_on(async {
            let inner = MemoryStore::new().into_crypto_store();
            let pause = Arc::new(RotationPause::default());
            let store = store_on(&inner, Arc::new(History::new(None)), Arc::clone(&pause));
            let session = bundled_session(&owned_room_id!("!room:hs1.usir.test"));
            store.save_inbound_group_sessions(vec![session], None).await.unwrap();
            let waiting = async |version: &str| {
                let sessions = store.inbound_group_sessions_for_backup(version, 100).await;
                sessions.unwrap().len()
            };
            let receive = async |secret: &str| {
                let secrets = vec![SecretsInboxItem {
                    secret_name: SecretName::RecoveryKey,
                    secret: secret.to_owned().into(),
                }];
                let changes = Changes {
                    secrets,
                    ..Changes::default()
                };
                store.save_changes(changes).await.unwrap();
            };
            let inbox = async || {
                let secrets = store.get_secrets_from_inbox(&SecretName::RecoveryKey).await.unwrap();
                secrets.iter().map(|secret| secret.to_string()).collect::<Vec<_>>()
            };
            receive("before").await;
            assert_eq!((waiting("1").await, inbox().await), (1, vec!["before".to_owned()]));

            pause.begin(&*inner).await.unwrap();
            receive("during").await;
            assert_eq!((waiting("1").await, inbox().await), (0, Vec::new()));
            pause.allow_backup(&*inner, "2").await.unwrap();
            assert_eq!((waiting("1").await, waiting("2").await), (0, 1));

            pause.end(&*inner).await.unwrap();
            assert_eq!((waiting("1").await, inbox().await), (1, vec!["before".to_owned()]));
        });
    }
}
