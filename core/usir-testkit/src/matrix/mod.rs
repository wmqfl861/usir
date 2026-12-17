// SPDX-License-Identifier: AGPL-3.0-only

//! A Matrix homeserver in memory (WP3), and the conformance suite it shares
//! with the real client in `usir-matrix`.
//!
//! [`FakeMatrix`] is one server with many accounts and devices; each
//! [`FakeMatrixClient`] is one device and implements both
//! [`MatrixGateway`] and [`CryptoGateway`]. Encryption is simulated: a
//! device can read an encrypted message if it would have received the room
//! key, and otherwise sees it as undecryptable, like the real client
//! configured to send keys only to devices their owner cross-signed.
//!
//! Key recipient rules ([`KeyRule`]) hold as in the real client: a message
//! in an encrypted room is readable only on the devices its sender's rule
//! allows, a direct chat passes on only the events of both sides, and a
//! sync ends with the [`KeyRuleAlert`]s of the sender's rules.
//!
//! Join rules (`public`, `invite`, `knock`, `restricted`,
//! `knock_restricted`) hold for joins and knocks, and power levels for kicks
//! and bans: as `m.room.power_levels` sets them, or without it 100 for the
//! creators and 0 for everyone else, 50 needed to kick or ban.
//!
//! Besides the interfaces, [`FakeMatrix`] has controls only tests use, for
//! what a dishonest or broken server could do: put an account into a room on
//! its own, keep the room keys from a member, replace an account's
//! cross-signing identity and devices, change or delete account data.
//!
//! Each account has a profile of the fields written with
//! `set_profile_field`, with Synapse's limits; `displayname` and
//! `avatar_url` are not simulated.
//!
//! Not simulated: federation (test that with the local development
//! environment), media, history before joining, push. A new device starts
//! with the invites of its account, nothing else.

pub mod conformance;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use futures::stream::BoxStream;
use serde_json::{Value, json};
use usir_types::crypto::{OwnCrossSigning, PeerCrossSigning};
use usir_types::error::codes;
use usir_types::error_codes::USIR_AUTH_LOGIN_NOT_ALLOWED;
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceTarget, EventEncryption, KeyRule, KeyRuleAlert, Member, Membership, RoomEvent,
    Session, StateEvent, SyncItem, ToDeviceEvent, ToDeviceReport, codes as matrix_codes,
};
use usir_types::{
    Clock, CryptoGateway, DeviceId, ErrorKind, EventId, MasterKey, MatrixGateway, Result, RoomId, Timestamp, UserId,
    UsirError,
};

use crate::broadcast::Subscribers;
use crate::clock::ManualClock;

const MEGOLM: &str = "m.megolm.v1.aes-sha2";

fn forbidden(message: impl Into<String>) -> UsirError {
    UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, message)
}

fn not_found(message: impl Into<String>) -> UsirError {
    UsirError::new(ErrorKind::NotFound, codes::M_NOT_FOUND, message)
}

fn unknown_token() -> UsirError {
    UsirError::new(ErrorKind::Unauthorized, codes::M_UNKNOWN_TOKEN, "unknown access token")
}

/// The longest profile field name Synapse takes, in bytes.
const MAX_PROFILE_KEY_BYTES: usize = 255;
/// The largest profile as compact JSON (Matrix 1.16: 64 KiB).
const MAX_PROFILE_BYTES: usize = 64 * 1024;

/// Checks a profile field name as the client and the server do.
fn check_profile_key(field: &str) -> Result<()> {
    if field.is_empty() {
        return Err(UsirError::invalid_input("a profile field needs a name"));
    }
    if field.len() > MAX_PROFILE_KEY_BYTES {
        return Err(UsirError::new(
            ErrorKind::InvalidInput,
            codes::M_KEY_TOO_LARGE,
            "field name too long",
        ));
    }
    Ok(())
}

fn restricted_join_denied() -> UsirError {
    UsirError::new(
        ErrorKind::Forbidden,
        matrix_codes::RESTRICTED_JOIN_DENIED,
        "the account is in none of the rooms the join rule names",
    )
}

fn key_rule_missing() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        matrix_codes::KEY_RULE_MISSING,
        "the room has no key rule",
    )
}

fn peer_key_changed() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        matrix_codes::PEER_KEY_CHANGED,
        "the peer does not have the registered master key",
    )
}

/// A login token from [`FakeMatrix::login_token`], with the device ID to
/// log in with: the part of a C3 `LoginResult` that the Matrix login needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FakeLogin {
    /// The account.
    pub user_id: UserId,
    /// One-time token for [`MatrixGateway::login_with_token`].
    pub login_token: String,
    /// The device ID the token was issued for.
    pub device_id: DeviceId,
}

/// A Matrix homeserver in memory. Clones share the same server.
#[derive(Clone)]
pub struct FakeMatrix {
    server: Arc<Mutex<Server>>,
}

struct Server {
    name: String,
    clock: Arc<dyn Clock>,
    next: u64,
    accounts: BTreeMap<UserId, Account>,
    /// Login token to the account and the device ID issued with it.
    login_tokens: HashMap<String, (UserId, DeviceId)>,
    access_tokens: HashMap<String, (UserId, DeviceId)>,
    rooms: BTreeMap<RoomId, Room>,
}

