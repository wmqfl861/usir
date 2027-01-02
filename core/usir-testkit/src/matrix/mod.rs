// SPDX-License-Identifier: AGPL-3.0-only

//! A Matrix homeserver in memory (WP3), and the conformance suite it shares
//! with the real client in `usir-matrix`.
//!
//! [`FakeMatrix`] is one server with many accounts and devices; each
//! [`FakeMatrixClient`] is one device and implements [`MatrixGateway`],
//! [`CryptoGateway`], [`Pushers`] and [`PushRules`](usir_types::PushRules).
//! Encryption is simulated with Megolm sessions that carry no cryptography: each device sends with a
//! session of its own in each room, which reaches the devices that would
//! get the room key (like the real client configured to send keys only to
//! devices their owner cross-signed) from the message index of the first
//! message they got it with. A device reads a message when it holds the
//! message's session from that index or an earlier one, and otherwise sees
//! it as undecryptable. A device starts a new session when the real client
//! does: for its first message in a room, when a device that had the
//! session no longer gets it, when the history visibility changed, after
//! the first alert about a creator's device, and after it invited someone
//! or joined. Exports are in the Megolm export format, with made-up
//! ratchet bytes.
//!
//! History invites hand over, as a key bundle (MSC4268), the sessions the
//! inviter's device saw used at or after the cutoff: in a sync, in what a
//! sync left out of the timeline, in a fetched event, its own messages, or
//! a bundle it took (counted at that time by the server's clock). The
//! invitee's device takes the bundle when it joins after a sync showed it
//! the invite.
//!
//! A sync gives the latest [`TIMELINE_LIMIT`] events of each room, fewer
//! than what the real client asks for, so that tests need not write that
//! many. What comes before those is a gap ([`SyncItem::Gap`]), of which the
//! state changes come as [`SyncItem::State`]. A room that is new to the device
//! comes with its state and a gap for everything before the account joined or,
//! on a new device, before the device logged in. Of its members a sync names
//! only those who wrote what it brings, as with the real client (`lists.rs`).
//!
//! Key recipient rules ([`KeyRule`]) hold as in the real client: a message
//! in an encrypted room is readable only on the devices its sender's rule
//! allows, a direct chat passes on only the events of both sides, and a
//! sync ends with the [`KeyRuleAlert`]s of the sender's rules.
//!
//! Rooms have version [`PROVABLE_VERSION`], and their IDs are the hashes of
//! their creation events. When the clock stands still, a room is created a
//! millisecond after the one with the same creator and content before it.
//!
//! Join rules (`public`, `invite`, `knock`, `restricted`,
//! `knock_restricted`) hold for joins and knocks, and power levels for kicks,
//! bans and deleting the messages of others: as `m.room.power_levels` sets
//! them, or without it 0 for everyone, 50 needed for each of the three; the
//! creators are above all levels.
//!
//! Of a deleted message ([`MatrixGateway::redact`]) only the event stays,
//! without what it said, in the clear or encrypted. A message that its device
//! sends again under the same ID is the one that is there (`sending.rs`).
//!
//! A new device of an account can be verified with one that holds the
//! account's keys ([`usir_types::verification`]), with fewer messages than
//! Matrix has for it and with the times of the real client.
//!
//! Besides the interfaces, [`FakeMatrix`] has controls only tests use, for
//! what a dishonest or broken server could do: put an account into a room on
//! its own, tell another story about the creation of a room, keep the room
//! keys from a member, replace an account's cross-signing identity and
//! devices, change or delete account data, take no gap any more. It deletes a
//! room without a word, as a server does when a community is dissolved
//! ([`FakeMatrix::delete_room`]), and refuses what an account that its
//! operator suspended cannot do ([`FakeMatrix::set_suspended`]). It also
//! delivers unencrypted to-device messages
//! ([`FakeMatrix::send_plain_to_device`]), as from an account without
//! device keys; clients take them only for the types in
//! [`PLAIN_TO_DEVICE_TYPES`], and those types only unencrypted. And it
//! stands in for the second verification of C3
//! ([`FakeMatrix::reauth_credential`]): as on a U社 server, logging out
//! another device waits for its credential, and so does a reset of
//! cross-signing unless the account had no cross-signing yet or has these
//! very keys already.
//!
//! [`PLAIN_TO_DEVICE_TYPES`]: usir_types::matrix::PLAIN_TO_DEVICE_TYPES
//!
//! Each account has a profile of the fields written with
//! `set_profile_field`, with Synapse's limits. The two fields that show in
//! rooms are set with `set_global_name` and `set_global_avatar`, and for
//! another app of the account with [`FakeMatrix::set_global_name`] and
//! [`FakeMatrix::set_global_avatar`]. The fake server writes them into the
//! member events as Synapse does.
//!
//! Secret storage keeps the real client's account data and steps, with
//! made-up cryptography (`secrets.rs`): a device holds the private
//! cross-signing keys of the identity it set up or restored.
//! [`FakeMatrix::account_data`] and [`FakeMatrix::set_account_data`] read
//! and change the account data as a dishonest server could. The key backup
//! has versions numbered as Synapse numbers them, which a device that holds
//! the current key uploads the sessions it holds to when it syncs, and a
//! restore takes the sessions of the rooms a device knows from its syncs
//! (those its account is in, was invited to or knocked on when it synced,
//! and those it created or joined), refusing before its first sync;
//! [`FakeMatrix::key_backup`] shows a version as the server would.
//!
//! The pause of a key rotation stays with the device, so a client that
//! restores its session is paused as well. It holds back encrypted messages
//! and the upload of room keys, and refuses what the interface says. Not
//! simulated, since the fake has nothing like them: verified identities,
//! the backup keys and the requests for room keys that other devices of the
//! account send, and the trust that one device alone notes in another.
//!
//! Files wait at their addresses, and go with the messages that show them,
//! as on a U社 server (`media.rs`). One of another server is there when a
//! test puts it there ([`FakeMatrix::put_file`]).
//!
//! Servers that cannot reach each other for a while are played on this one
//! (`cuts.rs`).
//!
//! Events fetched by ID follow the history visibility as Synapse applies
//! it. Not simulated: the rest of federation (test that with the local
//! development environment), earlier messages in the timeline of a member who
//! just joined or of a new device (they are all in the gap), what happened
//! between leaving a room and joining it again since the last sync (not even
//! in a gap), key bundles that arrive after joining, push (the server keeps
//! the registrations and the rules for it and sends nothing). The first sync
//! of a new device gives the invites and knocks of its account, the state of
//! its rooms and where it was removed or banned, but no account data.
//!
//! [`FakeDevices`] makes the devices for whoever opens them by the address of
//! their server and a directory.

mod asked_keys;
mod communities;
pub mod conformance;
mod cuts;
mod devices;
mod ignoring;
mod lists;
mod logins;
mod media;
mod own_data;
mod peers;
mod reports;
mod secrets;
mod sending;
mod signals;
mod uia;
mod verification;

pub(crate) use communities::KnownCommunity;
pub use devices::FakeDevices;
pub(crate) use media::FileLimits;
pub use media::{FILES_WAIT, FileRequest, LARGEST_FILE};
pub use sending::{MESSAGE_IDS_KEPT, SyncStop};
pub use signals::{NUDGE_WINDOW, NUDGES};

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::mem;
use std::ops::{Deref, DerefMut};
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use ed25519_dalek::{Signer as _, SigningKey};
use futures::StreamExt;
use futures::future::{Either, select};
use futures::stream::{self, BoxStream};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::sync::futures::Notified;
use tokio::task::yield_now;
use usir_types::canonical_json;
use usir_types::crypto::{
    CrossSigningReset, KeyRotationChain, KeyRotationPrepared, MessageKey, OldKeyBackups, OwnCrossSigning,
    PeerCrossSigning, PrivateKeys, ReauthCredential, RecoveryKey, RecoveryKeyCheck, RecoveryNote, RecoveryOutcome,
    RecoverySecret, RecoveryState, RoomKeysImported,
};
use usir_types::error::codes;
use usir_types::error_codes::USIR_AUTH_LOGIN_NOT_ALLOWED;
use usir_types::matrix::{
    CreateRoom, DeviceInfo, DeviceRemoval, DeviceTarget, EventEncryption, GapPage, KeyRule, KeyRuleAlert,
    LoggedInDevice, Member, Membership, Outsiders, ReplacedState, RoomEvent, RoomListCheck, RoomProfile, SentMessage,
    Session, StateEvent, SyncItem, SyncPosition, TimelineGap, ToDeviceEvent, ToDeviceReport, codes as matrix_codes,
    is_plain_to_device_type, rooms_left, target_account,
};
use usir_types::media::{MediaDownload, MediaStream, MediaUri};
use usir_types::push::{PushRule, PushRuleKind, Pusher};
use usir_types::room_creation::{PROVABLE_VERSION, created_room_id, creation_event};
use usir_types::verification::{DeviceVerification, VerificationRequest};
use usir_types::{
    Clock, CryptoGateway, DeviceId, DeviceKey, ErrorKind, EventId, MasterKey, MatrixGateway, MessageId, Pushers,
    Result, RoomCreation, RoomId, RoomKeyId, SecretBytes, Timestamp, UserId, UsirError,
};

use self::cuts::{Cuts, Hole};
use crate::broadcast::Subscribers;
use crate::clock::ManualClock;

const MEGOLM: &str = "m.megolm.v1.aes-sha2";
const REDACTION: &str = "m.room.redaction";

/// How many of a room's latest events a sync gives: what Synapse gives a
/// client that asks for no other number, like the real one.
pub const TIMELINE_LIMIT: usize = 10;

fn forbidden(message: impl Into<String>) -> UsirError {
    UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, message)
}

fn not_found(message: impl Into<String>) -> UsirError {
    UsirError::new(ErrorKind::NotFound, codes::M_NOT_FOUND, message)
}

/// What Synapse says of a room that it does not know, when nobody names a
/// server that does.
fn no_server_in_room() -> UsirError {
    UsirError::new(ErrorKind::NotFound, "M_UNKNOWN", "no server is in the room")
}

fn unknown_token() -> UsirError {
    UsirError::new(ErrorKind::Unauthorized, codes::M_UNKNOWN_TOKEN, "unknown access token")
}

/// The longest profile field name Synapse takes, in bytes.
const MAX_PROFILE_KEY_BYTES: usize = 255;
/// The largest profile as compact JSON (Matrix 1.16: 64 KiB).
const MAX_PROFILE_BYTES: usize = 64 * 1024;
/// The longest name of an account, in characters (Synapse).
const MAX_NAME_CHARS: usize = 256;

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

fn room_not_encrypted() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        matrix_codes::ROOM_NOT_ENCRYPTED,
        "the server shows no encryption for a room that must be encrypted",
    )
}

fn outside_community(message: impl Into<String>) -> UsirError {
    UsirError::new(ErrorKind::Conflict, matrix_codes::OUTSIDE_COMMUNITY, message)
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
    /// Tells the syncs that wait for news when something has changed.
    changed: Arc<Notify>,
    /// See [`Self::have_stores_take_turns`].
    stores_take_turns: Arc<AtomicBool>,
}

/// The server, while somebody works with it.
struct Locked<'a> {
    server: MutexGuard<'a, Server>,
    changed: &'a Notify,
    has_changed: bool,
}

impl Deref for Locked<'_> {
    type Target = Server;

    fn deref(&self) -> &Server {
        &self.server
    }
}

impl DerefMut for Locked<'_> {
    fn deref_mut(&mut self) -> &mut Server {
        self.has_changed = true;
        &mut self.server
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        if self.has_changed {
            self.changed.notify_waiters();
        }
    }
}

struct Server {
    name: String,
    clock: Arc<dyn Clock>,
    next: u64,
    accounts: BTreeMap<UserId, Account>,
    login_tokens: HashMap<String, logins::Grant>,
    access_tokens: HashMap<String, logins::Login>,
    takeovers: BTreeMap<UserId, logins::PendingTakeover>,
    network: logins::Network,
    rooms: BTreeMap<RoomId, Room>,
    files: media::Files,
    /// Since when, and how often since then, an account has nudged another.
    nudges: BTreeMap<(UserId, UserId), (Timestamp, usize)>,
    uia_sessions: HashMap<String, uia::UiaSession>,
    /// Unused credentials of second verifications, with the UIA session each
    /// is for.
    reauth_credentials: HashMap<String, String>,
    /// The private key of every master key that a device has made. The server
    /// has none of them: this is for the devices that hold one.
    master_keys: HashMap<MasterKey, [u8; 32]>,
    /// Test control: accounts that are not told when a knock of theirs is
    /// refused.
    remote_applicants: BTreeSet<UserId>,
    /// Test control: the rooms that the server has deleted, and who created
    /// them, which the devices that knew one still have.
    deleted_rooms: BTreeMap<RoomId, Option<UserId>>,
    /// Test control: the rooms that the server of an account has lost
    /// ([`FakeMatrix::lose_room`]).
    lost_rooms: BTreeSet<(UserId, RoomId)>,
    /// Test control: how often the server stopped taking the gaps it gave
    /// out.
    gaps_refused: u64,
    /// Test control: see [`FakeMatrix::fail_gaps`].
    gaps_fail: Option<UsirError>,
    longest_page: usize,
    /// Test control: see [`FakeMatrix::fix_profiles`].
    profiles_are_fixed: bool,
    /// Test control: see [`FakeMatrix::withhold_identity`].
    withheld_identities: BTreeSet<UserId>,
    /// Test control: see [`FakeMatrix::set_suspended`].
    suspended: BTreeSet<UserId>,
    /// Test control: see [`FakeMatrix::set_server_answers`].
    unanswered: BTreeSet<UserId>,
    /// Test control: see [`FakeMatrix::derivations`].
    derivations: Cell<usize>,
    /// Test control: see [`FakeMatrix::fail_syncs`].
    syncs_fail: BTreeMap<DeviceId, UsirError>,
    mishaps: sending::Mishaps,
}

#[derive(Default)]
struct Account {
    devices: BTreeMap<DeviceId, Device>,
    /// Those that are gone, as their phones still have them.
    earlier_devices: BTreeMap<DeviceId, Device>,
    identity: Option<Identity>,
    room_account_data: BTreeMap<(RoomId, String), Value>,
    /// Global account data by type: secret storage (`secrets.rs`).
    account_data: BTreeMap<String, Value>,
    /// Test control: how many of the next writes of each type of global
    /// account data the server loses.
    lost_writes: BTreeMap<String, usize>,
    /// Test control: how many times its devices still change the account data
    /// or the key backups before the connection breaks.
    writes_left: Option<usize>,
    /// Test control: the answer to the next upload of cross-signing keys
    /// that the server takes is lost.
    lose_next_identity_answer: bool,
    /// The versions of the key backup.
    key_backups: secrets::KeyBackups,
    /// The profile fields written with `set_profile_field`.
    profile: BTreeMap<String, Value>,
    /// The name of the global profile ([`FakeMatrix::set_global_name`]).
    name: Option<String>,
    /// Its picture ([`FakeMatrix::set_global_avatar`]).
    avatar: Option<String>,
    /// The registrations for push, each with the device that made it.
    pushers: Vec<(DeviceId, Pusher)>,
    /// The push rules of the app, and whether each is on.
    push_rules: Vec<(PushRule, bool)>,
    /// How many times these have changed.
    push_rule_changes: u64,
}

impl Account {
    /// Ends the registration for push with this app ID and push key.
    fn end_push(&mut self, app_id: &str, pushkey: &str) {
        self.pushers.retain(|(_, p)| p.app_id != app_id || p.pushkey != pushkey);
    }
}

struct Identity {
    master_key: MasterKey,
}

#[derive(Default)]
struct Device {
    /// What tells it from every other device; made up like all keys here.
    public_key: [u8; 32],
    /// Signed by the account's current self-signing key.
    signed: bool,
    /// Shown to other accounts. False once the server has replaced the
    /// account's devices; the device itself still works.
    hidden: bool,
    /// Its login is over: no sync brings it anything any more, be it a room key
    /// or another identity of the account.
    is_out: bool,
    /// The name it gave itself.
    name: Option<String>,
    /// When the server last heard from it, as far as that says so.
    last_seen: Option<Timestamp>,
    /// What the next sync returns.
    inbox: Vec<SyncItem>,
    /// What other devices of the account have sent it about a verification,
    /// for its next sync.
    verifications: Vec<verification::Message>,
    /// What it returns ahead of that: what a sync gave out before, but was
    /// not stored when the device was opened again.
    again: Vec<SyncItem>,
    /// The to-device messages among that, as they were given out.
    messages_again: Vec<SyncItem>,
    /// How the last sync left the device.
    stand: Stand,
    /// How the last one did whose items are stored, where the device goes
    /// back to when it is opened again ([`MatrixGateway::taken`]).
    taken: Stand,
    /// What the later ones gave out, the oldest first.
    given: Vec<Given>,
    /// The master key whose private cross-signing keys the device holds:
    /// it set them up, or took them from secret storage or a file. Gone
    /// once the server shows another identity of the account.
    private_keys: Option<MasterKey>,
    /// The identities of the account whose private keys the device has held,
    /// the one held last at the end.
    held_identities: Vec<MasterKey>,
    /// The key backup version whose key the device stores, with that key.
    backup_key: Option<secrets::BackupKey>,
    /// The key backup version the device uploads to, as the real client
    /// keeps it in memory: the one it started, or that of the key it took
    /// last; none once the server refused an upload there, which happens
    /// when another version is current.
    uploading: Option<u64>,
    /// The sessions the device counts as backed up, with the first message
    /// index it had then; like the real client's store, without a version.
    backed_up: BTreeMap<(RoomId, usize), u32>,
    /// Test control: the next upload of room keys fails.
    fail_next_upload: bool,
    /// The pause of a key rotation, which outlives the client as the real
    /// client's store does.
    pause: Option<secrets::RotationPause>,
    /// The new cross-signing keys of a reset that the server took and the
    /// device has had no answer about. They outlive the client as well.
    unanswered_reset: Option<MasterKey>,
    /// The rooms the device knows, as the real client keeps them from its
    /// syncs: those its account was in, invited to or knocking on when it
    /// synced, or had been removed from, and those it created, joined or
    /// knocked on itself. They stay known after a leave. A key backup restore
    /// covers these.
    known_rooms: BTreeSet<RoomId>,
    /// The rooms that its syncs showed its account in. Like the real client's
    /// store it does not go back when the device is opened again, unlike
    /// [`Stand::followed`].
    joined_rooms: BTreeSet<RoomId>,
    /// The rooms that it created or joined itself and no sync has spoken of
    /// yet.
    entered: BTreeSet<RoomId>,
    /// Those of `entered` that it had not heard of before: not even who
    /// created them, which comes along with an invite or a knock.
    unheard_of: BTreeSet<RoomId>,
    /// The rooms that it has left itself since it came into them, of which it
    /// says no more that they are gone ([`Server::gone_from`]): the real client
    /// notes when the server has answered that. Here also one whose answer the
    /// app did not get, as when it is closed by then.
    left_here: BTreeSet<RoomId>,
    /// The rooms that its syncs showed its account out of, each with how much
    /// of the timeline the device has: up to the end of the membership. An
    /// invite or a knock takes the place of that. Also those that its server
    /// has lost, with what the syncs had brought until then.
    left_rooms: BTreeMap<RoomId, usize>,
    /// The messages its syncs left out of each room's timeline, until a
    /// history invite goes back through them.
    gaps: BTreeMap<RoomId, Vec<EventId>>,
    /// What it has of the members of the rooms.
    lists: BTreeMap<RoomId, lists::MemberList>,
    /// What it knows of the devices of the peers of its direct chats.
    peers: peers::Peers,
    /// The room keys that it lacks for what it got.
    missing_keys: Vec<asked_keys::Missing>,
    /// The other accounts whose identity the device knows, as the real
    /// client does: those it asked for or sent something to, and the members
    /// of the encrypted rooms that it has heard of.
    acquainted: BTreeSet<UserId>,
    /// Those of whom it has only got messages. It asks for their identities
    /// with the next sync.
    strangers: BTreeSet<UserId>,
    /// The push rules of the app that were on when it last synced. Like the
    /// real client's store it does not go back when the device is opened
    /// again.
    push_rules: Option<Vec<PushRule>>,
    /// The same for the ignore list of its account.
    ignore_list: Option<BTreeSet<UserId>>,
    /// Who hears of the room keys it gets ([`MatrixGateway::room_keys`]).
    room_keys: Subscribers<Vec<(RoomId, RoomKeyId)>>,
}

/// How a sync left a device, as far as the next one goes by it.
#[derive(Clone, Default)]
struct Stand {
    /// There was one, as the real client keeps a sync token: a key backup
    /// restore needs one.
    synced: bool,
    /// The rooms its account was in, whose state the device has, and those
    /// deleted since that it does not know of yet.
    followed: BTreeSet<RoomId>,
    /// The other devices of its account.
    other_devices: BTreeSet<DeviceId>,
    /// How many times the push rules of the account had changed.
    push_rule_changes: u64,
}

/// What a sync gave out.
struct Given {
    position: SyncPosition,
    /// What it took from the inbox, without the to-device messages.
    inbox: Vec<SyncItem>,
    /// Those messages, as they were given out.
    messages: Vec<SyncItem>,
    /// How it left the device, or a later one that gave out nothing.
    stand: Stand,
}

struct Room {
    /// The time of its creation event, which its ID covers.
    created: Timestamp,
    encrypted: bool,
    /// Created as a direct chat: invites carry `is_direct`.
    direct: bool,
    members: BTreeMap<UserId, Membership>,
    /// Current state by (type, state key).
    state: BTreeMap<(String, String), StateEntry>,
    /// Members that never get the room keys.
    withheld: BTreeSet<UserId>,
    /// Test control: the members whose devices get the room keys late, with
    /// those on their way: for which device, of which session, and from
    /// which message index on.
    late: BTreeMap<UserId, BTreeMap<(DeviceId, usize), u32>>,
    /// Accounts of whose member events from a position on only the whole list
    /// tells ([`FakeMatrix::hide_member`]).
    hidden: BTreeMap<UserId, usize>,
    /// Members that the whole list leaves out
    /// ([`FakeMatrix::leave_out_member`]).
    unlisted: BTreeSet<UserId>,
    /// Every event, oldest first.
    timeline: Vec<StoredEvent>,
    /// The position of each event in `timeline`.
    positions: HashMap<EventId, usize>,
    /// The Megolm sessions of the room's encrypted messages.
    sessions: Vec<FakeSession>,
    /// The session each device sends with, by position in `sessions`.
    outbound: BTreeMap<(UserId, DeviceId), usize>,
    /// The key bundles of history invites that no device has taken yet.
    bundles: Vec<KeyBundle>,
    /// Which events each request for what is missing went over, by their
    /// positions, and whose it was ([`FakeMatrix::pages_of`]).
    pages: Vec<(UserId, Vec<usize>)>,
    /// From which position on the server of an account has the messages, where
    /// that is not from the beginning ([`FakeMatrix::forget_messages`]).
    known_from: BTreeMap<UserId, usize>,
    /// Who could not reach whom ([`FakeMatrix::cut_off`]).
    cuts: Cuts,
}

/// One event of a room's timeline, as the server keeps it.
struct StoredEvent {
    event_id: EventId,
    sender: UserId,
    event_type: String,
    state_key: Option<String>,
    content: Value,
    origin_server_ts: Timestamp,
    /// For a state event: the position of the one it took the place of.
    replaces: Option<usize>,
    /// For an encrypted message: where its room key comes from.
    megolm: Option<Megolm>,
    /// The devices that deleted the message; what it said is gone then.
    deleted_by: BTreeSet<(UserId, DeviceId)>,
    /// For an encrypted message that was deleted: what it said, and where its
    /// room key comes from. A device that had got it before can open it all
    /// the same.
    was: Option<(Value, Megolm)>,
    /// For a message: the device that sent it, and under which ID.
    sent_as: Option<(DeviceId, MessageId)>,
}

/// The Megolm session and message index of an encrypted message.
#[derive(Clone)]
struct Megolm {
    /// The position in [`Room::sessions`].
    session: usize,
    index: u32,
    sender_device: DeviceId,
}

