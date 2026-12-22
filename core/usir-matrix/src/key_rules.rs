// SPDX-License-Identifier: AGPL-3.0-only

//! The key recipient rules ([`KeyRule`]) inside matrix-sdk.
//!
//! [`KeyRules`] holds the rule of each room, in memory. matrix-sdk shares a
//! room key in two steps, and the rules hold in both (the stores are in
//! [`crate::stores`]; the reasoning is in
//! `docs/adr/0008-key-recipient-rules.md`):
//!
//! 1. It lists the accounts of the room with the state store's
//!    `get_user_ids`. [`KeyRules::narrow`] keeps only the recipients of the
//!    rule: in a community room every member but its creators, in a direct
//!    chat the account itself and the peer, without a rule or with
//!    [`KeyRule::Unencrypted`] the account itself.
//! 2. It picks the devices of those accounts, encrypts the room key for each
//!    of them and stores the outbound room key together with the to-device
//!    messages waiting to carry it; only then does it hand those messages
//!    out for sending. [`KeyRules::check_outbound`] runs in that save and
//!    refuses it unless every waiting device is allowed at that moment: no
//!    creator, no third account, and of the peer only devices signed (through
//!    the self-signing key) by the registered master key.
//!
//! The second check reads the peer's identity after the SDK picked the
//! devices, so a master key that the server swaps in while a message is
//! being sent cannot slip through between the two steps.
//!
//! Whether a message is encrypted at all is checked before the SDK gets it
//! (`send_message` in [`crate::client`]), because the SDK sends in the clear
//! wherever the server shows no `m.room.encryption`. Nothing can change
//! between that check and the SDK's own: once a room counts as encrypted
//! there, it stays so, as long as the SDK never asks the server itself (see
//! `is_encrypted` there).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::sync::{Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use matrix_sdk::ruma::{OwnedDeviceId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk_base::crypto::olm::{OutboundGroupSession, ShareInfo};
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};
use matrix_sdk_base::crypto::{DeviceData, UserIdentityData};
use usir_types::matrix::KeyRule;

/// Who gets the room keys of one room, in the SDK's terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Recipients {
    /// Every member except these accounts: the creators of a community
    /// room.
    AllBut(BTreeSet<OwnedUserId>),
    /// The account itself and `peer`, and of the peer only devices signed by
    /// the master key `master_key` (unpadded base64).
    Peer {
        /// The other side of the direct chat.
        peer: OwnedUserId,
        /// Its registered master key.
        master_key: String,
    },
}

impl Recipients {
    /// Whether `user`, not the account itself, may get room keys at all.
    fn includes(&self, user: &UserId) -> bool {
        match self {
            Self::AllBut(excluded) => !excluded.contains(user),
            Self::Peer { peer, .. } => peer == user,
        }
    }
}

/// Why a room key could not go out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The room has no key rule.
    NoRule,
    /// The rule leaves out an account the SDK was about to share with.
    NotARecipient,
    /// A device of the peer is not signed by the registered master key: the
    /// peer has another master key now, or the device is not its own.
    PeerKey,
    /// The crypto store could not be read for the check.
    Unreadable,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoRule => "key rule: the room has no key rule",
            Self::NotARecipient => "key rule: an account outside the rule was about to get the room key",
            Self::PeerKey => "key rule: a device of the peer is not signed by the registered master key",
            Self::Unreadable => "key rule: the crypto store could not be read for the check",
        })
    }
}

impl std::error::Error for Refusal {}

/// The key rules of one client, shared with its two stores.
#[derive(Debug, Default)]
pub(crate) struct KeyRules {
    own_user: RwLock<Option<OwnedUserId>>,
    /// A rule without recipients is [`KeyRule::Unencrypted`].
    rooms: RwLock<HashMap<OwnedRoomId, (KeyRule, Option<Recipients>)>>,
    /// The last refusal of each room, until the sender takes it.
    refusals: Mutex<HashMap<OwnedRoomId, Refusal>>,
}