#[derive(Default)]
struct Account {
    devices: BTreeMap<DeviceId, Device>,
    identity: Option<Identity>,
    room_account_data: BTreeMap<(RoomId, String), Value>,
    /// The profile fields written with `set_profile_field`.
    profile: BTreeMap<String, Value>,
}

struct Identity {
    master_key: MasterKey,
    /// The device that holds the private keys.
    holder: Option<DeviceId>,
}

#[derive(Default)]
struct Device {
    /// Signed by the account's current self-signing key.
    signed: bool,
    /// Shown to other accounts. False once the server has replaced the
    /// account's devices; the device itself still works.
    hidden: bool,
    /// What the next sync returns.
    inbox: Vec<SyncItem>,
}

struct Room {
    encrypted: bool,
    /// Created as a direct chat: invites carry `is_direct`.
    direct: bool,
    members: BTreeMap<UserId, Membership>,
    /// Current state by (type, state key).
    state: BTreeMap<(String, String), StateEntry>,
    /// Members that never get the room keys.
    withheld: BTreeSet<UserId>,
}

/// One current state event of a room.
struct StateEntry {
    sender: UserId,
    content: Value,
    event_id: EventId,
    origin_server_ts: Timestamp,
}

/// An event about to be sent.
struct Outgoing<'a> {
    event_type: &'a str,
    /// `Some` for a state event.
    state_key: Option<&'a str>,
    content: Value,
}

impl Server {
    fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn user_id(&self, localpart: &str) -> UserId {
        UserId::new(format!("@{localpart}:{}", self.name))
    }

    fn account(&self, user: &UserId) -> Result<&Account> {
        self.accounts
            .get(user)
            .ok_or_else(|| not_found(format!("no account {user}")))
    }

    fn room(&self, room: &RoomId) -> Result<&Room> {
        self.rooms.get(room).ok_or_else(|| not_found(format!("no room {room}")))
    }

    fn room_mut(&mut self, room: &RoomId) -> Result<&mut Room> {
        self.rooms
            .get_mut(room)
            .ok_or_else(|| not_found(format!("no room {room}")))
    }

    fn membership(&self, room: &RoomId, user: &UserId) -> Result<Option<Membership>> {
        Ok(self.room(room)?.members.get(user).copied())
    }

    fn require_joined(&self, room: &RoomId, user: &UserId) -> Result<()> {
        match self.membership(room, user)? {
            Some(Membership::Join) => Ok(()),
            _ => Err(forbidden(format!("{user} is not in {room}"))),
        }
    }

    /// The content of a current state event of `room`.
    fn state_content(&self, room: &RoomId, event_type: &str, state_key: &str) -> Option<&Value> {
        let key = (event_type.to_owned(), state_key.to_owned());
        self.rooms.get(room)?.state.get(&key).map(|entry| &entry.content)
    }

    /// The join rule of `room` (`invite` without `m.room.join_rules`) and
    /// the rooms a restricted rule names.
    fn join_rule(&self, room: &RoomId) -> (String, Vec<RoomId>) {
        let Some(content) = self.state_content(room, "m.room.join_rules", "") else {
            return ("invite".to_owned(), Vec::new());
        };
        let rule = content["join_rule"].as_str().unwrap_or("invite").to_owned();
        let allow = content["allow"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| entry["type"] == "m.room_membership")
            .filter_map(|entry| entry["room_id"].as_str().map(RoomId::new))
            .collect();
        (rule, allow)
    }

    /// The power level of `user` in `room`: as `m.room.power_levels` says,
    /// or without it 100 for the creators and 0 for everyone else.
    fn power_level(&self, room: &RoomId, user: &UserId) -> i64 {
        match self.state_content(room, "m.room.power_levels", "") {
            Some(levels) => levels["users"][user.as_str()]
                .as_i64()
                .or_else(|| levels["users_default"].as_i64())
                .unwrap_or(0),
            None if self.creators(room).contains(user) => 100,
            None => 0,
        }
    }

    /// The power level `room` asks for `action` (`kick`, `ban`): 50 unless
    /// `m.room.power_levels` sets another.
    fn required_level(&self, room: &RoomId, action: &str) -> i64 {
        self.state_content(room, "m.room.power_levels", "")
            .and_then(|levels| levels[action].as_i64())
            .unwrap_or(50)
    }

    /// Fails unless `sender` may `action` (`kick`, `ban`) `target` in
    /// `room`: it is joined, has the level for it and a higher level than
    /// `target`.
    fn require_power_over(&self, room: &RoomId, sender: &UserId, target: &UserId, action: &str) -> Result<()> {
        self.require_joined(room, sender)?;
        let level = self.power_level(room, sender);
        if level < self.required_level(room, action) || level <= self.power_level(room, target) {
            return Err(forbidden(format!("{sender} may not {action} {target} in {room}")));
        }
        Ok(())
    }