/// One simulated Megolm session of a sending device.
struct FakeSession {
    /// The Ed25519 public key; its unpadded base64 is the session ID.
    public_key: [u8; 32],
    /// The device that made it; `None` for a forged one.
    made_by: Option<(UserId, DeviceId)>,
    next_index: u32,
    /// The devices the key went to.
    keyed: BTreeSet<(UserId, DeviceId)>,
    /// The accounts it was for while it was in use, each with its identity then
    /// and the first message.
    readers: BTreeMap<(UserId, MasterKey), u32>,
    /// The devices that have the key, with the first message index each
    /// one can decrypt.
    holders: BTreeMap<(UserId, DeviceId), u32>,
    /// When each device last saw the session used, or took it from a key
    /// bundle: what a history invite of that device goes by.
    seen: BTreeMap<(UserId, DeviceId), Timestamp>,
    /// Created while the history visibility let later members read
    /// earlier messages (`shared`, `world_readable`).
    shared_history: bool,
    /// The master key of the identity that signed the sending device, from
    /// the first message on that it sent as a signed device.
    sender_master_key: Option<MasterKey>,
}

/// The room keys a history invite handed over, until the invitee joins.
struct KeyBundle {
    inviter: UserId,
    invitee: UserId,
    /// The invitee's devices the bundle went to: the cross-signed ones.
    devices: BTreeSet<DeviceId>,
    /// The sessions, with the first index the inviter's device had.
    sessions: Vec<(usize, u32)>,
}

impl Room {
    fn new(created: Timestamp, direct: bool, members: BTreeMap<UserId, Membership>) -> Self {
        Self {
            created,
            encrypted: false,
            direct,
            members,
            state: BTreeMap::new(),
            withheld: BTreeSet::new(),
            late: BTreeMap::new(),
            hidden: BTreeMap::new(),
            unlisted: BTreeSet::new(),
            timeline: Vec::new(),
            positions: HashMap::new(),
            sessions: Vec::new(),
            outbound: BTreeMap::new(),
            bundles: Vec::new(),
            pages: Vec::new(),
            known_from: BTreeMap::new(),
            cuts: Cuts::default(),
        }
    }

    /// Whether the current history visibility lets later members read
    /// earlier messages (`shared` without `m.room.history_visibility`).
    fn shares_history(&self) -> bool {
        let key = ("m.room.history_visibility".to_owned(), String::new());
        let visibility = self
            .state
            .get(&key)
            .and_then(|entry| entry.content["history_visibility"].as_str())
            .unwrap_or("shared");
        matches!(visibility, "shared" | "world_readable")
    }

    /// Whether `device` needs a new session to send to the devices of
    /// `keyed`: it has none yet, a device that had the key would not get it
    /// (its account left, or the device is no longer cross-signed or
    /// shown), or the history visibility changed. Joining accounts get the
    /// current session from the current index, as in the SDK.
    fn needs_new_session(&self, device: &(UserId, DeviceId), keyed: &BTreeSet<(UserId, DeviceId)>) -> bool {
        let shared_history = self.shares_history();
        self.outbound.get(device).is_none_or(|&position| {
            let session = &self.sessions[position];
            session.shared_history != shared_history || !session.keyed.is_subset(keyed)
        })
    }

    /// The session and index of the next message from `device`, whose room
    /// key goes to the devices marked in `recipients`; `fresh` is the key
    /// of a new session when [`Self::needs_new_session`] said so. The
    /// identity with `master_key` has signed the device. Also the devices
    /// that did not have the key before.
    fn encrypt(
        &mut self,
        device: &(UserId, DeviceId),
        master_key: Option<MasterKey>,
        recipients: &[((UserId, DeviceId), bool)],
        fresh: Option<[u8; 32]>,
    ) -> (Megolm, Vec<(UserId, DeviceId)>) {
        if let Some(public_key) = fresh {
            self.sessions.push(FakeSession {
                public_key,
                made_by: Some(device.clone()),
                next_index: 0,
                keyed: BTreeSet::new(),
                readers: BTreeMap::new(),
                holders: BTreeMap::from([(device.clone(), 0)]),
                seen: BTreeMap::new(),
                shared_history: self.shares_history(),
                sender_master_key: None,
            });
            self.outbound.insert(device.clone(), self.sessions.len() - 1);
        }
        let position = self.outbound[device];
        let session = &mut self.sessions[position];
        session.sender_master_key = session.sender_master_key.take().or(master_key);
        let index = session.next_index;
        session.next_index += 1;
        let mut new_holders = Vec::new();
        for (recipient, _) in recipients.iter().filter(|(_, gets_key)| *gets_key) {
            session.keyed.insert(recipient.clone());
            if session.holders.contains_key(recipient) {
                continue;
            }
            let (user, device_id) = recipient;
            if let Some(on_their_way) = self.late.get_mut(user) {
                on_their_way.entry((device_id.clone(), position)).or_insert(index);
            } else {
                session.holders.insert(recipient.clone(), index);
                new_holders.push(recipient.clone());
            }
        }
        let megolm = Megolm {
            session: position,
            index,
            sender_device: device.1.clone(),
        };
        (megolm, new_holders)
    }

    /// Whether the event at `position` is a member event that the server
    /// tells `user` nothing of ([`FakeMatrix::hide_member`]).
    fn is_hidden_from(&self, user: &UserId, position: usize) -> bool {
        let event = &self.timeline[position];
        let member = event.state_key.as_deref();
        let member = member.filter(|member| event.event_type == "m.room.member" && *member != user.as_str());
        let hidden_from = member.and_then(|member| self.hidden.get(&UserId::new(member)));
        hidden_from.is_some_and(|from| position >= *from)
    }

    /// The position of the event that the server gives `user` for `entry` of
    /// the state: of a member that it hides the last one before that.
    fn shown_to(&self, user: &UserId, entry: &StateEntry) -> Option<usize> {
        let current = self.positions[&entry.event_id];
        let mut before = std::iter::successors(Some(current), |position| self.timeline[*position].replaces);
        before.find(|position| !self.is_hidden_from(user, *position))
    }

    /// The state as it was when `user` left, who was in the room before: the
    /// positions of its events. `None` for everybody else who is out of it.
    fn state_when_left(&self, user: &UserId) -> Option<Vec<usize>> {
        self.members.get(user).filter(|now| **now == Membership::Leave)?;
        let is_own = |event: &StoredEvent| {
            event.event_type == "m.room.member" && event.state_key.as_deref() == Some(user.as_str())
        };
        let mut was_in = false;
        let mut end = None;
        for (position, event) in self.timeline.iter().enumerate().filter(|(_, event)| is_own(event)) {
            let is_in = event.content["membership"] == "join";
            if was_in && !is_in {
                end = Some(position);
            }
            was_in = is_in;
        }
        let mut state = BTreeMap::new();
        for (position, event) in self.timeline[..=end?].iter().enumerate() {
            let state_key = event.state_key.as_deref();
            let state_key = state_key.filter(|_| !self.is_hidden_from(user, position));
            state.extend(state_key.map(|state_key| ((event.event_type.as_str(), state_key), position)));
        }
        Some(state.into_values().collect())
    }

    /// Whether `user` may see the event at `position`, as Synapse decides
    /// by the history visibility (`shared` without one): always for
    /// `world_readable`, when the user was in the room then, for `shared`
    /// also while the user is in the room now, for `invited` also when the
    /// user was invited then.
    fn visible_to(&self, user: &UserId, position: usize) -> bool {
        let mut membership = None;
        let mut visibility = "shared";
        for event in &self.timeline[..=position] {
            match (event.event_type.as_str(), event.state_key.as_deref()) {
                ("m.room.member", Some(key)) if key == user.as_str() => {
                    membership = event.content["membership"].as_str().and_then(Membership::parse);
                }
                ("m.room.history_visibility", Some("")) if event.event_id != self.timeline[position].event_id => {
                    visibility = event.content["history_visibility"].as_str().unwrap_or("shared");
                }
                _ => {}
            }
        }
        match visibility {
            "world_readable" => true,
            _ if membership == Some(Membership::Join) => true,
            "shared" => self.members.get(user) == Some(&Membership::Join),
            "invited" => membership == Some(Membership::Invite),
            _ => false,
        }
    }

    /// Whether the server of `user` has the event at `position`: always when
    /// it is a state event.
    fn is_known_to(&self, user: &UserId, position: usize) -> bool {
        let from = self.known_from.get(user).copied().unwrap_or_default();
        let has_come = position >= from && self.cuts.has(user, position);
        has_come || self.timeline[position].state_key.is_some()
    }

    /// Whether `user` finds the event at `position` in the room's timeline.
    fn shows(&self, user: &UserId, position: usize) -> bool {
        let is_visible = self.visible_to(user, position) && self.is_known_to(user, position);
        is_visible && !self.is_deleted(position) && !self.cuts.is_late(user, position)
    }

    /// The event at `position` as `device` gets it: decrypted when it has
    /// the session from that index on.
    fn event_for(&self, room_id: &RoomId, position: usize, device: &(UserId, DeviceId)) -> RoomEvent {
        let stored = &self.timeline[position];
        self.event_with(room_id, stored, (&stored.content, stored.megolm.as_ref()), device)
    }

    /// The event at `position` as `device` has it, which got it when it was not
    /// deleted yet.
    fn event_kept(&self, room_id: &RoomId, position: usize, device: &(UserId, DeviceId)) -> RoomEvent {
        let stored = &self.timeline[position];
        match &stored.was {
            Some((said, megolm)) => self.event_with(room_id, stored, (said, Some(megolm)), device),
            None => self.event_for(room_id, position, device),
        }
    }

    fn event_with(
        &self,
        room_id: &RoomId,
        stored: &StoredEvent,
        (said, megolm): (&Value, Option<&Megolm>),
        device: &(UserId, DeviceId),
    ) -> RoomEvent {
        let (event_type, content, encryption) = match megolm {
            None => (stored.event_type.clone(), said.clone(), EventEncryption::Plain),
            Some(megolm) => {
                let session = &self.sessions[megolm.session];
                if session.holders.get(device).is_some_and(|first| *first <= megolm.index) {
                    // Only the sending device itself vouches for who it is,
                    // not a key backup or the bundle of a history invite.
                    let from_sender = session.keyed.contains(device);
                    let sender_device = from_sender.then(|| megolm.sender_device.clone());
                    let sender_master_key = session.sender_master_key.clone().filter(|_| from_sender);
                    (
                        stored.event_type.clone(),
                        said.clone(),
                        EventEncryption::Decrypted {
                            sender_device,
                            sender_master_key,
                            room_key: RoomKeyId::new(session.id()),
                        },
                    )
                } else {
                    let mut content = json!({ "algorithm": MEGOLM, "session_id": session.id() });
                    // Never encrypted, because the servers go by it.
                    if let Some(relation) = said.get("m.relates_to") {
                        content["m.relates_to"] = relation.clone();
                    }
                    ("m.room.encrypted".to_owned(), content, EventEncryption::UnableToDecrypt)
                }
            }
        };
        RoomEvent {
            room_id: room_id.clone(),
            event_id: stored.event_id.clone(),
            sender: stored.sender.clone(),
            event_type,
            state_key: stored.state_key.clone(),
            origin_server_ts: Timestamp::said_by_server(stored.origin_server_ts.as_millis()),
            content,
            encryption,
            replaces: stored.replaces.map(|position| {
                let replaced = &self.timeline[position];
                ReplacedState {
                    event_id: replaced.event_id.clone(),
                    content: Some(replaced.content.clone()),
                }
            }),
            sent_as: stored.sent_as.as_ref().and_then(|(sender_device, id)| {
                let (user, device) = device;
                (*user == stored.sender && device == sender_device).then(|| id.clone())
            }),
        }
    }

    /// Whether the event at `position` is a message that was deleted.
    fn is_deleted(&self, position: usize) -> bool {
        !self.timeline[position].deleted_by.is_empty()
    }

    /// Whether `user` was in the room and has left it itself.
    fn was_left_by(&self, user: &UserId) -> bool {
        let own = self.state.get(&("m.room.member".to_owned(), user.to_string()));
        self.members.get(user) == Some(&Membership::Leave) && own.is_some_and(|own| own.sender == *user)
    }

    /// How a sync gives the events of `timeline`, positions of events since
    /// the previous sync: the positions of what it gives as state, and those
    /// it leaves out of the timeline, all but the latest
    /// [`TIMELINE_LIMIT`]. Of each type and state key that the rest of the
    /// timeline does not have, the last event left out is state. For an
    /// account that `entered` the room, so is all the state from before,
    /// except the member events of other accounts. What is before a `hole` is
    /// left out as well.
    fn section<'a>(&self, timeline: &'a [usize], hole: usize, entered: Option<&UserId>) -> (Vec<usize>, &'a [usize]) {
        let (before, kept) = timeline.split_at(timeline.len().saturating_sub(TIMELINE_LIMIT).max(hole));
        let start = kept.first().copied().unwrap_or(self.timeline.len());
        let earlier = 0..entered.map_or(0, |_| start);
        // What came late is older than what is left out here.
        let later = before.iter().copied().filter(|position| !earlier.contains(position));
        let candidates: Vec<usize> = earlier.clone().chain(later).collect();
        let key = |position: usize| {
            let event = &self.timeline[position];
            Some((event.event_type.as_str(), event.state_key.as_deref()?))
        };
        let mut last: BTreeMap<(&str, &str), usize> = BTreeMap::new();
        last.extend(
            candidates
                .into_iter()
                .filter_map(|position| Some((key(position)?, position))),
        );
        for position in kept {
            key(*position).and_then(|key| last.remove(&key));
        }
        if let Some(user) = entered {
            last.retain(|(event_type, state_key), _| *event_type != "m.room.member" || *state_key == user.as_str());
        }
        let mut state: Vec<usize> = last.into_values().collect();
        state.sort_unstable();
        (state, before)
    }

    /// Notes that `device` saw `event` (in a sync or fetched it): the
    /// session of an encrypted message counts as used then.
    fn note_seen(&mut self, event: &EventId, device: &(UserId, DeviceId)) {
        let Some(&position) = self.positions.get(event) else {
            return;
        };
        let stored = &self.timeline[position];
        if let Some(megolm) = &stored.megolm {
            let ts = stored.origin_server_ts;
            let seen = self.sessions[megolm.session].seen.entry(device.clone()).or_insert(ts);
            *seen = (*seen).max(ts);
        }
    }
}

/// Whether `event` is the member event of `user`.
fn is_membership_of(event: &RoomEvent, user: &UserId) -> bool {
    event.event_type == "m.room.member" && event.state_key.as_deref() == Some(user.as_str())
}

/// Events that a sync left out of a room's timeline, by their positions.
struct Gap {
    /// [`Server::gaps_refused`] when the server gave it out.
    refused: u64,
    first: usize,
    /// One past the last event.
    end: usize,
    /// Others that came later than what they are older than, or have yet to
    /// come ([`FakeMatrix::reconnect`]).
    late: Vec<usize>,
}

impl Gap {
    fn to_text(&self) -> TimelineGap {
        TimelineGap::new(json!((self.refused, self.first, self.end, &self.late)).to_string())
    }

    fn from_text(text: &TimelineGap) -> Option<Self> {
        let (refused, first, end, late) = serde_json::from_str(text.as_str()).ok()?;
        Some(Self {
            refused,
            first,
            end,
            late,
        })
    }

    /// What is left of it when all from the position `end` on is there.
    fn up_to(mut self, end: usize) -> Self {
        self.late.retain(|position| *position < end);
        Self { end, ..self }
    }
}

impl Account {
    /// What the phone that is `device`, or was it, has in its stores.
    fn stored(&self, device: &DeviceId) -> Option<&Device> {
        self.devices.get(device).or_else(|| self.earlier_devices.get(device))
    }

    /// The server shows `master_key` as the account's identity from now on.
    /// It has signed no device yet, and the devices that hold the private
    /// keys of another one drop them, as matrix-sdk does once it sees that.
    fn show_identity(&mut self, master_key: MasterKey) {
        for device in self.devices.values_mut() {
            device.signed = false;
            let is_out = device.is_out;
            device.private_keys.take_if(|held| !is_out && *held != master_key);
        }
        self.identity = Some(Identity { master_key });
    }
}

impl Device {
    fn key(&self) -> DeviceKey {
        DeviceKey::new(base64_unpadded(&self.public_key))
    }

    /// What the device signs with, a real key. Made of what everybody can
    /// see: no more of a secret than the other keys here.
    fn signing_key(&self) -> SigningKey {
        SigningKey::from_bytes(&self.public_key)
    }

    /// The device takes the private keys of the account's identity
    /// `master_key`, with which it signs itself.
    fn hold_identity(&mut self, master_key: MasterKey) {
        if !self.held_identities.contains(&master_key) {
            self.held_identities.push(master_key.clone());
        }
        self.private_keys = Some(master_key);
        self.unanswered_reset = None;
        self.signed = true;
    }

    /// Whether the device knows that the account has replaced the identity
    /// `master_key`: it has held a later one since.
    fn knows_replaced(&self, master_key: &MasterKey) -> bool {
        self.held_identities.last() != Some(master_key) && self.held_identities.contains(master_key)
    }
}

impl FakeSession {
    fn id(&self) -> String {
        base64_unpadded(&self.public_key)
    }

    /// The session exported at `index` in the Megolm export format: version
    /// byte 1, the index (4 bytes, big-endian), a 128-byte ratchet (made up
    /// here, but different for each index), the public key.
    fn export(&self, index: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(165);
        bytes.push(1);
        bytes.extend_from_slice(&index.to_be_bytes());
        let index_bytes = index.to_le_bytes();
        bytes.extend((0..128).map(|i| self.public_key[i % 32] ^ index_bytes[i % 4] ^ (i as u8)));
        bytes.extend_from_slice(&self.public_key);
        bytes
    }

    /// The key of the message at `index`: made up as well, and a different
    /// one for each message.
    fn message_key(&self, index: u32) -> SecretBytes {
        SecretBytes::new(self.export(index)[5..37].to_vec())
    }
}

/// A made-up public key: the `n`-th thing of a server that needs one, a
/// device or a Megolm session.
fn fake_public_key(n: u64) -> [u8; 32] {
    let mut key = [0u8; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = (i as u8).wrapping_mul(37) ^ 0x5a;
    }
    key[..8].copy_from_slice(&n.to_le_bytes());
    key
}

/// Standard base64 without padding, as Matrix writes keys and session IDs.
pub(crate) fn base64_unpadded(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let digits = chunk.len() + 1;
        for shift in [18, 12, 6, 0].into_iter().take(digits) {
            out.push(char::from(ALPHABET[((n >> shift) & 63) as usize]));
        }
    }
    out
}

/// The state that comes along with an invite or a knock, besides the member
/// events of the account and of who invited it: Synapse's defaults, and what
/// `room_prejoin_state` in `server/deploy/dev/synapse/baseline.yaml` adds.
const STRIPPED_STATE: [&str; 10] = [
    "m.room.create",
    "m.room.join_rules",
    "m.room.canonical_alias",
    "m.room.avatar",
    "m.room.encryption",
    "m.room.name",
    "m.room.topic",
    "org.usir.community",
    "org.usir.channel",
    "org.usir.dm",
];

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
    /// See [`StoredEvent::sent_as`].
    sent_as: Option<(DeviceId, MessageId)>,
}

impl Server {
    fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The account `name` of this server, or of the one that the name goes on
    /// with.
    fn user_id(&self, name: &str) -> UserId {
        match name.contains(':') {
            true => UserId::new(format!("@{name}")),
            false => UserId::new(format!("@{name}:{}", self.name)),
        }
    }

    fn account(&self, user: &UserId) -> Result<&Account> {
        self.accounts
            .get(user)
            .ok_or_else(|| not_found(format!("no account {user}")))
    }

    fn pushers_of(&self, user: &UserId) -> Vec<Pusher> {
        let account = self.accounts.get(user).into_iter();
        account
            .flat_map(|account| &account.pushers)
            .map(|(_, pusher)| pusher.clone())
            .collect()
    }

    fn room(&self, room: &RoomId) -> Result<&Room> {
        self.rooms.get(room).ok_or_else(|| self.no_room(room))
    }

    fn room_mut(&mut self, room: &RoomId) -> Result<&mut Room> {
        let missing = self.no_room(room);
        self.rooms.get_mut(room).ok_or(missing)
    }

    /// Why there is no `room`. Synapse does not tell a room that it has
    /// deleted from one that the account is not in.
    fn no_room(&self, room: &RoomId) -> UsirError {
        if self.deleted_rooms.contains_key(room) {
            forbidden(format!("not in {room}"))
        } else {
            not_found(format!("no room {room}"))
        }
    }

    /// Fails as Synapse does when `me` wants to get into a room that it has
    /// deleted, or that nobody is in any more whose server has not lost it, by
    /// way of `via`. It asks the others among them, and says the same whether
    /// they do not know the room either or do not answer.
    fn not_deserted(&self, room: &RoomId, me: &UserId, via: &[String]) -> Result<()> {
        let has_it = |user: &UserId| self.not_lost(room, user).is_ok();
        let has_one = |there: &Room| {
            let mut members = there.members.iter();
            members.any(|(user, membership)| *membership == Membership::Join && has_it(user))
        };
        if !self.deleted_rooms.contains_key(room) && self.rooms.get(room).is_none_or(has_one) {
            return Ok(());
        }
        if via.iter().all(|server| Some(server.as_str()) == me.server_name()) {
            return Err(no_server_in_room());
        }
        Err(UsirError::new(
            ErrorKind::Unavailable,
            "M_UNKNOWN",
            "by way of no server",
        ))
    }

    fn membership(&self, room: &RoomId, user: &UserId) -> Result<Option<Membership>> {
        Ok(self.room(room)?.members.get(user).copied())
    }

    /// Fails as Synapse does when `user` asks for something in a room that
    /// their server has lost.
    fn not_lost(&self, room: &RoomId, user: &UserId) -> Result<()> {
        if self.lost_rooms.contains(&(user.clone(), room.clone())) {
            return Err(forbidden(format!("{user} is not in {room}")));
        }
        Ok(())
    }

    /// The same for taking somebody out of the room, and for lifting a ban: of
    /// accounts from elsewhere the server says that they are none of its own.
    fn not_lost_to_moderators(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.not_lost(room, user)
            .map_err(|_| UsirError::new(ErrorKind::InvalidInput, "M_BAD_JSON", "a non-local user"))
    }

    /// Fails as the SDK does when `me` writes in a room that its server has
    /// lost, once the device has it as left ([`SyncItem::Gone`]). It does not
    /// ask the server.
    fn not_gone(&self, room: &RoomId, me: &(UserId, DeviceId)) -> Result<()> {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        let has_it = device.is_some_and(|device| device.stand.followed.contains(room));
        if !has_it && self.not_lost(room, &me.0).is_err() {
            return Err(forbidden("the device has the room as left"));
        }
        Ok(())
    }

    /// `user` joins `room` by way of another server, knocks there or is invited
    /// from there, and their own server hears of the room anew: so do the
    /// syncs of all devices, and nobody told these who came and went meanwhile.
    fn no_longer_lost(&mut self, room: &RoomId, user: &UserId) {
        if !self.lost_rooms.remove(&(user.clone(), room.clone())) {
            return;
        }
        let devices = self.accounts.get_mut(user).map(|account| account.devices.values_mut());
        for device in devices.into_iter().flatten() {
            let given = device.given.iter_mut().map(|given| &mut given.stand);
            for stand in given.chain([&mut device.taken, &mut device.stand]) {
                stand.followed.remove(room);
            }
            if let Some(list) = device.lists.get_mut(room) {
                list.is_cut_off();
            }
        }
    }

    /// Fails when the operator has suspended the account.
    fn require_good_standing(&self, user: &UserId) -> Result<()> {
        match self.suspended.contains(user) {
            true => Err(UsirError::suspended()),
            false => Ok(()),
        }
    }

    fn require_joined(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.not_lost(room, user)?;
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

    /// The power level of `user` in `room`: above all for the creators, and
    /// for the others as `m.room.power_levels` says, 0 without it.
    fn power_level(&self, room: &RoomId, user: &UserId) -> i64 {
        if self.creators(room).contains(user) {
            return i64::MAX;
        }
        let levels = self.state_content(room, "m.room.power_levels", "");
        let level = levels.and_then(|levels| {
            let own = levels["users"][user.as_str()].as_i64();
            own.or_else(|| levels["users_default"].as_i64())
        });
        level.unwrap_or(0)
    }

    /// The power level `room` asks for `action` (`kick`, `ban`, `redact`):
    /// 50 unless `m.room.power_levels` sets another.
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
        self.signed_by(user, device).is_some()
    }