impl KeyRules {
    /// Sets the logged-in account, whose own devices always get room keys.
    pub(crate) fn set_own_user(&self, user: OwnedUserId) {
        *write(&self.own_user) = Some(user);
    }

    fn own_user(&self) -> Option<OwnedUserId> {
        read(&self.own_user).clone()
    }

    /// Sets the rule of `room` and returns the one it replaces.
    pub(crate) fn set(
        &self,
        room: OwnedRoomId,
        rule: KeyRule,
        recipients: Option<Recipients>,
    ) -> Option<(KeyRule, Option<Recipients>)> {
        write(&self.rooms).insert(room, (rule, recipients))
    }

    /// The rule of `room` as the caller set it.
    pub(crate) fn rule(&self, room: &RoomId) -> Option<KeyRule> {
        read(&self.rooms).get(room).map(|(rule, _)| rule.clone())
    }

    /// The recipients of `room`'s rule; `None` without a rule and with
    /// [`KeyRule::Unencrypted`].
    pub(crate) fn recipients(&self, room: &RoomId) -> Option<Recipients> {
        read(&self.rooms)
            .get(room)
            .and_then(|(_, recipients)| recipients.clone())
    }

    /// Every room whose rule has recipients, with them.
    pub(crate) fn all(&self) -> Vec<(OwnedRoomId, Recipients)> {
        read(&self.rooms)
            .iter()
            .filter_map(|(room, (_, recipients))| Some((room.clone(), recipients.clone()?)))
            .collect()
    }

    /// Takes the refusal recorded for `room` since the last call.
    pub(crate) fn take_refusal(&self, room: &RoomId) -> Option<Refusal> {
        lock(&self.refusals).remove(room)
    }

    /// Step 1: keeps of `users`, the members of `room`, the account itself
    /// and the recipients of the room's rule.
    pub(crate) fn narrow(&self, room: &RoomId, mut users: Vec<OwnedUserId>) -> Vec<OwnedUserId> {
        let own = self.own_user();
        let recipients = self.recipients(room);
        users.retain(|user| own.as_ref() == Some(user) || recipients.as_ref().is_some_and(|r| r.includes(user)));
        users
    }

    /// Step 2: refuses to store `sessions` when one of them has to-device
    /// messages waiting to carry it to a device the rule of its room does
    /// not allow. A refusal is recorded for the room, for the sender.
    pub(crate) async fn check_outbound(
        &self,
        sessions: &[OutboundGroupSession],
        store: &DynCryptoStore,
    ) -> Result<(), CryptoStoreError> {
        for session in sessions {
            // An invalidated room key is never shared again; the SDK stores
            // it when it discards a room key, also after a refused save.
            if session.invalidated() {
                continue;
            }
            let waiting = waiting_devices(session).await;
            if waiting.is_empty() {
                continue;
            }
            if let Err(refusal) = self.allows(session.room_id(), &waiting, store).await {
                lock(&self.refusals).insert(session.room_id().to_owned(), refusal);
                return Err(CryptoStoreError::backend(refusal));
            }
        }
        Ok(())
    }

    async fn allows(
        &self,
        room: &RoomId,
        waiting: &BTreeMap<OwnedUserId, BTreeSet<OwnedDeviceId>>,
        store: &DynCryptoStore,
    ) -> Result<(), Refusal> {
        let own = self.own_user();
        let recipients = self.recipients(room);
        for (user, devices) in waiting {
            if own.as_ref() == Some(user) {
                continue;
            }
            let Some(recipients) = &recipients else {
                return Err(Refusal::NoRule);
            };
            if !recipients.includes(user) {
                return Err(Refusal::NotARecipient);
            }
            if let Recipients::Peer { master_key, .. } = recipients {
                signed_by(store, user, master_key, devices).await?;
            }
        }
        Ok(())
    }
}

