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
//!    rule: in a channel of a community the members that are in the space as
//!    well, without the creators, in a direct chat the account itself and
//!    the peer, without a rule or with [`KeyRule::Unencrypted`] the account
//!    itself.
//! 2. It picks the devices of those accounts, encrypts the room key for each
//!    of them and stores the outbound room key together with the to-device
//!    messages waiting to carry it; only then does it hand those messages
//!    out for sending. [`KeyRules::check_outbound`] runs in that save and
//!    refuses it unless every waiting device is allowed at that moment: no
//!    creator, nobody outside the space, no third account, and of the peer
//!    only devices signed (through the self-signing key) by the registered
//!    master key. A device ID is only a name, so the device read back for the
//!    check must have the key that the room key was encrypted for.
//!
//! The second check reads the peer's identity after the SDK picked the
//! devices, so a master key that the server swaps in while a message is
//! being sent cannot slip through between the two steps. The members of a
//! space are read for each account once, when its messages begin to wait:
//! the SDK saves the room key again after every request it sends, and whoever
//! leaves the community meanwhile gets no part of the next one.
//!
//! The SDK starts a new room key when somebody who got the last one is not
//! on its list any more, and when it sees anybody leave the room, who may
//! have got the last one in a key bundle from another member. The latter it
//! does not do for the space: [`KeyRules::left`] says in which channels to
//! start one.
//!
//! While a key rotation pauses this device ([`crate::pause`]), the second
//! step refuses every room key, whatever the rule: it would also go to the
//! account's own devices that the old self-signing key signed.
//!
//! Whether a message is encrypted at all is checked before the SDK gets it
//! (`send_message` in [`crate::client`]), because the SDK sends in the clear
//! wherever the server shows no `m.room.encryption`. Nothing can change
//! between that check and the SDK's own: once a room counts as encrypted
//! there, it stays so, as long as the SDK never asks the server itself (see
//! `is_encrypted` there).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::hash::{BuildHasher as _, RandomState};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use matrix_sdk::ruma::{DeviceId, OwnedDeviceId, OwnedRoomId, OwnedUserId, RoomId, UserId};
use matrix_sdk_base::crypto::UserIdentityData;
use matrix_sdk_base::crypto::olm::{Curve25519PublicKey, OutboundGroupSession, PickledOutboundGroupSession, ShareInfo};
use matrix_sdk_base::crypto::store::{CryptoStoreError, DynCryptoStore};
use matrix_sdk_base::crypto::types::DeviceKeys;
use matrix_sdk_base::store::DynStateStore;
use matrix_sdk_base::{RoomMemberships, StoreError};
use usir_types::matrix::KeyRule;
use usir_types::{DeviceKey, MasterKey};

use crate::pause::RotationPause;

/// Who gets the room keys of one room, in the SDK's terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Recipients {
    /// The members of a channel that are in the space of its community as
    /// well.
    Community {
        /// The space.
        space: OwnedRoomId,
        /// The creators of the channel, who get nothing.
        creators: BTreeSet<OwnedUserId>,
    },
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
    /// The space of the community whose channel this is.
    pub(crate) fn space(&self) -> Option<&RoomId> {
        match self {
            Self::Community { space, .. } => Some(space),
            Self::Peer { .. } => None,
        }
    }

    /// The other side of the direct chat that this is.
    fn peer(&self) -> Option<&OwnedUserId> {
        match self {
            Self::Peer { peer, .. } => Some(peer),
            Self::Community { .. } => None,
        }
    }
}

/// The rule of each room, without recipients where that is
/// [`KeyRule::Unencrypted`].
type Rooms = HashMap<OwnedRoomId, (KeyRule, Option<Recipients>)>;

/// The accounts that the rules of direct chats among `rooms` name.
fn peers_in(rooms: &Rooms) -> impl Iterator<Item = &OwnedUserId> {
    rooms.values().filter_map(|(_, recipients)| recipients.as_ref()?.peer())
}

/// Whether an event that `sender` sent to a room with `rule` may reach
/// callers: in a direct chat only those of the account itself, `own_user`, and
/// of the peer do.
pub(crate) fn shows(rule: &KeyRule, own_user: &UserId, sender: &usir_types::UserId) -> bool {
    match rule {
        KeyRule::Direct { peer, .. } => sender == peer || sender.as_str() == own_user.as_str(),
        KeyRule::Community { .. } | KeyRule::Unencrypted => true,
    }
}

/// Why a room key could not go out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The room has no key rule.
    NoRule,
    /// The rule leaves out an account the SDK was about to share with.
    NotARecipient,
    /// An account the SDK was about to share with is not in the community's
    /// space, maybe any more.
    OutsideSpace,
    /// A device of the peer is not signed by the registered master key: the
    /// peer has another master key now, or the device is not its own.
    PeerKey,
    /// The stores could not be read for the check.
    Unreadable,
    /// A key rotation pauses this device.
    Paused,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoRule => "key rule: the room has no key rule",
            Self::NotARecipient => "key rule: an account outside the rule was about to get the room key",
            Self::OutsideSpace => "key rule: an account outside the community was about to get the room key",
            Self::PeerKey => "key rule: a device of the peer is not signed by the registered master key",
            Self::Unreadable => "key rule: the stores could not be read for the check",
            Self::Paused => "key rule: a key rotation pauses this device",
        })
    }
}