    /// The master key of that identity.
    fn signed_by(&self, user: &UserId, device: &DeviceId) -> Option<&MasterKey> {
        let account = self.accounts.get(user)?;
        let signed = account.devices.get(device).is_some_and(|d| d.signed && !d.hidden);
        account.identity.as_ref().filter(|_| signed).map(|i| &i.master_key)
    }

    /// `device` of `user` uploads cross-signing keys with `master_key`, which
    /// the server takes: no device is signed any longer, and the private keys
    /// that the devices hold are no longer the account's. Then `device` takes
    /// the private keys and signs itself, unless a test loses the answer
    /// ([`FakeMatrix::lose_next_identity_answer`]). The same keys again
    /// change nothing on the server.
    fn upload_identity(&mut self, user: &UserId, device: &DeviceId, master_key: &MasterKey) -> Result<()> {
        let account = self.accounts.get_mut(user).ok_or_else(unknown_token)?;
        if account.identity.as_ref().map(|identity| &identity.master_key) != Some(master_key) {
            account.show_identity(master_key.clone());
        }
        if std::mem::take(&mut account.lose_next_identity_answer) {
            return Err(UsirError::network("upload the new cross-signing keys: no answer"));
        }
        let uploader = account.devices.get_mut(device).ok_or_else(unknown_token)?;
        uploader.hold_identity(master_key.clone());
        Ok(())
    }

    /// Uploads the new keys of a reset in the same way. `device` keeps them
    /// until it has the answer.
    fn upload_reset(&mut self, user: &UserId, device: &DeviceId, master_key: &MasterKey) -> Result<()> {
        self.own_device_mut(user, device)?.unanswered_reset = Some(master_key.clone());
        self.upload_identity(user, device, master_key)
    }

    /// The current master key of `user`, if it has cross-signing.
    fn master_key(&self, user: &UserId) -> Option<MasterKey> {
        self.accounts
            .get(user)
            .and_then(|a| a.identity.as_ref())
            .map(|i| i.master_key.clone())
    }

    /// The creation event of `room` as the server shows it.
    fn creation_event(&self, room: &RoomId) -> Option<&StateEntry> {
        let state = &self.rooms.get(room)?.state;
        state.get(&("m.room.create".to_owned(), String::new()))
    }

    /// The creators of `room`; see [`RoomCreation::creators`].
    fn creators(&self, room: &RoomId) -> BTreeSet<UserId> {
        let creation = self.creation_event(room).map(|event| RoomCreation {
            creator: event.sender.clone(),
            content: event.content.clone(),
        });
        creation.map(|creation| creation.creators()).unwrap_or_default()
    }

    /// The creation of `room` if the device `me` has the whole event: with
    /// the room's state, from a sync that showed its account in the room.
    fn creation(&self, me: &(UserId, DeviceId), room: &RoomId) -> Result<Option<RoomCreation>> {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        let has = |device: &Device| device.joined_rooms.contains(room) || device.left_rooms.contains_key(room);
        if !device.is_some_and(has) {
            return Ok(None);
        }
        let Some(event) = self.creation_event(room) else {
            return Ok(None);
        };
        let proven = RoomCreation::proven(room, &event.sender, event.origin_server_ts, &event.content);
        let unproven = || {
            UsirError::new(
                ErrorKind::Conflict,
                matrix_codes::ROOM_CREATION_UNPROVEN,
                "the room's ID does not prove its creation event",
            )
        };
        proven.map(Some).ok_or_else(unproven)
    }

    /// Whether `user` is in `room`, invited or joined, as the server has it.
    fn is_active(&self, room: &RoomId, user: &UserId) -> bool {
        let membership = self.rooms.get(room).and_then(|room| room.members.get(user));
        membership.is_some_and(|membership| membership.is_active())
    }