/// The devices that `session` has to-device messages waiting for, carrying
/// the room key itself (not a withheld notice).
async fn waiting_devices(session: &OutboundGroupSession) -> BTreeMap<OwnedUserId, BTreeSet<OwnedDeviceId>> {
    let pickle = session.pickle().await;
    let mut waiting: BTreeMap<OwnedUserId, BTreeSet<OwnedDeviceId>> = BTreeMap::new();
    for (_, share_infos) in pickle.requests.values() {
        for (user, devices) in share_infos {
            let keyed = devices
                .iter()
                .filter(|(_, info)| matches!(info, ShareInfo::Shared(_)))
                .map(|(device, _)| device.clone());
            waiting.entry(user.clone()).or_default().extend(keyed);
        }
    }
    waiting.retain(|_, devices| !devices.is_empty());
    waiting
}

/// Whether the self-signing key of `identity` signed `device`. The SDK
/// stores a self-signing key only after checking that the master key signed
/// it.
pub(crate) fn vouches_for(identity: &UserIdentityData, device: &DeviceData) -> bool {
    let key = identity.self_signing_key();
    key.verify_device_keys(device.as_device_keys()).is_ok()
}

/// Whether the current identity of `peer` has the master key `master_key`
/// and vouches for each of `devices`.
async fn signed_by(
    store: &DynCryptoStore,
    peer: &UserId,
    master_key: &str,
    devices: &BTreeSet<OwnedDeviceId>,
) -> Result<(), Refusal> {
    let identity = store.get_user_identity(peer).await.map_err(|_| Refusal::Unreadable)?;
    let Some(identity @ UserIdentityData::Other(_)) = identity else {
        return Err(Refusal::PeerKey);
    };
    let current = identity.master_key().get_first_key().map(|key| key.to_base64());
    if current.as_deref() != Some(master_key) {
        return Err(Refusal::PeerKey);
    }
    for device in devices {
        let data = store
            .get_device(peer, device)
            .await
            .map_err(|_| Refusal::Unreadable)?
            .ok_or(Refusal::PeerKey)?;
        if !vouches_for(&identity, &data) {
            return Err(Refusal::PeerKey);
        }
    }
    Ok(())
}

fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use matrix_sdk::ruma::api::client::keys::get_keys;
    use matrix_sdk::ruma::events::AnyToDeviceEventContent;
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{DeviceId, TransactionId, device_id, owned_device_id, owned_room_id, owned_user_id};
    use matrix_sdk_base::crypto::olm::Account;
    use matrix_sdk_base::crypto::store::caches::SequenceNumber;
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};
    use matrix_sdk_base::crypto::types::requests::{AnyOutgoingRequest, ToDeviceRequest};
    use matrix_sdk_base::crypto::{DeviceData, EncryptionSettings, OlmMachine, OlmMachineBuilder};
    use matrix_sdk_base::deserialized_responses::WithheldCode;
    use serde_json::Value;
    use usir_types::MasterKey;

    use super::*;

    fn alice() -> OwnedUserId {
        owned_user_id!("@alice:hs1.usir.test")
    }

    fn bob() -> OwnedUserId {
        owned_user_id!("@bob:hs1.usir.test")
    }

    fn service() -> OwnedUserId {
        owned_user_id!("@service:hs1.usir.test")
    }

    fn room() -> OwnedRoomId {
        owned_room_id!("!room:hs1.usir.test")
    }

    fn rules() -> KeyRules {
        let rules = KeyRules::default();
        rules.set_own_user(alice());
        rules
    }

    fn community(rules: &KeyRules) {
        rules.set(room(), KeyRule::Community, Some(Recipients::AllBut([service()].into())));
    }

    fn direct(rules: &KeyRules) {
        let rule = KeyRule::Direct {
            peer: usir_types::UserId::new(bob().as_str()),
            master_key: MasterKey::new("registered"),
        };
        let recipients = Recipients::Peer {
            peer: bob(),
            master_key: "registered".to_owned(),
        };
        rules.set(room(), rule, Some(recipients));
    }

    /// An outbound room key of `room()` with one to-device message waiting
    /// for each of `devices`: the room key itself where `keyed`, a withheld
    /// notice otherwise.
    fn session(devices: &[(OwnedUserId, &str, bool)]) -> OutboundGroupSession {
        let account = Account::with_device_id(&alice(), device_id!("ALICEDEVICE"));
        let session = OutboundGroupSession::new(
            account.device_id().to_owned(),
            Arc::new(account.identity_keys()),
            &room(),
            EncryptionSettings::default(),
        )
        .expect("a megolm session");
        let mut share_infos: BTreeMap<OwnedUserId, BTreeMap<OwnedDeviceId, ShareInfo>> = BTreeMap::new();
        for (user, device, keyed) in devices {
            let info = if *keyed {
                ShareInfo::new_shared(account.identity_keys().curve25519, 0, SequenceNumber::default())
            } else {
                ShareInfo::new_withheld(WithheldCode::Unverified)
            };
            share_infos
                .entry(user.clone())
                .or_default()
                .insert(OwnedDeviceId::from(*device), info);
        }
        let content: Raw<AnyToDeviceEventContent> = Raw::new(&serde_json::json!({})).unwrap().cast_unchecked();
        let request = ToDeviceRequest::new(&alice(), owned_device_id!("ALICEDEVICE"), "m.room.encrypted", content);
        session.add_request(TransactionId::new(), Arc::new(request), share_infos);
        session
    }

    fn store() -> Arc<DynCryptoStore> {
        MemoryStore::new().into_crypto_store()
    }

    fn raw<T>(json: &Value) -> Raw<T> {
        Raw::new(json).expect("serializable").cast_unchecked()
    }

    /// A new device of `user` with a new cross-signing identity, as a keys
    /// query shows it to others.
    struct Published {
        device_id: OwnedDeviceId,
        master: Value,
        self_signing: Value,
        /// Signed by the device itself and by the self-signing key.
        device: Value,
        /// The master key, unpadded base64.
        master_key: String,
    }

    async fn published(user: &UserId, device: &DeviceId) -> Published {
        let machine = OlmMachine::new(user, device).await;
        let upload = machine
            .outgoing_requests()
            .await
            .unwrap()
            .into_iter()
            .find_map(|r| match r.request() {
                AnyOutgoingRequest::KeysUpload(upload) => upload.device_keys.clone(),
                _ => None,
            })
            .expect("device keys to upload");
        let mut device_keys: Value = upload.deserialize_as_unchecked().unwrap();
        let boot = machine.bootstrap_cross_signing(false).await.unwrap();
        let master = serde_json::to_value(boot.upload_signing_keys_req.master_key.unwrap()).unwrap();
        let self_signing = serde_json::to_value(boot.upload_signing_keys_req.self_signing_key.unwrap()).unwrap();
        let signed = serde_json::to_value(&boot.upload_signatures_req.signed_keys).unwrap();
        let by_self_signing_key = signed[user.as_str()][device.as_str()]["signatures"][user.as_str()]
            .as_object()
            .expect("the self-signing key signed the device")
            .clone();
        device_keys["signatures"][user.as_str()]
            .as_object_mut()
            .expect("the device signed itself")
            .extend(by_self_signing_key);
        let master_key = master["keys"]
            .as_object()
            .and_then(|keys| keys.values().next())
            .and_then(Value::as_str)
            .expect("a master key")
            .to_owned();
        Published {
            device_id: device.to_owned(),
            master,
            self_signing,
            device: device_keys,
            master_key,
        }
    }

    /// `alice` gets a keys query response for `user`: the identity of
    /// `identity` and the devices of `devices`.
    async fn show(alice: &OlmMachine, user: &UserId, identity: &Published, devices: &[&Published]) {
        let (request_id, _) = alice.query_keys_for_users([user]);
        let mut response = get_keys::v3::Response::new();
        response.master_keys.insert(user.to_owned(), raw(&identity.master));
        response
            .self_signing_keys
            .insert(user.to_owned(), raw(&identity.self_signing));
        let shown = devices.iter().map(|d| (d.device_id.clone(), raw(&d.device))).collect();
        response.device_keys.insert(user.to_owned(), shown);
        alice.mark_request_as_sent(&request_id, &response).await.unwrap();
    }

    fn register(rules: &KeyRules, master_key: &str) {
        let rule = KeyRule::Direct {
            peer: usir_types::UserId::new(bob().as_str()),
            master_key: MasterKey::new(master_key),
        };
        let recipients = Recipients::Peer {
            peer: bob(),
            master_key: master_key.to_owned(),
        };
        rules.set(room(), rule, Some(recipients));
    }

    async fn refused(rules: &KeyRules, store: &DynCryptoStore, device: &str) -> Option<Refusal> {
        let session = session(&[(bob(), device, true)]);
        let result = rules.check_outbound(&[session], store).await;
        let refusal = rules.take_refusal(&room());
        assert_eq!(result.is_err(), refusal.is_some());
        refusal
    }

    #[test]
    fn rooms_without_a_rule_list_only_the_account_itself() {
        let rules = rules();
        assert_eq!(rules.narrow(&room(), vec![alice(), bob(), service()]), vec![alice()]);
    }

    #[test]
    fn community_rooms_leave_out_their_creators() {
        let rules = rules();
        community(&rules);
        assert_eq!(
            rules.narrow(&room(), vec![alice(), bob(), service()]),
            vec![alice(), bob()]
        );
    }

    #[test]
    fn direct_chats_list_only_both_sides() {
        let rules = rules();
        direct(&rules);
        let carol = owned_user_id!("@carol:hs2.usir.test");
        assert_eq!(rules.narrow(&room(), vec![alice(), bob(), carol]), vec![alice(), bob()]);
    }

    #[test]
    fn without_a_login_nobody_is_listed() {
        let rules = KeyRules::default();
        community(&rules);
        assert_eq!(rules.narrow(&room(), vec![alice()]), vec![alice()]);
        let rules = KeyRules::default();
        assert_eq!(rules.narrow(&room(), vec![alice()]), Vec::<OwnedUserId>::new());
    }

    #[tokio::test]
    async fn own_devices_always_get_room_keys() {
        let rules = rules();
        let session = session(&[(alice(), "OTHERDEVICE", true)]);
        rules.check_outbound(&[session], store().as_ref()).await.unwrap();
        assert_eq!(rules.take_refusal(&room()), None);
    }

    #[tokio::test]
    async fn rooms_without_a_rule_refuse_other_accounts() {
        let rules = rules();
        let session = session(&[(bob(), "BOBDEVICE", true)]);
        assert!(rules.check_outbound(&[session], store().as_ref()).await.is_err());
        assert_eq!(rules.take_refusal(&room()), Some(Refusal::NoRule));
        assert_eq!(rules.take_refusal(&room()), None, "taken once");
    }

    /// A room that is meant to be unencrypted has no room key to share.
    #[tokio::test]
    async fn unencrypted_rooms_share_no_room_keys() {
        let rules = rules();
        rules.set(room(), KeyRule::Unencrypted, None);
        assert_eq!(rules.rule(&room()), Some(KeyRule::Unencrypted));
        assert_eq!(rules.recipients(&room()), None);
        assert_eq!(rules.all(), []);
        assert_eq!(rules.narrow(&room(), vec![alice(), bob()]), vec![alice()]);
        assert_eq!(
            refused(&rules, store().as_ref(), "BOBDEVICE").await,
            Some(Refusal::NoRule)
        );
    }

    #[tokio::test]
    async fn creators_never_get_room_keys() {
        let rules = rules();
        community(&rules);
        let allowed = session(&[(bob(), "BOBDEVICE", true), (service(), "SERVICEDEVICE", false)]);
        rules.check_outbound(&[allowed], store().as_ref()).await.unwrap();

        let refused = session(&[(bob(), "BOBDEVICE", true), (service(), "SERVICEDEVICE", true)]);
        assert!(rules.check_outbound(&[refused], store().as_ref()).await.is_err());
        assert_eq!(rules.take_refusal(&room()), Some(Refusal::NotARecipient));
    }

    #[tokio::test]
    async fn invalidated_room_keys_are_stored_anyway() {
        let rules = rules();
        let session = session(&[(service(), "SERVICEDEVICE", true)]);
        session.invalidate_session();
        rules.check_outbound(&[session], store().as_ref()).await.unwrap();
    }

    #[tokio::test]
    async fn third_accounts_never_get_room_keys_in_direct_chats() {
        let rules = rules();
        direct(&rules);
        let carol = owned_user_id!("@carol:hs2.usir.test");
        let session = session(&[(carol, "CAROLDEVICE", true)]);
        assert!(rules.check_outbound(&[session], store().as_ref()).await.is_err());
        assert_eq!(rules.take_refusal(&room()), Some(Refusal::NotARecipient));
    }

    #[tokio::test]
    async fn peers_without_the_registered_identity_get_no_room_keys() {
        let rules = rules();
        direct(&rules);
        // The store knows the device but no identity of the peer.
        let store = store();
        let device = DeviceData::from_account(&Account::with_device_id(&bob(), device_id!("BOBDEVICE")));
        let mut changes = matrix_sdk_base::crypto::store::types::Changes::default();
        changes.devices.new.push(device);
        store.save_changes(changes).await.unwrap();

        let session = session(&[(bob(), "BOBDEVICE", true)]);
        assert!(rules.check_outbound(&[session], store.as_ref()).await.is_err());
        assert_eq!(rules.take_refusal(&room()), Some(Refusal::PeerKey));
    }

    /// The check of step 2 against identities and devices the way the SDK
    /// stores them after a keys query: the server swaps in its own identity
    /// and device for the peer, and later shows the real identity again next
    /// to its own device.
    #[tokio::test]
    async fn peers_get_room_keys_only_on_devices_of_the_registered_key() {
        let store = store();
        let alice_machine = OlmMachineBuilder::new(&alice(), device_id!("ALICEDEVICE"))
            .with_crypto_store(Arc::clone(&store))
            .build()
            .await
            .unwrap();
        let real = published(&bob(), device_id!("BOBDEVICE")).await;
        let impostor = published(&bob(), device_id!("IMPOSTOR")).await;
        assert_ne!(real.master_key, impostor.master_key);

        let rules = rules();
        register(&rules, &real.master_key);
        show(&alice_machine, &bob(), &real, &[&real]).await;
        assert_eq!(refused(&rules, store.as_ref(), "BOBDEVICE").await, None);
        assert_eq!(
            refused(&rules, store.as_ref(), "NOSUCHDEVICE").await,
            Some(Refusal::PeerKey)
        );

        show(&alice_machine, &bob(), &impostor, &[&impostor]).await;
        assert_eq!(
            refused(&rules, store.as_ref(), "IMPOSTOR").await,
            Some(Refusal::PeerKey)
        );
        assert_eq!(
            refused(&rules, store.as_ref(), "BOBDEVICE").await,
            Some(Refusal::PeerKey)
        );

        // The registered identity again, but with the server's device next
        // to bob's: only bob's is signed by it.
        show(&alice_machine, &bob(), &real, &[&real, &impostor]).await;
        assert_eq!(refused(&rules, store.as_ref(), "BOBDEVICE").await, None);
        assert_eq!(
            refused(&rules, store.as_ref(), "IMPOSTOR").await,
            Some(Refusal::PeerKey)
        );

        // Once the user accepts the server's key, it is the other way round.
        show(&alice_machine, &bob(), &impostor, &[&real, &impostor]).await;
        register(&rules, &impostor.master_key);
        assert_eq!(refused(&rules, store.as_ref(), "IMPOSTOR").await, None);
        assert_eq!(
            refused(&rules, store.as_ref(), "BOBDEVICE").await,
            Some(Refusal::PeerKey)
        );
    }

    #[test]
    fn refusals_name_no_account() {
        for refusal in [
            Refusal::NoRule,
            Refusal::NotARecipient,
            Refusal::PeerKey,
            Refusal::Unreadable,
        ] {
            assert!(!refusal.to_string().contains('@'), "{refusal}");
        }
    }
}