    /// Whether `device` gets room keys and encrypted to-device messages:
    /// its account has a cross-signing identity that signed it, and the
    /// server still shows it.
    fn cross_signed(&self, user: &UserId, device: &DeviceId) -> bool {
        self.accounts.get(user).is_some_and(|account| {
            account.identity.is_some() && account.devices.get(device).is_some_and(|d| d.signed && !d.hidden)
        })
    }

    /// The current master key of `user`, if it has cross-signing.
    fn master_key(&self, user: &UserId) -> Option<MasterKey> {
        self.accounts
            .get(user)
            .and_then(|a| a.identity.as_ref())
            .map(|i| i.master_key.clone())
    }

    /// The creators of `room`: the sender of `m.room.create` and its
    /// `additional_creators`.
    fn creators(&self, room: &RoomId) -> BTreeSet<UserId> {
        let Some(StateEntry { sender, content, .. }) = self
            .rooms
            .get(room)
            .and_then(|r| r.state.get(&("m.room.create".to_owned(), String::new())))
        else {
            return BTreeSet::new();
        };
        let additional = content["additional_creators"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str().map(UserId::new));
        std::iter::once(sender.clone()).chain(additional).collect()
    }

    /// What the key rules of `me` guard against right now.
    fn key_rule_alerts(&self, me: &UserId, rules: &HashMap<RoomId, KeyRule>) -> Vec<KeyRuleAlert> {
        let mut found = Vec::new();
        for (room_id, rule) in rules {
            let Some(room) = self.rooms.get(room_id) else {
                continue;
            };
            match rule {
                KeyRule::Community => {
                    for creator in self.creators(room_id) {
                        let Some(account) = self.accounts.get(&creator) else {
                            continue;
                        };
                        let shown = account.devices.iter().filter(|(_, d)| !d.hidden);
                        found.extend(shown.map(|(device_id, _)| KeyRuleAlert::CreatorDevice {
                            room_id: room_id.clone(),
                            user_id: creator.clone(),
                            device_id: device_id.clone(),
                        }));
                    }
                }
                KeyRule::Direct { peer, master_key } => {
                    for (user, membership) in &room.members {
                        if user != me && user != peer && membership.is_active() {
                            found.push(KeyRuleAlert::ExtraMember {
                                room_id: room_id.clone(),
                                user_id: user.clone(),
                                membership: *membership,
                            });
                        }
                    }
                    if let Some(current) = self.master_key(peer)
                        && current != *master_key
                    {
                        found.push(KeyRuleAlert::PeerKeyChanged {
                            room_id: room_id.clone(),
                            peer: peer.clone(),
                            registered: master_key.clone(),
                            current,
                        });
                    }
                }
            }
        }
        found
    }

    /// A device ID in the shape the login check hands out: 16 characters
    /// of upper-case base32.
    fn new_device_id(&mut self) -> DeviceId {
        const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let mut n = self.next();
        let mut id = [b'A'; 16];
        id[..4].copy_from_slice(b"FAKE");
        for slot in id[4..].iter_mut().rev() {
            *slot = BASE32[(n % 32) as usize];
            n /= 32;
        }
        DeviceId::new(String::from_utf8_lossy(&id).into_owned())
    }

    fn new_device(&mut self, user: &UserId, device_id: DeviceId) -> Session {
        let n = self.next();
        let access_token = format!("fake_access_{n}");
        self.access_tokens
            .insert(access_token.clone(), (user.clone(), device_id.clone()));
        let invites: Vec<SyncItem> = self
            .rooms
            .iter()
            .filter(|(_, room)| room.members.get(user) == Some(&Membership::Invite))
            .map(|(room_id, room)| SyncItem::Invited {
                room_id: room_id.clone(),
                inviter: room
                    .state
                    .get(&("m.room.member".to_owned(), user.to_string()))
                    .map(|entry| entry.sender.clone()),
            })
            .collect();
        let device = Device {
            inbox: invites,
            ..Device::default()
        };
        self.accounts
            .entry(user.clone())
            .or_default()
            .devices
            .insert(device_id.clone(), device);
        Session {
            user_id: user.clone(),
            device_id,
            access_token,
            refresh_token: None,
        }
    }

    /// Puts an event into the room and into the inbox of every device of
    /// every joined member, plus `also` (a member who just left).
    fn send_event(
        &mut self,
        room_id: &RoomId,
        sender: &UserId,
        sender_device: Option<&DeviceId>,
        event: Outgoing<'_>,
        also: Option<&UserId>,
    ) -> Result<EventId> {
        self.send_event_keyed(room_id, sender, sender_device, event, also, &|_| true)
    }