    /// What the key rules of `me` guard against right now, and since a while
    /// in the case of [`KeyRuleAlert::OutsideCommunity`].
    fn key_rule_alerts(&mut self, me: &(UserId, DeviceId), state: &mut ClientState) -> Vec<KeyRuleAlert> {
        let rules = state.key_rules.clone();
        let channels = rules.iter().filter(|(_, rule)| match rule {
            KeyRule::Community { space } => self.has_membership(space, &me.0, Membership::Join),
            _ => false,
        });
        let channels = channels.map(|(channel, _)| channel.clone());
        let to_compare = state.outsiders.due(channels, self.clock.now());
        let mut found = Vec::new();
        for (room_id, rule) in &rules {
            if !self.rooms.contains_key(room_id) {
                continue;
            }
            match rule {
                KeyRule::Unencrypted => {}
                KeyRule::Community { space } => {
                    if to_compare.contains(room_id) {
                        found.extend(self.outside_alerts(me, (room_id, space), state));
                    }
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
                    if self.has_membership(room_id, &me.0, Membership::Join) && !self.knows_who_is_there(me, room_id) {
                        self.miss_list(me, room_id);
                    }
                    for (user_id, membership) in self.known_members(me, room_id).unwrap_or_default() {
                        let third = user_id != me.0 && user_id != *peer && self.vouches_for(me, room_id, &user_id);
                        if third && membership.is_active() {
                            found.push(KeyRuleAlert::ExtraMember {
                                room_id: room_id.clone(),
                                user_id,
                                membership,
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

    /// A login token for `user`, creating the account if needed.
    fn new_login(&mut self, user: &UserId, takes_over: bool) -> FakeLogin {
        self.accounts.entry(user.clone()).or_default();
        let login_token = format!("fake_login_{}", self.next());
        let device_id = self.new_device_id();
        let grant = logins::Grant {
            user: user.clone(),
            device: device_id.clone(),
            takes_over,
        };
        self.login_tokens.insert(login_token.clone(), grant);
        FakeLogin {
            user_id: user.clone(),
            login_token,
            device_id,
        }
    }

    fn new_device(&mut self, user: &UserId, device_id: DeviceId) -> Session {
        let n = self.next();
        let public_key = fake_public_key(n);
        let access_token = format!("fake_access_{n}");
        let login = logins::Login {
            user: user.clone(),
            device: device_id.clone(),
            expired: false,
        };
        self.access_tokens.insert(access_token.clone(), login);
        let device = Device {
            public_key,
            inbox: self.before_the_first_sync(&(user.clone(), device_id.clone())),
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

    /// What the first sync of `me` has besides the rooms that the account is
    /// in: the open invites and knocks, and how others put it out of a room.
    fn before_the_first_sync(&self, me: &(UserId, DeviceId)) -> Vec<SyncItem> {
        let user = &me.0;
        let waiting = self.rooms.iter().filter_map(|(room_id, room)| {
            let room_id = room_id.clone();
            match room.members.get(user)? {
                Membership::Invite => {
                    let inviter = self.invited_by(&room_id, user);
                    Some(SyncItem::Invited { room_id, inviter })
                }
                Membership::Knock => Some(SyncItem::Knocked { room_id }),
                Membership::Leave | Membership::Ban => {
                    let key = ("m.room.member".to_owned(), user.to_string());
                    let own = room.state.get(&key).filter(|own| own.sender != *user)?;
                    let position = *room.positions.get(&own.event_id)?;
                    Some(SyncItem::Timeline(room.event_for(&room_id, position, me)))
                }
                Membership::Join => None,
            }
        });
        waiting.collect()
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
        let room = self.room(room_id)?;
        let encrypted = room.encrypted && event.state_key.is_none();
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
        let may_read = |user: &UserId| keyed(user) && !withheld.contains(user);

        // Every device of the recipients, and whether it gets the room key.
        let mut devices: Vec<((UserId, DeviceId), bool)> = Vec::new();
        for user in &recipients {
            let Some(account) = self.accounts.get(user) else {
                continue;
            };
            for device in account.devices.keys() {
                let own = user == sender && Some(device) == sender_device;
                let gets_key = own || (may_read(user) && self.cross_signed(user, device));
                devices.push(((user.clone(), device.clone()), gets_key));
            }
        }
        let megolm = match sender_device {
            Some(device) if encrypted => {
                let me = (sender.clone(), device.clone());
                let keyed_now: BTreeSet<(UserId, DeviceId)> = devices
                    .iter()
                    .filter(|(_, gets_key)| *gets_key)
                    .map(|(device, _)| device.clone())
                    .collect();
                let fresh = self
                    .room(room_id)?
                    .needs_new_session(&me, &keyed_now)
                    .then(|| fake_public_key(self.next()));
                let master_key = self.master_key(sender).filter(|_| self.cross_signed(sender, device));
                // With or without a device at the moment.
                let readers: Vec<(UserId, MasterKey)> = recipients
                    .iter()
                    .filter(|user| may_read(user))
                    .filter_map(|user| Some((user.clone(), self.master_key(user)?)))
                    .collect();
                let (megolm, new_holders) = self.room_mut(room_id)?.encrypt(&me, master_key, &devices, fresh);
                let session = &mut self.room_mut(room_id)?.sessions[megolm.session];
                for reader in readers {
                    session.readers.entry(reader).or_insert(megolm.index);
                }
                for holder in &new_holders {
                    if self.device_mut(holder).is_some_and(|device| device.is_out) {
                        // It waits at the server, for nobody.
                        let sessions = &mut self.room_mut(room_id)?.sessions;
                        sessions[megolm.session].holders.remove(holder);
                    } else {
                        self.tell_of_keys(holder, room_id, [megolm.session]);
                    }
                }
                Some(megolm)
            }
            _ => None,
        };
        let devices: Vec<(UserId, DeviceId)> = devices.into_iter().map(|(device, _)| device).collect();
        let event_id = self.store_event(room_id, sender, event, megolm, &devices)?;
        // The sender's device saw its session used as it sent.
        if let Some(device) = sender_device {
            let me = (sender.clone(), device.clone());
            self.room_mut(room_id)?.note_seen(&event_id, &me);
        }
        Ok(event_id)
    }

    /// Leaves nothing of what the message `event` said, and says in the room
    /// that `by` deleted it.
    fn take_down(
        &mut self,
        room_id: &RoomId,
        event: &EventId,
        by: &UserId,
        sent_as: Option<(DeviceId, MessageId)>,
    ) -> Result<()> {
        let room = self.room_mut(room_id)?;
        let message = &mut room.timeline[room.positions[event]];
        let said = mem::replace(&mut message.content, json!({}));
        // Whoever deletes it again has nothing more to take.
        message.was = message
            .megolm
            .take()
            .map(|megolm| (said, megolm))
            .or(message.was.take());
        let deletion = Outgoing {
            event_type: REDACTION,
            state_key: None,
            content: json!({ "redacts": event }),
            sent_as,
        };
        self.files.delete_shown_by(event);
        let devices = self.devices_in(room_id)?;
        self.store_event(room_id, by, deletion, None, &devices)?;
        Ok(())
    }

    /// Puts an event at the end of the room's timeline and into the inboxes
    /// of `devices`.
    fn store_event(
        &mut self,
        room_id: &RoomId,
        sender: &UserId,
        event: Outgoing<'_>,
        megolm: Option<Megolm>,
        devices: &[(UserId, DeviceId)],
    ) -> Result<EventId> {
        let has_room = |(user, _): &&(UserId, DeviceId)| self.not_lost(room_id, user).is_ok();
        let devices: Vec<&(UserId, DeviceId)> = devices.iter().filter(has_room).collect();
        let made_up = EventId::new(format!("$fake{}", self.next()));
        let now = self.clock.now();
        let room = self.room_mut(room_id)?;
        let is_creation = event.event_type == "m.room.create";
        let origin_server_ts = if is_creation { room.created } else { now };
        let of_creation = creation_event(room_id).filter(|_| is_creation);
        let event_id = of_creation.unwrap_or(made_up);
        let position = room.timeline.len();
        room.positions.insert(event_id.clone(), position);
        let replaces = event.state_key.and_then(|state_key| {
            let earlier = room.state.get(&(event.event_type.to_owned(), state_key.to_owned()))?;
            Some(room.positions[&earlier.event_id])
        });
        room.timeline.push(StoredEvent {
            event_id: event_id.clone(),
            sender: sender.clone(),
            event_type: event.event_type.to_owned(),
            state_key: event.state_key.map(str::to_owned),
            content: event.content.clone(),
            origin_server_ts,
            replaces,
            megolm,
            deleted_by: BTreeSet::new(),
            was: None,
            sent_as: event.sent_as,
        });
        if event.state_key.is_none() {
            room.cuts.note(sender, position);
        }
        if let Some(state_key) = event.state_key {
            let entry = StateEntry {
                sender: sender.clone(),
                content: event.content,
                event_id: event_id.clone(),
                origin_server_ts,
            };
            room.state
                .insert((event.event_type.to_owned(), state_key.to_owned()), entry);
        }
        let told = devices
            .into_iter()
            .filter(|(user, _)| !room.is_hidden_from(user, position) && room.cuts.has(user, position));
        let deliveries: Vec<_> = told
            .map(|device| (device, room.event_for(room_id, position, device)))
            .collect();
        for ((user, device), event) in deliveries {
            self.push(user, device, SyncItem::Timeline(event));
        }
        Ok(event_id)
    }

    fn push(&mut self, user: &UserId, device: &DeviceId, item: SyncItem) {
        if let Some(device) = self.accounts.get_mut(user).and_then(|a| a.devices.get_mut(device)) {
            device.inbox.push(item);
        }
    }

    /// `me` sends a message to those of the devices `targets` that the identity
    /// with the master key `signed_by` vouches for.
    fn send_to_devices(
        &mut self,
        me: &(UserId, DeviceId),
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: &Value,
    ) -> ToDeviceReport {
        let sender_key = self.device_mut(me).map(|device| device.key());
        let mut report = ToDeviceReport::default();
        for target in targets {
            self.acquaint(me, &target.user_id);
            if self.signed_by(&target.user_id, &target.device_id) == Some(signed_by) {
                // The receiving client takes these types only unencrypted.
                if is_plain_to_device_type(event_type) {
                    continue;
                }
                let item = SyncItem::ToDevice(ToDeviceEvent {
                    sender: me.0.clone(),
                    sender_device: Some(me.1.clone()),
                    sender_key: sender_key.clone(),
                    // Known only when the receiving device syncs.
                    sender_master_key: None,
                    event_type: event_type.to_owned(),
                    content: content.clone(),
                });
                self.push(&target.user_id, &target.device_id, item);
            } else {
                report.failed.push(target.clone());
            }
        }
        report
    }

    fn push_to_account(&mut self, user: &UserId, item: &SyncItem) {
        if let Some(account) = self.accounts.get_mut(user) {
            for device in account.devices.values_mut() {
                device.inbox.push(item.clone());
            }
        }
    }

    /// What a sync gives `me`: what came for the device since its last one,
    /// but of each room's timeline only the latest events, with the gap and
    /// the state before them ([`Room::section`]) ahead of everything else. An
    /// invite or a knock comes only while it is open. With it, for
    /// [`Self::note_given`], what it took from the inbox.
    fn take_sync(&mut self, me: &(UserId, DeviceId)) -> (Vec<SyncItem>, Vec<SyncItem>) {
        let (user, _) = me;
        let joined: BTreeSet<RoomId> = self
            .rooms
            .iter()
            .filter(|(room_id, room)| {
                room.members.get(user) == Some(&Membership::Join) && self.not_lost(room_id, user).is_ok()
            })
            .map(|(room_id, _)| room_id.clone())
            .collect();
        let lost = self.lost_rooms.iter().filter(|(of, _)| of == user);
        let unmentioned = lost.map(|(_, room)| room).chain(self.deleted_rooms.keys());
        let unmentioned: BTreeSet<RoomId> = unmentioned.cloned().collect();
        let is_out = |(_, room): &(&RoomId, &Room)| {
            let own = room.members.get(user);
            own.is_none_or(|own| matches!(own, Membership::Leave | Membership::Ban))
        };
        let out: BTreeSet<RoomId> = self.rooms.iter().filter(is_out).map(|(id, _)| id.clone()).collect();
        let Some(device) = self.device_mut(me) else {
            return (Vec::new(), Vec::new());
        };
        // A room that the account left and joined again in the meantime is
        // as new to the device as the others that it joined.
        let left_meanwhile = device.again.iter().chain(&device.inbox).filter_map(|item| match item {
            SyncItem::Timeline(event) => {
                let is_out = is_membership_of(event, user) && event.content["membership"] != "join";
                is_out.then_some(&event.room_id)
            }
            _ => None,
        });
        let came_back: Vec<RoomId> = left_meanwhile.filter(|room| joined.contains(*room)).cloned().collect();
        device.stand.followed.retain(|room| !came_back.contains(room));
        let strangers = std::mem::take(&mut device.strangers);
        let new: Vec<RoomId> = joined.difference(&device.stand.followed).cloned().collect();
        for stranger in strangers {
            self.acquaint(me, &stranger);
        }
        // What the device has of them from an earlier stay of its account.
        let earlier = new.into_iter().map(|room| {
            let members = self.synced_state(me, &room, "m.room.member");
            (room, members)
        });
        let earlier: BTreeMap<RoomId, Vec<usize>> = earlier.collect();
        let Some(device) = self.device_mut(me) else {
            return (Vec::new(), Vec::new());
        };
        let first = !std::mem::replace(&mut device.stand.synced, true);
        let mut inbox = std::mem::take(&mut device.again);
        inbox.append(&mut device.inbox);
        let taken = inbox.clone();
        let messages_again = std::mem::take(&mut device.messages_again);
        let followed = std::mem::replace(&mut device.stand.followed, joined.clone());
        device
            .stand
            .followed
            .extend(followed.intersection(&unmentioned).cloned());
        device.joined_rooms.retain(|room| unmentioned.contains(room));
        device.joined_rooms.extend(joined.iter().cloned());
        device.left_here.retain(|room| !joined.contains(room));

        // The timeline events of each room by position. The rooms that are
        // new to the device: joined since the last sync, some left again, and
        // for a new device those that the account was removed from.
        let mut entered: BTreeSet<RoomId> = joined.difference(&followed).cloned().collect();
        for item in &inbox {
            if let SyncItem::Timeline(event) = item
                && is_membership_of(event, user)
                && (first || event.content["membership"] == "join")
                && !followed.contains(&event.room_id)
            {
                entered.insert(event.room_id.clone());
            }
        }
        for room_id in &entered {
            self.fill_in(me, room_id, &mut inbox);
        }
        inbox.retain(|item| !self.keeps_out_of_sync(user, item));
        let mut timelines: BTreeMap<&RoomId, Vec<usize>> = BTreeMap::new();
        let mut holes: BTreeMap<&RoomId, Hole> = BTreeMap::new();
        for item in &inbox {
            match item {
                SyncItem::Timeline(event) => {
                    let position = self.rooms[&event.room_id].positions[&event.event_id];
                    timelines.entry(&event.room_id).or_default().push(position);
                }
                SyncItem::Gap { room_id, gap } => {
                    let at = timelines.get(room_id).map_or(0, Vec::len);
                    holes.entry(room_id).or_default().add(at, gap);
                }
                _ => {}
            }
        }
        let mut items = Vec::new();
        let mut left_out: BTreeMap<RoomId, Vec<EventId>> = BTreeMap::new();
        let rooms: BTreeSet<&RoomId> = timelines.keys().copied().chain(&entered).collect();
        for room_id in rooms {
            let timeline = timelines.get(room_id).map_or(&[][..], Vec::as_slice);
            let entered = entered.contains(room_id).then_some(user);
            let hole = holes.remove(room_id).unwrap_or_default();
            let (mut state, before) = self.rooms[room_id].section(timeline, hole.at, entered);
            let given = &timeline[before.len()..];
            if entered.is_some() {
                let earlier = earlier.get(room_id).map_or(&[][..], Vec::as_slice);
                self.introduce(me, room_id, earlier, given);
            } else {
                state.extend(self.name_senders(me, room_id, given));
                state.sort_unstable();
            }
            let room = &self.rooms[room_id];
            let is_late = |position: &&usize| room.cuts.is_late(user, **position);
            let first_of = |positions: &[usize]| positions.iter().find(|position| !is_late(position)).copied();
            let end = first_of(given).unwrap_or(room.timeline.len());
            let (refused, came_late) = (self.gaps_refused, before.iter().filter(is_late));
            let missing = match entered {
                // Whoever has been there before lacks all that is late, too.
                Some(_) => Gap {
                    refused,
                    first: 0,
                    end,
                    late: room.cuts.late_before(user, end),
                },
                None => Gap {
                    refused,
                    first: first_of(before).unwrap_or(end),
                    end,
                    late: came_late.chain(&hole.lacks).copied().collect(),
                },
            };
            if missing.first < missing.end || !missing.late.is_empty() {
                items.push(SyncItem::Gap {
                    room_id: room_id.clone(),
                    gap: missing.to_text(),
                });
            }
            let events = state.into_iter().map(|position| room.event_for(room_id, position, me));
            items.extend(events.map(SyncItem::State));
            let ids = before.iter().map(|&position| room.timeline[position].event_id.clone());
            left_out.insert(room_id.clone(), ids.collect());
        }

        let left = followed.iter().chain(&entered);
        let left = left.filter(|room| !joined.contains(*room) && !unmentioned.contains(*room));
        let left: Vec<(RoomId, usize)> = left
            .filter_map(|room_id| {
                let room = self.rooms.get(room_id)?;
                let own = room.state.get(&("m.room.member".to_owned(), user.to_string()))?;
                Some((room_id.clone(), room.positions[&own.event_id] + 1))
            })
            .collect();

        // The sync asks for the identities of the members it names before it
        // gives out their messages.
        for member in self.fellow_members(me, &joined) {
            self.acquaint(me, &member);
        }
        for item in &mut inbox {
            match item {
                SyncItem::ToDevice(event) if self.knows(me, &event.sender) => {
                    event.sender_master_key = self.signer_of(&event.sender, event.sender_key.as_ref()).cloned();
                }
                SyncItem::Timeline(event) => self.name_sender(me, event),
                _ => {}
            }
        }
        let written = inbox.iter().filter_map(|item| match item {
            SyncItem::Timeline(event) => Some(event),
            _ => None,
        });
        self.note_strangers(me, written);

        // An invite or a knock ends an earlier one, or it is over by now.
        let mut open: BTreeSet<RoomId> = self.rooms.keys().cloned().collect();
        for index in (0..inbox.len()).rev() {
            let stays = match &inbox[index] {
                SyncItem::Timeline(event) => {
                    let room = &self.rooms[&event.room_id];
                    !left_out[&event.room_id].contains(&event.event_id)
                        && !room.is_deleted(room.positions[&event.event_id])
                }
                SyncItem::Gap { .. } => false,
                SyncItem::Invited { room_id, .. } => {
                    self.has_membership(room_id, user, Membership::Invite) && open.remove(room_id)
                }
                SyncItem::Knocked { room_id } => {
                    self.has_membership(room_id, user, Membership::Knock) && open.remove(room_id)
                }
                _ => true,
            };
            if !stays {
                inbox.remove(index);
            }
        }
        // The first sync of a device brings what the account keeps with its
        // rooms, a later one only what is new.
        if first {
            inbox.retain(|item| !matches!(item, SyncItem::RoomAccountData { .. }));
            let kept = self.accounts.get(user).into_iter();
            let kept = kept.flat_map(|account| &account.room_account_data);
            let kept = kept.filter(|((room_id, _), _)| joined.contains(room_id));
            inbox.extend(kept.map(|((room_id, event_type), content)| SyncItem::RoomAccountData {
                room_id: room_id.clone(),
                event_type: event_type.clone(),
                content: content.clone(),
            }));
        }
        items.extend(messages_again);
        items.append(&mut inbox);
        if let Some(device) = self.device_mut(me) {
            // The first sync can leave out a room that the account left before
            // it ([`Self::go_back`]), and no later one says a word of that.
            let is_told = |room: &RoomId| left.iter().any(|(left, _)| left == room);
            let is_silent = |room: &RoomId| unmentioned.contains(room) || out.contains(room) && !is_told(room);
            device.entered.retain(is_silent);
            device.unheard_of.retain(is_silent);
            device.left_rooms.extend(left);
            device.left_rooms.retain(|room, _| !joined.contains(room));
            for item in &items {
                if let SyncItem::Invited { room_id, .. } | SyncItem::Knocked { room_id } = item {
                    device.left_rooms.remove(room_id);
                }
            }
            for (room_id, events) in left_out {
                device.known_rooms.insert(room_id.clone());
                device.gaps.entry(room_id).or_default().extend(events);
            }
        }
        (items, taken)
    }

    /// Adds to `inbox`, which has what happened in a room while the account of
    /// `me` was in there, what the account may see of the time in between: the
    /// timeline that a sync gives of a room new to a device has no holes.
    fn fill_in(&self, me: &(UserId, DeviceId), room_id: &RoomId, inbox: &mut Vec<SyncItem>) {
        let room = &self.rooms[room_id];
        let mut end = 0;
        for index in (0..inbox.len()).rev() {
            let at = match &inbox[index] {
                SyncItem::Timeline(event) if event.room_id == *room_id => room.positions[&event.event_id],
                _ => continue,
            };
            let missed = (at + 1..end).filter(|&position| room.shows(&me.0, position));
            let missed: Vec<SyncItem> = missed
                .map(|position| SyncItem::Timeline(room.event_for(room_id, position, me)))
                .collect();
            inbox.splice(index + 1..index + 1, missed);
            end = at;
        }
    }

    /// The sync that `me` has just made gives out `items`, for which it took
    /// `inbox`: the next restart brings that again, unless its app has said
    /// by then that it has stored what came up to `position`.
    fn note_given(
        &mut self,
        me: &(UserId, DeviceId),
        position: SyncPosition,
        inbox: Vec<SyncItem>,
        items: &[SyncItem],
    ) {
        let Some(device) = self.device_mut(me) else {
            return;
        };
        let stand = device.stand.clone();
        if items.is_empty() {
            let before = device.given.last_mut().map(|given| &mut given.stand);
            *before.unwrap_or(&mut device.taken) = stand;
            return;
        }
        let is_message = |item: &&SyncItem| matches!(item, SyncItem::ToDevice(_));
        device.given.push(Given {
            position,
            inbox: inbox.into_iter().filter(|item| !is_message(&item)).collect(),
            messages: items.iter().filter(is_message).cloned().collect(),
            stand,
        });
    }

    /// The app of `me` has stored what the syncs gave out up to `position`.
    fn take_given(&mut self, me: &(UserId, DeviceId), position: SyncPosition) {
        let Some(device) = self.device_mut(me) else {
            return;
        };
        while device.given.first().is_some_and(|given| given.position <= position) {
            device.taken = device.given.remove(0).stand;
        }
    }

    /// `me` is opened again: the next sync brings what was not stored once
    /// more, with what has come since. A first one has nothing of the rooms
    /// that the account has left itself.
    fn go_back(&mut self, me: &(UserId, DeviceId)) {
        let Some(device) = self.device_mut(me) else {
            return;
        };
        device.stand = device.taken.clone();
        device.lists.values_mut().for_each(lists::MemberList::is_put_down);
        let is_first = !device.stand.synced;
        for given in std::mem::take(&mut device.given) {
            device.again.extend(given.inbox);
            device.messages_again.extend(given.messages);
        }
        let mut lists = [&mut device.again, &mut device.inbox].map(std::mem::take);
        for list in &mut lists {
            list.retain_mut(|item| {
                let SyncItem::Timeline(event) = item else {
                    return true;
                };
                let room = &self.rooms[&event.room_id];
                let position = room.positions[&event.event_id];
                *event = room.event_for(&event.room_id, position, me);
                !is_first || !room.was_left_by(&me.0)
            });
        }
        if let Some(device) = self.device_mut(me) {
            [device.again, device.inbox] = lists;
        }
    }

    /// The latest events of the rooms that the account of `me` is in.
    fn latest_events(&self, me: &(UserId, DeviceId)) -> Vec<SyncItem> {
        let mut latest = Vec::new();
        for (room_id, room) in &self.rooms {
            let is_there = room.members.get(&me.0) == Some(&Membership::Join);
            if !is_there || self.not_lost(room_id, &me.0).is_err() {
                continue;
            }
            let shown = (0..room.timeline.len()).rev();
            let shown = shown.filter(|&position| room.shows(&me.0, position));
            let mut positions: Vec<usize> = shown.take(TIMELINE_LIMIT).collect();
            positions.reverse();
            let events = positions
                .into_iter()
                .map(|position| room.event_for(room_id, position, me));
            latest.extend(events.map(SyncItem::Timeline));
        }
        latest
    }

    /// `me` is opened again after its stores were mended
    /// ([`usir_types::matrix::Devices::mend`]): it has its keys, and of what
    /// came with the syncs only the messages to it that nobody has stored.
    /// The next one is a first one, which has the latest events of each room,
    /// whether the device has had them or not.
    fn begin_anew(&mut self, me: &(UserId, DeviceId)) {
        let mut waiting = self.before_the_first_sync(me);
        waiting.extend(self.latest_events(me));
        self.syncs_fail
            .retain(|device, error| *device != me.1 || error.code != matrix_codes::STORES_DAMAGED);
        let Some(device) = self.device_mut(me) else {
            return;
        };
        let messages = std::mem::take(&mut device.given).into_iter();
        device.messages_again.extend(messages.flat_map(|given| given.messages));
        device.again.clear();
        device.inbox.retain(|item| matches!(item, SyncItem::ToDevice(_)));
        device.inbox.splice(..0, waiting);
        (device.stand, device.taken) = Default::default();
        let rooms = [
            &mut device.known_rooms,
            &mut device.joined_rooms,
            &mut device.entered,
            &mut device.unheard_of,
            &mut device.left_here,
        ];
        rooms.into_iter().for_each(BTreeSet::clear);
        device.left_rooms.clear();
        device.lists.clear();
        device.push_rules = None;
    }

    /// The devices of the account of `me` apart from this one.
    fn other_devices(&self, me: &(UserId, DeviceId)) -> BTreeSet<DeviceId> {
        let account = self.accounts.get(&me.0);
        let devices = account.into_iter().flat_map(|account| account.devices.keys());
        devices.filter(|device| **device != me.1).cloned().collect()
    }

    /// Whether other devices of the account came or went since the last sync
    /// of `me`, which knows of them from now on.
    fn note_other_devices(&mut self, me: &(UserId, DeviceId)) -> bool {
        let others = self.other_devices(me);
        let Some(device) = self.device_mut(me) else {
            return false;
        };
        let changed = device.stand.other_devices != others;
        device.stand.other_devices = others;
        changed
    }

    /// Whether the next sync of `me` has something to tell. `asks_for_rooms`:
    /// it compares its rooms with the server's.
    fn has_news(&self, me: &(UserId, DeviceId), asks_for_rooms: bool) -> bool {
        let account = self.accounts.get(&me.0);
        let Some(device) = account.and_then(|account| account.devices.get(&me.1)) else {
            return true;
        };
        !device.stand.synced
            || !device.inbox.is_empty()
            || !device.verifications.is_empty()
            || !device.again.is_empty()
            || !device.messages_again.is_empty()
            || device.stand.other_devices != self.other_devices(me)
            || self.has_other_push_rules(me)
            || self.has_other_peers(me)
            || asks_for_rooms && self.gone_from(&me.0, device).next().is_some()
    }

    /// The rooms that the server has deleted or lost, or does not speak of
    /// any more, and `device` of `user` still has the account in, with those
    /// whose end is told once more because nobody stored it.
    fn gone_from<'a>(&'a self, user: &'a UserId, device: &'a Device) -> impl Iterator<Item = &'a RoomId> {
        let rooms = [&device.joined_rooms, &device.stand.followed, &device.entered];
        let rooms: BTreeSet<&RoomId> = rooms.into_iter().flatten().collect();
        rooms.into_iter().filter(|room| {
            let is_out = || device.entered.contains(*room) && !self.has_membership(room, user, Membership::Join);
            let is_gone = self.deleted_rooms.contains_key(*room) || self.not_lost(room, user).is_err() || is_out();
            is_gone && !device.left_here.contains(*room)
        })
    }

    /// Tells `me` of [these rooms](Self::gone_from). From now on it has them as
    /// left.
    fn gone_rooms(&mut self, me: &(UserId, DeviceId)) -> Vec<SyncItem> {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        let gone = device.into_iter().flat_map(|device| self.gone_from(&me.0, device));
        let gone: Vec<RoomId> = gone.cloned().collect();
        for room in &gone {
            self.have_as_left(room, me);
        }
        gone.into_iter().map(|room_id| SyncItem::Gone { room_id }).collect()
    }

    /// The device `me` has `room`, which the server has deleted or lost, as
    /// left.
    fn have_as_left(&mut self, room: &RoomId, me: &(UserId, DeviceId)) {
        if let Some(device) = self.device_mut(me) {
            device.stand.followed.remove(room);
            device.joined_rooms.remove(room);
            device.entered.remove(room);
        }
    }

    /// The accounts that are in or invited to an encrypted room of `rooms`, as
    /// far as the device of `me` knows.
    fn fellow_members(&self, me: &(UserId, DeviceId), rooms: &BTreeSet<RoomId>) -> BTreeSet<UserId> {
        rooms
            .iter()
            .filter(|room| self.rooms[*room].encrypted)
            .flat_map(|room| self.known_members(me, room).unwrap_or_default())
            .filter(|(_, membership)| membership.is_active())
            .map(|(member, _)| member)
            .collect()
    }

    /// The master key of the identity of `user` when it vouches for the
    /// device with `key`.
    fn signer_of(&self, user: &UserId, key: Option<&DeviceKey>) -> Option<&MasterKey> {
        let devices = &self.accounts.get(user)?.devices;
        let (device, _) = devices.iter().find(|(_, device)| Some(&device.key()) == key)?;
        self.signed_by(user, device)
    }

    /// Whether the device `me` knows the identity of `user`.
    fn knows(&self, me: &(UserId, DeviceId), user: &UserId) -> bool {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        me.0 == *user || device.is_some_and(|device| device.acquainted.contains(user))
    }

    /// Whose message `event` is for the device `me`. While it does not know
    /// the sender, it cannot tell who signed the sending device. Then it is
    /// the sender's current identity when that vouches for the device, and
    /// otherwise the one that did when the room key was sent.
    fn name_sender(&self, me: &(UserId, DeviceId), event: &mut RoomEvent) {
        let EventEncryption::Decrypted {
            sender_device: Some(device),
            sender_master_key,
            ..
        } = &mut event.encryption
        else {
            return;
        };
        if !self.knows(me, &event.sender) {
            *sender_master_key = None;
        } else if sender_master_key.is_some()
            && let Some(now) = self.signed_by(&event.sender, device)
        {
            *sender_master_key = Some(now.clone());
        }
    }

    /// The device `me` asks with its next sync who has sent those of `events`
    /// of which it could not tell.
    fn note_strangers<'a>(&mut self, me: &(UserId, DeviceId), events: impl IntoIterator<Item = &'a RoomEvent>) {
        let is_unknown = |event: &&RoomEvent| {
            matches!(
                event.encryption,
                EventEncryption::Decrypted {
                    sender_device: Some(_),
                    sender_master_key: None,
                    ..
                }
            )
        };
        let strangers = events.into_iter().filter(is_unknown).map(|event| event.sender.clone());
        if let Some(device) = self.device_mut(me) {
            device.strangers.extend(strangers);
        }
    }

    /// `me` has asked for the identity of `user` or sent it something. It
    /// can tell by now who sent it the keys that it has from that account.
    fn acquaint(&mut self, me: &(UserId, DeviceId), user: &UserId) {
        if self.withheld_identities.contains(user) {
            return;
        }
        let is_new = self
            .device_mut(me)
            .is_some_and(|device| device.acquainted.insert(user.clone()));
        if !is_new {
            return;
        }
        let by_user = |room: &Room| -> BTreeSet<usize> {
            let theirs = room.timeline.iter().filter(|event| event.sender == *user);
            theirs
                .filter_map(|event| Some(event.megolm.as_ref()?.session))
                .filter(|&session| room.sessions[session].holders.contains_key(me))
                .collect()
        };
        let sessions = self.rooms.iter().map(|(id, room)| (id.clone(), by_user(room)));
        let sessions: Vec<(RoomId, BTreeSet<usize>)> = sessions.collect();
        for (room, sessions) in sessions {
            self.tell_of_keys(me, &room, sessions);
        }
    }

    /// Whoever listens at `device` hears of the keys of `sessions` in `room`,
    /// by their positions ([`MatrixGateway::room_keys`]).
    fn tell_of_keys(&mut self, device: &(UserId, DeviceId), room: &RoomId, sessions: impl IntoIterator<Item = usize>) {
        let there = self.rooms.get(room).map_or(&[][..], |room| &room.sessions);
        let keys = sessions.into_iter().filter_map(|position| there.get(position));
        let keys: Vec<(RoomId, RoomKeyId)> = keys
            .map(|session| (room.clone(), RoomKeyId::new(session.id())))
            .collect();
        if let Some(device) = self.device_mut(device).filter(|_| !keys.is_empty()) {
            device.room_keys.send(&keys);
        }
    }

    /// Every device of every member in `room`.
    fn devices_in(&self, room: &RoomId) -> Result<Vec<(UserId, DeviceId)>> {
        let members = self.room(room)?.members.iter();
        let joined = members.filter(|(_, membership)| **membership == Membership::Join);
        Ok(joined
            .filter_map(|(user, _)| Some((user, self.accounts.get(user)?)))
            .flat_map(|(user, account)| account.devices.keys().map(|device| (user.clone(), device.clone())))
            .collect())
    }

    fn device_mut(&mut self, (user, device): &(UserId, DeviceId)) -> Option<&mut Device> {
        self.accounts.get_mut(user)?.devices.get_mut(device)
    }

    fn has_membership(&self, room: &RoomId, user: &UserId, membership: Membership) -> bool {
        self.rooms.get(room).and_then(|room| room.members.get(user)) == Some(&membership)
    }

    /// Whether the next sync of `me` brings an invite to `room` or the own
    /// knock on it that none has brought before.
    fn is_waiting(&self, me: &(UserId, DeviceId), room: &RoomId) -> bool {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        let mut inbox = device.into_iter().flat_map(|device| &device.inbox);
        inbox.any(|item| match item {
            SyncItem::Invited { room_id, .. } | SyncItem::Knocked { room_id } => room_id == room,
            _ => false,
        })
    }

    /// Whether no sync of `me` has spoken of `room`, which the device has come
    /// into itself ([`Device::unheard_of`]).
    fn is_unheard_of(&self, me: &(UserId, DeviceId), room: &RoomId) -> bool {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        device.is_some_and(|device| device.unheard_of.contains(room))
    }

    /// Whether `device` of `user` knows `room`; see [`Device::known_rooms`].
    fn knows_room(&self, room: &RoomId, user: &UserId, device: &DeviceId) -> bool {
        let devices = self.accounts.get(user).map(|account| &account.devices);
        let device = devices.and_then(|devices| devices.get(device));
        device.is_some_and(|device| device.known_rooms.contains(room))
    }

    /// Fails like the real client when `device` of `user` does not know
    /// `room`.
    fn require_known(&self, room: &RoomId, user: &UserId, device: &DeviceId) -> Result<()> {
        match self.knows_room(room, user, device) {
            true => Ok(()),
            false => Err(not_found("the room is not known here")),
        }
    }

    /// The own member event of `me`, who is not in `room` any more, once a
    /// sync has brought it.
    fn heard_of_leaving(&self, me: &(UserId, DeviceId), room: &RoomId) -> Option<&StateEntry> {
        let key = ("m.room.member".to_owned(), me.0.to_string());
        let own = self.rooms.get(room)?.state.get(&key)?;
        let device = self.accounts.get(&me.0)?.devices.get(&me.1)?;
        let is_own = |item: &SyncItem| matches!(item, SyncItem::Timeline(event) if event.event_id == own.event_id);
        (!device.inbox.iter().any(is_own)).then_some(own)
    }

    /// The positions of the state events of `event_type` that the syncs of
    /// `me` have brought of `room`, for each state key of the last one: what
    /// waits for the next sync is not among them. None of a room that no sync
    /// has shown the account in.
    fn synced_state(&self, me: &(UserId, DeviceId), room: &RoomId, event_type: &str) -> Vec<usize> {
        let device = self.accounts.get(&me.0).and_then(|account| account.devices.get(&me.1));
        let (Some(device), Some(known)) = (device, self.rooms.get(room)) else {
            return Vec::new();
        };
        let waiting = || {
            device.inbox.iter().find_map(|item| match item {
                SyncItem::Timeline(event) if event.room_id == *room => Some(known.positions[&event.event_id]),
                _ => None,
            })
        };
        let brought = if device.joined_rooms.contains(room) {
            waiting().unwrap_or(known.timeline.len())
        } else {
            device.left_rooms.get(room).copied().unwrap_or(0)
        };
        let brought = &known.timeline[..brought];
        let list = device.lists.get(room).filter(|_| event_type == "m.room.member");
        let is_told = |user: &str, position: usize| {
            let is_told = list.is_none_or(|list| list.is_told(&UserId::new(user), position));
            is_told && !known.is_hidden_from(&me.0, position)
        };
        let mut last: BTreeMap<&str, usize> = BTreeMap::new();
        for (position, event) in brought.iter().enumerate() {
            let state_key = event.state_key.as_deref().filter(|_| event.event_type == event_type);
            let state_key = state_key.filter(|state_key| is_told(state_key, position));
            last.extend(state_key.map(|state_key| (state_key, position)));
        }
        for (user, taken) in list.into_iter().flat_map(|list| list.taken()) {
            let position = last.entry(user.as_str()).or_insert(taken);
            *position = taken.max(*position);
        }
        last.into_values().collect()
    }

    /// The ID of a new room that `creator` creates with `content`, and the
    /// time of its creation event.
    fn new_room_id(&self, creator: &UserId, content: &Value) -> Result<(RoomId, Timestamp)> {
        let mut created = self.clock.now();
        loop {
            let id = created_room_id(creator, created, content)
                .ok_or_else(|| UsirError::invalid_input("creation content: no canonical JSON"))?;
            if !self.rooms.contains_key(&id) && !self.deleted_rooms.contains_key(&id) {
                return Ok((id, created));
            }
            created = created.saturating_add(Duration::from_millis(1));
        }
    }

    /// Creates a room for `user`, who asks from `device` unless it is the
    /// server itself.
    fn create_room(&mut self, user: &UserId, device: Option<&DeviceId>, request: CreateRoom) -> Result<RoomId> {
        for invitee in &request.invite {
            self.account(invitee)?;
        }
        let mut creation = request.creation_content;
        creation.insert("room_version".to_owned(), json!(PROVABLE_VERSION));
        let creation = Value::Object(creation);
        let (room_id, created) = self.new_room_id(user, &creation)?;
        let members = BTreeMap::from([(user.clone(), Membership::Join)]);
        let room = Room::new(created, request.is_direct, members);
        self.rooms.insert(room_id.clone(), room);
        let creator = self.member_content(user, Membership::Join, &RoomProfile::default());
        let mut initial = vec![
            StateEvent::new("m.room.create", creation),
            StateEvent::with_key("m.room.member", user.as_str(), creator),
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
                self.room_mut(&room_id)?.encrypted = true;
            }
            let outgoing = Outgoing {
                event_type: &event.event_type,
                state_key: Some(&event.state_key),
                content: event.content,
                sent_as: None,
            };
            self.send_event(&room_id, user, device, outgoing, None)?;
        }
        for invitee in &request.invite {
            self.set_membership(&room_id, invitee, user, Membership::Invite)?;
        }
        Ok(room_id)
    }

    /// `device` knows `room` from now on, as the real client does after
    /// creating, joining or knocking on it.
    fn know_room(&mut self, room: &RoomId, device: &(UserId, DeviceId)) {
        if let Some(device) = self
            .accounts
            .get_mut(&device.0)
            .and_then(|a| a.devices.get_mut(&device.1))
        {
            device.known_rooms.insert(room.clone());
        }
    }

    /// The account came into `room` on `device`, which has it as joined from
    /// now on, as the real client does.
    fn enter_room(&mut self, room: &RoomId, device: &(UserId, DeviceId)) {
        let is_new = !self.knows_room(room, &device.0, &device.1) || self.is_waiting(device, room);
        self.know_room(room, device);
        if let Some(device) = self.device_mut(device) {
            device.entered.insert(room.clone());
            device.unheard_of.extend(is_new.then(|| room.clone()));
            device.left_here.remove(room);
        }
    }

    /// What a sync of `device` shows of the account's rooms, besides those
    /// with news: the ones it is in, invited to or knocking on, as the real
    /// client's syncs do. A first sync does not show the rooms that the
    /// account left before it.
    fn sync_rooms(&mut self, device: &(UserId, DeviceId)) {
        let rooms: Vec<RoomId> = self
            .rooms
            .iter()
            .filter(|(_, room)| {
                matches!(
                    room.members.get(&device.0),
                    Some(Membership::Join | Membership::Invite | Membership::Knock)
                )
            })
            .map(|(room_id, _)| room_id.clone())
            .collect();
        for room in rooms {
            self.know_room(&room, device);
        }
    }

    /// `sender` invites `user` to `room`, as the server checks it.
    fn invite_member(&mut self, room: &RoomId, sender: &UserId, user: &UserId) -> Result<()> {
        self.require_joined(room, sender)?;
        self.account(user)?;
        match self.membership(room, user)? {
            Some(Membership::Join) => Err(forbidden(format!("{user} is already in the room"))),
            Some(Membership::Ban) => Err(UsirError::new(
                ErrorKind::Forbidden,
                codes::M_BAD_STATE,
                format!("{user} is banned from the room"),
            )),
            // Once more by the same account changes nothing. By another one it
            // is a new invitation.
            Some(Membership::Invite) if self.invited_by(room, user).as_ref() == Some(sender) => Ok(()),
            _ => self.set_membership(room, user, sender, Membership::Invite),
        }
    }

    /// Who sent the member event that `user` has in `room` now: for an
    /// invited account, who invited it.
    fn invited_by(&self, room: &RoomId, user: &UserId) -> Option<UserId> {
        let key = ("m.room.member".to_owned(), user.to_string());
        Some(self.rooms.get(room)?.state.get(&key)?.sender.clone())
    }

    /// What the real client does after `device` invited someone or joined:
    /// its next message loads the whole member list again, and matrix-sdk
    /// then starts a new session as a precaution (MSC4268).
    fn reload_members(&mut self, room: &RoomId, device: &(UserId, DeviceId)) {
        self.renew_room_key(room, device);
        self.reset_list(device, room);
    }

    /// The next message of `device` in `room` starts a new session.
    fn renew_room_key(&mut self, room: &RoomId, device: &(UserId, DeviceId)) {
        if let Some(room) = self.rooms.get_mut(room) {
            room.outbound.remove(device);
        }
    }

    /// The next message of `device` in each room starts a new session.
    fn renew_room_keys(&mut self, device: &(UserId, DeviceId)) {
        for room in self.rooms.values_mut() {
            room.outbound.remove(device);
        }
    }

    /// The key bundle of a history invite from `inviter` (MSC4268): the
    /// sessions `holder` has that it saw used at or after `since`, for the
    /// invitee's cross-signed devices. Nothing while the history visibility
    /// is `joined` or `invited`, or before the inviter has cross-signing.
    fn send_key_bundle(
        &mut self,
        room: &RoomId,
        holder: &(UserId, DeviceId),
        invitee: &UserId,
        since: Timestamp,
    ) -> Result<()> {
        if self.account(&holder.0)?.identity.is_none() || !self.room(room)?.shares_history() {
            return Ok(());
        }
        // As the real client, it first pages back through what its syncs
        // left out.
        let gap = self.device_mut(holder).and_then(|device| device.gaps.remove(room));
        for event in gap.into_iter().flatten() {
            self.room_mut(room)?.note_seen(&event, holder);
        }
        let devices: BTreeSet<DeviceId> = self
            .account(invitee)?
            .devices
            .keys()
            .filter(|device| self.cross_signed(invitee, device))
            .cloned()
            .collect();
        let room = self.room_mut(room)?;
        let sessions: Vec<(usize, u32)> = room
            .sessions
            .iter()
            .enumerate()
            .filter(|(_, session)| session.shared_history)
            .filter(|(_, session)| session.seen.get(holder).is_some_and(|seen| *seen >= since))
            .filter_map(|(position, session)| session.holders.get(holder).map(|first| (position, *first)))
            .collect();
        if !devices.is_empty() && !sessions.is_empty() {
            room.bundles.push(KeyBundle {
                inviter: holder.0.clone(),
                invitee: invitee.clone(),
                devices,
                sessions,
            });
        }
        Ok(())
    }

    /// `device` joins `room` it was invited to: as the SDK does, it takes a
    /// key bundle from the account that invited it, if a sync has shown it
    /// the invite (so it knows who that was).
    fn take_key_bundle(&mut self, room_id: &RoomId, device: &(UserId, DeviceId)) -> Result<()> {
        let key = ("m.room.member".to_owned(), device.0.as_str().to_owned());
        let inviter = match self.room(room_id)?.state.get(&key) {
            Some(entry) if entry.content["membership"] == "invite" => entry.sender.clone(),
            _ => return Ok(()),
        };
        if self.is_waiting(device, room_id) {
            return Ok(());
        }
        let now = self.clock.now();
        let room = self.room_mut(room_id)?;
        let (taken, kept): (Vec<KeyBundle>, Vec<KeyBundle>) = std::mem::take(&mut room.bundles)
            .into_iter()
            .partition(|b| b.inviter == inviter && b.invitee == device.0 && b.devices.contains(&device.1));
        room.bundles = kept;
        let mut got = BTreeSet::new();
        for bundle in taken {
            for (position, first) in bundle.sessions {
                let session = &mut room.sessions[position];
                let held = session.holders.entry(device.clone()).or_insert(first);
                *held = (*held).min(first);
                let seen = session.seen.entry(device.clone()).or_insert(now);
                *seen = (*seen).max(now);
                got.insert(position);
            }
        }
        self.tell_of_keys(device, room_id, got);
        Ok(())
    }

    /// The position of `event` in `room` if `user` may see it: like
    /// Synapse, `M_NOT_FOUND` otherwise.
    fn visible_event(&self, room: &RoomId, user: &UserId, event: &EventId) -> Result<usize> {
        let known = self.rooms.get(room).filter(|_| self.not_lost(room, user).is_ok());
        let found = known.and_then(|room| Some((room, *room.positions.get(event)?)));
        match found {
            Some((room, position)) if room.visible_to(user, position) && room.is_known_to(user, position) => {
                let event = &room.timeline[position];
                match self.keeps_away(user, &event.sender, event.state_key.as_deref()) {
                    true => Err(not_found("event not found")),
                    false => Ok(position),
                }
            }
            _ => Err(not_found("event not found")),
        }
    }

    /// What encrypted `event` in `room`, and the room; `user` must see the
    /// event.
    fn megolm_of(&self, user: &UserId, room: &RoomId, event: &EventId) -> Result<(&Room, &Megolm)> {
        let position = self.visible_event(room, user, event)?;
        let room = self.room(room)?;
        let megolm = room.timeline[position].megolm.as_ref();
        let megolm = megolm.ok_or_else(|| UsirError::invalid_input("the event is not encrypted with Megolm"))?;
        Ok((room, megolm))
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
        if !matches!(membership, Membership::Leave | Membership::Ban) {
            self.no_longer_lost(room, user);
        }
        let was = self.room_mut(room)?.members.insert(user.clone(), membership);
        let mut content = self.member_content(user, membership, &RoomProfile::default());
        if membership == Membership::Invite && self.room(room)?.direct {
            content["is_direct"] = json!(true);
        }
        if let Some(reason) = reason {
            content["reason"] = json!(reason);
        }
        // An account sees its own leave or ban as the last event of the
        // room, also when it ends an invite or a knock.
        let removed = matches!(membership, Membership::Leave | Membership::Ban);
        let untold = match was {
            Some(Membership::Knock | Membership::Ban) => true,
            Some(Membership::Join) => false,
            Some(Membership::Invite | Membership::Leave) | None => membership == Membership::Ban,
        };
        let unseen = untold && sender != user && self.remote_applicants.contains(user);
        let also = (removed && !unseen).then_some(user);
        let outgoing = Outgoing {
            event_type: "m.room.member",
            state_key: Some(user.as_str()),
            content,
            sent_as: None,
        };
        self.send_event(room, sender, None, outgoing, also)?;
        let room_id = room.clone();
        match membership {
            Membership::Invite => {
                let inviter = Some(sender.clone());
                self.push_to_account(user, &SyncItem::Invited { room_id, inviter });
            }
            Membership::Knock => self.push_to_account(user, &SyncItem::Knocked { room_id }),
            _ => {}
        }
        Ok(())
    }

    /// The content of a member event of `user`. What `profile` does not say
    /// comes from the global profile, and only for those who are to be in
    /// the room, as on Synapse.
    fn member_content(&self, user: &UserId, membership: Membership, profile: &RoomProfile) -> Value {
        let mut content = json!({ "membership": membership.as_str() });
        if matches!(membership, Membership::Leave | Membership::Ban) {
            return content;
        }
        let global = self.accounts.get(user);
        let name = global.and_then(|account| account.name.as_ref());
        if let Some(name) = profile.displayname.as_ref().or(name) {
            content["displayname"] = json!(name);
        }
        let avatar = global.and_then(|account| account.avatar.as_ref());
        if let Some(avatar) = profile.avatar_url.as_ref().or(avatar) {
            content["avatar_url"] = json!(avatar);
        }
        content
    }

    /// Fails when the server lets nobody change what `is_set` finds in the
    /// global profile of `user`.
    fn may_change(&self, user: &UserId, is_set: impl FnOnce(&Account) -> bool) -> Result<()> {
        if self.profiles_are_fixed && self.accounts.get(user).is_some_and(is_set) {
            return Err(UsirError::new(
                ErrorKind::Forbidden,
                codes::M_FORBIDDEN,
                "profiles do not change on this server",
            ));
        }
        Ok(())
    }

    /// Writes the member event of `user`, who is in `room`, anew. The same
    /// content again makes no event, as on Synapse.
    fn show_member(&mut self, room: &RoomId, user: &UserId, profile: &RoomProfile) -> Result<()> {
        let content = self.member_content(user, Membership::Join, profile);
        if self.state_content(room, "m.room.member", user.as_str()) == Some(&content) {
            return Ok(());
        }
        let outgoing = Outgoing {
            event_type: "m.room.member",
            state_key: Some(user.as_str()),
            content,
            sent_as: None,
        };
        self.send_event(room, user, None, outgoing, None)?;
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
                takeovers: BTreeMap::new(),
                network: logins::Network::default(),
                rooms: BTreeMap::new(),
                files: media::Files::default(),
                nudges: BTreeMap::new(),
                uia_sessions: HashMap::new(),
                reauth_credentials: HashMap::new(),
                master_keys: HashMap::new(),
                remote_applicants: BTreeSet::new(),
                unanswered: BTreeSet::new(),
                syncs_fail: BTreeMap::new(),
                mishaps: sending::Mishaps::default(),
                deleted_rooms: BTreeMap::new(),
                lost_rooms: BTreeSet::new(),
                gaps_refused: 0,
                gaps_fail: None,
                longest_page: 1000,
                profiles_are_fixed: false,
                withheld_identities: BTreeSet::new(),
                suspended: BTreeSet::new(),
                derivations: Cell::new(0),
            })),
            changed: Arc::default(),
            stores_take_turns: Arc::default(),
        }
    }

    fn lock(&self) -> Locked<'_> {
        let mut server = self.server.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let has_changed = server.end_overdue_takeovers();
        Locked {
            server,
            changed: &self.changed,
            has_changed,
        }
    }

    /// Creates the account `localpart` if needed and returns a one-time
    /// login token with the device ID to log in with, like a U社 login.
    /// Unlike the development login, logging in with another device ID
    /// fails, as the server's login check does.
    ///
    /// An account of another server is called like `bob:hs2.example.org`: the
    /// fake is all servers at once, and knows whose a room is that it loses
    /// ([`Self::lose_room`]).
    pub fn login_token(&self, localpart: &str) -> FakeLogin {
        let mut server = self.lock();
        let user_id = server.user_id(localpart);
        server.new_login(&user_id, false)
    }

    /// One for a device whose stores were mended
    /// ([`Devices::mend`](usir_types::matrix::Devices::mend)).
    fn mended_client(&self) -> FakeMatrixClient {
        let client = self.client();
        client.lock().is_mended = true;
        client
    }

    /// Test control: from now on what a device has stored is there for one call
    /// at a time, in the order in which they ask for it, as the stores of
    /// matrix-sdk are. A call keeps its turn when nobody polls it any more, and
    /// then every other one of the device waits for ever. So with this a test
    /// shows who holds on to a call, and does something else meanwhile.
    pub fn have_stores_take_turns(&self) {
        self.stores_take_turns.store(true, Ordering::SeqCst);
    }

    /// A client for one device, not logged in yet.
    pub fn client(&self) -> FakeMatrixClient {
        FakeMatrixClient {
            server: self.clone(),
            given_up: Arc::default(),
            broken_off: Arc::default(),
            stores: Arc::default(),
            state: Arc::new(Mutex::new(ClientState {
                session: None,
                subscribers: Subscribers::new(),
                position: SyncPosition::default(),
                key_rules: HashMap::new(),
                changed: peers::Changed::default(),
                alerted: HashSet::new(),
                outsiders: Outsiders::default(),
                exchange: asked_keys::Exchange::default(),
                replaced: BTreeSet::new(),
                pending_reset: None,
                room_list: RoomListCheck::default(),
                verifications: verification::Verifications::default(),
                is_mended: false,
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

    /// Test control: the server shows another creation event for `room`, one
    /// by `creator` with `content`, as a dishonest server could. What it shows
    /// does not match the ID of the room, unless it is what it was before.
    pub fn show_creation(&self, room: &RoomId, creator: &UserId, content: Value) -> Result<()> {
        let mut server = self.lock();
        let room = server.room_mut(room)?;
        let event = &mut room.timeline[0];
        event.sender = creator.clone();
        event.content = content.clone();
        let entry = StateEntry {
            sender: creator.clone(),
            content,
            event_id: event.event_id.clone(),
            origin_server_ts: event.origin_server_ts,
        };
        room.state.insert(("m.room.create".to_owned(), String::new()), entry);
        Ok(())
    }

    /// Test control: the registrations of `user` for push.
    pub fn pushers_of(&self, user: &UserId) -> Vec<Pusher> {
        self.lock().pushers_of(user)
    }

    /// Test control: the server deletes `room` with everyone in it and tells
    /// nobody, as it does with the rooms of a dissolved community. A device
    /// that had the account there learns of it from [`SyncItem::Gone`].
    pub fn delete_room(&self, room: &RoomId) -> Result<()> {
        let mut server = self.lock();
        server.room(room)?;
        let creator = server.creation_event(room).map(|event| event.sender.clone());
        server.rooms.remove(room);
        server.deleted_rooms.insert(room.clone(), creator);
        let accounts = server.accounts.values_mut();
        for device in accounts.flat_map(|account| account.devices.values_mut()) {
            let given = device.given.iter_mut().map(|given| &mut given.inbox);
            for list in given.chain([&mut device.again, &mut device.inbox]) {
                list.retain(|item| room_of(item) != Some(room));
            }
        }
        Ok(())
    }

    /// Test control: the server of `user` loses `room`, like one that goes back
    /// to a backup from before the account came there. It refuses what the
    /// account does in the room, and has nothing that the account kept with
    /// it. No sync says a word about that: the devices have the account in
    /// there until they compare the list of its rooms ([`SyncItem::Gone`]),
    /// and the others in the room still do. The account is back once it joins
    /// by way of another server ([`MatrixGateway::join_via`]).
    pub fn lose_room(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let mut server = self.lock();
        let end = server.room(room)?.timeline.len();
        server.account(user)?;
        server.lost_rooms.insert((user.clone(), room.clone()));
        let Server { rooms, accounts, .. } = &mut *server;
        let Some(account) = accounts.get_mut(user) else {
            return Ok(());
        };
        account.room_account_data.retain(|(of, _), _| of != room);
        for device in account.devices.values_mut() {
            let waiting = device.inbox.iter().find_map(|item| match item {
                SyncItem::Timeline(event) if event.room_id == *room => Some(rooms[room].positions[&event.event_id]),
                _ => None,
            });
            if device.joined_rooms.remove(room) {
                device.left_rooms.insert(room.clone(), waiting.unwrap_or(end));
            }
            let given = device.given.iter_mut().map(|given| &mut given.inbox);
            for inbox in given.chain([&mut device.again, &mut device.inbox]) {
                inbox.retain(|item| room_of(item) != Some(room));
            }
        }
        Ok(())
    }

    /// Test control: whether the server of `user` has lost `room`, and the
    /// account is not back in there yet.
    pub fn has_lost(&self, room: &RoomId, user: &UserId) -> bool {
        self.lock().not_lost(room, user).is_err()
    }

    /// Test control: from now on the server lets no account that has a name or
    /// a picture change that (Synapse's `enable_set_displayname: false` and
    /// `enable_set_avatar_url: false`).
    pub fn fix_profiles(&self) {
        self.lock().profiles_are_fixed = true;
    }

    /// Test control: how often the devices made a secret storage key from a
    /// passphrase so far, which takes a real phone a second or so each time.
    pub fn derivations(&self) -> usize {
        self.lock().derivations.get()
    }

    /// Test control: the syncs of `device` fail with `error` from now on and
    /// ask the server nothing, as on a phone that has no space left. With
    /// `None` they go on, and after
    /// [`STORES_DAMAGED`](matrix_codes::STORES_DAMAGED) once the stores were
    /// mended.
    pub fn fail_syncs(&self, device: &DeviceId, error: Option<UsirError>) {
        let failing = &mut self.lock().syncs_fail;
        match error {
            Some(error) => failing.insert(device.clone(), error),
            None => failing.remove(device),
        };
    }

    /// Test control: the server does not take the gaps that it gave out so
    /// far any more ([`matrix_codes::GAP_REFUSED`]).
    pub fn refuse_gaps(&self) {
        self.lock().gaps_refused += 1;
    }

    /// Test control: whoever asks for what was missing of a room gets `error`
    /// from now on, while everything else goes on, as with a server that has
    /// too much to do. With `None` it answers again.
    pub fn fail_gaps(&self, error: Option<UsirError>) {
        self.lock().gaps_fail = error;
    }

    /// Test control: a page of what was missing has `most` events at most from
    /// now on, however many are asked for, and more of them are left. Synapse
    /// ends one where it would have to ask other servers once more.
    pub fn shorten_pages(&self, most: usize) {
        self.lock().longest_page = most.clamp(1, 1000);
    }

    /// Test control: the server of `user` has no message of `room` from before
    /// now, like one of which `user` is the first account there: it got the
    /// state when they joined, and gets the messages from the other servers
    /// only as far as somebody asks for them ([`MatrixGateway::fill_gap`]).
    pub fn forget_messages(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let mut server = self.lock();
        let room = server.room_mut(room)?;
        room.known_from.insert(user.clone(), room.timeline.len());
        Ok(())
    }

    /// Test control: what `user` has asked for so far of what was missing of
    /// `room` ([`MatrixGateway::fill_gap`]): for each request the events that it
    /// went over, the oldest first, whether or not the account gets to see
    /// them.
    pub fn pages_of(&self, room: &RoomId, user: &UserId) -> Result<Vec<Vec<EventId>>> {
        let server = self.lock();
        let room = server.room(room)?;
        let pages = room.pages.iter().filter(|(asked_by, _)| asked_by == user);
        let event = |position: &usize| room.timeline[*position].event_id.clone();
        Ok(pages.map(|(_, page)| page.iter().map(event).collect()).collect())
    }

    /// Test control: `user` is like an account of another server that has
    /// nobody else in the rooms of `user`. While `user` is not in a room, that
    /// server does not see what happens there, so no sync tells `user` when a
    /// knock is refused, or of a ban and when it is lifted. It hears when an
    /// invitation is taken back.
    pub fn make_remote_applicant(&self, user: &UserId) {
        self.lock().remote_applicants.insert(user.clone());
    }

    /// Test control: `user` is like an account of another server, and that one
    /// does not answer this server from now on, or does again. While `user` is
    /// in a room here, this server still has the identity and the devices.
    pub fn set_server_answers(&self, user: &UserId, answers: bool) {
        let unanswered = &mut self.lock().unanswered;
        match answers {
            true => unanswered.remove(user),
            false => unanswered.insert(user.clone()),
        };
    }

    /// Test control: the server tells nobody else that `user` comes to `room`
    /// or goes from now on, neither in the syncs nor in the state that it
    /// gives, as a dishonest one could. Only the whole list of the members
    /// ([`MatrixGateway::complete_members`]) says so.
    pub fn hide_member(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let mut server = self.lock();
        let room = server.room_mut(room)?;
        room.hidden.insert(user.clone(), room.timeline.len());
        Ok(())
    }

    /// Test control: the whole list of the members of `room` leaves `user` out
    /// from now on.
    pub fn leave_out_member(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.lock().room_mut(room)?.unlisted.insert(user.clone());
        Ok(())
    }

    /// Test control: `user` never gets the room keys of `room` from now on
    /// and sees its encrypted messages as undecryptable.
    pub fn withhold_room_keys(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.lock().room_mut(room)?.withheld.insert(user.clone());
        Ok(())
    }

    /// Test control: from now on the room keys of `room` are on their way to
    /// the devices of `user` until [`Self::deliver_room_keys`], while its
    /// messages come at once.
    pub fn delay_room_keys(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.lock().room_mut(room)?.late.entry(user.clone()).or_default();
        Ok(())
    }

    /// Test control: the room keys that are on their way to the devices of
    /// `user` arrive ([`Self::delay_room_keys`]), and the later ones come in
    /// time again.
    pub fn deliver_room_keys(&self, room: &RoomId, user: &UserId) -> Result<()> {
        let mut server = self.lock();
        let there = server.room_mut(room)?;
        for ((device, position), first) in there.late.remove(user).unwrap_or_default() {
            let device = (user.clone(), device);
            server.room_mut(room)?.sessions[position]
                .holders
                .insert(device.clone(), first);
            server.tell_of_keys(&device, room, [position]);
        }
        Ok(())
    }

    /// Test control: the operator suspends the account of `user`, or lifts
    /// that again. While it is `suspended`, it can still log in, read, leave
    /// and take its own messages back, and its devices can write to others
    /// directly. The server refuses the rest with `M_USER_SUSPENDED`
    /// (`suspendAccount` in `contracts/http/admin-governance.yaml`).
    pub fn set_suspended(&self, user: &UserId, suspended: bool) {
        let accounts = &mut self.lock().suspended;
        if suspended {
            accounts.insert(user.clone());
        } else {
            accounts.remove(user);
        }
    }

    /// Test control: as long as the identity of `user` is `withheld`, the
    /// server does not answer when a device asks for it. A device that does
    /// not know it yet cannot tell who signed the devices of `user`.
    pub fn withhold_identity(&self, user: &UserId, withheld: bool) {
        let withheld_identities = &mut self.lock().withheld_identities;
        if withheld {
            withheld_identities.insert(user.clone());
        } else {
            withheld_identities.remove(user);
        }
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
            let master_key = server.new_master_key();
            let device_id = server.new_device_id();
            let session = server.new_device(user, device_id);
            let account = server.accounts.get_mut(user).expect("account exists");
            account.show_identity(master_key.clone());
            for (device_id, device) in &mut account.devices {
                let impostor = *device_id == session.device_id;
                device.hidden = !impostor;
                if impostor {
                    device.hold_identity(master_key.clone());
                }
            }
            session
        };
        let client = self.client();
        client.lock().session = Some(session);
        Ok(client)
    }

    /// The master key of the identity of `user` that the server shows, if it
    /// shows one.
    pub fn shown_identity(&self, user: &UserId) -> Option<MasterKey> {
        self.lock().master_key(user)
    }

    /// Test control: the server shows `master_key` as the identity of `user`,
    /// one that the account had before for example, as a dishonest server
    /// could. The signatures of its devices do not come back with it.
    pub fn show_identity(&self, user: &UserId, master_key: &MasterKey) -> Result<()> {
        let mut server = self.lock();
        let account = server.accounts.get_mut(user).ok_or_else(unknown_token)?;
        account.show_identity(master_key.clone());
        Ok(())
    }

    /// Test control: `user` passes the second verification of C3 for the
    /// Matrix UIA session `uia_session`, of a reset of cross-signing or of
    /// logging out a device, and gets its credential, which counts once.
    /// Fails with `NotFound` for a session that is not one of `user`'s.
    pub fn reauth_credential(&self, user: &UserId, uia_session: &str) -> Result<ReauthCredential> {
        let mut server = self.lock();
        let session = server.uia_sessions.get(uia_session);
        if session.is_none_or(|session| session.user != *user) {
            return Err(not_found("no such UIA session of the account"));
        }
        let n = server.next();
        let credential = format!("fakereauth{n}");
        server
            .reauth_credentials
            .insert(credential.clone(), uia_session.to_owned());
        Ok(ReauthCredential::new(credential))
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

    /// Test control: `user` takes another name in its global profile, or
    /// none (`PUT /profile/{user}/displayname`). The server writes that over
    /// the account's member events in all rooms it is in, also where
    /// [`MatrixGateway::set_own_room_profile`] set another name.
    pub fn set_global_name(&self, user: &UserId, name: Option<&str>) -> Result<()> {
        self.change_profile(user, |account| account.name = name.map(ToOwned::to_owned))
    }

    /// The name in the global profile of `user` as the server keeps it.
    pub fn global_name(&self, user: &UserId) -> Option<String> {
        self.lock().accounts.get(user)?.name.clone()
    }

    /// Sets the picture in the global profile of `user`, with another app of
    /// the account, the same way.
    pub fn set_global_avatar(&self, user: &UserId, uri: Option<&str>) -> Result<()> {
        self.change_profile(user, |account| account.avatar = uri.map(ToOwned::to_owned))
    }

    /// The picture in the global profile of `user` as the server keeps it.
    pub fn global_avatar(&self, user: &UserId) -> Option<String> {
        self.lock().accounts.get(user)?.avatar.clone()
    }

    /// Does `change` to what shows of `user` in their rooms.
    fn change_profile(&self, user: &UserId, change: impl FnOnce(&mut Account)) -> Result<()> {
        let mut server = self.lock();
        server.account(user)?;
        change(server.accounts.entry(user.clone()).or_default());
        let rooms = server.rooms.iter();
        let is_in = rooms.filter(|(_, room)| room.members.get(user) == Some(&Membership::Join));
        let rooms: Vec<RoomId> = is_in.map(|(room, _)| room.clone()).collect();
        for room in rooms {
            server.show_member(&room, user, &RoomProfile::default())?;
        }
        Ok(())
    }

    /// Global account data `event_type` of `user` as the server keeps it:
    /// secret storage, for one.
    pub fn account_data(&self, user: &UserId, event_type: &str) -> Option<Value> {
        self.lock().global_account_data(user, event_type).cloned()
    }

    /// Test control: the server changes global account data of `user`, or
    /// deletes it with `None`.
    pub fn set_account_data(&self, user: &UserId, event_type: &str, content: Option<Value>) -> Result<()> {
        let mut server = self.lock();
        server.account(user)?;
        server.set_global_account_data(user, event_type, content);
        Ok(())
    }

    /// Test control: the server answers the next `writes` writes of global
    /// account data `event_type` of `user`, but goes on showing what it had.
    pub fn lose_account_data_writes(&self, user: &UserId, event_type: &str, writes: usize) -> Result<()> {
        let mut server = self.lock();
        let account = server.accounts.get_mut(user).ok_or_else(unknown_token)?;
        account.lost_writes.insert(event_type.to_owned(), writes);
        Ok(())
    }

    /// Test control: the connection breaks once the devices of `user` have
    /// written account data, or made or deleted a key backup, `writes` more
    /// times. The next time does not reach the server: that call fails with
    /// `Network`, half-way when it had written before. `None` takes that back.
    /// Answers whether it was still to break.
    pub fn break_after_writes(&self, user: &UserId, writes: Option<usize>) -> Result<bool> {
        let mut server = self.lock();
        let account = server.accounts.get_mut(user).ok_or_else(unknown_token)?;
        Ok(std::mem::replace(&mut account.writes_left, writes).is_some())
    }

    /// Test control: the next upload of cross-signing keys that the server
    /// takes from a device of `user` gets no answer: the call fails with
    /// `Network`, while the account has the new identity. In a reset the
    /// device does not take the private keys, in the first set-up it has them
    /// and has not signed itself yet.
    pub fn lose_next_identity_answer(&self, user: &UserId) -> Result<()> {
        let mut server = self.lock();
        let account = server.accounts.get_mut(user).ok_or_else(unknown_token)?;
        account.lose_next_identity_answer = true;
        Ok(())
    }

    /// Key backup version `version` of `user`, or the current one with
    /// `None`, as the server shows it (`GET /room_keys/version`); `None`
    /// when there is no such version.
    pub fn key_backup(&self, user: &UserId, version: Option<&str>) -> Option<conformance::KeyBackupVersion> {
        self.lock().key_backup(user, version)
    }

    /// Test control: whether key backup version `version` of `user` holds a
    /// room key that opens `event` in `room`.
    pub fn is_backed_up(&self, user: &UserId, version: &str, room: &RoomId, event: &EventId) -> Result<bool> {
        self.lock().is_backed_up(user, version, room, event)
    }

    /// Test control: key backup version `version` of `user` is deleted, as
    /// another client of the account could; `M_NOT_FOUND` when the server
    /// has no such version. Its number is not given again.
    pub fn delete_key_backup(&self, user: &UserId, version: &str) -> Result<()> {
        self.lock().delete_key_backup(user, version)
    }

    /// Test control: the server gets a new key backup version of `user`
    /// whose key no device holds, as a reset whose answer was lost leaves
    /// it; returns the version.
    pub fn add_key_backup(&self, user: &UserId) -> Result<String> {
        self.lock().add_key_backup(user)
    }

    /// Test control: the server shows key backup version `version` of `user`
    /// with another public key, as a dishonest one could; `M_NOT_FOUND` when
    /// it has no such version.
    pub fn swap_backup_key(&self, user: &UserId, version: &str) -> Result<()> {
        self.lock().swap_backup_key(user, version)
    }

    /// Test control: another app of `user` writes `text` as secret `name`
    /// under the secret storage key `key_id`, next to its copies under other
    /// keys. Fails as [`CryptoGateway::recover`] does when `recovery` does
    /// not open that key.
    pub fn write_secret(
        &self,
        user: &UserId,
        key_id: &str,
        recovery: &RecoverySecret,
        name: &str,
        text: &str,
    ) -> Result<()> {
        self.lock().write_secret(user, key_id, recovery, name, text)
    }

    /// Test control: `device` of `user` has given itself the name `name`, and
    /// the server says that it last heard from it at `last_seen`.
    pub fn describe_device(
        &self,
        user: &UserId,
        device: &DeviceId,
        name: Option<&str>,
        last_seen: Option<Timestamp>,
    ) -> Result<()> {
        let mut server = self.lock();
        let device = server
            .accounts
            .get_mut(user)
            .and_then(|account| account.devices.get_mut(device))
            .ok_or_else(unknown_token)?;
        device.name = name.map(ToOwned::to_owned);
        device.last_seen = last_seen;
        Ok(())
    }

    /// Test control: the next upload of room keys from `device` of `user`
    /// to the key backup fails, as on a network error. A sync still
    /// succeeds; [`CryptoGateway::finish_key_rotation`] answers `Network`
    /// without deleting anything.
    pub fn fail_next_key_upload(&self, user: &UserId, device: &DeviceId) -> Result<()> {
        let mut server = self.lock();
        let device = server
            .accounts
            .get_mut(user)
            .and_then(|account| account.devices.get_mut(device))
            .ok_or_else(unknown_token)?;
        device.fail_next_upload = true;
        Ok(())
    }

    /// Test control: the server delivers an unencrypted to-device message
    /// from `sender` to `device` of `user`, or to all its devices with
    /// `None`, as for one sent through the client API. `sender` is any
    /// account, also one that does not exist here, such as the service
    /// account of a community's server. The devices take it only if
    /// `event_type` is one of [`usir_types::matrix::PLAIN_TO_DEVICE_TYPES`],
    /// as the real client does. Fails for an unknown `user`.
    pub fn send_plain_to_device(
        &self,
        sender: &UserId,
        user: &UserId,
        device: Option<&DeviceId>,
        event_type: &str,
        content: Value,
    ) -> Result<()> {
        let mut server = self.lock();
        server.account(user)?;
        if !is_plain_to_device_type(event_type) {
            return Ok(());
        }
        let item = SyncItem::ToDevice(ToDeviceEvent {
            sender: sender.clone(),
            sender_device: None,
            sender_key: None,
            sender_master_key: None,
            event_type: event_type.to_owned(),
            content,
        });
        match device {
            Some(device) => server.push(user, device, item),
            None => server.push_to_account(user, &item),
        }
        Ok(())
    }
}

impl FakeMatrix {
    /// Test control: the server makes up a device with the account and the
    /// device ID of `claimed`, and `to` gets an encrypted to-device message
    /// from it. The keys of the device are new and no identity signed them.
    pub fn forge_to_device(
        &self,
        claimed: &DeviceTarget,
        to: &DeviceTarget,
        event_type: &str,
        content: Value,
    ) -> Result<()> {
        let mut server = self.lock();
        server.account(&to.user_id)?;
        let made_up = fake_public_key(server.next());
        let item = SyncItem::ToDevice(ToDeviceEvent {
            sender: claimed.user_id.clone(),
            sender_device: Some(claimed.device_id.clone()),
            sender_key: Some(DeviceKey::new(base64_unpadded(&made_up))),
            sender_master_key: None,
            event_type: event_type.to_owned(),
            content,
        });
        server.push(&to.user_id, &to.device_id, item);
        Ok(())
    }

    /// Test control: the same for a message in the encrypted `room`. The
    /// made-up device gives its room key to every device of the members.
    pub fn forge_message(
        &self,
        room: &RoomId,
        claimed: &DeviceTarget,
        event_type: &str,
        content: Value,
    ) -> Result<EventId> {
        let mut server = self.lock();
        let public_key = fake_public_key(server.next());
        let devices = server.devices_in(room)?;
        let forged_in = server.room_mut(room)?;
        if !forged_in.encrypted {
            return Err(UsirError::invalid_input(format!("{room} is not encrypted")));
        }
        forged_in.sessions.push(FakeSession {
            public_key,
            made_by: None,
            next_index: 1,
            keyed: devices.iter().cloned().collect(),
            readers: BTreeMap::new(),
            holders: devices.iter().map(|device| (device.clone(), 0)).collect(),
            seen: BTreeMap::new(),
            shared_history: forged_in.shares_history(),
            sender_master_key: None,
        });
        let megolm = Megolm {
            session: forged_in.sessions.len() - 1,
            index: 0,
            sender_device: claimed.device_id.clone(),
        };
        for device in &devices {
            server.tell_of_keys(device, room, [megolm.session]);
        }
        let event = Outgoing {
            event_type,
            state_key: None,
            content,
            sent_as: None,
        };
        server.store_event(room, &claimed.user_id, event, Some(megolm), &devices)
    }

    /// Test control: shows the message `event` of `room` once more, as
    /// another event, as a dishonest server can with what it has seen.
    /// Returns the ID of that.
    pub fn replay_message(&self, room: &RoomId, event: &EventId) -> Result<EventId> {
        let mut server = self.lock();
        let devices = server.devices_in(room)?;
        let there = server.room(room)?;
        let position = there.positions.get(event).ok_or_else(|| not_found("event not found"))?;
        let StoredEvent {
            sender,
            event_type,
            content,
            megolm,
            ..
        } = &there.timeline[*position];
        let (sender, event_type) = (sender.clone(), event_type.clone());
        let (content, megolm) = (content.clone(), megolm.clone());
        let again = Outgoing {
            event_type: &event_type,
            state_key: None,
            content,
            sent_as: None,
        };
        server.store_event(room, &sender, again, megolm, &devices)
    }
}

/// One device on a [`FakeMatrix`]. Clones are the same device.
#[derive(Clone)]
pub struct FakeMatrixClient {
    server: FakeMatrix,
    /// Tells a sync that waits for news not to.
    given_up: Arc<Notify>,
    /// The same for one of whose answer a part is there.
    broken_off: Arc<Notify>,
    /// Whose turn it is at what the device has stored.
    stores: Arc<tokio::sync::Mutex<()>>,
    state: Arc<Mutex<ClientState>>,
}

struct ClientState {
    session: Option<Session>,
    subscribers: Subscribers<SyncItem>,
    position: SyncPosition,
    key_rules: HashMap<RoomId, KeyRule>,
    changed: peers::Changed,
    /// The key rule alerts reported so far, each reported once.
    alerted: HashSet<KeyRuleAlert>,
    outsiders: Outsiders,
    exchange: asked_keys::Exchange,
    /// The rooms whose member lists the device took whole since the last sync.
    replaced: BTreeSet<RoomId>,
    /// The new cross-signing keys that the server has not taken yet.
    pending_reset: Option<PendingReset>,
    room_list: RoomListCheck,
    verifications: verification::Verifications,
    /// The stores have only the keys of the device.
    is_mended: bool,
}

/// New cross-signing keys of a reset, as the real client keeps them in
/// memory ([`Device::unanswered_reset`] is what it stores of them).
#[derive(Clone)]
struct PendingReset {
    master_key: MasterKey,
    /// The UIA session of the last upload that the server asked a second
    /// verification for.
    uia_session: Option<String>,
}

fn reset_not_started() -> UsirError {
    UsirError::new(
        ErrorKind::Conflict,
        matrix_codes::CROSS_SIGNING_RESET_NOT_STARTED,
        "no new cross-signing keys wait for this step",
    )
}

impl FakeMatrixClient {
    fn lock(&self) -> MutexGuard<'_, ClientState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A call reads or writes what the device has stored, which takes a
    /// moment, and may then get nowhere ([`FakeMatrix::stand_still`]). Every
    /// async method of the client begins with this, and the sync, which goes
    /// on all the same, with [`Self::take_turn`].
    async fn use_stores(&self) {
        self.take_turn().await;
        self.server.goes_on().await;
    }

    /// What a sync brings this device, and what the real client does with that.
    fn take_sync(&self) -> Result<Vec<SyncItem>> {
        let mut server = self.server.lock();
        // Whoever does not get the answer asks for the same again.
        server.network.bring_answer()?;
        let me = self.me(&server)?;
        // Before the first sync of the device counts as one.
        let has_other_push_rules = server.has_other_push_rules(&me);
        server.sync_push_rules(&me);
        server.sync_ignore_list(&me);
        let (mut items, inbox) = server.take_sync(&me);
        if server.note_other_devices(&me) {
            items.push(SyncItem::OwnDevices);
        }
        if has_other_push_rules {
            items.push(SyncItem::PushRules);
        }
        server.sync_rooms(&me);
        // As the real client after a sync: the room keys the device holds go
        // to its key backup, in the background.
        let _ = server.upload_room_keys(&me.0, &me.1);
        // The device has now seen these messages and their sessions used.
        for item in &items {
            if let SyncItem::Timeline(event) = item
                && let Some(room) = server.rooms.get_mut(&event.room_id)
            {
                room.note_seen(&event.event_id, &me);
            }
        }
        let mut state = self.lock();
        let state = &mut *state;
        state.verifications.sync(&mut server, &me);
        // Like the real client, the device starts a new session after someone
        // left the room, or the space of its community.
        for left in rooms_left(&items) {
            let channels = state.key_rules.iter();
            let channels = channels.filter(|(_, rule)| matches!(rule, KeyRule::Community { space } if space == left));
            for room in channels.map(|(channel, _)| channel).chain([left]) {
                server.renew_room_key(room, &me);
            }
        }
        for item in &items {
            if let SyncItem::Gap { room_id, .. } = item {
                server.reset_list(&me, room_id);
            }
        }
        state.changed.note(server.take_changed_peers(&me), &state.key_rules);
        items.extend(state.changed.tell());
        let now = server.clock.now();
        let compared = state.room_list.is_due(now);
        if compared {
            items.extend(server.gone_rooms(&me));
        }
        state.room_list.synced(now, compared);
        let events = items.iter().filter_map(|item| match item {
            SyncItem::Timeline(event) => Some(event),
            _ => None,
        });
        server.note_missing_keys(&me, events);
        state.exchange.synced(&mut items);
        // In a direct chat only the events of both sides reach the caller.
        items.retain(|item| match item {
            SyncItem::Timeline(event) | SyncItem::State(event) => match state.key_rules.get(&event.room_id) {
                Some(KeyRule::Direct { peer, .. }) => event.sender == me.0 || event.sender == *peer,
                _ => true,
            },
            _ => true,
        });
        let alerts = server.key_rule_alerts(&me, state);
        let replaced = std::mem::take(&mut state.replaced);
        items.extend(replaced.into_iter().map(|room_id| SyncItem::Members { room_id }));
        for alert in alerts {
            if state.alerted.insert(alert.clone()) {
                // Like the real client, a device of a creator also ends this
                // device's current session in the room.
                if let KeyRuleAlert::CreatorDevice { room_id, .. } = &alert
                    && let Some(room) = server.rooms.get_mut(room_id)
                {
                    room.outbound.remove(&me);
                }
                items.push(SyncItem::KeyRuleAlert(alert));
            }
        }
        if !items.is_empty() {
            state.position = state.position.following();
        }
        server.note_given(&me, state.position, inbox, &items);
        state.replaced.extend(server.catch_up(&me));
        Ok(items)
    }

    /// See [`FakeMatrix::have_stores_take_turns`].
    async fn take_turn(&self) {
        if self.server.stores_take_turns.load(Ordering::SeqCst) {
            let _turn = self.stores.lock().await;
            yield_now().await;
        }
    }

    /// Has this device do `takes`, which takes the private keys of the
    /// account's identity. Like the real client it notes which identity that is
    /// a moment before the keys are there: others may look in between, and the
    /// app may end.
    async fn take_private_keys<T>(
        &self,
        takes: impl FnOnce(&mut Server, &(UserId, DeviceId)) -> Result<T> + Send,
    ) -> Result<T> {
        self.use_stores().await;
        let (me, taken, done) = {
            let mut server = self.server.lock();
            let me = self.me(&server)?;
            self.lock().verifications.give_up(&mut server, &me);
            let had = server.device_mut(&me).and_then(|device| device.private_keys.clone());
            let done = takes(&mut server, &me)?;
            let held = server.device_mut(&me).map(|device| &mut device.private_keys);
            let taken = held.and_then(|held| held.take_if(|held| Some(&*held) != had.as_ref()));
            (me, taken, done)
        };
        if let Some(taken) = taken {
            yield_now().await;
            let mut server = self.server.lock();
            let is_shown = server.master_key(&me.0).as_ref() == Some(&taken);
            if let Some(device) = server.device_mut(&me).filter(|_| is_shown) {
                device.private_keys = Some(taken);
            }
        }
        Ok(done)
    }

    /// The logged-in account and device, checked against the server.
    fn me(&self, server: &Server) -> Result<(UserId, DeviceId)> {
        let session = self.lock().session.clone().ok_or_else(UsirError::no_session)?;
        server.device_of(&session.access_token)
    }

    /// The same by what this device itself has in its stores, which it has also
    /// once its login is over.
    fn stored_me(&self) -> Result<(UserId, DeviceId)> {
        let session = self.lock().session.clone().ok_or_else(UsirError::no_session)?;
        Ok((session.user_id, session.device_id))
    }

    /// The same for what a suspended account cannot do.
    fn in_good_standing(&self, server: &Server) -> Result<(UserId, DeviceId)> {
        let me = self.me(server)?;
        server.require_good_standing(&me.0)?;
        Ok(me)
    }

    /// The identity that the server shows for the account, and what this
    /// device has of it.
    fn own_identity(&self, server: &Server) -> Result<OwnCrossSigning> {
        let (me, device) = self.me(server)?;
        let account = server.account(&me)?;
        let master_key = account.identity.as_ref().map(|i| i.master_key.clone());
        let held = account.devices.get(&device).and_then(|d| d.private_keys.as_ref());
        Ok(OwnCrossSigning {
            has_private_keys: master_key.is_some() && held == master_key.as_ref(),
            master_key,
            device_signed: server.cross_signed(&me, &device),
        })
    }

    /// Beside a sync the device gives others the room keys that they ask for,
    /// and asks for those that it lacks.
    fn exchange_room_keys(&self) {
        let mut server = self.server.lock();
        if let Ok(me) = self.me(&server) {
            server.exchange_room_keys(&me, &mut self.lock());
        }
    }

    /// The device asks for the whole member lists of `rooms`, but not where
    /// nothing can be missing. The next sync says for which it did.
    fn complete_lists(&self, server: &mut Server, me: &(UserId, DeviceId), rooms: &[&RoomId]) {
        for room in rooms {
            if server.complete_list(me, room) {
                self.lock().replaced.insert((*room).clone());
            }
        }
    }

    /// Somebody needs the whole list of the members of `room`, which the
    /// account is in. When the server cannot be reached, it comes later.
    fn read_list(&self, server: &mut Server, me: &(UserId, DeviceId), room: &RoomId) -> Result<()> {
        if let Err(error) = server.network.reach() {
            server.miss_list(me, room);
            return Err(error);
        }
        self.complete_lists(server, me, &[room]);
        Ok(())
    }

    /// Whether the server answers a sync now, or would let it wait.
    fn has_news(&self) -> Result<bool> {
        let server = self.server.lock();
        server.network.is_there()?;
        let me = self.me(&server)?;
        let state = self.lock();
        let asks_for_rooms = state.room_list.is_due(server.clock.now());
        Ok(!state.replaced.is_empty() || state.changed.is_news() || server.has_news(&me, asks_for_rooms))
    }

    /// Waits at most `timeout`, by the clock of the server, until that has
    /// news, and not once the sync is `given_up`.
    async fn wait_for_news(&self, timeout: Duration, given_up: Pin<&mut Notified<'_>>) -> Result<()> {
        let clock = self.server.clock();
        let mut waited = select(clock.sleep(timeout), given_up);
        self.server.lock().network.reach()?;
        loop {
            // Counts from before the look at the server.
            let changed = pin!(self.server.changed.notified());
            if self.has_news()? {
                return Ok(());
            }
            match select(&mut waited, changed).await {
                Either::Left(_) => return Ok(()),
                Either::Right(_) => {}
            }
        }
    }
}

#[async_trait]
impl MatrixGateway for FakeMatrixClient {
    async fn login_with_token(&self, token: &str, device_id: &DeviceId) -> Result<Session> {
        self.use_stores().await;
        if self.server.lock().network.slow_to_log_in {
            return std::future::pending().await;
        }
        if self.lock().session.is_some() {
            return Err(UsirError::new(
                ErrorKind::Conflict,
                codes::INVALID_INPUT,
                "already logged in",
            ));
        }
        let session = self.server.over_network(|| {
            let mut server = self.server.lock();
            let grant = server
                .login_tokens
                .remove(token)
                .ok_or_else(|| forbidden("invalid login token"))?;
            if grant.device != *device_id {
                return Err(UsirError::new(
                    ErrorKind::Forbidden,
                    USIR_AUTH_LOGIN_NOT_ALLOWED,
                    "the login token was issued for another device",
                ));
            }
            server.begin_takeover(&grant);
            Ok(server.new_device(&grant.user, grant.device))
        })?;
        self.lock().session = Some(session.clone());
        Ok(session)
    }

    async fn restore_session(&self, session: Session) -> Result<()> {
        self.use_stores().await;
        // As the real client when it starts: the upload goes to the version
        // whose key the device holds. Whether the login still counts, only
        // the next request shows.
        let mut server = self.server.lock();
        server.resume_key_uploads(&session.user_id, &session.device_id);
        let mut state = self.lock();
        if state.session.is_none() {
            let me = (session.user_id.clone(), session.device_id.clone());
            if state.is_mended {
                server.begin_anew(&me);
            } else {
                server.go_back(&me);
            }
        }
        state.session = Some(session);
        Ok(())
    }

    fn session(&self) -> Option<Session> {
        self.lock().session.clone()
    }

    async fn log_out(&self) -> Result<()> {
        self.use_stores().await;
        let session = self.session().ok_or_else(UsirError::no_session)?;
        // A token that has ended is still good for this.
        self.server.over_network(|| {
            let mut server = self.server.lock();
            server.log_out(&session.user_id, |device| *device == session.device_id);
            Ok(())
        })
    }

    async fn logged_in_devices(&self) -> Result<Vec<LoggedInDevice>> {
        self.use_stores().await;
        self.server.over_network(|| {
            let server = self.server.lock();
            let (user, _) = self.me(&server)?;
            let devices = server.account(&user)?.devices.iter();
            let listed = devices.map(|(device_id, device)| LoggedInDevice {
                device_id: device_id.clone(),
                display_name: device.name.clone(),
                last_seen: device.last_seen,
            });
            Ok(listed.collect())
        })
    }

    async fn remove_device(&self, device: &DeviceId) -> Result<DeviceRemoval> {
        self.use_stores().await;
        self.server.over_network(|| {
            let mut server = self.server.lock();
            let (user, _) = self.me(&server)?;
            let uia_session = server.new_uia_session(user, Some(device.clone()));
            Ok(DeviceRemoval::NeedsReauth { uia_session })
        })
    }

    async fn finish_device_removal(
        &self,
        device: &DeviceId,
        uia_session: &str,
        credential: &ReauthCredential,
    ) -> Result<()> {
        self.use_stores().await;
        self.server.over_network(|| {
            let mut server = self.server.lock();
            let (user, _) = self.me(&server)?;
            server.pass_uia(uia_session, &user, Some(device), credential)?;
            server.log_out(&user, |other| other == device);
            Ok(())
        })
    }

    async fn sync_once(&self, timeout: Duration) -> Result<Vec<SyncItem>> {
        // Like the real client, it can be given up from now on until it has
        // the answer, and broken off until it has all of that.
        let mut given_up = pin!(self.given_up.notified());
        let broken_off = pin!(self.broken_off.notified());
        let is_over = || {
            Err(UsirError::new(
                ErrorKind::Cancelled,
                codes::CANCELLED,
                "the sync was given up",
            ))
        };
        self.take_turn().await;
        let session = self.session().ok_or_else(UsirError::no_session)?;
        if let Some(error) = self.server.lock().syncs_fail.get(&session.device_id) {
            return Err(error.clone());
        }
        self.exchange_room_keys();
        self.wait_for_news(timeout, given_up.as_mut()).await?;
        self.take_turn().await;
        if given_up.enable() {
            return is_over();
        }
        let rest = pin!(self.server.sync_goes_on(SyncStop::InTheAnswer));
        if let Either::Left(_) = select(broken_off, rest).await {
            return is_over();
        }
        let items = self.take_sync()?;
        self.server.sync_goes_on(SyncStop::AfterTheAnswer).await;
        self.repeat(&items);
        Ok(items)
    }

    fn interrupt_sync(&self) {
        self.given_up.notify_waiters();
    }

    fn break_off_sync(&self) {
        self.given_up.notify_waiters();
        self.broken_off.notify_waiters();
    }

    fn subscribe(&self) -> BoxStream<'static, SyncItem> {
        self.lock().subscribers.subscribe([])
    }

    fn position(&self) -> SyncPosition {
        self.lock().position
    }

    async fn taken(&self, position: SyncPosition) -> Result<()> {
        self.use_stores().await;
        let session = self.session().ok_or_else(UsirError::no_session)?;
        let me = (session.user_id, session.device_id);
        self.server.lock().take_given(&me, position);
        Ok(())
    }

    fn repeat(&self, items: &[SyncItem]) {
        let mut state = self.lock();
        for item in items {
            state.subscribers.send(item);
        }
    }

    fn repeat_alerts(&self) {
        let mut state = self.lock();
        state.alerted.clear();
        state.outsiders.look_again();
    }

    async fn create_room(&self, request: CreateRoom) -> Result<RoomId> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (user, device) = self.in_good_standing(&server)?;
        let room_id = server.create_room(&user, Some(&device), request)?;
        server.enter_room(&room_id, &(user, device));
        Ok(room_id)
    }

    async fn invite(&self, room: &RoomId, user: &UserId) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.in_good_standing(&server)?;
        server.invite_member(room, &me, user)?;
        server.reload_members(room, &(me, device));
        Ok(())
    }

    async fn invite_with_history(
        &self,
        room: &RoomId,
        user: &UserId,
        since: Timestamp,
        signed_by: Option<&MasterKey>,
    ) -> Result<()> {
        self.use_stores().await;
        let rule = self.lock().key_rules.get(room).cloned();
        let mut server = self.server.lock();
        let (me, device) = self.in_good_standing(&server)?;
        match rule {
            None | Some(KeyRule::Unencrypted) => return Err(key_rule_missing()),
            Some(KeyRule::Direct { .. }) => {
                return Err(UsirError::invalid_input(
                    "a direct chat never hands over earlier messages",
                ));
            }
            Some(KeyRule::Community { .. }) if server.creators(room).contains(user) => {
                return Err(UsirError::invalid_input("a creator of the room never gets room keys"));
            }
            // A room that is its own space has no member yet to look for.
            Some(KeyRule::Community { space }) if space == *room => {}
            Some(KeyRule::Community { space }) => {
                server.require_joined(&space, &me)?;
                if !server.is_active(&space, user) {
                    return Err(outside_community(format!("{user} is not in {space}")));
                }
            }
        }
        server.require_joined(room, &me)?;
        if signed_by.is_some() {
            server.has_answer_of(user)?;
        }
        server.account(user)?;
        if signed_by.is_some() && server.master_key(user).as_ref() != signed_by {
            return Err(peer_key_changed());
        }
        let holder = (me.clone(), device);
        server.acquaint(&holder, user);
        server.send_key_bundle(room, &holder, user, since)?;
        server.invite_member(room, &me, user)?;
        server.reload_members(room, &holder);
        Ok(())
    }

    async fn join(&self, room: &RoomId) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.in_good_standing(&server)?;
        server.not_deserted(room, &me, &[])?;
        if server.not_lost(room, &me).is_err() {
            return Err(no_server_in_room());
        }
        match server.membership(room, &me)? {
            Some(Membership::Join) => Ok(()),
            Some(Membership::Invite) => {
                let joiner = (me.clone(), device);
                server.take_key_bundle(room, &joiner)?;
                server.set_membership(room, &me, &me, Membership::Join)?;
                server.reload_members(room, &joiner);
                server.enter_room(room, &joiner);
                Ok(())
            }
            _ => Err(forbidden(format!("{me} is not invited to {room}"))),
        }
    }

    async fn leave(&self, room: &RoomId) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let holder = self.me(&server)?;
        if server.deleted_rooms.contains_key(room) || server.not_lost(room, &holder.0).is_err() {
            // The server does not know the room, which the real client takes
            // for left. Nobody else hears of it.
            server.have_as_left(room, &holder);
            return Ok(());
        }
        let me = &holder.0;
        match server.membership(room, me)? {
            Some(Membership::Join | Membership::Invite | Membership::Knock) => {
                server.set_membership(room, me, me, Membership::Leave)?;
                if let Some(device) = server.device_mut(&holder) {
                    device.left_here.insert(room.clone());
                }
                Ok(())
            }
            _ => Err(forbidden(format!("{me} is not in {room}"))),
        }
    }

    async fn join_via(&self, room: &RoomId, via: &[String]) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.in_good_standing(&server)?;
        server.not_deserted(room, &me, via)?;
        let lost = server.not_lost(room, &me).is_err();
        if lost && via.is_empty() {
            return Err(no_server_in_room());
        }
        let joiner = (me.clone(), device);
        match server.membership(room, &me)? {
            // For the others it never left: they let it in again, whatever
            // the join rule is.
            Some(Membership::Join) if lost => {}
            Some(Membership::Join) => return Ok(()),
            Some(Membership::Ban) => return Err(forbidden(format!("{me} is banned from {room}"))),
            Some(Membership::Invite) => server.take_key_bundle(room, &joiner)?,
            _ => {
                let (rule, allow) = server.join_rule(room);
                let is_in = |room: &RoomId| server.has_membership(room, &me, Membership::Join);
                match rule.as_str() {
                    "public" => {}
                    "restricted" | "knock_restricted" if allow.iter().any(is_in) => {}
                    "restricted" | "knock_restricted" => return Err(restricted_join_denied()),
                    _ => return Err(forbidden(format!("{room} needs an invite"))),
                }
            }
        }
        server.set_membership(room, &me, &me, Membership::Join)?;
        server.reload_members(room, &joiner);
        server.enter_room(room, &joiner);
        Ok(())
    }