impl std::error::Error for Refusal {}

/// A room key that this device uses in a channel.
pub(crate) struct ChannelKey {
    pub(crate) session: OutboundGroupSession,
    /// What `session` is made of now.
    pub(crate) pickle: PickledOutboundGroupSession,
    /// The accounts whose messages with the key begin to wait, without the one
    /// of this device.
    pub(crate) users: HashSet<OwnedUserId>,
    /// Which accounts the SDK has on its list for this channel: another number
    /// for others.
    pub(crate) list: Option<u64>,
}

/// The key rules of one client, shared with its two stores.
#[derive(Debug, Default)]
pub(crate) struct KeyRules {
    own_user: RwLock<Option<OwnedUserId>>,
    rooms: RwLock<Rooms>,
    /// The last refusal of each room, until the sender takes it.
    refusals: Mutex<HashMap<OwnedRoomId, Refusal>>,
    /// For each channel, the ID of the room key on its way and the accounts
    /// that were in the space when its messages to them began to wait.
    in_space: Mutex<HashMap<OwnedRoomId, (String, HashSet<OwnedUserId>)>>,
    /// What the accounts come to that the SDK got last for each channel.
    lists: Mutex<HashMap<OwnedRoomId, u64>>,
    hasher: RandomState,
    /// The rooms that somebody left, as syncs showed since the start.
    left: Mutex<HashSet<OwnedRoomId>>,
    /// The peers of direct chats whose devices changed since the last call of
    /// [`Self::take_changed_peers`].
    changed_peers: Mutex<BTreeSet<OwnedUserId>>,
    /// The other accounts whose devices changed since the start: a rule can
    /// name one of them yet. The app sets those of its chats while the first
    /// sync is on its way already.
    changed_others: Mutex<HashSet<OwnedUserId>>,
    pause: Arc<RotationPause>,
}

impl KeyRules {
    /// No rules yet, for a device that `pause` may hold back.
    pub(crate) fn new(pause: Arc<RotationPause>) -> Self {
        Self {
            pause,
            ..Self::default()
        }
    }

    /// Sets the logged-in account, whose own devices always get room keys.
    pub(crate) fn set_own_user(&self, user: OwnedUserId) {
        *write(&self.own_user) = Some(user);
    }

    pub(crate) fn own_user(&self) -> Option<OwnedUserId> {
        read(&self.own_user).clone()
    }

    /// Sets the rule of `room`. When that is the first to name a peer whose
    /// devices have changed since the start, the peer counts as changed now.
    pub(crate) fn set(&self, room: OwnedRoomId, rule: KeyRule, recipients: Option<Recipients>) {
        lock(&self.in_space).remove(&room);
        let peer = recipients.as_ref().and_then(Recipients::peer).cloned();
        let mut rooms = write(&self.rooms);
        rooms.insert(room, (rule, recipients));
        if let Some(peer) = peer.filter(|peer| lock(&self.changed_others).remove(peer)) {
            lock(&self.changed_peers).insert(peer);
        }
    }