    /// [`Self::send_event`] for a message whose room key goes only to the
    /// accounts `keyed` picks, the sender's own device always.
    fn send_event_keyed(
        &mut self,
        room_id: &RoomId,
        sender: &UserId,
        sender_device: Option<&DeviceId>,
        event: Outgoing<'_>,
        also: Option<&UserId>,
        keyed: &dyn Fn(&UserId) -> bool,
    ) -> Result<EventId> {
        let Outgoing {
            event_type,
            state_key,
            content,
        } = event;
        let event_id = EventId::new(format!("$fake{}", self.next()));
        let origin_server_ts = self.clock.now();
        let room = self.room(room_id)?;
        let encrypted = room.encrypted && state_key.is_none();
        let mut recipients: Vec<UserId> = room
            .members
            .iter()
            .filter(|(_, m)| **m == Membership::Join)
            .map(|(u, _)| u.clone())
            .collect();
        if let Some(also) = also
            && !recipients.contains(also)
        {
            recipients.push(also.clone());
        }
        let withheld = room.withheld.clone();

        let mut deliveries = Vec::new();
        for user in &recipients {
            let Some(account) = self.accounts.get(user) else {
                continue;
            };
            for device in account.devices.keys() {
                let own = user == sender && Some(device) == sender_device;
                let encryption = if !encrypted {
                    EventEncryption::Plain
                } else if own || (keyed(user) && !withheld.contains(user) && self.cross_signed(user, device)) {
                    EventEncryption::Decrypted {
                        sender_device: sender_device.cloned(),
                    }
                } else {
                    EventEncryption::UnableToDecrypt
                };
                let (event_type, content) = match encryption {
                    EventEncryption::UnableToDecrypt => ("m.room.encrypted".to_owned(), json!({ "algorithm": MEGOLM })),
                    _ => (event_type.to_owned(), content.clone()),
                };
                let event = RoomEvent {
                    room_id: room_id.clone(),
                    event_id: event_id.clone(),
                    sender: sender.clone(),
                    event_type,
                    state_key: state_key.map(str::to_owned),
                    origin_server_ts,
                    content,
                    encryption,
                };
                deliveries.push((user.clone(), device.clone(), SyncItem::Timeline(event)));
            }
        }
        for (user, device, item) in deliveries {
            self.push(&user, &device, item);
        }
        if let Some(key) = state_key {
            let entry = StateEntry {
                sender: sender.clone(),
                content,
                event_id: event_id.clone(),
                origin_server_ts,
            };
            let room = self.room_mut(room_id)?;
            room.state.insert((event_type.to_owned(), key.to_owned()), entry);
        }
        Ok(event_id)
    }

    fn push(&mut self, user: &UserId, device: &DeviceId, item: SyncItem) {
        if let Some(device) = self.accounts.get_mut(user).and_then(|a| a.devices.get_mut(device)) {
            device.inbox.push(item);
        }
    }

    fn push_to_account(&mut self, user: &UserId, item: &SyncItem) {
        if let Some(account) = self.accounts.get_mut(user) {
            for device in account.devices.values_mut() {
                device.inbox.push(item.clone());
            }
        }
    }

    fn set_membership(&mut self, room: &RoomId, user: &UserId, sender: &UserId, membership: Membership) -> Result<()> {
        self.set_membership_with(room, user, sender, membership, None)
    }

    /// [`Self::set_membership`] with the `reason` of the member event.
    fn set_membership_with(
        &mut self,
        room: &RoomId,
        user: &UserId,
        sender: &UserId,
        membership: Membership,
        reason: Option<&str>,
    ) -> Result<()> {
        let was = self.membership(room, user)?;
        self.room_mut(room)?.members.insert(user.clone(), membership);
        let mut content = json!({ "membership": membership.as_str() });
        if membership == Membership::Invite && self.room(room)?.direct {
            content["is_direct"] = json!(true);
        }
        if let Some(reason) = reason {
            content["reason"] = json!(reason);
        }
        // A member who is removed sees its own leave or ban as the last
        // event of the room.
        let removed = matches!(membership, Membership::Leave | Membership::Ban);
        let also = (was == Some(Membership::Join) && removed).then_some(user);
        let outgoing = Outgoing {
            event_type: "m.room.member",
            state_key: Some(user.as_str()),
            content,
        };
        self.send_event(room, sender, None, outgoing, also)?;
        if membership == Membership::Invite {
            let item = SyncItem::Invited {
                room_id: room.clone(),
                inviter: Some(sender.clone()),
            };
            self.push_to_account(user, &item);
        }
        Ok(())
    }

    fn set_account_data(&mut self, user: &UserId, room: &RoomId, event_type: &str, content: Value) -> Result<()> {
        self.room(room)?;
        self.accounts
            .entry(user.clone())
            .or_default()
            .room_account_data
            .insert((room.clone(), event_type.to_owned()), content.clone());
        let item = SyncItem::RoomAccountData {
            room_id: room.clone(),
            event_type: event_type.to_owned(),
            content,
        };
        self.push_to_account(user, &item);
        Ok(())
    }
}

impl FakeMatrix {
    /// A server called `server_name`, with its own [`ManualClock`] for event
    /// times.
    pub fn new(server_name: impl Into<String>) -> Self {
        Self::with_clock(server_name, Arc::new(ManualClock::default()))
    }