    async fn knock(&self, room: &RoomId, via: &[String], reason: Option<&str>) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.in_good_standing(&server)?;
        server.not_deserted(room, &me, via)?;
        if let Some(Membership::Join | Membership::Invite | Membership::Ban) = server.membership(room, &me)? {
            return Err(forbidden(format!("{me} cannot knock on {room}")));
        }
        let (rule, _) = server.join_rule(room);
        if !matches!(rule.as_str(), "knock" | "knock_restricted") {
            return Err(forbidden(format!("{room} does not take knocks")));
        }
        server.set_membership_with(room, &me, &me, Membership::Knock, reason)?;
        server.know_room(room, &(me, device));
        Ok(())
    }

    async fn kick(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.in_good_standing(&server)?;
        server.not_lost_to_moderators(room, &me)?;
        server.require_power_over(room, &me, user, "kick")?;
        match server.membership(room, user)? {
            Some(Membership::Join | Membership::Invite | Membership::Knock) => {
                server.set_membership_with(room, user, &me, Membership::Leave, reason)
            }
            _ => Err(forbidden(format!("{user} is not in {room}"))),
        }
    }

    async fn ban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.in_good_standing(&server)?;
        server.require_power_over(room, &me, user, "ban")?;
        server.set_membership_with(room, user, &me, Membership::Ban, reason)
    }

    async fn unban(&self, room: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.in_good_standing(&server)?;
        server.not_lost_to_moderators(room, &me)?;
        server.require_power_over(room, &me, user, "ban")?;
        match server.membership(room, user)? {
            Some(Membership::Ban) => server.set_membership_with(room, user, &me, Membership::Leave, reason),
            _ => Err(forbidden(format!("{user} is not banned from {room}"))),
        }
    }

    async fn event(&self, room: &RoomId, event: &EventId) -> Result<RoomEvent> {
        self.use_stores().await;
        let rule = self.lock().key_rules.get(room).cloned();
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.require_known(room, &me, &device)?;
        let position = server.visible_event(room, &me, event)?;
        if server.room(room)?.is_deleted(position) {
            return Err(UsirError::new(
                ErrorKind::NotFound,
                matrix_codes::MESSAGE_DELETED,
                "the message was deleted",
            ));
        }
        let holder = (me.clone(), device);
        let mut found = server.room(room)?.event_for(room, position, &holder);
        only_id(&mut found.replaces);
        server.name_sender(&holder, &mut found);
        if let Some(KeyRule::Direct { peer, .. }) = rule
            && found.sender != me
            && found.sender != peer
        {
            return Err(not_found("the event is not shown in this direct chat"));
        }
        server.room_mut(room)?.note_seen(event, &holder);
        server.note_strangers(&holder, [&found]);
        Ok(found)
    }

    async fn look_again(&self, event: &RoomEvent) -> Result<RoomEvent> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.require_known(&event.room_id, &me.0, &me.1)?;
        let room = server.room(&event.room_id)?;
        let position = room.positions.get(&event.event_id).copied();
        let Some(position) = position.filter(|_| event.encryption != EventEncryption::Plain) else {
            return Ok(event.clone());
        };
        let mut now = room.event_kept(&event.room_id, position, &me);
        server.name_sender(&me, &mut now);
        let EventEncryption::Decrypted { sender_master_key, .. } = &now.encryption else {
            return Ok(event.clone());
        };
        if event.encryption == EventEncryption::UnableToDecrypt {
            server.room_mut(&event.room_id)?.note_seen(&event.event_id, &me);
            return Ok(now);
        }
        let encryption = if sender_master_key.is_some() {
            now.encryption
        } else {
            event.encryption.clone()
        };
        Ok(RoomEvent {
            encryption,
            ..event.clone()
        })
    }

    fn room_keys(&self) -> BoxStream<'static, Vec<(RoomId, RoomKeyId)>> {
        let mut server = self.server.lock();
        let device = self.me(&server).ok().and_then(|me| server.device_mut(&me));
        device.map_or_else(|| stream::pending().boxed(), |device| device.room_keys.subscribe([]))
    }

    async fn fill_gap(&self, room: &RoomId, gap: &TimelineGap, limit: usize) -> Result<GapPage> {
        self.use_stores().await;
        let rule = self.lock().key_rules.get(room).cloned();
        let mut server = self.server.lock();
        server.network.reach()?;
        if let Some(error) = &server.gaps_fail {
            return Err(error.clone());
        }
        let me = self.me(&server)?;
        if server.membership(room, &me.0)?.is_none() {
            return Err(not_found(format!("{room} is not known to {}", me.0)));
        }
        server.not_lost(room, &me.0)?;
        let gap = if *gap == TimelineGap::whole_timeline() {
            Gap {
                refused: server.gaps_refused,
                first: 0,
                end: server.room(room)?.timeline.len(),
                late: Vec::new(),
            }
        } else {
            Gap::from_text(gap).ok_or_else(|| UsirError::invalid_input("not a gap of a timeline"))?
        };
        if gap.refused != server.gaps_refused {
            return Err(UsirError::new(
                ErrorKind::NotFound,
                matrix_codes::GAP_REFUSED,
                "the server does not take the gap any more",
            ));
        }
        // As Synapse, which counts events that it then leaves out because
        // the account may not see them, and those that were deleted. What the
        // server does not have it gets from the others.
        let limit = limit.clamp(1, server.longest_page);
        let asked = server.room_mut(room)?;
        let page = asked.latest_of(&gap, &me.0, limit);
        asked.pages.push((me.0.clone(), page.clone()));
        let first = page.first().copied();
        let asked = server.room(room)?;
        let seen = page.into_iter().filter(|&position| {
            let event = &asked.timeline[position];
            asked.visible_to(&me.0, position) && !server.keeps_away(&me.0, &event.sender, event.state_key.as_deref())
        });
        let (deleted, seen): (Vec<usize>, Vec<usize>) = seen.partition(|position| asked.is_deleted(*position));
        let deleted = deleted.into_iter();
        let deleted = deleted
            .map(|position| asked.timeline[position].event_id.clone())
            .collect();
        let mut events: Vec<RoomEvent> = seen
            .iter()
            .map(|position| asked.event_for(room, *position, &me))
            .collect();
        for event in &mut events {
            server.name_sender(&me, event);
            server.room_mut(room)?.note_seen(&event.event_id, &me);
        }
        if let Some(KeyRule::Direct { peer, .. }) = rule {
            events.retain(|event| event.sender == me.0 || event.sender == peer);
        }
        server.note_strangers(&me, &events);
        server.note_missing_keys(&me, &events);
        // As Synapse, which says that there is no more only once nothing
        // comes. Before the creation of the room there is nothing.
        let first = first.filter(|_| seen.first() != Some(&0));
        let left = first.map(|first| gap.up_to(first).to_text());
        Ok(GapPage { events, deleted, left })
    }

    fn join_gaps(&self, earlier: &TimelineGap, later: &TimelineGap) -> Option<TimelineGap> {
        let later = Gap::from_text(later)?;
        let earlier = match *earlier == TimelineGap::whole_timeline() {
            true => Gap {
                refused: later.refused,
                first: 0,
                end: 0,
                late: Vec::new(),
            },
            false => Gap::from_text(earlier)?,
        };
        let late = [earlier.late, later.late].concat();
        let both = Gap {
            refused: earlier.refused.min(later.refused),
            first: earlier.first,
            end: later.end,
            late: Vec::from_iter(BTreeSet::from_iter(late)),
        };
        Some(both.to_text())
    }

    fn goes_to_the_beginning(&self, gap: &TimelineGap) -> bool {
        *gap == TimelineGap::whole_timeline() || Gap::from_text(gap).is_some_and(|gap| gap.first == 0)
    }

    async fn room_state(&self, room: &RoomId) -> Result<Vec<RoomEvent>> {
        self.use_stores().await;
        let server = self.server.lock();
        let me = self.me(&server)?;
        server.not_lost(room, &me.0)?;
        let known = server.room(room)?;
        let is_in = server.has_membership(room, &me.0, Membership::Join);
        let shown = |entry| known.shown_to(&me.0, entry);
        let positions = match is_in {
            true => Some(known.state.values().filter_map(shown).collect()),
            false => known.state_when_left(&me.0),
        };
        let positions = positions.ok_or_else(|| forbidden(format!("{} is not in {room}", me.0)))?;
        let events = positions.into_iter().map(|position| {
            let mut event = known.event_for(room, position, &me);
            only_id(&mut event.replaces);
            event
        });
        Ok(events.collect())
    }

    async fn state_events(&self, room: &RoomId, event_type: &str) -> Result<Vec<RoomEvent>> {
        self.use_stores().await;
        // The real client reads a database, and others go on meanwhile.
        tokio::task::yield_now().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        if !server.knows_room(room, &me.0, &me.1) {
            return Err(not_found(format!("{room} is not known to {}", me.0)));
        }
        let is_in = server.has_membership(room, &me.0, Membership::Join);
        if event_type == "m.room.member" {
            server.note_reader(&me, room);
        }
        if event_type == "m.room.member" && is_in && !server.is_brought(&me, room) {
            server.miss_list(&me, room);
        } else if event_type == "m.room.member" && is_in && !server.knows_everybody(&me, room) {
            // Without an answer those that are here will do.
            let _ = self.read_list(&mut server, &me, room);
        }
        let known = server.room(room)?;
        let events = server
            .synced_state(&me, room, event_type)
            .into_iter()
            .map(|position| RoomEvent {
                replaces: None,
                ..known.event_for(room, position, &me)
            });
        Ok(events.collect())
    }

    async fn state(&self, room: &RoomId, event_type: &str, state_key: &str) -> Result<Option<Value>> {
        self.use_stores().await;
        let server = self.server.lock();
        let me = self.me(&server)?;
        let is_out = matches!(
            server.membership(room, &me.0)?,
            None | Some(Membership::Leave | Membership::Ban)
        );
        let is_lost = server.not_lost(room, &me.0).is_err();
        if is_out && !is_lost {
            server.require_known(room, &me.0, &me.1)?;
            // The real client goes on as if the account were there until a
            // sync says that it is not. No test may count on that.
            let Some(own) = server.heard_of_leaving(&me, room) else {
                return Err(forbidden(format!("{} is not in {room}", me.0)));
            };
            if event_type == "m.room.member" && state_key == me.0.as_str() {
                return Ok(Some(own.content.clone()));
            }
        }
        // What the syncs have brought stays when the account leaves.
        if is_out || is_lost {
            let events = &server.room(room)?.timeline;
            let synced = server.synced_state(&me, room, event_type).into_iter();
            let mut synced = synced.map(|position| &events[position]);
            let event = synced.find(|event| event.state_key.as_deref() == Some(state_key));
            return Ok(event.map(|event| event.content.clone()));
        }
        if let Some(Membership::Invite | Membership::Knock) = server.membership(room, &me.0)? {
            if !server.knows_room(room, &me.0, &me.1) {
                return Err(not_found(format!("no sync brought {room} yet")));
            }
            // Whoever knocked invited itself, so to say.
            let inviter = server.invited_by(room, &me.0);
            let involved = state_key == me.0.as_str() || inviter.is_some_and(|by| by.as_str() == state_key);
            let comes_along = state_key.is_empty() && STRIPPED_STATE.contains(&event_type);
            if !(event_type == "m.room.member" && involved) && !comes_along {
                return Ok(None);
            }
        }
        let key = (event_type.to_owned(), state_key.to_owned());
        let known = server.room(room)?;
        let user = UserId::new(state_key);
        let is_other = event_type == "m.room.member" && user != me.0 && server.is_brought(&me, room);
        let position = if is_other && !server.vouches_for(&me, room, &user) && !server.knows_everybody(&me, room) {
            // The device asks for this one alone.
            server.network.reach()?;
            known.state.get(&key).and_then(|entry| known.shown_to(&me.0, entry))
        } else {
            server.state_here(&me, room, &key)
        };
        Ok(position.map(|position| known.timeline[position].content.clone()))
    }

    async fn room_creation(&self, room: &RoomId) -> Result<Option<RoomCreation>> {
        self.use_stores().await;
        let server = self.server.lock();
        let me = self.me(&server)?;
        server.creation(&me, room)
    }

    async fn room_creator(&self, room: &RoomId) -> Result<Option<UserId>> {
        self.use_stores().await;
        let server = self.server.lock();
        let me = self.me(&server)?;
        match server.creation(&me, room) {
            Ok(Some(creation)) => return Ok(Some(creation.creator)),
            Err(e) if e.code == matrix_codes::ROOM_CREATION_UNPROVEN => return Ok(None),
            Err(e) => return Err(e),
            // A member gets the whole event with the next sync.
            Ok(None) if server.has_membership(room, &me.0, Membership::Join) => return Ok(None),
            Ok(None) => {}
        }
        // As the servers told it with an invite or a knock.
        let (user, device) = &me;
        let has_told = !server.is_waiting(&me, room) && !server.is_unheard_of(&me, room);
        if !server.knows_room(room, user, device) || !has_told {
            return Ok(None);
        }
        // It keeps what it knew when the server deletes the room.
        let deleted = || server.deleted_rooms.get(room).cloned().flatten();
        let creator = server.creation_event(room).map(|event| event.sender.clone());
        Ok(creator.or_else(deleted))
    }

    async fn members(&self, room: &RoomId) -> Result<Vec<Member>> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.note_reader(&me, room);
        match server.membership(room, &me.0)? {
            None => return Err(not_found(format!("{room} is not known to {}", me.0))),
            Some(_) if server.is_brought(&me, room) && !server.knows_who_is_there(&me, room) => {
                self.read_list(&mut server, &me, room)?;
            }
            Some(_) => {}
        }
        let members = server.known_members(&me, room)?.into_iter();
        let room = server.room(room)?;
        let list = members.map(|(user_id, membership)| Member {
            display_name: room
                .state
                .get(&("m.room.member".to_owned(), user_id.to_string()))
                .and_then(|entry| entry.content["displayname"].as_str().map(ToOwned::to_owned)),
            user_id,
            membership,
        });
        Ok(list.collect())
    }

    async fn complete_members(&self, room: &RoomId) -> Result<Vec<Member>> {
        self.use_stores().await;
        {
            let mut server = self.server.lock();
            let me = self.me(&server)?;
            if !server.knows_room(room, &me.0, &me.1) {
                return Err(not_found(format!("{room} is not known to {}", me.0)));
            }
            server.require_joined(room, &me.0)?;
            self.read_list(&mut server, &me, room)?;
        }
        self.members(room).await
    }

    async fn set_key_rule(&self, room: &RoomId, rule: KeyRule) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        if server.membership(room, &me)?.is_none() {
            return Err(not_found(format!("{room} is not known to {me}")));
        }
        if matches!(rule, KeyRule::Community { .. }) && server.creation(&(me.clone(), device.clone()), room)?.is_none()
        {
            return Err(not_found("the creation event of the room is not known here"));
        }
        if matches!(&rule, KeyRule::Direct { peer, .. } if *peer == me) {
            return Err(UsirError::invalid_input(
                "the peer of a direct chat is the account itself",
            ));
        }
        let mut state = self.lock();
        let is_direct = |rule: &KeyRule| matches!(rule, KeyRule::Direct { .. });
        match state.key_rules.get(room) {
            Some(earlier) if is_direct(earlier) && !is_direct(&rule) => {
                return Err(UsirError::invalid_input("a direct chat never becomes a community room"));
            }
            Some(earlier) if *earlier != rule => {
                server.room_mut(room)?.outbound.remove(&(me.clone(), device.clone()));
            }
            _ => {}
        }
        if let KeyRule::Direct { peer, .. } = &rule {
            server.has_peer(&(me, device), peer);
            state.changed.is_named(peer);
        }
        state.key_rules.insert(room.clone(), rule);
        state.alerted.retain(|alert| alert_room(alert) != room);
        state.outsiders.forget(room);
        Ok(())
    }

    fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        self.lock().key_rules.get(room).cloned()
    }

    async fn send_state(&self, room: &RoomId, event: StateEvent) -> Result<EventId> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let holder = self.me(&server)?;
        server.not_gone(room, &holder)?;
        let (me, device) = self.in_good_standing(&server)?;
        server.require_joined(room, &me)?;
        if event.event_type == "m.room.member" {
            return Err(UsirError::invalid_input(
                "change membership with invite, join and leave",
            ));
        }
        // A state that is there already makes no new event, as on Synapse.
        let key = (event.event_type.clone(), event.state_key.clone());
        let same = server.room(room)?.state.get(&key);
        if let Some(same) = same.filter(|same| same.sender == me && same.content == event.content) {
            return Ok(same.event_id.clone());
        }
        if event.event_type == "m.room.encryption" {
            server.room_mut(room)?.encrypted = true;
        }
        let outgoing = Outgoing {
            event_type: &event.event_type,
            state_key: Some(&event.state_key),
            content: event.content,
            sent_as: None,
        };
        server.send_event(room, &me, Some(&device), outgoing, None)
    }

    async fn send_message(&self, room: &RoomId, event_type: &str, content: Value) -> Result<EventId> {
        self.use_stores().await;
        Ok(self.send(room, None, event_type, content).await?.event_id)
    }

    async fn send_message_as(
        &self,
        room: &RoomId,
        id: &MessageId,
        event_type: &str,
        content: Value,
    ) -> Result<SentMessage> {
        self.use_stores().await;
        self.send(room, Some(id), event_type, content).await
    }

    async fn own_room_keys(&self, room: &RoomId) -> Result<Vec<RoomKeyId>> {
        self.use_stores().await;
        let server = self.server.lock();
        let me = self.me(&server)?;
        server.require_known(room, &me.0, &me.1)?;
        let sessions = server.room(room)?.sessions.iter();
        let own = sessions.filter(|session| session.made_by.as_ref() == Some(&me));
        Ok(own.map(|session| RoomKeyId::new(session.id())).collect())
    }

    async fn redact(&self, room: &RoomId, event: &EventId) -> Result<()> {
        self.use_stores().await;
        self.delete(room, event).await
    }

    async fn nudge(&self, room: &RoomId) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.in_good_standing(&server)?;
        server.nudge(room, &me)
    }

    async fn reserve_media(&self) -> Result<MediaUri> {
        self.use_stores().await;
        self.reserve()
    }

    async fn upload_media(&self, to: &MediaUri, media_type: &str, size: u64, bytes: MediaStream) -> Result<()> {
        self.use_stores().await;
        self.upload(to, media_type, size, bytes).await
    }

    async fn download_media(&self, from: &MediaUri) -> Result<MediaDownload> {
        self.use_stores().await;
        self.download(from).await
    }

    async fn devices(&self, user: &UserId) -> Result<Vec<DeviceInfo>> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.has_keys_of(&me.0, user)?;
        server.acquaint(&me, user);
        Ok(server.shown_devices(user))
    }

    async fn send_to_device(
        &self,
        event_type: &str,
        targets: &[DeviceTarget],
        signed_by: &MasterKey,
        content: Value,
    ) -> Result<ToDeviceReport> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        if let Some(user) = target_account(targets)? {
            server.has_keys_of(&me.0, user)?;
        }
        Ok(server.send_to_devices(&me, event_type, targets, signed_by, &content))
    }

    async fn room_account_data(&self, room: &RoomId, event_type: &str) -> Result<Option<Value>> {
        self.use_stores().await;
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

    async fn set_own_room_profile(&self, room: &RoomId, profile: &RoomProfile) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.in_good_standing(&server)?;
        if server.room(room).is_err() {
            // The server says no more of a room to an account outside it.
            return Err(forbidden(format!("{me} is not in {room}")));
        }
        // It takes that for a join.
        server.not_lost(room, &me).map_err(|_| no_server_in_room())?;
        server.require_joined(room, &me)?;
        server.show_member(room, &me, profile)
    }

    async fn set_room_account_data(&self, room: &RoomId, event_type: &str, content: Value) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.set_account_data(&me, room, event_type, content)
    }

    async fn ignore_list(&self) -> Result<Option<BTreeSet<UserId>>> {
        self.use_stores().await;
        self.synced_ignore_list()
    }

    async fn set_ignore_list(&self, users: &BTreeSet<UserId>) -> Result<()> {
        self.use_stores().await;
        self.write_ignore_list(users)
    }

    async fn set_global_name(&self, name: Option<&str>) -> Result<()> {
        self.use_stores().await;
        let (me, _) = self.in_good_standing(&self.server.lock())?;
        if name.is_some_and(|name| name.chars().count() > MAX_NAME_CHARS) {
            return Err(UsirError::new(
                ErrorKind::InvalidInput,
                "M_UNKNOWN",
                "the name is too long",
            ));
        }
        let name = name.filter(|name| !name.is_empty());
        self.server.over_network(|| {
            self.server.lock().may_change(&me, |account| account.name.is_some())?;
            self.server.set_global_name(&me, name)
        })
    }

    async fn set_global_avatar(&self, uri: Option<&MediaUri>) -> Result<()> {
        self.use_stores().await;
        let (me, _) = self.in_good_standing(&self.server.lock())?;
        self.server.over_network(|| {
            self.server.lock().may_change(&me, |account| account.avatar.is_some())?;
            self.server.set_global_avatar(&me, uri.map(MediaUri::as_str))
        })
    }

    async fn profile_field(&self, user: &UserId, field: &str) -> Result<Option<Value>> {
        self.use_stores().await;
        let server = self.server.lock();
        server.network.reach()?;
        self.me(&server)?;
        check_profile_key(field)?;
        let account = server.accounts.get(user);
        Ok(account.and_then(|account| match field {
            "displayname" => account.name.as_ref().map(|name| json!(name)),
            "avatar_url" => account.avatar.as_ref().map(|avatar| json!(avatar)),
            _ => account.profile.get(field).cloned(),
        }))
    }

    async fn set_profile_field(&self, field: &str, value: Option<Value>) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.in_good_standing(&server)?;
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
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        let (master_key, is_new) = match server.master_key(&me) {
            Some(master_key) => (master_key, false),
            None => (server.new_master_key(), true),
        };
        let account = server.accounts.get_mut(&me).ok_or_else(unknown_token)?;
        if is_new {
            account.show_identity(master_key.clone());
        }
        let is_lost = is_new && std::mem::take(&mut account.lose_next_identity_answer);
        let uploader = account.devices.get_mut(&device).ok_or_else(unknown_token)?;
        if is_new {
            uploader.private_keys = Some(master_key.clone());
        }
        if is_lost {
            return Err(UsirError::network("set up cross-signing: no answer"));
        }
        if uploader.private_keys.as_ref() == Some(&master_key) {
            uploader.hold_identity(master_key);
        }
        Ok(())
    }

    async fn own_cross_signing(&self) -> Result<OwnCrossSigning> {
        self.use_stores().await;
        let server = self.server.lock();
        server.network.reach()?;
        self.own_identity(&server)
    }

    /// This device sees another identity of the account at once, the real
    /// client with its next sync or question.
    async fn held_master_key(&self) -> Result<Option<MasterKey>> {
        self.use_stores().await;
        let (user, device) = self.stored_me()?;
        let server = self.server.lock();
        let Some(account) = server.accounts.get(&user) else {
            return Ok(None);
        };
        // It hears of no other identity once its login is over.
        let is_shown = |device: &Device, held: &MasterKey| {
            let shown = account.identity.as_ref().map(|identity| &identity.master_key);
            device.is_out || shown == Some(held)
        };
        let held = account.stored(&device).and_then(|device| {
            let held = device.private_keys.as_ref();
            held.filter(|held| is_shown(device, held))
        });
        Ok(held.cloned())
    }

    async fn last_held_master_key(&self) -> Result<Option<MasterKey>> {
        self.use_stores().await;
        let (user, device) = self.stored_me()?;
        let server = self.server.lock();
        let device = server.accounts.get(&user).and_then(|account| account.stored(&device));
        Ok(device.and_then(|device| device.held_identities.last().cloned()))
    }

    async fn sign_with_device_key(&self, message: &str) -> Result<[u8; 64]> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        let device = server.device_mut(&me).ok_or_else(UsirError::no_session)?;
        Ok(device.signing_key().sign(message.as_bytes()).to_bytes())
    }

    async fn own_device_signing_key(&self, device: &DeviceId) -> Result<Option<[u8; 32]>> {
        self.use_stores().await;
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        let device = server.account(&me)?.devices.get(device);
        Ok(device
            .filter(|device| !device.hidden)
            .map(|device| device.signing_key().verifying_key().to_bytes()))
    }

    async fn message_keys(
        &self,
        room: &RoomId,
        events: &[EventId],
        is_shown: &(dyn for<'e> Fn(&'e RoomEvent) -> bool + Send + Sync),
    ) -> Result<Vec<MessageKey>> {
        self.use_stores().await;
        let server = self.server.lock();
        let holder = self.me(&server)?;
        let mut keys = Vec::with_capacity(events.len());
        for event in events {
            let (stored, megolm) = server.megolm_of(&holder.0, room, event)?;
            let session = &stored.sessions[megolm.session];
            match session.holders.get(&holder) {
                None => return Err(not_found("this device does not know the session of the event")),
                Some(first) if *first > megolm.index => {
                    return Err(UsirError::new(
                        ErrorKind::NotFound,
                        matrix_codes::ROOM_KEY_INDEX_UNAVAILABLE,
                        "this device knows the session only from a later message",
                    ));
                }
                Some(_) => {}
            }
            let mut copy = stored.event_for(room, stored.positions[event], &holder);
            server.name_sender(&holder, &mut copy);
            if !is_shown(&copy) {
                return Err(UsirError::new(
                    ErrorKind::Conflict,
                    matrix_codes::EVENT_NOT_AS_SHOWN,
                    "the server's copy of the event is not the message shown",
                ));
            }
            keys.push(MessageKey {
                event_id: event.clone(),
                key: session.message_key(megolm.index),
            });
        }
        Ok(keys)
    }

    async fn export_private_keys(&self) -> Result<PrivateKeys> {
        self.use_stores().await;
        let (user, device) = self.stored_me()?;
        self.server.lock().export_private_keys(&user, &device)
    }

    async fn import_private_keys(&self, keys: &PrivateKeys) -> Result<RecoveryOutcome> {
        self.take_private_keys(|server, me| server.import_private_keys(&me.0, &me.1, keys))
            .await
    }

    async fn export_room_keys(&self) -> Result<BoxStream<'static, Result<Value>>> {
        self.use_stores().await;
        let holder = self.stored_me()?;
        let room_keys = self.server.lock().export_room_keys(&holder);
        Ok(stream::iter(room_keys.into_iter().map(Ok)).boxed())
    }

    async fn import_room_keys(&self, room_keys: Vec<Value>) -> Result<RoomKeysImported> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let holder = self.me(&server)?;
        Ok(server.import_room_keys(&holder, &room_keys))
    }

    async fn peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.has_keys_of(&me.0, user)?;
        server.acquaint(&me, user);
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

    async fn fetch_peer_cross_signing(&self, user: &UserId) -> Result<PeerCrossSigning> {
        self.use_stores().await;
        {
            let server = self.server.lock();
            server.network.reach()?;
            server.has_answer_of(user)?;
        }
        self.peer_cross_signing(user).await
    }

    fn generate_recovery_key(&self) -> Result<RecoveryKey> {
        Ok(self.server.lock().generate_recovery_key())
    }

    fn read_recovery_key(&self, text: &str) -> Result<Option<RecoveryKey>> {
        Ok(secrets::is_recovery_key(text).then(|| RecoveryKey::new(text.to_owned())))
    }

    async fn recovery_state(&self) -> Result<RecoveryState> {
        self.use_stores().await;
        let server = self.server.lock();
        let (me, device) = self.me(&server)?;
        Ok(server.recovery_state(&me, &device))
    }

    async fn default_recovery_key(&self) -> Result<Option<RecoveryKeyCheck>> {
        self.use_stores().await;
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        Ok(server.default_recovery_key(&me))
    }

    async fn default_recovery_key_id(&self) -> Result<Option<String>> {
        self.use_stores().await;
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        Ok(server.default_key_id(&me))
    }

    async fn recovery_note(&self) -> Result<Option<RecoveryNote>> {
        self.use_stores().await;
        let server = self.server.lock();
        server.network.reach()?;
        let (me, _) = self.me(&server)?;
        Ok(server.recovery_note(&me))
    }

    async fn set_recovery_note(&self, note: &RecoveryNote) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        server.network.reach()?;
        let (me, _) = self.me(&server)?;
        server.set_recovery_note(&me, note)?;
        Ok(())
    }

    async fn opens_recovery_key(&self, secret: &RecoverySecret) -> Result<bool> {
        self.use_stores().await;
        let server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.opens_recovery_key(&me, secret)
    }

    async fn opens(&self, secret: &RecoverySecret, check: &RecoveryKeyCheck) -> Result<bool> {
        self.use_stores().await;
        self.server.lock().opens(secret, check)
    }

    async fn recovery_key_check(&self, secret: &RecoverySecret) -> Result<RecoveryKeyCheck> {
        self.use_stores().await;
        self.server.lock().check_for(secret)
    }

    async fn enable_recovery(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.enable_recovery(&me, &device, secret)
    }

    async fn recover(&self, secret: &RecoverySecret) -> Result<RecoveryOutcome> {
        self.take_private_keys(|server, me| server.recover(&me.0, &me.1, secret))
            .await
    }

    async fn change_recovery_secret(&self, current: &RecoverySecret, new: &RecoverySecret) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.change_recovery_secret(&me, &device, current, new)
    }

    async fn request_verification(&self) -> Result<Arc<dyn DeviceVerification>> {
        self.use_stores().await;
        self.request_verification_now()
    }

    fn verification_requests(&self) -> BoxStream<'static, Vec<VerificationRequest>> {
        self.listed_verification_requests()
    }

    async fn accept_verification(&self, id: &str) -> Result<Arc<dyn DeviceVerification>> {
        self.use_stores().await;
        self.accept_verification_now(id)
    }

    async fn decline_verification(&self, id: &str) -> Result<()> {
        self.use_stores().await;
        self.decline_verification_now(id)
    }

    async fn restore_room_keys_from_backup(&self) -> Result<u64> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.network.reach()?;
        server.restore_room_keys(&me, &device)
    }

    async fn restore_room_keys_with(&self, secret: &RecoverySecret) -> Result<u64> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.network.reach()?;
        server.restore_room_keys_with(&me, &device, secret)
    }

    async fn reset_key_backup(&self, recovery: &RecoverySecret) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.reset_key_backup(&me, &device, recovery)
    }

    async fn secret(&self, recovery: &RecoverySecret, name: &str) -> Result<Option<SecretBytes>> {
        self.use_stores().await;
        let server = self.server.lock();
        server.network.reach()?;
        let (me, _) = self.me(&server)?;
        server.app_secret(&me, recovery, name)
    }

    async fn set_secret(&self, recovery: &RecoverySecret, name: &str, value: &SecretBytes) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.set_app_secret(&me, &device, recovery, name, value)
    }

    async fn cross_signing_master_secret(&self, recovery: &RecoverySecret) -> Result<Option<SecretBytes>> {
        self.use_stores().await;
        let server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.master_secret(&me, &device, recovery)
    }

    async fn prepare_key_rotation(
        &self,
        current: &RecoverySecret,
        new: &RecoverySecret,
        chain: &canonical_json::Value,
    ) -> Result<KeyRotationPrepared> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.prepare_key_rotation(&me, &device, current, new, chain)
    }

    async fn key_rotation_chain(&self, recovery: &RecoverySecret) -> Result<KeyRotationChain> {
        self.use_stores().await;
        let server = self.server.lock();
        server.network.reach()?;
        let (me, _) = self.me(&server)?;
        server.key_rotation_chain(&me, recovery)
    }

    async fn pause_for_key_rotation(&self) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.pause_for_key_rotation(&me.0, &me.1)?;
        self.lock().verifications.give_up(&mut server, &me);
        Ok(())
    }

    async fn resume_after_key_rotation(&self) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.resume_after_key_rotation(&me, &device)
    }

    fn paused_for_key_rotation(&self) -> Result<bool> {
        let server = self.server.lock();
        let (me, device) = self.me(&server)?;
        Ok(server.is_paused(&me, &device))
    }

    async fn abandon_key_rotation(&self, new: &RecoverySecret) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.abandon_key_rotation(&me, &device, new)
    }

    async fn set_default_recovery_key(&self, new: &RecoverySecret) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.set_default_recovery_key(&me, new)
    }

    async fn create_default_recovery_key(&self, secret: &RecoverySecret) -> Result<RecoveryKey> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, _) = self.me(&server)?;
        server.create_default_recovery_key(&me, secret)
    }

    async fn start_cross_signing_reset(&self) -> Result<MasterKey> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        let master_key = server.new_master_key();
        server.note_reset(&me, &device, &master_key)?;
        server.own_device_mut(&me, &device)?.unanswered_reset = None;
        self.lock().pending_reset = Some(PendingReset {
            master_key: master_key.clone(),
            uia_session: None,
        });
        Ok(master_key)
    }

    async fn submit_cross_signing_reset(&self) -> Result<CrossSigningReset> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let device = self.me(&server)?;
        self.lock().verifications.give_up(&mut server, &device);
        let (me, device) = device;
        let current = server.master_key(&me);
        let pending = self.lock().pending_reset.clone();
        let pending = pending.or_else(|| {
            // Of no use before the server shows them.
            let kept = server.accounts.get(&me)?.devices.get(&device)?.unanswered_reset.clone();
            let master_key = kept.filter(|kept| current.as_ref() == Some(kept))?;
            Some(PendingReset {
                master_key,
                uia_session: None,
            })
        });
        let pending = pending.ok_or_else(reset_not_started)?;
        // A server takes the first keys of an account, and the very keys it
        // has already, without a second verification, as Synapse does.
        if current.is_none() || current.as_ref() == Some(&pending.master_key) {
            server.upload_reset(&me, &device, &pending.master_key)?;
            self.lock().pending_reset = None;
            return Ok(CrossSigningReset::Done);
        }
        server.own_device_mut(&me, &device)?.unanswered_reset = None;
        let uia_session = server.new_uia_session(me, None);
        self.lock().pending_reset = Some(PendingReset {
            uia_session: Some(uia_session.clone()),
            ..pending
        });
        Ok(CrossSigningReset::NeedsReauth { uia_session })
    }

    async fn finish_cross_signing_reset(&self, credential: &ReauthCredential) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let device = self.me(&server)?;
        self.lock().verifications.give_up(&mut server, &device);
        let (me, device) = device;
        let Some(PendingReset {
            master_key,
            uia_session: Some(uia_session),
        }) = self.lock().pending_reset.clone()
        else {
            return Err(reset_not_started());
        };
        // The very keys that the account has need no verification.
        if server.master_key(&me).as_ref() != Some(&master_key) {
            server.pass_uia(&uia_session, &me, None, credential)?;
        }
        server.upload_reset(&me, &device, &master_key)?;
        self.lock().pending_reset = None;
        Ok(())
    }

    async fn store_cross_signing_keys(&self, recovery: &RecoverySecret, master_key: &MasterKey) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.store_cross_signing_keys(&me, &device, recovery, master_key)
    }

    async fn discard_outbound_room_keys(&self) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let me = self.me(&server)?;
        server.renew_room_keys(&me);
        Ok(())
    }

    async fn finish_key_rotation(&self, recovery: &RecoverySecret) -> Result<OldKeyBackups> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (me, device) = self.me(&server)?;
        server.finish_key_rotation(&me, &device, recovery)
    }
}