    /// Leaves `room` without a rule and returns the one it had.
    pub(crate) fn remove(&self, room: &RoomId) -> Option<(KeyRule, Option<Recipients>)> {
        write(&self.rooms).remove(room)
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

    /// Notes that somebody left `room`, or may have, and returns the
    /// channels of which it is the space: they need a new room key each.
    pub(crate) fn left(&self, room: &RoomId) -> Vec<OwnedRoomId> {
        lock(&self.left).insert(room.to_owned());
        let channels = self.all().into_iter();
        let channels = channels.filter(|(_, recipients)| recipients.space() == Some(room));
        channels.map(|(channel, _)| channel).collect()
    }

    /// Whether somebody left the space of `recipients` since the start. For a
    /// rule that was not set yet when it happened.
    pub(crate) fn missed_leaving(&self, recipients: &Recipients) -> bool {
        recipients.space().is_some_and(|space| lock(&self.left).contains(space))
    }

    /// The accounts that the rules of direct chats name.
    pub(crate) fn peers(&self) -> HashSet<OwnedUserId> {
        peers_in(&read(&self.rooms)).cloned().collect()
    }

    /// Notes that the devices of `accounts` changed, whether a rule names them
    /// or not.
    pub(crate) fn note_changed(&self, accounts: BTreeSet<OwnedUserId>) {
        // Nobody sets a rule in the middle of this.
        let rooms = read(&self.rooms);
        let peers: HashSet<&OwnedUserId> = peers_in(&rooms).collect();
        let (named, others): (Vec<_>, Vec<_>) = accounts.into_iter().partition(|account| peers.contains(account));
        lock(&self.changed_peers).extend(named);
        lock(&self.changed_others).extend(others);
    }

    /// The peers noted since the last call.
    pub(crate) fn take_changed_peers(&self) -> BTreeSet<OwnedUserId> {
        std::mem::take(&mut *lock(&self.changed_peers))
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
    pub(crate) async fn narrow(
        &self,
        room: &RoomId,
        mut users: Vec<OwnedUserId>,
        store: &DynStateStore,
    ) -> Result<Vec<OwnedUserId>, StoreError> {
        let own = self.own_user();
        match self.recipients(room) {
            None => users.retain(|user| own.as_ref() == Some(user)),
            Some(Recipients::Peer { peer, .. }) => users.retain(|user| own.as_ref() == Some(user) || *user == peer),
            Some(Recipients::Community { space, creators }) => {
                let members = active_members(store, &space).await?;
                let included = |user: &UserId| members.contains(user) && !creators.contains(user);
                users.retain(|user| own.as_ref() == Some(user) || included(user));
                // The same in any order.
                let list = users.iter().map(|user| self.hasher.hash_one(user));
                lock(&self.lists).insert(room.to_owned(), list.fold(0, u64::wrapping_add));
            }
        }
        Ok(users)
    }

    /// Step 2: refuses to store `sessions` when the room of one of them has
    /// no rule with recipients, or when one has to-device messages waiting
    /// to carry it to a device the rule does not allow. A refusal is
    /// recorded for the room, for the sender.
    ///
    /// Without recipients not even a session for the account's own devices
    /// passes: a message that only they can read is of no use. And none at
    /// all passes while a key rotation pauses this device.
    ///
    /// Gives those of channels.
    pub(crate) async fn check_outbound(
        &self,
        sessions: &[OutboundGroupSession],
        store: &DynCryptoStore,
        state: &DynStateStore,
    ) -> Result<Vec<ChannelKey>, CryptoStoreError> {
        let mut of_channels = Vec::new();
        for session in sessions {
            // An invalidated room key is never shared again; the SDK stores
            // it when it discards a room key, also after a refused save.
            if session.invalidated() {
                continue;
            }
            let pickle = session.pickle().await;
            let allowed = match self.recipients(session.room_id()) {
                _ if self.pause.is_paused() => Err(Refusal::Paused),
                None => Err(Refusal::NoRule),
                Some(recipients) => {
                    let waiting = waiting_devices(&pickle);
                    self.allows(&recipients, session, waiting, store, state).await
                }
            };
            match allowed {
                Ok(None) => {}
                Ok(Some(users)) => of_channels.push(ChannelKey {
                    session: session.clone(),
                    pickle,
                    users,
                    list: lock(&self.lists).get(session.room_id()).copied(),
                }),
                Err(refusal) => {
                    lock(&self.refusals).insert(session.room_id().to_owned(), refusal);
                    return Err(CryptoStoreError::backend(refusal));
                }
            }
        }
        Ok(of_channels)
    }

    /// The other accounts that the room keys of the channel `room` are for now:
    /// those in the channel and in the community, without the creators. Nobody
    /// in any other room.
    pub(crate) async fn readers(
        &self,
        room: &RoomId,
        state: &DynStateStore,
    ) -> Result<HashSet<OwnedUserId>, StoreError> {
        let Some(Recipients::Community { space, creators }) = self.recipients(room) else {
            return Ok(HashSet::new());
        };
        let own = self.own_user();
        let mut readers = active_members(state, room).await?;
        let members = active_members(state, &space).await?;
        readers.retain(|user| members.contains(user) && !creators.contains(user) && own.as_ref() != Some(user));
        Ok(readers)
    }

    /// Refuses `session` if the rule does not allow all that is `waiting`. In
    /// the channel of a community it gives the accounts whose messages have
    /// begun to wait.
    async fn allows(
        &self,
        recipients: &Recipients,
        session: &OutboundGroupSession,
        mut waiting: BTreeMap<OwnedUserId, KeyedDevices>,
        store: &DynCryptoStore,
        state: &DynStateStore,
    ) -> Result<Option<HashSet<OwnedUserId>>, Refusal> {
        if let Some(own) = self.own_user() {
            waiting.remove(&own);
        }
        match recipients {
            Recipients::Peer { peer, master_key } => {
                for (user, devices) in &waiting {
                    if user != peer {
                        return Err(Refusal::NotARecipient);
                    }
                    signed_by(store, user, master_key, devices).await?;
                }
                Ok(None)
            }
            Recipients::Community { space, creators } => {
                if waiting.keys().any(|user| creators.contains(user)) {
                    return Err(Refusal::NotARecipient);
                }
                let waiting = waiting.into_keys().collect();
                self.check_in_space(space, session, waiting, state).await.map(Some)
            }
        }
    }

    /// Refuses `session` unless each account of `waiting` was in `space` when
    /// the messages to its devices began to wait. Gives those of which that is
    /// only now.
    async fn check_in_space(
        &self,
        space: &RoomId,
        session: &OutboundGroupSession,
        waiting: HashSet<OwnedUserId>,
        state: &DynStateStore,
    ) -> Result<HashSet<OwnedUserId>, Refusal> {
        let room = session.room_id();
        let checked = lock(&self.in_space).remove(room);
        let checked = checked.filter(|(id, _)| id == session.session_id());
        let checked = checked.map(|(_, users)| users).unwrap_or_default();
        let begun: HashSet<OwnedUserId> = waiting.difference(&checked).cloned().collect();
        if !begun.is_empty() {
            let members = active_members(state, space).await.map_err(|_| Refusal::Unreadable)?;
            if !begun.is_subset(&members) {
                return Err(Refusal::OutsideSpace);
            }
        }
        if !waiting.is_empty() {
            lock(&self.in_space).insert(room.to_owned(), (session.session_id().to_owned(), waiting));
        }
        Ok(begun)
    }
}

/// The accounts invited to `room` or joined there, whoever its key rule
/// leaves out; `store` is the state store without its wrapper.
pub(crate) async fn active_members(store: &DynStateStore, room: &RoomId) -> Result<HashSet<OwnedUserId>, StoreError> {
    let members = store.get_user_ids(room, RoomMemberships::ACTIVE).await?;
    Ok(members.into_iter().collect())
}

/// Devices of one account, each with the key that a room key was encrypted
/// for.
type KeyedDevices = BTreeSet<(OwnedDeviceId, [u8; 32])>;

/// The devices that `session` has to-device messages waiting for, carrying
/// the room key itself (not a withheld notice).
fn waiting_devices(session: &PickledOutboundGroupSession) -> BTreeMap<OwnedUserId, KeyedDevices> {
    let mut waiting: BTreeMap<OwnedUserId, KeyedDevices> = BTreeMap::new();
    for (_, share_infos) in session.requests.values() {
        for (user, devices) in share_infos {
            let keyed = devices.iter().filter_map(|(device, info)| match info {
                ShareInfo::Shared(with) => Some((device.clone(), with.sender_key.to_bytes())),
                ShareInfo::Withheld(_) => None,
            });
            waiting.entry(user.clone()).or_default().extend(keyed);
        }
    }
    waiting.retain(|_, devices| !devices.is_empty());
    waiting
}

/// Whether the SDK has given `session` to this device of `user`.
pub(crate) fn went_to(session: &PickledOutboundGroupSession, user: &UserId, device: &usir_types::DeviceId) -> bool {
    let devices = session.shared_with_set.get(user);
    let info = devices.and_then(|devices| devices.get::<DeviceId>(device.as_str().into()));
    matches!(info, Some(ShareInfo::Shared(_)))
}

/// The master key of `identity`, as callers know it.
pub(crate) fn master_key_of(identity: &UserIdentityData) -> Option<MasterKey> {
    let key = identity.master_key().get_first_key()?;
    Some(MasterKey::new(key.to_base64()))
}

/// The key that `device` encrypts with, as callers know it.
pub(crate) fn device_key(device: &DeviceKeys) -> Option<DeviceKey> {
    Some(DeviceKey::new(device.curve25519_key()?.to_base64()))
}

/// Whether the self-signing key of `identity` signed `device`. The SDK
/// stores a self-signing key only after checking that the master key signed
/// it.
pub(crate) fn vouches_for(identity: &UserIdentityData, device: &DeviceKeys) -> bool {
    identity.self_signing_key().verify_device_keys(device).is_ok()
}

/// Whether the current identity of `peer` has the master key `master_key`
/// and vouches for each of `devices`, the very ones with those keys.
async fn signed_by(
    store: &DynCryptoStore,
    peer: &UserId,
    master_key: &str,
    devices: &KeyedDevices,
) -> Result<(), Refusal> {
    let identity = store.get_user_identity(peer).await.map_err(|_| Refusal::Unreadable)?;
    let Some(identity @ UserIdentityData::Other(_)) = identity else {
        return Err(Refusal::PeerKey);
    };
    if master_key_of(&identity).as_ref().map(MasterKey::as_str) != Some(master_key) {
        return Err(Refusal::PeerKey);
    }
    for (device, key) in devices {
        let data = store
            .get_device(peer, device)
            .await
            .map_err(|_| Refusal::Unreadable)?
            .ok_or(Refusal::PeerKey)?;
        let same = data.curve25519_key() == Some(Curve25519PublicKey::from_bytes(*key));
        if !same || !vouches_for(&identity, data.as_device_keys()) {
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
pub(crate) mod tests {
    use std::sync::Arc;

    use matrix_sdk::ruma::api::client::keys::get_keys;
    use matrix_sdk::ruma::events::{AnyToDeviceEventContent, StateEventType};
    use matrix_sdk::ruma::serde::Raw;
    use matrix_sdk::ruma::{TransactionId, device_id, owned_device_id, owned_room_id, owned_user_id};
    use matrix_sdk_base::crypto::olm::Account;
    use matrix_sdk_base::crypto::store::caches::SequenceNumber;
    use matrix_sdk_base::crypto::store::{IntoCryptoStore, MemoryStore};
    use matrix_sdk_base::crypto::types::requests::{AnyOutgoingRequest, ToDeviceRequest};
    use matrix_sdk_base::crypto::{DeviceData, EncryptionSettings, OlmMachine, OlmMachineBuilder};
    use matrix_sdk_base::deserialized_responses::WithheldCode;
    use matrix_sdk_base::store::{IntoStateStore, StateChanges};
    use serde_json::{Value, json};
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

    fn carol() -> OwnedUserId {
        owned_user_id!("@carol:hs2.usir.test")
    }

    fn room() -> OwnedRoomId {
        owned_room_id!("!room:hs1.usir.test")
    }

    fn space() -> OwnedRoomId {
        owned_room_id!("!space:hs1.usir.test")
    }

    fn rules() -> KeyRules {
        let rules = KeyRules::default();
        rules.set_own_user(alice());
        rules
    }

    fn channel_of(rules: &KeyRules, channel: OwnedRoomId, space: OwnedRoomId) {
        let rule = KeyRule::Community {
            space: usir_types::RoomId::new(space.as_str()),
        };
        let creators = [service()].into();
        rules.set(channel, rule, Some(Recipients::Community { space, creators }));
    }

    fn community(rules: &KeyRules) {
        channel_of(rules, room(), space());
    }

    /// A state store as it is after a sync showed these memberships in
    /// `space()`.
    async fn members(members: &[(OwnedUserId, &str)]) -> Arc<DynStateStore> {
        let store = matrix_sdk_base::store::MemoryStore::new().into_state_store();
        show_members(&store, members).await;
        store
    }

    async fn show_members(store: &DynStateStore, members: &[(OwnedUserId, &str)]) {
        show_members_of(space(), store, members).await;
    }

    async fn show_members_of(room: OwnedRoomId, store: &DynStateStore, members: &[(OwnedUserId, &str)]) {
        let mut changes = StateChanges::default();
        let events = changes.state.entry(room).or_default();
        let events = events.entry(StateEventType::RoomMember).or_default();
        for (user, membership) in members {
            let event = json!({
                "type": "m.room.member",
                "state_key": user,
                "sender": user,
                "event_id": format!("$member-{user}-{membership}"),
                "origin_server_ts": 1,
                "content": { "membership": membership },
            });
            events.insert(user.to_string(), raw(&event));
        }
        store.save_changes(&changes).await.unwrap();
    }

    /// The members of the community in most tests.
    async fn all_members() -> Arc<DynStateStore> {
        members(&[(service(), "join"), (alice(), "join"), (bob(), "join")]).await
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

    /// The key of a device where any will do.
    fn some_key() -> Curve25519PublicKey {
        Curve25519PublicKey::from_bytes([7; 32])
    }

    /// An outbound room key of `room()` with one to-device message waiting
    /// for each of `devices`: the room key itself, encrypted for the given
    /// key, or a withheld notice for `None`.
    fn session(devices: &[(OwnedUserId, &str, Option<Curve25519PublicKey>)]) -> OutboundGroupSession {
        let account = Account::with_device_id(&alice(), device_id!("ALICEDEVICE"));
        let session = OutboundGroupSession::new(
            account.device_id().to_owned(),
            Arc::new(account.identity_keys()),
            &room(),
            EncryptionSettings::default(),
        )
        .expect("a megolm session");
        let mut share_infos: BTreeMap<OwnedUserId, BTreeMap<OwnedDeviceId, ShareInfo>> = BTreeMap::new();
        for (user, device, key) in devices {
            let info = match key {
                Some(key) => ShareInfo::new_shared(*key, 0, SequenceNumber::default()),
                None => ShareInfo::new_withheld(WithheldCode::Unverified),
            };
            share_infos
                .entry(user.clone())
                .or_default()
                .insert(OwnedDeviceId::from(*device), info);
        }
        let content: Raw<AnyToDeviceEventContent> = raw(&json!({}));
        let request = ToDeviceRequest::new(&alice(), owned_device_id!("ALICEDEVICE"), "m.room.encrypted", content);
        session.add_request(TransactionId::new(), Arc::new(request), share_infos);
        session
    }

    fn store() -> Arc<DynCryptoStore> {
        MemoryStore::new().into_crypto_store()
    }

    pub(crate) fn raw<T>(json: &Value) -> Raw<T> {
        Raw::new(json).expect("serializable").cast_unchecked()
    }

    /// A new device of `user` with a new cross-signing identity, as a keys
    /// query shows it to others.
    pub(crate) struct Published {
        pub(crate) device_id: OwnedDeviceId,
        pub(crate) master: Value,
        pub(crate) self_signing: Value,
        /// Signed by the device itself and by the self-signing key.
        pub(crate) device: Value,
        /// The master key, unpadded base64.
        pub(crate) master_key: String,
    }

    impl Published {
        pub(crate) fn key(&self) -> Curve25519PublicKey {
            let key = &self.device["keys"][format!("curve25519:{}", self.device_id)];
            Curve25519PublicKey::from_base64(key.as_str().expect("the key it encrypts with")).unwrap()
        }
    }

    pub(crate) async fn published(user: &UserId, device: &DeviceId) -> Published {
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
    pub(crate) async fn show(alice: &OlmMachine, user: &UserId, identity: &Published, devices: &[&Published]) {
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

    /// Why bob's `device` may not get a room key encrypted for `key`.
    async fn refused(
        rules: &KeyRules,
        store: &DynCryptoStore,
        device: &str,
        key: Curve25519PublicKey,
    ) -> Option<Refusal> {
        let session = session(&[(bob(), device, Some(key))]);
        check(rules, &session, store, &*all_members().await).await
    }

    /// Why `session` may not be stored.
    async fn check(
        rules: &KeyRules,
        session: &OutboundGroupSession,
        store: &DynCryptoStore,
        state: &DynStateStore,
    ) -> Option<Refusal> {
        let result = rules.check_outbound(std::slice::from_ref(session), store, state).await;
        let refusal = rules.take_refusal(&room());
        assert_eq!(result.is_err(), refusal.is_some());
        refusal
    }

    /// [`KeyRules::narrow`] on the members of `room()`.
    async fn listed(rules: &KeyRules, users: &[OwnedUserId], state: &DynStateStore) -> Vec<OwnedUserId> {
        rules.narrow(&room(), users.to_vec(), state).await.unwrap()
    }

    #[tokio::test]
    async fn rooms_without_a_rule_list_only_the_account_itself() {
        let rules = rules();
        let listed = listed(&rules, &[alice(), bob(), service()], &*all_members().await).await;
        assert_eq!(listed, [alice()]);
    }

    #[tokio::test]
    async fn channels_list_the_members_of_the_space_but_no_creators() {
        let rules = rules();
        community(&rules);
        let state = all_members().await;
        let channel = [alice(), bob(), carol(), service()];
        assert_eq!(listed(&rules, &channel, &*state).await, [alice(), bob()]);

        // Like in the channel, an invite is enough.
        show_members(&state, &[(carol(), "invite")]).await;
        assert_eq!(listed(&rules, &channel, &*state).await, [alice(), bob(), carol()]);
        assert_eq!(listed(&rules, &[alice(), carol()], &*state).await, [alice(), carol()]);

        for gone in ["leave", "ban", "knock"] {
            show_members(&state, &[(bob(), gone)]).await;
            assert_eq!(listed(&rules, &channel, &*state).await, [alice(), carol()], "{gone}");
        }

        // Nothing is known of the space yet.
        assert_eq!(listed(&rules, &channel, &*members(&[]).await).await, [alice()]);
    }

    #[tokio::test]
    async fn direct_chats_list_only_both_sides() {
        let rules = rules();
        direct(&rules);
        let listed = listed(&rules, &[alice(), bob(), carol()], &*members(&[]).await).await;
        assert_eq!(listed, [alice(), bob()]);
    }

    #[tokio::test]
    async fn without_a_login_nobody_is_listed() {
        let rules = KeyRules::default();
        let state = all_members().await;
        assert!(listed(&rules, &[alice()], &*state).await.is_empty());
        community(&rules);
        assert_eq!(listed(&rules, &[alice()], &*state).await, [alice()]);
    }

    #[tokio::test]
    async fn own_devices_always_get_room_keys() {
        let rules = rules();
        let session = session(&[(alice(), "OTHERDEVICE", Some(some_key()))]);
        for set in [community, direct] {
            set(&rules);
            assert_eq!(check(&rules, &session, &*store(), &*members(&[]).await).await, None);
        }
    }

    /// Whoever a server puts into a channel alone gets no room key, although
    /// the SDK takes everyone in the room for a recipient.
    #[tokio::test]
    async fn nobody_outside_the_space_gets_room_keys() {
        let rules = rules();
        community(&rules);
        let store = store();
        let state = all_members().await;
        let bobs = (bob(), "BOBDEVICE", Some(some_key()));
        let with_carol = session(&[bobs.clone(), (carol(), "CAROLDEVICE", Some(some_key()))]);
        let without_her = session(std::slice::from_ref(&bobs));
        assert_eq!(check(&rules, &without_her, &*store, &*state).await, None);
        let refused = check(&rules, &with_carol, &*store, &*state).await;
        assert_eq!(refused, Some(Refusal::OutsideSpace));

        // That she gets none is no reason to refuse.
        let told = session(&[bobs, (carol(), "CAROLDEVICE", None)]);
        assert_eq!(check(&rules, &told, &*store, &*state).await, None);

        show_members(&state, &[(carol(), "invite")]).await;
        assert_eq!(check(&rules, &with_carol, &*store, &*state).await, None);
    }

    /// Whoever has no device at the moment is a reader as well, and may ask for
    /// the room key later.
    #[tokio::test]
    async fn the_readers_of_a_channel_are_those_on_the_list_for_the_sdk() {
        let rules = rules();
        let store = store();
        let state = all_members().await;
        let in_the_channel = [alice(), bob(), carol(), service()].map(|user| (user, "join"));
        show_members_of(room(), &state, &in_the_channel).await;
        let readers = async || rules.readers(&room(), &*state).await.unwrap();
        assert!(readers().await.is_empty(), "no rule");
        register(&rules, "theirs");
        assert!(readers().await.is_empty(), "a direct chat");

        community(&rules);
        assert_eq!(readers().await, HashSet::from([bob()]));
        // The list changes when somebody comes, not with the order.
        let list = async |users: &[OwnedUserId]| {
            listed(&rules, users, &*state).await;
            let session = session(&[(bob(), "BOBDEVICE", Some(some_key()))]);
            let keys = rules.check_outbound(&[session], &*store, &*state).await.unwrap();
            assert_eq!(keys.len(), 1);
            assert_eq!(keys[0].users, HashSet::from([bob()]));
            keys[0].list
        };
        let first = list(&[alice(), bob(), carol(), service()]).await;
        assert!(first.is_some());
        assert_eq!(list(&[carol(), bob(), alice()]).await, first);
        show_members(&state, &[(carol(), "invite")]).await;
        assert_ne!(list(&[alice(), bob(), carol()]).await, first);
        assert_eq!(readers().await, HashSet::from([bob(), carol()]));
        show_members_of(room(), &state, &[(bob(), "leave")]).await;
        assert_eq!(readers().await, HashSet::from([carol()]));
    }

    /// The SDK stores a room key again after every request that carries it,
    /// one for 250 devices. Someone who leaves the community meanwhile does
    /// not stop the message to all the others, but gets no later room key.
    #[tokio::test]
    async fn members_are_checked_once_for_each_room_key() {
        let rules = rules();
        community(&rules);
        let store = store();
        let state = all_members().await;
        show_members(&state, &[(carol(), "join")]).await;
        let to = |users: &[OwnedUserId]| {
            let devices: Vec<_> = users
                .iter()
                .map(|user| (user.clone(), "DEVICE", Some(some_key())))
                .collect();
            session(&devices)
        };
        let on_its_way = to(&[bob(), carol()]);
        assert_eq!(check(&rules, &on_its_way, &*store, &*state).await, None);
        show_members(&state, &[(bob(), "leave")]).await;
        assert_eq!(check(&rules, &on_its_way, &*store, &*state).await, None);

        // The next one.
        let next = to(&[bob(), carol()]);
        assert_ne!(next.session_id(), on_its_way.session_id());
        assert_eq!(
            check(&rules, &next, &*store, &*state).await,
            Some(Refusal::OutsideSpace)
        );
        // Nor one more message for him with the old one.
        let refused = check(&rules, &on_its_way, &*store, &*state).await;
        assert_eq!(refused, Some(Refusal::OutsideSpace));
        assert_eq!(check(&rules, &to(&[carol()]), &*store, &*state).await, None);

        // A new rule for the room starts over.
        show_members(&state, &[(bob(), "join")]).await;
        assert_eq!(check(&rules, &on_its_way, &*store, &*state).await, None);
        show_members(&state, &[(bob(), "leave")]).await;
        community(&rules);
        let refused = check(&rules, &on_its_way, &*store, &*state).await;
        assert_eq!(refused, Some(Refusal::OutsideSpace));
    }

    /// Whoever leaves a community may have the room key of a channel from a
    /// key bundle.
    #[test]
    fn channels_need_a_new_room_key_when_somebody_leaves_the_space() {
        let rules = rules();
        let other_space = owned_room_id!("!other:hs1.usir.test");
        let more = [
            owned_room_id!("!second:hs1.usir.test"),
            owned_room_id!("!third:hs1.usir.test"),
        ];
        let missed = |rules: &KeyRules, room: &RoomId| {
            let recipients = rules.recipients(room).unwrap();
            rules.missed_leaving(&recipients)
        };
        assert!(rules.left(&space()).is_empty(), "no channel is known yet");
        community(&rules);
        assert!(missed(&rules, &room()));

        channel_of(&rules, more[0].clone(), space());
        channel_of(&rules, more[1].clone(), other_space.clone());
        assert!(!missed(&rules, &more[1]));
        let mut channels = rules.left(&space());
        channels.sort();
        assert_eq!(channels, [room(), more[0].clone()]);
        // The SDK itself sees who leaves a channel.
        assert!(rules.left(&more[0]).is_empty());

        rules.remove(&room());
        assert_eq!(rules.left(&space()), [more[0].clone()]);
        assert_eq!(rules.left(&other_space), [more[1].clone()]);
        direct(&rules);
        assert!(!missed(&rules, &room()));
    }

    /// Not even one that goes to nobody else, or to nobody yet: a message
    /// encrypted with it could be read by the account alone.
    #[tokio::test]
    async fn rooms_without_a_rule_have_no_room_keys() {
        let rules = rules();
        let for_bob = session(&[(bob(), "BOBDEVICE", Some(some_key()))]);
        let for_own_device = session(&[(alice(), "OTHERDEVICE", Some(some_key()))]);
        for session in [for_bob, for_own_device, session(&[])] {
            let refused = check(&rules, &session, &*store(), &*all_members().await).await;
            assert_eq!(refused, Some(Refusal::NoRule));
            assert_eq!(rules.take_refusal(&room()), None, "taken once");
        }
    }

    /// While a rule changes, the room has none: a room key made just before
    /// must not go out any more.
    #[tokio::test]
    async fn a_removed_rule_stops_room_keys_at_once() {
        let rules = rules();
        community(&rules);
        let state = all_members().await;
        let session = session(&[(bob(), "BOBDEVICE", Some(some_key()))]);
        assert_eq!(check(&rules, &session, &*store(), &*state).await, None);
        let (rule, recipients) = rules.remove(&room()).expect("the rule it had");
        assert_eq!(rules.rule(&room()), None);
        let refused = check(&rules, &session, &*store(), &*state).await;
        assert_eq!(refused, Some(Refusal::NoRule));
        rules.set(room(), rule, recipients);
        assert_eq!(check(&rules, &session, &*store(), &*state).await, None);
    }

    /// A key rotation stops them all, whatever the rule: of the account's
    /// own devices too, some may be signed by the old self-signing key alone.
    #[tokio::test]
    async fn a_key_rotation_stops_every_room_key() {
        let pause = Arc::new(RotationPause::default());
        let rules = KeyRules::new(Arc::clone(&pause));
        rules.set_own_user(alice());
        let store = store();
        let state = all_members().await;
        let for_own_device = session(&[(alice(), "OTHERDEVICE", Some(some_key()))]);
        let for_nobody = session(&[]);
        for set in [community, direct] {
            set(&rules);
            pause.begin(store.as_ref()).await.unwrap();
            for session in [&for_own_device, &for_nobody] {
                let refused = check(&rules, session, &*store, &*state).await;
                assert_eq!(refused, Some(Refusal::Paused));
            }
            pause.end(store.as_ref()).await.unwrap();
            assert_eq!(check(&rules, &for_own_device, &*store, &*state).await, None);
        }
    }

    /// A room that is meant to be unencrypted has no room key to share.
    #[tokio::test]
    async fn unencrypted_rooms_share_no_room_keys() {
        let rules = rules();
        rules.set(room(), KeyRule::Unencrypted, None);
        assert_eq!(rules.rule(&room()), Some(KeyRule::Unencrypted));
        assert_eq!(rules.recipients(&room()), None);
        assert_eq!(rules.all(), []);
        let listed = listed(&rules, &[alice(), bob()], &*all_members().await).await;
        assert_eq!(listed, [alice()]);
        assert_eq!(
            refused(&rules, store().as_ref(), "BOBDEVICE", some_key()).await,
            Some(Refusal::NoRule)
        );
    }

    #[tokio::test]
    async fn creators_never_get_room_keys() {
        let rules = rules();
        community(&rules);
        let state = all_members().await;
        let bobs = (bob(), "BOBDEVICE", Some(some_key()));
        let allowed = session(&[bobs.clone(), (service(), "SERVICEDEVICE", None)]);
        assert_eq!(check(&rules, &allowed, &*store(), &*state).await, None);

        let with_service = session(&[bobs, (service(), "SERVICEDEVICE", Some(some_key()))]);
        let refused = check(&rules, &with_service, &*store(), &*state).await;
        assert_eq!(refused, Some(Refusal::NotARecipient));
    }

    #[tokio::test]
    async fn invalidated_room_keys_are_stored_anyway() {
        let rules = rules();
        let session = session(&[(service(), "SERVICEDEVICE", Some(some_key()))]);
        session.invalidate_session();
        assert_eq!(check(&rules, &session, &*store(), &*all_members().await).await, None);
    }

    #[tokio::test]
    async fn third_accounts_never_get_room_keys_in_direct_chats() {
        let rules = rules();
        direct(&rules);
        let session = session(&[(carol(), "CAROLDEVICE", Some(some_key()))]);
        let refused = check(&rules, &session, &*store(), &*all_members().await).await;
        assert_eq!(refused, Some(Refusal::NotARecipient));
    }

    #[tokio::test]
    async fn peers_without_the_registered_identity_get_no_room_keys() {
        let rules = rules();
        direct(&rules);
        // The store knows the device but no identity of the peer.
        let store = store();
        let device = DeviceData::from_account(&Account::with_device_id(&bob(), device_id!("BOBDEVICE")));
        let key = device.curve25519_key().expect("the key it encrypts with");
        let mut changes = matrix_sdk_base::crypto::store::types::Changes::default();
        changes.devices.new.push(device);
        store.save_changes(changes).await.unwrap();
        assert_eq!(refused(&rules, &*store, "BOBDEVICE", key).await, Some(Refusal::PeerKey));
    }

    /// The check of step 2 against identities and devices the way the SDK
    /// stores them after a keys query: the server swaps in its own identity
    /// and device for the peer, and later shows the real identity again next
    /// to its own device, or its own device under the ID of the real one.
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
        let to_bob = async || refused(&rules, store.as_ref(), "BOBDEVICE", real.key()).await;
        let to_impostor = async || refused(&rules, store.as_ref(), "IMPOSTOR", impostor.key()).await;
        show(&alice_machine, &bob(), &real, &[&real]).await;
        assert_eq!(to_bob().await, None);
        assert_eq!(
            refused(&rules, store.as_ref(), "NOSUCHDEVICE", real.key()).await,
            Some(Refusal::PeerKey)
        );
        // The SDK encrypted for a device that the server showed under this
        // ID a moment ago, and by now it shows bob's own again.
        assert_eq!(
            refused(&rules, store.as_ref(), "BOBDEVICE", impostor.key()).await,
            Some(Refusal::PeerKey)
        );

        show(&alice_machine, &bob(), &impostor, &[&impostor]).await;
        assert_eq!(to_impostor().await, Some(Refusal::PeerKey));
        assert_eq!(to_bob().await, Some(Refusal::PeerKey));

        // The registered identity again, but with the server's device next
        // to bob's: only bob's is signed by it.
        show(&alice_machine, &bob(), &real, &[&real, &impostor]).await;
        assert_eq!(to_bob().await, None);
        assert_eq!(to_impostor().await, Some(Refusal::PeerKey));

        // Once the user accepts the server's key, it is the other way round.
        show(&alice_machine, &bob(), &impostor, &[&real, &impostor]).await;
        register(&rules, &impostor.master_key);
        assert_eq!(to_impostor().await, None);
        assert_eq!(to_bob().await, Some(Refusal::PeerKey));
    }

    #[test]
    fn refusals_name_no_account() {
        for refusal in [
            Refusal::NoRule,
            Refusal::NotARecipient,
            Refusal::OutsideSpace,
            Refusal::PeerKey,
            Refusal::Unreadable,
            Refusal::Paused,
        ] {
            assert!(!refusal.to_string().contains('@'), "{refusal}");
        }
    }
}