    /// A server whose event times come from `clock`.
    pub fn with_clock(server_name: impl Into<String>, clock: Arc<dyn Clock>) -> Self {
        Self {
            server: Arc::new(Mutex::new(Server {
                name: server_name.into(),
                clock,
                next: 0,
                accounts: BTreeMap::new(),
                login_tokens: HashMap::new(),
                access_tokens: HashMap::new(),
                rooms: BTreeMap::new(),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Server> {
        self.server.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Creates the account `localpart` if needed and returns a one-time
    /// login token with the device ID to log in with, like a U社 login.
    /// Unlike the development login, logging in with another device ID
    /// fails, as the server's login check does.
    pub fn login_token(&self, localpart: &str) -> FakeLogin {
        let mut server = self.lock();
        let user_id = server.user_id(localpart);
        server.accounts.entry(user_id.clone()).or_default();
        let login_token = format!("fake_login_{}", server.next());
        let device_id = server.new_device_id();
        server
            .login_tokens
            .insert(login_token.clone(), (user_id.clone(), device_id.clone()));
        FakeLogin {
            user_id,
            login_token,
            device_id,
        }
    }

    /// A client for one device, not logged in yet.
    pub fn client(&self) -> FakeMatrixClient {
        FakeMatrixClient {
            server: self.clone(),
            state: Arc::new(Mutex::new(ClientState {
                session: None,
                subscribers: Subscribers::new(),
                key_rules: HashMap::new(),
                alerted: HashSet::new(),
            })),
        }
    }

    /// A new device of `localpart`, logged in, creating the account if
    /// needed.
    pub async fn logged_in_client(&self, localpart: &str) -> FakeMatrixClient {
        let login = self.login_token(localpart);
        let client = self.client();
        client
            .login_with_token(&login.login_token, &login.device_id)
            .await
            .expect("log in to FakeMatrix");
        client
    }

    /// Test control: the server puts `user` into `room` without an invite,
    /// as a dishonest server could.
    pub fn force_join(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let mut server = self.lock();
        server.account(user)?;
        server.set_membership(room, user, user, Membership::Join)
    }

    /// Test control: `user` never gets the room keys of `room` from now on
    /// and sees its encrypted messages as undecryptable.
    pub fn withhold_room_keys(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.lock().room_mut(room)?.withheld.insert(user.clone());
        Ok(())
    }

    /// Test control: the server replaces the cross-signing identity and the
    /// devices of `user` with its own. Other accounts see a new master key
    /// and only the impostor device, which the returned client controls. The
    /// account's real devices keep working but are no longer shown to
    /// anyone or signed.
    pub fn replace_identity(&self, user: &UserId) -> Result<FakeMatrixClient> {
        let session = {
            let mut server = self.lock();
            server.account(user)?;
            let n = server.next();
            let device_id = server.new_device_id();
            let session = server.new_device(user, device_id);
            let account = server.accounts.get_mut(user).expect("account exists");
            for (device_id, device) in &mut account.devices {
                let impostor = *device_id == session.device_id;
                device.signed = impostor;
                device.hidden = !impostor;
            }
            account.identity = Some(Identity {
                master_key: MasterKey::new(format!("fakemasterkey{n}")),
                holder: Some(session.device_id.clone()),
            });
            session
        };
        let client = self.client();
        client.lock().session = Some(session);
        Ok(client)
    }

    /// Test control: the server changes room account data of `user`, or
    /// deletes it with `None`. The account's devices see the change in
    /// their next sync, a deletion as an empty object.
    pub fn set_room_account_data(
        &self,
        user: &UserId,
        room: &RoomId,
        event_type: &str,
        content: Option<Value>,
    ) -> Result<()> {
        self.lock()
            .set_account_data(user, room, event_type, content.unwrap_or_else(|| json!({})))
    }
}

/// One device on a [`FakeMatrix`]. Clones are the same device.
#[derive(Clone)]
pub struct FakeMatrixClient {
    server: FakeMatrix,
    state: Arc<Mutex<ClientState>>,
}

struct ClientState {
    session: Option<Session>,
    subscribers: Subscribers<SyncItem>,
    key_rules: HashMap<RoomId, KeyRule>,
    /// The key rule alerts reported so far, each reported once.
    alerted: HashSet<KeyRuleAlert>,
}

impl FakeMatrixClient {
    fn lock(&self) -> MutexGuard<'_, ClientState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The logged-in account and device, checked against the server.
    fn me(&self, server: &Server) -> Result<(UserId, DeviceId)> {
        let session = self.lock().session.clone().ok_or_else(UsirError::no_session)?;
        match server.access_tokens.get(&session.access_token) {
            Some((user, device)) if *user == session.user_id && *device == session.device_id => {
                Ok((user.clone(), device.clone()))
            }
            _ => Err(unknown_token()),
        }
    }
}

#[async_trait]
impl MatrixGateway for FakeMatrixClient {
    async fn login_with_token(&self, token: &str, device_id: &DeviceId) -> Result<Session> {
        if self.lock().session.is_some() {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::INVALID_INPUT,
                "already logged in",
            ));
        }
        let session = {
            let mut server = self.server.lock();
            let (user, issued) = server
                .login_tokens
                .remove(token)
                .ok_or_else(|| forbidden("invalid login token"))?;
            if issued != *device_id {
                return Err(UsirError::new(
                    ErrorKind::Forbidden,
                    USIR_AUTH_LOGIN_NOT_ALLOWED,
                    "the login token was issued for another device",
                ));
            }
            server.new_device(&user, issued)
        };
        self.lock().session = Some(session.clone());
        Ok(session)
    }

    async fn restore_session(&self, session: Session) -> Result<()> {
        let valid = {
            let server = self.server.lock();
            server.access_tokens.get(&session.access_token)
                == Some(&(session.user_id.clone(), session.device_id.clone()))
        };
        if !valid {
            return Err(unknown_token());
        }
        self.lock().session = Some(session);
        Ok(())
    }

    fn session(&self) -> Option<Session> {
        self.lock().session.clone()
    }

    async fn sync_once(&self, _timeout: Duration) -> Result<Vec<SyncItem>> {
        let mut server = self.server.lock();
        let (user, device) = self.me(&server)?;
        let device = server.accounts.get_mut(&user).and_then(|a| a.devices.get_mut(&device));
        let mut items = device.map(|d| std::mem::take(&mut d.inbox)).unwrap_or_default();
        let mut state = self.lock();
        // In a direct chat only the events of both sides reach the caller.
        items.retain(|item| match item {
            SyncItem::Timeline(event) => match state.key_rules.get(&event.room_id) {
                Some(KeyRule::Direct { peer, .. }) => event.sender == user || event.sender == *peer,
                _ => true,
            },
            _ => true,
        });
        let alerts = server.key_rule_alerts(&user, &state.key_rules);
        for alert in alerts {
            if state.alerted.insert(alert.clone()) {
                items.push(SyncItem::KeyRuleAlert(alert));
            }
        }
        drop(server);
        for item in &items {
            state.subscribers.send(item);
        }
        Ok(items)
    }

    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        self.lock().subscribers.subscribe([])
    }

    async fn create_room(&self, request: CreateRoom) -> Result<RoomId> {
        let mut server = self.server.lock();
        let (user, device) = self.me(&server)?;
        for invitee in &request.invite {
            server.account(invitee)?;
        }
        let room_id = RoomId::new(format!("!fake{}:{}", server.next(), server.name));
        let mut members = BTreeMap::new();
        members.insert(user.clone(), Membership::Join);
        server.rooms.insert(
            room_id.clone(),
            Room {
                encrypted: false,
                direct: request.is_direct,
                members,
                state: BTreeMap::new(),
                withheld: BTreeSet::new(),
            },
        );
        let mut initial = vec![
            StateEvent::new("m.room.create", json!({ "creator": user, "room_version": "11" })),
            StateEvent::with_key("m.room.member", user.as_str(), json!({ "membership": "join" })),
        ];
        if request.encrypted {
            initial.push(StateEvent::new("m.room.encryption", json!({ "algorithm": MEGOLM })));
        }
        if let Some(name) = &request.name {
            initial.push(StateEvent::new("m.room.name", json!({ "name": name })));
        }
        initial.extend(request.initial_state);
        for event in initial {
            if event.event_type == "m.room.encryption" {
                server.room_mut(&room_id)?.encrypted = true;
            }
            let outgoing = Outgoing {
                event_type: &event.event_type,
                state_key: Some(&event.state_key),
                content: event.content,
            };
            server.send_event(&room_id, &user, Some(&device), outgoing, None)?;
        }
        for invitee in &request.invite {
            server.set_membership(&room_id, invitee, &user, Membership::Invite)?;
        }
        Ok(room_id)
    }

    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.require_joined(room, &me)?;
        server.account(user)?;
        match server.membership(room, user)? {
            Some(Membership::Join) => Err(forbidden(format!("{user} is already in the room"))),
            Some(Membership::Ban) => Err(UsirError::new(
                ErrorKind::Forbidden,
                codes::M_BAD_STATE,
                format!("{user} is banned from the room"),
            )),
            Some(Membership::Invite) => Ok(()),
            _ => server.set_membership(room, user, &me, Membership::Invite),
        }
    }

    async fn join(&self, room: &RoomId) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        match server.membership(room, &me)? {
            Some(Membership::Join) => Ok(()),
            Some(Membership::Invite) => server.set_membership(room, &me, &me, Membership::Join),
            _ => Err(forbidden(format!("{me} is not invited to {room}"))),
        }
    }

    async fn leave(&self, room: &RoomId) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        match server.membership(room, &me)? {
            Some(Membership::Join | Membership::Invite) => server.set_membership(room, &me, &me, Membership::Leave),
            _ => Err(forbidden(format!("{me} is not in {room}"))),
        }
    }