#[async_trait]
impl Pushers for FakeMatrixClient {
    async fn pushers(&self) -> Result<Vec<Pusher>> {
        self.use_stores().await;
        let server = self.server.lock();
        let (user, _) = self.me(&server)?;
        Ok(server.pushers_of(&user))
    }

    async fn set_pusher(&self, pusher: &Pusher) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (user, device) = self.me(&server)?;
        for account in server.accounts.values_mut() {
            account.end_push(&pusher.app_id, &pusher.pushkey);
        }
        let account = server.accounts.entry(user).or_default();
        account.pushers.push((device, pusher.clone()));
        Ok(())
    }

    async fn remove_pusher(&self, app_id: &str, pushkey: &str) -> Result<()> {
        self.use_stores().await;
        let mut server = self.server.lock();
        let (user, _) = self.me(&server)?;
        server.accounts.entry(user).or_default().end_push(app_id, pushkey);
        Ok(())
    }
}

/// The room an item of a sync is about; `None` for a to-device message.
fn room_of(item: &SyncItem) -> Option<&RoomId> {
    match item {
        SyncItem::State(event) | SyncItem::Timeline(event) => Some(&event.room_id),
        SyncItem::Invited { room_id, .. }
        | SyncItem::Knocked { room_id }
        | SyncItem::Gap { room_id, .. }
        | SyncItem::Members { room_id }
        | SyncItem::Gone { room_id }
        | SyncItem::RoomAccountData { room_id, .. } => Some(room_id),
        SyncItem::KeyRuleAlert(alert) => Some(alert_room(alert)),
        SyncItem::ToDevice(_) | SyncItem::OwnDevices | SyncItem::PushRules | SyncItem::PeerDevices { .. } => None,
    }
}