    async fn join_via(&self, room: &RoomId, _via: &[String]) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        match server.membership(room, &me)? {
            Some(Membership::Join) => return Ok(()),
            Some(Membership::Ban) => return Err(forbidden(format!("{me} is banned from {room}"))),
            Some(Membership::Invite) => return server.set_membership(room, &me, &me, Membership::Join),
            _ => {}
        }
        let (rule, allow) = server.join_rule(room);
        match rule.as_str() {
            "public" => {}
            "restricted" | "knock_restricted" => {
                let member = allow
                    .iter()
                    .any(|allowed| matches!(server.membership(allowed, &me), Ok(Some(Membership::Join))));
                if !member {
                    return Err(restricted_join_denied());
                }
            }
            _ => return Err(forbidden(format!("{room} needs an invite"))),
        }
        server.set_membership(room, &me, &me, Membership::Join)
    }

    async fn knock(&self, room: &RoomId, _via: &[String], reason: Option<&str>) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        if let Some(Membership::Join | Membership::Invite | Membership::Ban) = server.membership(room, &me)? {
            return Err(forbidden(format!("{me} cannot knock on {room}")));
        }
        let (rule, _) = server.join_rule(room);
        if !matches!(rule.as_str(), "knock" | "knock_restricted") {
            return Err(forbidden(format!("{room} does not take knocks")));
        }
        server.set_membership_with(room, &me, &me, Membership::Knock, reason)
    }

    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.require_power_over(room, &me, user, "kick")?;
        match server.membership(room, user)? {
            Some(Membership::Join | Membership::Invite | Membership::Knock) => {
                server.set_membership_with(room, user, &me, Membership::Leave, reason)
            }
            _ => Err(forbidden(format!("{user} is not in {room}"))),
        }
    }

    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.require_power_over(room, &me, user, "ban")?;
        server.set_membership_with(room, user, &me, Membership::Ban, reason)
    }

    async fn unban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.require_power_over(room, &me, user, "ban")?;
        match server.membership(room, user)? {
            Some(Membership::Ban) => server.set_membership_with(room, user, &me, Membership::Leave, reason),
            _ => Err(forbidden(format!("{user} is not banned from {room}"))),
        }
    }

    async fn room_state(&self, room: &RoomId) -> Result<Vec<RoomEvent>> {
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.require_joined(room, &me)?;
        Ok(server
            .room(room)?
            .state
            .iter()
            .map(|((event_type, state_key), entry)| RoomEvent {
                room_id: room.clone(),
                event_id: entry.event_id.clone(),
                sender: entry.sender.clone(),
                event_type: event_type.clone(),
                state_key: Some(state_key.clone()),
                origin_server_ts: entry.origin_server_ts,
                content: entry.content.clone(),
                encryption: EventEncryption::Plain,
            })
            .collect())
    }

    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>> {
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.require_joined(room, &me)?;
        let key = (event_type.to_owned(), state_key.to_owned());
        Ok(server.room(room)?.state.get(&key).map(|entry| entry.content.clone()))
    }

    async fn members(&self, room: &RoomId) -> Result<Vec<Member>> {
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        if server.membership(room, &me)?.is_none() {
            return Err(not_found(format!("{room} is not known to {me}")));
        }
        let room = server.room(room)?;
        Ok(room
            .members
            .iter()
            .map(|(user_id, membership)| Member {
                user_id: user_id.clone(),
                membership: *membership,
                display_name: room
                    .state
                    .get(&("m.room.member".to_owned(), user_id.to_string()))
                    .and_then(|entry| entry.content["displayname"].as_str().map(ToOwned::to_owned)),
            })
            .collect())
    }

    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> Result<()> {
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        if server.membership(room, &me)?.is_none() {
            return Err(not_found(format!("{room} is not known to {me}")));
        }
        if matches!(&rule, KeyRule::Direct { peer, .. } if *peer == me) {
            return Err(UsirError::invalid_input(
                "the peer of a direct chat is the account itself",
            ));
        }
        let mut state = self.lock();
        state.key_rules.insert(room.clone(), rule);
        state.alerted.retain(|alert| alert_room(alert) != room);
        Ok(())
    }

    fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        self.lock().key_rules.get(room).cloned()
    }

    async fn send_state(&self, room: &RoomId, event: StateEvent) -> Result<EventId> {
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.require_joined(room, &me)?;
        if event.event_type == "m.room.member" {
            return Err(UsirError::invalid_input(
                "change membership with invite, join and leave",
            ));
        }
        if event.event_type == "m.room.encryption" {
            server.room_mut(room)?.encrypted = true;
        }
        let outgoing = Outgoing {
            event_type: &event.event_type,
            state_key: Some(&event.state_key),
            content: event.content,
        };
        server.send_event(room, &me, Some(&device), outgoing, None)
    }

    async fn send_message(&self, room: &RoomId, event_type: &str, content: Value) -> Result<EventId> {
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.require_joined(room, &me)?;
        let rule = self.lock().key_rules.get(room).cloned();
        let keyed: Box<dyn Fn(&UserId) -> bool> = if server.room(room)?.encrypted {
            match rule {
                None => return Err(key_rule_missing()),
                Some(KeyRule::Community) => {
                    let creators = server.creators(room);
                    let me = me.clone();
                    Box::new(move |user| *user == me || !creators.contains(user))
                }
                Some(KeyRule::Direct { peer, master_key }) => {
                    if server.master_key(&peer) != Some(master_key) {
                        return Err(peer_key_changed());
                    }
                    let me = me.clone();
                    Box::new(move |user| *user == me || *user == peer)
                }
            }
        } else {
            Box::new(|_| true)
        };
        let outgoing = Outgoing {
            event_type,
            state_key: None,
            content,
        };
        server.send_event_keyed(room, &me, Some(&device), outgoing, None, &*keyed)
    }

    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>> {
        let server = self.server.lock();
        self.me(&server)?;
        let Some(account) = server.accounts.get(user) else {
            return Ok(Vec::new());
        };
        Ok(account
            .devices
            .iter()
            .filter(|(_, device)| !device.hidden)
            .map(|(device_id, _)| DeviceInfo {
                user_id: user.clone(),
                device_id: device_id.clone(),
                display_name: None,
                cross_signed: server.cross_signed(user, device_id),
            })
            .collect())
    }

    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        content: Value,
    ) -> Result<ToDeviceReport> {
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        let mut report = ToDeviceReport::default();
        for target in targets {
            if server.cross_signed(&target.user_id, &target.device_id) {
                let item = SyncItem::ToDevice(ToDeviceEvent {
                    sender: me.clone(),
                    sender_device: Some(device.clone()),
                    event_type: event_type.to_owned(),
                    content: content.clone(),
                });
                server.push(&target.user_id, &target.device_id, item);
            } else {
                report.failed.push(target.clone());
            }
        }
        Ok(report)
    }

    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> Result<Option<Value>> {
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        let key = (room.clone(), event_type.to_owned());
        let content = server
            .accounts
            .get(&me)
            .and_then(|a| a.room_account_data.get(&key))
            .cloned();
        Ok(content.filter(|c| c.as_object().is_none_or(|o| !o.is_empty())))
    }

    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.set_account_data(&me, room, event_type, content)
    }

    async fn profile_field(&self, user: &UserId, field: &str) -> Result<Option<Value>> {
        let server = self.server.lock();
        self.me(&server)?;
        check_profile_key(field)?;
        Ok(server
            .accounts
            .get(user)
            .and_then(|account| account.profile.get(field))
            .cloned())
    }

    async fn set_profile_field(&self, field: &str, value: Option<Value>) -> Result<()> {
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        if matches!(field, "displayname" | "avatar_url") {
            return Err(UsirError::invalid_input(
                "displayname and avatar_url are not set as profile fields",
            ));
        }
        check_profile_key(field)?;
        let account = server.accounts.get_mut(&me).ok_or_else(unknown_token)?;
        let Some(value) = value else {
            account.profile.remove(field);
            return Ok(());
        };
        if field == "m.tz" && !value.is_string() {
            return Err(UsirError::invalid_input("m.tz is a string"));
        }
        if value.is_null() {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                codes::M_INVALID_PARAM,
                "a profile field cannot be null",
            ));
        }
        let mut profile = account.profile.clone();
        profile.insert(field.to_owned(), value);
        let size = serde_json::to_vec(&profile).map_or(usize::MAX, |json| json.len());
        if size > MAX_PROFILE_BYTES {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                codes::M_PROFILE_TOO_LARGE,
                "profile too large",
            ));
        }
        account.profile = profile;
        Ok(())
    }
}

#[async_trait]
impl CryptoGateway for FakeMatrixClient {
    async fn bootstrap_cross_signing(&self) -> Result<()> {
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        if server.account(&me)?.identity.is_some() {
            return Ok(());
        }
        let n = server.next();
        let account = server.accounts.get_mut(&me).expect("account exists");
        account.identity = Some(Identity {
            master_key: MasterKey::new(format!("fakemasterkey{n}")),
            holder: Some(device.clone()),
        });
        if let Some(device) = account.devices.get_mut(&device) {
            device.signed = true;
        }
        Ok(())
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        let server = self.server.lock();
        let (me, device) = self.me(&server)?;
        let account = server.account(&me)?;
        let identity = account.identity.as_ref();
        Ok(OwnCrossSigning {
            master_key: identity.map(|i| i.master_key.clone()),
            has_private_keys: identity.is_some_and(|i| i.holder.as_ref() == Some(&device)),
            device_signed: server.cross_signed(&me, &device),
        })
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        let server = self.server.lock();
        self.me(&server)?;
        let master_key = server
            .accounts
            .get(user)
            .and_then(|a| a.identity.as_ref())
            .map(|i| i.master_key.clone());
        Ok(PeerCrossSigning {
            master_key,
            verified: false,
        })
    }
}

/// The room an alert is about.
fn alert_room(alert: &KeyRuleAlert) -> &RoomId {
    match alert {
        KeyRuleAlert::CreatorDevice { room_id, .. }
        | KeyRuleAlert::ExtraMember { room_id, .. }
        | KeyRuleAlert::PeerKeyChanged { room_id, .. } => room_id,
    }
}

/// The harness that runs the Matrix conformance suite against
/// [`FakeMatrix`].
pub struct FakeMatrixHarness {
    server: FakeMatrix,
    next: AtomicU64,
}

impl FakeMatrixHarness {
    /// A harness with a fresh server.
    pub fn new() -> Self {
        Self {
            server: FakeMatrix::new("fake.usir.test"),
            next: AtomicU64::new(0),
        }
    }

    /// The server, for the test controls.
    pub fn server(&self) -> &FakeMatrix {
        &self.server
    }
}

impl Default for FakeMatrixHarness {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl conformance::MatrixHarness for FakeMatrixHarness {
    async fn new_account(&self) -> conformance::TestAccount {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let client = self.server.logged_in_client(&format!("user{n}")).await;
        conformance::TestAccount::new(Arc::new(client))
    }
}

#[cfg(test)]
mod tests;