/// Only in a sync and in a gap does the server say for certain what the
/// content of a replaced state event was.
fn only_id(replaces: &mut Option<ReplacedState>) {
    if let Some(replaced) = replaces {
        replaced.content = None;
    }
}

/// The room an alert is about.
fn alert_room(alert: &KeyRuleAlert) -> &RoomId {
    match alert {
        KeyRuleAlert::CreatorDevice { room_id, .. }
        | KeyRuleAlert::OutsideCommunity { room_id, .. }
        | KeyRuleAlert::ExtraMember { room_id, .. }
        | KeyRuleAlert::PeerKeyChanged { room_id, .. } => room_id,
    }
}

/// A clock that moves on a millisecond each time it is read.
#[derive(Default)]
struct TickingClock(ManualClock);

#[async_trait]
impl Clock for TickingClock {
    fn now(&self) -> Timestamp {
        self.0.advance(Duration::from_millis(1));
        self.0.now()
    }

    async fn sleep(&self, duration: Duration) {
        self.0.sleep(duration).await;
    }
}

/// The harness that runs the Matrix conformance suite against
/// [`FakeMatrix`].
pub struct FakeMatrixHarness {
    server: FakeMatrix,
    clock: Arc<TickingClock>,
    next: AtomicU64,
}

impl FakeMatrixHarness {
    /// A harness with a fresh server, whose clock moves on a millisecond
    /// with every event, so that events have distinct times as on a real
    /// server.
    pub fn new() -> Self {
        let clock = Arc::new(TickingClock::default());
        Self {
            server: FakeMatrix::with_clock("fake.usir.test", clock.clone()),
            clock,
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

fn target(account: &conformance::TestAccount) -> DeviceTarget {
    DeviceTarget {
        user_id: account.user_id.clone(),
        device_id: account.device_id(),
    }
}

#[async_trait]
impl conformance::MatrixHarness for FakeMatrixHarness {
    async fn new_account(&self) -> conformance::TestAccount {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let client = self.server.logged_in_client(&format!("user{n}")).await;
        conformance::TestAccount::new(Arc::new(client))
    }

    async fn new_device(&self, account: &conformance::TestAccount) -> conformance::TestAccount {
        let localpart = account
            .user_id
            .as_str()
            .strip_prefix('@')
            .and_then(|rest| rest.split(':').next())
            .expect("a user ID");
        let client = self.server.logged_in_client(localpart).await;
        conformance::TestAccount::new(Arc::new(client))
    }

    async fn reopen(&self, account: conformance::TestAccount) -> conformance::TestAccount {
        let session = account.matrix.session().expect("the test account is logged in");
        let client = self.server.client();
        client.restore_session(session).await.expect("restore the session");
        conformance::TestAccount::new(Arc::new(client))
    }

    async fn mend(&self, account: conformance::TestAccount) -> conformance::TestAccount {
        let session = account.matrix.session().expect("the test account is logged in");
        let client = self.server.mended_client();
        client.restore_session(session).await.expect("restore the session");
        conformance::TestAccount::new(Arc::new(client))
    }

    async fn account_data(&self, account: &conformance::TestAccount, event_type: &str) -> Option<Value> {
        self.server.account_data(&account.user_id, event_type)
    }

    async fn put_account_data(&self, account: &conformance::TestAccount, event_type: &str, content: Value) {
        self.server
            .set_account_data(&account.user_id, event_type, Some(content))
            .expect("the account exists");
    }

    async fn switch_push_rule_off(&self, account: &conformance::TestAccount, kind: PushRuleKind, id: &str) {
        let found = self.server.switch_push_rule_off(&account.user_id, kind, id);
        assert!(found, "the account has the push rule");
    }

    async fn write_secret(
        &self,
        account: &conformance::TestAccount,
        key_id: &str,
        recovery: &RecoverySecret,
        name: &str,
        text: &str,
    ) {
        self.server
            .write_secret(&account.user_id, key_id, recovery, name, text)
            .expect("the secret opens the key");
    }

    async fn key_backup(
        &self,
        account: &conformance::TestAccount,
        version: Option<&str>,
    ) -> Option<conformance::KeyBackupVersion> {
        self.server.key_backup(&account.user_id, version)
    }

    async fn delete_key_backup(&self, account: &conformance::TestAccount, version: &str) {
        self.server
            .delete_key_backup(&account.user_id, version)
            .expect("the version exists");
    }

    async fn session_of(&self, account: &conformance::TestAccount, room: &RoomId, event: &EventId) -> String {
        let server = self.server.lock();
        let found = server.megolm_of(&account.user_id, room, event);
        let (room, megolm) = found.expect("an encrypted event that the account sees");
        room.sessions[megolm.session].id()
    }

    async fn opens(
        &self,
        account: &conformance::TestAccount,
        room: &RoomId,
        event: &EventId,
        key: &SecretBytes,
    ) -> bool {
        let server = self.server.lock();
        let found = server.megolm_of(&account.user_id, room, event);
        let (room, megolm) = found.expect("an encrypted event that the account sees");
        room.sessions[megolm.session].message_key(megolm.index) == *key
    }

    async fn add_key_backup(&self, account: &conformance::TestAccount) -> String {
        self.server
            .add_key_backup(&account.user_id)
            .expect("the account exists")
    }

    async fn swap_backup_key(&self, account: &conformance::TestAccount, version: &str) {
        self.server
            .swap_backup_key(&account.user_id, version)
            .expect("the version exists");
    }

    async fn send_plain_to_device(
        &self,
        sender: &conformance::TestAccount,
        receiver: &conformance::TestAccount,
        event_type: &str,
        content: Value,
    ) {
        self.server
            .send_plain_to_device(&sender.user_id, &receiver.user_id, None, event_type, content)
            .expect("the receiver exists");
    }

    async fn forge_to_device(
        &self,
        claimed: &conformance::TestAccount,
        receiver: &conformance::TestAccount,
        event_type: &str,
        content: Value,
    ) {
        self.server
            .forge_to_device(&target(claimed), &target(receiver), event_type, content)
            .expect("the receiver exists");
    }

    async fn forge_message(
        &self,
        claimed: &conformance::TestAccount,
        _receiver: &conformance::TestAccount,
        room: &RoomId,
        content: Value,
    ) -> EventId {
        self.server
            .forge_message(room, &target(claimed), "m.room.message", content)
            .expect("an encrypted room")
    }

    async fn replay_message(&self, _sender: &conformance::TestAccount, room: &RoomId, event: &EventId) -> EventId {
        self.server.replay_message(room, event).expect("the message exists")
    }

    async fn delete_room(&self, _member: &conformance::TestAccount, room: &RoomId) {
        self.server.delete_room(room).expect("the room exists");
    }

    async fn refused_gap(&self) -> TimelineGap {
        let refused = u64::MAX;
        Gap {
            refused,
            first: 0,
            end: 1,
            late: Vec::new(),
        }
        .to_text()
    }

    async fn new_reauth_account(&self) -> conformance::TestAccount {
        self.new_account().await
    }

    async fn new_deceivable_account(&self) -> conformance::TestAccount {
        self.new_account().await
    }

    async fn shown_identity(&self, account: &conformance::TestAccount) -> Value {
        let master_key = self.server.shown_identity(&account.user_id);
        json!(master_key.expect("the account has cross-signing").as_str())
    }

    async fn show_identity(&self, account: &conformance::TestAccount, identity: &Value) {
        let master_key = MasterKey::new(identity.as_str().expect("an answer of shown_identity"));
        self.server
            .show_identity(&account.user_id, &master_key)
            .expect("the account exists");
    }

    async fn show_creation(&self, _account: &conformance::TestAccount, room: &RoomId, creator: &UserId) {
        let content = json!({ "room_version": PROVABLE_VERSION });
        self.server
            .show_creation(room, creator, content)
            .expect("the room exists");
    }

    fn pass(&self, duration: Duration) {
        self.clock.0.advance(duration);
    }

    async fn reauth_credential(&self, account: &conformance::TestAccount, uia_session: &str) -> ReauthCredential {
        self.server
            .reauth_credential(&account.user_id, uia_session)
            .expect("a UIA session of the account")
    }
}

#[cfg(test)]
mod tests;
