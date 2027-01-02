// SPDX-License-Identifier: AGPL-3.0-only

//! One direct chat as the archive keeps it, and the decisions about it that
//! need no I/O.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use usir_types::archive::{ConversationKind, ConversationRecord, MessageRecord};
use usir_types::identity::{self, ChainEnd, ContactAction, DeclarationStatus, IdentityCheck, IdentityVerdict};
use usir_types::matrix::{KeyRule, Member, Membership, TimelineGap};
use usir_types::{
    CommunityRef, ConversationId, DeviceId, DeviceKey, MasterKey, MessageId, Result, RoomId, Timestamp, UserId,
    UsirError,
};

use crate::delivery::DeliveryConfig;
use crate::events::{Note, PeerRecord, Policy};

/// The version of [`Chat`] in the archive.
const VERSION: u32 = 1;

/// How many other accounts a chat remembers. A server can add any number.
const MAX_OTHERS: usize = 20;

/// How many characters of the name of such an account a chat has: as many as
/// Synapse takes for a display name.
const MAX_NAME_CHARS: usize = 256;

/// How many messages that came late a chat notes ([`Chat::came_late`]). A
/// peer can send any number.
const LATE_KEPT: usize = 100;

/// Stands for the peer of a chat while nobody can tell which account that is
/// ([`ChatAlert::PeerChoiceNeeded`]). No account has this ID.
pub(crate) fn nobody() -> UserId {
    UserId::new("")
}

/// Where a direct chat stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatState {
    /// This account sent the request; the peer has not answered.
    Requested,
    /// The peer sent a request that this account has not answered.
    Incoming,
    /// Both accounts are in the chat.
    Active,
    /// The peer declined this account's request.
    Declined,
    /// The peer left the chat after it was active.
    PeerLeft,
}

impl ChatState {
    /// Whether a new request to the same peer would be one too many.
    pub fn is_waiting_or_active(self) -> bool {
        matches!(self, Self::Requested | Self::Incoming | Self::Active)
    }

    /// Whether the user wants to hear from the peer: asked it, or accepted
    /// its request.
    pub(crate) fn is_wanted(self) -> bool {
        matches!(self, Self::Requested | Self::Active)
    }
}

/// The request that started a direct chat, while it waits or after it was
/// declined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatRequest {
    /// The note, if there is one. It becomes the first message of the chat
    /// once the request is accepted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    /// The community through whose member list the requester found the
    /// other account. On an incoming request only when this phone made sure
    /// that both are in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<CommunityRef>,
    /// When this phone sent or got it.
    pub at: Timestamp,
}

/// Something about the safety of a direct chat that the user should see.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatAlert {
    /// The room has another account besides the two.
    ExtraAccount,
    /// The peer's identity changed: nothing is sent until the user confirms
    /// the new one.
    IdentityChanged,
    /// The peer is changing its identity: its declaration still names its
    /// former master key. Nothing is sent meanwhile. It takes the peer's app
    /// seconds; a minute later this phone looks again.
    IdentityUpdating,
    /// The peer's identity fails its check, or it is a key identity that
    /// declares none: nothing is sent until the user verified the peer in
    /// person.
    IdentityRefused,
    /// This phone found the chat on the server, without a record of the peer
    /// that it can read, and more than one account can be the peer. Nothing
    /// is sent until the user says which one it is
    /// ([`Engine::choose_peer`](crate::engine::Engine::choose_peer)).
    PeerChoiceNeeded,
    /// This phone found the chat on the server, without a record of the peer
    /// that it can read: who the peer is, and which identity it has, only the
    /// server says. Nothing is sent until the user confirms the peer.
    PeerUnconfirmed,
}

/// What this phone knows of the room of a chat that the account's own server
/// has lost.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RoomLost {
    /// Since when the peer's server does not answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unanswered: Option<Timestamp>,
}

/// Whom this phone takes for the peer: only the devices that `master_key`
/// vouches for get room keys, requests and signals.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Registration {
    pub master_key: MasterKey,
    /// For a key identity, the end of the rotation chain and the time of the
    /// declaration that were accepted with the master key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared: Option<(ChainEnd, i64)>,
    /// The user met the peer, or confirmed this identity when asked about
    /// it. Without that it is only what a server showed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirmed: bool,
    /// When the user did; otherwise when this account first saw it.
    pub updated: Timestamp,
}

impl Registration {
    /// Registers the identity that `check` found; `None` when the account
    /// has none.
    pub fn from_check(check: &IdentityCheck, now: Timestamp) -> Option<Self> {
        Some(Self {
            master_key: check.master_key.clone()?,
            declared: accepted_declaration(check),
            confirmed: check.verified,
            updated: now,
        })
    }

    /// The one of two registrations of the same account that counts, as
    /// after the import of a backup.
    ///
    /// What the user confirmed counts for more than what a server showed. Of
    /// two that the user confirmed it is the later one. Of two others it is
    /// the one seen first: when the peer has another identity now, the user
    /// is asked, whether the backup or this phone saw it first.
    pub fn or(self, other: Self) -> Self {
        let declared = |registration: &Self| registration.declared.as_ref().map(|(_, ts)| *ts);
        let weight = |registration: &Self| {
            let at = registration.updated.as_millis();
            let time = if registration.confirmed {
                at
            } else {
                at.saturating_neg()
            };
            (registration.confirmed, time)
        };
        let (mut more, less) = if weight(&other) > weight(&self) {
            (other, self)
        } else {
            (self, other)
        };
        if more.master_key == less.master_key && declared(&more) < declared(&less) {
            more.declared = less.declared;
        }
        more
    }
}

/// The declaration that `check` found, when it is the accepted one or the
/// first one seen.
pub(crate) fn accepted_declaration(check: &IdentityCheck) -> Option<(ChainEnd, i64)> {
    match (&check.key_identity.as_ref()?.declaration, check.verdict()) {
        (DeclarationStatus::Valid { presented, ts, .. }, IdentityVerdict::NoObjection) => {
            Some((presented.clone(), *ts))
        }
        _ => None,
    }
}

/// What the last check of the peer's identity allows
/// ([`IdentityCheck::action`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Standing {
    /// Go on.
    #[default]
    Proceed,
    /// Ask the user first.
    Ask,
    /// Stop for now ([`is_updating`]).
    Updating,
    /// Stop; only verifying the peer in person ends it.
    Refuse,
}

impl Standing {
    /// The standing of an account of which this phone has `registered`.
    /// `overdue` when an earlier check already found that the account
    /// [`is_updating`], long enough ago.
    pub fn of(check: &IdentityCheck, registered: identity::Registration<'_>, overdue: bool) -> Self {
        match check.action(registered) {
            ContactAction::Proceed => Self::Proceed,
            ContactAction::Ask => Self::Ask,
            ContactAction::Refuse if is_updating(check) && !overdue => Self::Updating,
            ContactAction::Refuse => Self::Refuse,
        }
    }
}

/// Whether the declaration of the account names another master key than the
/// one it uses. Every change of an encryption identity goes through this
/// state for a few seconds, so it is a warning only when it lasts
/// (`identity.md`, "核对的结论").
pub(crate) fn is_updating(check: &IdentityCheck) -> bool {
    let declaration = check.key_identity.as_ref().map(|key| &key.declaration);
    matches!(declaration, Some(DeclarationStatus::Invalid { reason }) if reason == "master_key_mismatch")
}

/// What the members of the room say about a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    /// Nothing new.
    None,
    /// The peer accepted, or came back.
    Joined,
    /// The peer declined the request.
    Declined,
    /// The chat is over: the peer left, or the server says this account did.
    Left,
    /// The request is gone: this account is not invited any more, or the peer
    /// left.
    Withdrawn,
    /// The peer left, and this account may already be in the room.
    Deserted,
}

/// Settings that a device told in the peer's name. It can be a new phone of
/// the peer's or one that a server made up. Until this phone has looked for
/// it, they only make it more careful: nothing goes through the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Told {
    pub by: DeviceKey,
    pub policy: Policy,
}

/// The watch (`org.usir.p2p.watch`) that this phone sent last: the peer's
/// says when its app opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Watch {
    /// The phone of this account that sent it. The answer goes there.
    pub from: DeviceId,
    /// The phone of the peer that has it.
    pub phone: DeviceKey,
    pub at: Timestamp,
}

/// An account in the room of a chat that does not belong there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherAccount {
    /// The account.
    pub user_id: UserId,
    /// The name that it gave itself in the room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// The phone of the peer that sent this one a watch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Watcher {
    pub phone: DeviceKey,
    /// The watch expires. Until then the phone hears each time that the app
    /// opens.
    pub until: Timestamp,
    /// It heard that the app is open now.
    #[serde(skip)]
    pub answered: bool,
}

/// The time before a chat came to this phone, or before the account came back
/// to it. What the two wrote then does not come from their phones: the server
/// has the messages of the last days, and the key backup of the account most
/// of the keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Past {
    /// When it came, by the clock of the server.
    pub until: Timestamp,
    /// The last message that the user had seen by then, as a backup says that
    /// ended before it brought all up to that one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_to: Option<Place>,
    /// This phone could not open all of it. The key may still come.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lacks_keys: bool,
}

impl Past {
    /// The one of a chat that comes `now`.
    pub fn before(now: Timestamp) -> Self {
        Self {
            until: now,
            read_to: None,
            lacks_keys: false,
        }
    }

    /// Whether the server, on which it is `now`, can still have something of
    /// that time. As long as it has not said what time it is, it can.
    pub fn is_on_server(&self, now: Option<Timestamp>, config: &DeliveryConfig) -> bool {
        let last = self.until.saturating_add(config.server_retention);
        now.is_none_or(|now| now <= last)
    }

    /// Whether a message is of that time that came to the server `at`.
    pub fn covers(&self, at: Timestamp, config: &DeliveryConfig) -> bool {
        at <= self.until.saturating_add(config.max_clock_lead)
    }
}

/// A place among the messages of a chat. Those of the same time are in the
/// order of their IDs.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub(crate) struct Place {
    pub at: Timestamp,
    pub id: MessageId,
}

impl Place {
    /// Where the archive has `message`.
    pub fn of(message: &MessageRecord) -> Self {
        Self {
            at: message.timestamp,
            id: message.id.clone(),
        }
    }
}

fn is_zero<N: Default + PartialEq>(number: &N) -> bool {
    *number == N::default()
}

/// A direct chat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Chat {
    v: u32,
    pub room_id: RoomId,
    /// [`nobody`] while the user has to say which of the [`Chat::others`] it
    /// is.
    pub peer: UserId,
    pub state: ChatState,
    /// This phone saw that the account that started the chat created the
    /// room. From then on the room is this chat's, whatever the server says.
    pub room_checked: bool,
    /// The name this phone knew the peer by before the chat: the app gave it
    /// with the request, or the sender of the request has it in the community
    /// that the request names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The peer's name in the room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<ChatRequest>,
    /// `None` when the user had the chat before this phone, and what was
    /// registered then is lost. Until the user confirms the peer the chat has
    /// no [`Standing::Proceed`], and nothing goes out in it or comes in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registration: Option<Registration>,
    /// The last word on the peer's identity ([`Chat::stands`]).
    #[serde(default)]
    pub standing: Standing,
    /// Since when the user is asked about it ([`Standing::Ask`]), as the app
    /// shows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asks_since: Option<Timestamp>,
    /// When the peer's identity was last checked against the registration;
    /// [`Timestamp::UNIX_EPOCH`] for never.
    pub checked: Timestamp,
    /// Since when this phone sees that the peer is changing its identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updating: Option<Timestamp>,
    /// The accounts in the room that do not belong there, in the order of
    /// their IDs and no more than [`MAX_OTHERS`]; or, while there is no
    /// [`Chat::peer`], those that can be the peer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<OtherAccount>,
    /// The server of this account ended the chat, or the request: its
    /// operator has blocked the server of the peer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub server_blocked: bool,
    /// The peer's devices that have the request, or for an incoming one the
    /// device that sent it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub requested: BTreeSet<DeviceKey>,
    /// The device of this account that sent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_from: Option<DeviceId>,
    /// The server of this account has lost the room. Until the account is back
    /// in there, nothing goes through it. This stays when the chat is over for
    /// that reason.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room_lost: Option<RoomLost>,
    /// When this phone last looked for devices of the peer that lack the
    /// request; `None` when it has to look now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked: Option<Timestamp>,
    /// The user accepted the incoming request on this phone, and joining the
    /// room is under way. The server's word that this account joined never
    /// stands in for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accepted: bool,
    /// Joining it failed, as the user has heard, and may have gone through all
    /// the same: no answer came. The request still waits for the user.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub may_be_in: bool,
    /// The peer record on the server is older than the registration.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub record_due: bool,
    /// The chat came with a backup, and this phone has not compared it with
    /// the peer record yet: the user may have confirmed the peer again since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub record_unread: bool,
    /// The next record also takes the place of one that another record key
    /// sealed. Only since this phone has the key that it has: one of another
    /// phone may be sealed with a later one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reseal: bool,
    /// This phone found the chat on the server, and lacks what was in it
    /// before, but for the last days. A backup that comes later brings that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_found: bool,
    /// The time before the chat came to this phone, if it did not start here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub past: Option<Past>,
    /// This chat's own choice for "never through the server"; `None` follows
    /// the default of all chats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub never_server: Option<bool>,
    /// The same for "hide IP". All chats with the same peer have the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_ip: Option<bool>,
    /// The delivery settings of this side, by its own choices and the
    /// defaults.
    pub policy: Policy,
    /// The peer does not have them yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub policy_due: bool,
    /// The device of the peer that got them last. They are due again once
    /// the chat sends to another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_at: Option<DeviceKey>,
    /// The peer's delivery settings, once it told them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer_policy: Option<Policy>,
    /// Later ones, from a device that this phone cannot place yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub told: Option<Told>,
    /// This phone asked the peer's to say when its app opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<Watch>,
    /// The peer's asked this phone the same, and has no answer yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watcher: Option<Watcher>,
    /// How many replacements of this account's key the peer's phone was told
    /// of, or knew of when it got the request.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rotations_told: u32,
    /// What the server has of the room's timeline and this phone does not,
    /// the latest part last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<TimelineGap>,
    /// When the user last asked the peer to come online.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nudged: Vec<Timestamp>,
    /// The last message that the user has seen, on this phone or on one
    /// before it. What the peer wrote behind it is unread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_to: Option<Place>,
    /// Messages in front of that one which came later, so that they are
    /// unread, too, and where they are: the peer's phone had no network, or
    /// its clock is behind.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub came_late: BTreeMap<MessageId, Timestamp>,
    /// How large the files are together that came without the user having
    /// asked for them, since the user last looked at the chat.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub unasked: u64,
    pub last_activity: Timestamp,
}

impl Chat {
    /// A chat that starts with `request`: this account's own
    /// ([`ChatState::Requested`]) or the peer's ([`ChatState::Incoming`]).
    pub fn new(
        room_id: RoomId,
        peer: UserId,
        state: ChatState,
        registration: Option<Registration>,
        request: ChatRequest,
        policy: Policy,
    ) -> Self {
        let standing = match registration {
            Some(_) => Standing::Proceed,
            None => Standing::Ask,
        };
        Self {
            v: VERSION,
            room_id,
            peer,
            state,
            // A request shows only once this is known.
            room_checked: state == ChatState::Incoming,
            name: None,
            display_name: None,
            checked: request.at,
            updating: None,
            last_activity: request.at,
            request: Some(request),
            registration,
            standing,
            asks_since: None,
            others: Vec::new(),
            server_blocked: false,
            requested: BTreeSet::new(),
            requested_from: None,
            room_lost: None,
            looked: None,
            accepted: false,
            may_be_in: false,
            record_due: false,
            record_unread: false,
            reseal: false,
            is_found: false,
            past: None,
            never_server: None,
            hide_ip: None,
            policy,
            policy_due: false,
            policy_at: None,
            peer_policy: None,
            told: None,
            watch: None,
            watcher: None,
            rotations_told: 0,
            gaps: Vec::new(),
            nudged: Vec::new(),
            read_to: None,
            came_late: BTreeMap::new(),
            unasked: 0,
        }
    }

    /// A chat that the user had before this phone, as the server has it. The
    /// last thing in it was `at` that time.
    pub fn found(
        room_id: RoomId,
        peer: UserId,
        state: ChatState,
        registration: Option<Registration>,
        at: Timestamp,
        policy: Policy,
    ) -> Self {
        let request = ChatRequest {
            note: None,
            source: None,
            at,
        };
        let is_lost = registration.is_none();
        let mut chat = Self::new(room_id, peer, state, registration, request, policy);
        chat.stand_at(state);
        chat.room_checked = true;
        chat.checked = Timestamp::UNIX_EPOCH;
        chat.reseal = is_lost;
        chat.is_found = true;
        chat
    }

    /// The user has seen the messages up to `place`. Gives whether some of
    /// them were new.
    pub fn read_up_to(&mut self, place: Place) -> bool {
        let count = self.came_late.len();
        self.came_late.retain(|late, at| (*at, late) > (place.at, &place.id));
        let is_further = self.read_to.as_ref() < Some(&place);
        if is_further {
            self.read_to = Some(place);
        }
        is_further || self.came_late.len() < count
    }

    /// Whether the user has seen the message at `place`.
    pub fn has_read(&self, place: &Place) -> bool {
        self.read_to.as_ref() >= Some(place) && !self.came_late.contains_key(&place.id)
    }

    /// A message came to `place`, which is unread.
    pub fn note_unread(&mut self, place: Place) {
        if self.read_to.as_ref() >= Some(&place) && self.came_late.len() < LATE_KEPT {
            self.came_late.insert(place.id, place.at);
        }
    }

    /// There is nothing to read at `place` any more. Gives whether there was
    /// something unread.
    pub fn note_gone(&mut self, place: &Place) -> bool {
        let was_unread = !self.has_read(place);
        self.came_late.remove(&place.id);
        was_unread
    }

    /// The members of the room say that a chat from before this phone is in
    /// `state`. The note of a request that still waits is lost.
    pub fn stand_at(&mut self, state: ChatState) {
        self.state = state;
        self.request = (state == ChatState::Requested).then_some(ChatRequest {
            note: None,
            source: None,
            at: self.last_activity,
        });
    }

    /// The conversation of the direct chat in `room_id`.
    pub fn id_of(room_id: &RoomId) -> ConversationId {
        ConversationId::of_direct_chat(room_id)
    }

    /// The conversation.
    pub fn id(&self) -> ConversationId {
        Self::id_of(&self.room_id)
    }

    /// The archive record.
    pub fn to_record(&self) -> ConversationRecord {
        ConversationRecord {
            id: self.id(),
            kind: ConversationKind::Direct,
            room_id: Some(self.room_id.clone()),
            last_activity: self.last_activity,
            data: serde_json::to_value(self).expect("the chat serializes"),
        }
    }

    /// The chat in an archive record; `None` for one of another kind or one
    /// that a later version of the app wrote.
    pub fn from_record(record: &ConversationRecord) -> Option<Self> {
        if record.kind != ConversationKind::Direct {
            return None;
        }
        let chat: Self = serde_json::from_value(record.data.clone()).ok()?;
        (chat.v == VERSION && chat.id() == record.id).then_some(chat)
    }

    /// Whether anybody knows which account the peer is.
    pub fn has_peer(&self) -> bool {
        self.peer != nobody()
    }

    /// The registered identity of the peer.
    pub fn master_key(&self) -> Option<&MasterKey> {
        self.registration.as_ref().map(|registration| &registration.master_key)
    }

    /// The registration, for a check of the peer's identity.
    pub fn registered(&self) -> identity::Registration<'_> {
        self.master_key()
            .map_or(identity::Registration::Lost, identity::Registration::Key)
    }

    /// The rule for the room keys of the chat: they are for the registered
    /// peer alone.
    pub fn key_rule(&self) -> Option<KeyRule> {
        let master_key = self.master_key()?.clone();
        let peer = self.peer.clone();
        Some(KeyRule::Direct { peer, master_key })
    }

    /// Whether one of the two hides its address from the other, as far as
    /// this phone knows.
    pub fn hides_ip(&self) -> bool {
        let told = self.told.as_ref().map(|told| &told.policy);
        let policies = [Some(&self.policy), self.peer_policy.as_ref(), told];
        policies.into_iter().flatten().any(|policy| policy.hide_ip)
    }

    /// The peer record that the registration gives.
    pub fn peer_record(&self) -> Option<PeerRecord> {
        let registration = self.registration.as_ref()?;
        Some(PeerRecord::new(self.room_id.clone(), self.peer.clone(), registration))
    }

    /// Whether the peer record on the server may say what this phone does not
    /// know.
    pub fn waits_for_record(&self) -> bool {
        self.state != ChatState::Incoming && (self.registration.is_none() || self.record_unread)
    }

    /// Goes by `registration` from now on. Gives whether that is another
    /// identity than before.
    pub fn go_by(&mut self, registration: Registration) -> bool {
        let is_new = self.master_key().is_some_and(|key| *key != registration.master_key);
        if is_new {
            // The devices of the other identity do not count, and the last
            // check says nothing about this one.
            self.requested.clear();
            self.checked = Timestamp::UNIX_EPOCH;
        }
        self.registration = Some(registration);
        // Until now no request went out.
        self.looked = None;
        self.record_due = self.state != ChatState::Incoming;
        is_new
    }

    /// Everything in here that says when something was, by the clock of this
    /// phone.
    pub fn times(&mut self) -> impl Iterator<Item = &mut Timestamp> {
        let lost = self.room_lost.as_mut().and_then(|lost| lost.unanswered.as_mut());
        let times = [
            self.request.as_mut().map(|request| &mut request.at),
            Some(&mut self.checked),
            self.updating.as_mut(),
            self.looked.as_mut(),
            self.watch.as_mut().map(|watch| &mut watch.at),
            lost,
            Some(&mut self.last_activity),
        ];
        times.into_iter().flatten()
    }

    /// The peer's identity stands at `standing` since `at`.
    pub fn stands(&mut self, standing: Standing, at: Timestamp) {
        self.asks_since = (standing == Standing::Ask).then_some(at);
        self.standing = standing;
    }

    /// Whether both this and what a backup has of the same chat know the
    /// peer, and it is not the same.
    pub fn is_with_another(&self, theirs: &Self) -> bool {
        let both_know = self.registration.is_some() && theirs.registration.is_some();
        both_know && self.peer != theirs.peer
    }

    /// Takes in what a backup has of the same chat. What this phone has
    /// stays, but for how far the chat came: a request may still wait here
    /// whose answer the other phone got. Whether the server has the room, this
    /// phone knows better.
    ///
    /// When this phone only found the chat on the server, the backup knows
    /// better how far it came and what the request said. What changed since,
    /// the members of the room say again at the next start.
    pub fn take_in(&mut self, theirs: Self) {
        let stage = |state| match state {
            ChatState::Requested | ChatState::Incoming => 0,
            ChatState::Declined => 1,
            ChatState::Active | ChatState::PeerLeft => 2,
        };
        let is_new = self.is_found && !theirs.is_found;
        if is_new || stage(self.state) < stage(theirs.state) {
            // There is a peer record only of what the user accepted.
            self.accepted = theirs.state == ChatState::Incoming && self.registration.is_some();
            self.state = theirs.state;
            self.server_blocked = theirs.server_blocked;
            self.request = theirs.request;
            self.requested = theirs.requested;
            self.requested_from = theirs.requested_from;
            self.looked = theirs.looked;
        }
        self.is_found &= theirs.is_found;
        self.room_checked |= theirs.room_checked;
        self.record_due |= theirs.record_due;
        if let Some(registration) = theirs.registration {
            match self.registration.clone() {
                Some(ours) => {
                    let counts = ours.or(registration);
                    if self.registration.as_ref() != Some(&counts) {
                        self.go_by(counts);
                    }
                }
                // The backup knows whom this phone had to ask for.
                None => {
                    (self.peer, self.others) = (theirs.peer, theirs.others);
                    (self.standing, self.asks_since) = (theirs.standing, theirs.asks_since);
                    self.go_by(registration);
                }
            }
        }
        self.name = self.name.take().or(theirs.name);
        self.display_name = self.display_name.take().or(theirs.display_name);
        // Without a choice of its own the chat follows the default of this
        // phone, and an old choice against that lifts nothing.
        let strict = |choice: Option<bool>| choice.filter(|on| is_new || *on);
        self.never_server = self.never_server.or(strict(theirs.never_server));
        self.hide_ip = self.hide_ip.or(strict(theirs.hide_ip));
        if self.policy.clock < theirs.policy.clock {
            // That is what the peer goes by, until it hears of a later one.
            self.policy = theirs.policy;
            self.policy_due = theirs.policy_due;
            self.policy_at = theirs.policy_at;
        }
        let told = |policy: &Option<Policy>| policy.as_ref().map(|policy| policy.clock);
        if told(&self.peer_policy) < told(&theirs.peer_policy) {
            self.peer_policy = theirs.peer_policy;
        }
        if let Some(past) = &mut self.past {
            past.read_to = past.read_to.take().max(theirs.read_to.clone());
        }
        self.read_to = self.read_to.take().max(theirs.read_to);
        self.came_late.extend(theirs.came_late);
        self.last_activity = self.last_activity.max(theirs.last_activity);
    }

    /// What `members` of the room mean for the chat, seen by `me`.
    ///
    /// The server makes the member list. What it says of the peer only ends
    /// a wait or the chat; that this account is in the room never accepts a
    /// request, which only the user does.
    pub fn change(&self, me: &UserId, members: &[Member]) -> Change {
        let joined = |user: &UserId| membership(members, user) == Some(Membership::Join);
        let (me_gone, peer_gone) = (has_left(me, members), has_left(&self.peer, members));
        match self.state {
            ChatState::Incoming if me_gone => Change::Withdrawn,
            ChatState::Incoming if peer_gone && (self.accepted || joined(me)) => Change::Deserted,
            // Turning the invitation down would show the server of the peer
            // that this phone is online.
            ChatState::Incoming if peer_gone => Change::Withdrawn,
            ChatState::Requested if me_gone || peer_gone => Change::Declined,
            ChatState::Requested if joined(&self.peer) => Change::Joined,
            ChatState::Active if me_gone || peer_gone => Change::Left,
            // For this phone a request is over that the server has lost,
            // which the peer may have accepted.
            ChatState::Declined | ChatState::PeerLeft if joined(me) && joined(&self.peer) => Change::Joined,
            _ => Change::None,
        }
    }

    /// The alerts, in their order.
    pub fn alerts(&self) -> Vec<ChatAlert> {
        if !self.has_peer() {
            return vec![ChatAlert::PeerChoiceNeeded];
        }
        let identity = match self.standing {
            // Nothing goes to somebody who is gone, and an account that was
            // deleted cannot prove its identity any more. Should the chat go
            // on, this phone says it then. What the user can answer it asks
            // all the same: messages may wait for that.
            Standing::Updating | Standing::Refuse if self.is_over() => None,
            Standing::Proceed => None,
            Standing::Ask if self.registration.is_none() => Some(ChatAlert::PeerUnconfirmed),
            Standing::Ask => Some(ChatAlert::IdentityChanged),
            Standing::Updating => Some(ChatAlert::IdentityUpdating),
            Standing::Refuse => Some(ChatAlert::IdentityRefused),
        };
        let extra = (!self.others.is_empty()).then_some(ChatAlert::ExtraAccount);
        extra.into_iter().chain(identity).collect()
    }

    /// Whether the peer declined or left.
    pub fn is_over(&self) -> bool {
        matches!(self.state, ChatState::Declined | ChatState::PeerLeft)
    }

    /// Whether the peer's phone may have the messages of the chat. It deletes
    /// them when the peer leaves, but not when a server loses the room.
    pub fn is_with_peer(&self) -> bool {
        match self.state {
            ChatState::Active => true,
            ChatState::PeerLeft => self.room_lost.is_some(),
            ChatState::Requested | ChatState::Incoming | ChatState::Declined => false,
        }
    }

    /// Whether both are in the chat, and the peer is still who it was.
    pub fn is_open(&self) -> bool {
        self.state == ChatState::Active && self.standing == Standing::Proceed
    }

    /// Fails with `USIR_CHAT_WRONG_STATE` unless the chat is in `state`.
    pub fn require(&self, state: ChatState) -> Result<()> {
        if self.state == state {
            Ok(())
        } else {
            Err(wrong_state())
        }
    }
}

/// The first of those who are in a room with these members besides `both`, or
/// invited to it.
pub(crate) fn others(members: &[Member], both: [&UserId; 2]) -> Vec<OtherAccount> {
    let is_other = |member: &&Member| member.membership.is_active() && !both.contains(&&member.user_id);
    first_of(members.iter().filter(is_other).collect())
}

/// Who can be the peer of a chat that `me` started in a room with these
/// members: whoever is or was in it, or invited to it. A server that adds an
/// account can also have the peer leave.
pub(crate) fn candidates(members: &[Member], me: &UserId) -> Vec<OtherAccount> {
    let can_be = |member: &&Member| member.membership != Membership::Knock && member.user_id != *me;
    first_of(members.iter().filter(can_be).collect())
}

/// The first [`MAX_OTHERS`] of `members`, those who left last.
fn first_of(mut members: Vec<&Member>) -> Vec<OtherAccount> {
    let name = |name: &String| name.chars().take(MAX_NAME_CHARS).collect();
    members.sort_by_key(|member| (!member.membership.is_active(), &member.user_id));
    let first = members.into_iter().take(MAX_OTHERS).map(|member| OtherAccount {
        user_id: member.user_id.clone(),
        name: member.display_name.as_ref().map(name),
    });
    first.collect()
}

/// Where a chat stands whose peer is one of these accounts, by what they are
/// in its room. `own` when this account started it.
pub(crate) fn state_by<'a>(peers: impl Iterator<Item = &'a Member> + Clone, own: bool) -> ChatState {
    let has = |membership| peers.clone().any(|peer| peer.membership == membership);
    if has(Membership::Join) {
        ChatState::Active
    } else if own && has(Membership::Invite) {
        ChatState::Requested
    } else {
        ChatState::PeerLeft
    }
}

pub(crate) fn membership(members: &[Member], user: &UserId) -> Option<Membership> {
    members.iter().find(|m| m.user_id == *user).map(|m| m.membership)
}

/// Whether `user` was in the room of `members`, or invited to it, and is not
/// any more.
pub(crate) fn has_left(user: &UserId, members: &[Member]) -> bool {
    matches!(membership(members, user), Some(Membership::Leave | Membership::Ban))
}

pub(crate) fn wrong_state() -> UsirError {
    UsirError::new(
        usir_types::ErrorKind::Conflict,
        crate::codes::WRONG_STATE,
        "the chat is not in the state the call needs",
    )
}

#[cfg(test)]
mod tests {
    use usir_types::identity::IdentityPublicKey;

    use super::*;

    #[test]
    fn a_chat_remembers_some_of_those_who_do_not_belong_there() {
        let (me, peer) = (UserId::new("@me:hs1.usir.test"), UserId::new("@peer:hs1.usir.test"));
        let other = |number: usize| UserId::new(format!("@other{number:02}:hs2.usir.test"));
        let member = |user_id, membership, name: Option<&str>| Member {
            user_id,
            membership,
            display_name: name.map(str::to_owned),
        };
        let both = [
            member(me.clone(), Membership::Join, None),
            member(peer.clone(), Membership::Invite, None),
        ];
        assert_eq!(others(&both, [&me, &peer]), []);

        let mut members = both.to_vec();
        members.push(member(other(0), Membership::Leave, None));
        members.push(member(other(1), Membership::Ban, None));
        members.push(member(other(2), Membership::Knock, None));
        let long = "长".repeat(MAX_NAME_CHARS + 1);
        // They come in any order.
        for number in (3..30).rev() {
            let membership = [Membership::Join, Membership::Invite][number % 2];
            let name = (number > 3).then_some(&*long);
            members.push(member(other(number), membership, name));
        }
        let expected = (3..3 + MAX_OTHERS).map(|number| OtherAccount {
            user_id: other(number),
            name: (number > 3).then(|| "长".repeat(MAX_NAME_CHARS)),
        });
        assert_eq!(others(&members, [&me, &peer]), expected.collect::<Vec<_>>());
    }

    #[test]
    fn whoever_was_in_the_room_can_be_the_peer() {
        use Membership::{Ban, Invite, Join, Knock, Leave};
        let user = |name: &str| UserId::new(format!("@{name}:hs1.usir.test"));
        let member = |(name, membership): (&str, Membership)| Member {
            user_id: user(name),
            membership,
            display_name: None,
        };
        let members = [
            ("me", Join),
            ("banned", Ban),
            ("asks", Knock),
            ("gone", Leave),
            ("there", Join),
            ("invited", Invite),
        ];
        let found = candidates(&members.map(member), &user("me"));
        let found: Vec<_> = found.into_iter().map(|account| account.user_id).collect();
        assert_eq!(found, ["invited", "there", "banned", "gone"].map(user));

        // Those who are there count first when there are too many.
        let left = (0..MAX_OTHERS).map(|number| member((&format!("a{number:02}"), Leave)));
        let mut members: Vec<_> = left.collect();
        members.push(member(("there", Join)));
        let found = candidates(&members, &user("me"));
        assert_eq!((found.len(), &found[0].user_id), (MAX_OTHERS, &user("there")));
    }

    /// Who is registered `at` that time.
    fn registered(key: &str, at: i64, confirmed: bool) -> Registration {
        Registration {
            master_key: MasterKey::new(key),
            declared: None,
            confirmed,
            updated: Timestamp::from_millis(at),
        }
    }

    fn policy(clock: i64) -> Policy {
        Policy {
            never_server: false,
            hide_ip: false,
            clock: Timestamp::from_millis(clock),
        }
    }

    /// A chat with `@peer`, whose request came `at` that time.
    fn chat(state: ChatState, registration: Registration, at: i64) -> Chat {
        let request = ChatRequest {
            note: None,
            source: None,
            at: Timestamp::from_millis(at),
        };
        let (room, peer) = (RoomId::new("!room:hs1.usir.test"), UserId::new("@peer:hs1.usir.test"));
        Chat::new(room, peer, state, Some(registration), request, policy(0))
    }

    /// The same, whose registration is lost.
    fn lost(state: ChatState) -> Chat {
        let chat = chat(state, registered("key", 1, false), 1);
        let request = chat.request.expect("a request");
        Chat::new(chat.room_id, chat.peer, state, None, request, policy(0))
    }

    #[test]
    fn the_user_is_asked_who_the_peer_is_once_the_registration_is_lost() {
        use ChatAlert::{ExtraAccount, IdentityChanged, IdentityRefused, IdentityUpdating};
        use ChatAlert::{PeerChoiceNeeded, PeerUnconfirmed};
        let known = chat(ChatState::Active, registered("key", 1, false), 1);
        assert_eq!((known.standing, known.alerts()), (Standing::Proceed, vec![]));
        assert_eq!(known.registered(), identity::Registration::Key(&MasterKey::new("key")));
        let unknown = lost(ChatState::Active);
        assert_eq!(
            (unknown.standing, unknown.alerts()),
            (Standing::Ask, vec![PeerUnconfirmed])
        );
        assert_eq!(unknown.registered(), identity::Registration::Lost);
        assert_eq!(unknown.peer_record(), None);

        let another = OtherAccount {
            user_id: UserId::new("@another:hs1.usir.test"),
            name: None,
        };
        for (standing, of_known, of_unknown) in [
            (Standing::Ask, IdentityChanged, PeerUnconfirmed),
            (Standing::Updating, IdentityUpdating, IdentityUpdating),
            (Standing::Refuse, IdentityRefused, IdentityRefused),
        ] {
            for (chat, alert) in [(&known, of_known), (&unknown, of_unknown)] {
                let others = vec![another.clone()];
                let mut chat = Chat {
                    standing,
                    others,
                    ..chat.clone()
                };
                assert_eq!(chat.alerts(), [ExtraAccount, alert]);
                assert!(!chat.is_open());
                // Whoever has left gets nothing.
                for over in [ChatState::Declined, ChatState::PeerLeft] {
                    chat.state = over;
                    let asks = (standing == Standing::Ask).then_some(alert);
                    assert_eq!(
                        chat.alerts(),
                        [Some(ExtraAccount), asks].into_iter().flatten().collect::<Vec<_>>()
                    );
                }
                // Without a peer there is no identity either.
                chat.peer = nobody();
                assert_eq!(chat.alerts(), [PeerChoiceNeeded]);
            }
        }
        // The archive has it all again.
        for chat in [known, unknown] {
            assert_eq!(Chat::from_record(&chat.to_record()), Some(chat));
        }
    }

    #[test]
    fn a_backup_says_who_the_peer_is_that_this_phone_would_ask_for() {
        let asks_since = Some(Timestamp::from_millis(7));
        let theirs = Chat {
            standing: Standing::Ask,
            asks_since,
            ..chat(ChatState::Active, registered("key", 1, false), 1)
        };
        let mut unknown = lost(ChatState::Active);
        assert!(!unknown.is_with_another(&theirs) && !theirs.is_with_another(&unknown));
        let mut without_peer = Chat {
            peer: nobody(),
            others: vec![OtherAccount {
                user_id: theirs.peer.clone(),
                name: None,
            }],
            ..unknown.clone()
        };
        assert!(!without_peer.is_with_another(&theirs));
        for ours in [&mut unknown, &mut without_peer] {
            ours.take_in(theirs.clone());
            assert_eq!((&ours.peer, &ours.registration), (&theirs.peer, &theirs.registration));
            assert_eq!((ours.standing, ours.asks_since), (Standing::Ask, asks_since));
            assert_eq!(ours.others, []);
            assert!(ours.record_due);
        }
        // A backup that does not know it either says nothing.
        let mut ours = theirs.clone();
        ours.take_in(lost(ChatState::Active));
        assert_eq!(ours, theirs);
        let stranger = Chat {
            peer: UserId::new("@another:hs1.usir.test"),
            ..theirs.clone()
        };
        assert!(stranger.is_with_another(&theirs));
    }

    #[test]
    fn which_of_two_registrations_counts() {
        let first = registered("genuine", 1, false);
        let later = registered("impostor", 2, false);
        let met = registered("met", 3, true);
        let met_again = registered("met again", 4, true);
        // The one behind counts more than all before it.
        let by_weight = [&later, &first, &met, &met_again];
        for (place, more) in by_weight.iter().enumerate() {
            for less in &by_weight[..=place] {
                assert_eq!((*more).clone().or((*less).clone()), **more);
                assert_eq!((*less).clone().or((*more).clone()), **more);
            }
        }
    }

    #[test]
    fn a_registration_keeps_the_latest_declaration_of_its_identity() {
        let end = ChainEnd {
            length: 0,
            key: IdentityPublicKey::new("key"),
        };
        let declared = |key: &str, at, ts| Registration {
            declared: Some((end.clone(), ts)),
            ..registered(key, at, false)
        };
        let (first, later) = (declared("key", 1, 5), declared("key", 2, 6));
        let expected = declared("key", 1, 6);
        assert_eq!(first.clone().or(later.clone()), expected);
        assert_eq!(later.or(first.clone()), expected);
        assert_eq!(first.clone().or(registered("key", 2, false)), first);
        assert_eq!(first.clone().or(declared("another", 2, 6)), first);
    }

    #[test]
    fn a_chat_takes_in_what_a_backup_knows_more() {
        use ChatState::{Active, Declined, Incoming, PeerLeft, Requested};
        let at = |state, at| chat(state, registered("key", 1, false), at);
        // How far the chat came on either phone. The rest stays, also what the
        // user chose here while the request waited: a backup turns the
        // delivery settings of a chat on, and never off.
        let choices = [
            (None, Some(true), Some(true)),
            (None, Some(false), None),
            (Some(false), Some(true), Some(false)),
            (Some(true), Some(false), Some(true)),
            (Some(false), None, Some(false)),
        ];
        for (here, there, comes_further) in [
            (Requested, Requested, false),
            (Requested, Declined, true),
            (Requested, Active, true),
            (Incoming, Active, true),
            (Incoming, PeerLeft, true),
            (Declined, Requested, false),
            (Declined, Active, true),
            (Active, Incoming, false),
            (Active, PeerLeft, false),
            (PeerLeft, Active, false),
        ] {
            for (ours, theirs, now) in choices {
                let (mut chat, mut backup) = (at(here, 1), at(there, 2));
                (chat.never_server, backup.never_server) = (ours, theirs);
                (chat.hide_ip, backup.hide_ip) = (ours, theirs);
                (chat.name, backup.name) = (Some("Bob".to_owned()), Some("Rob".to_owned()));
                backup.display_name = Some("bob".to_owned());
                chat.nudged = vec![Timestamp::from_millis(1)];
                chat.accepted = here == Incoming;
                backup.server_blocked = there == PeerLeft;
                let further = if comes_further { &backup } else { &chat };
                let expected = Chat {
                    state: further.state,
                    request: further.request.clone(),
                    server_blocked: further.server_blocked,
                    accepted: further.accepted,
                    room_checked: chat.room_checked || backup.room_checked,
                    never_server: now,
                    hide_ip: now,
                    display_name: Some("bob".to_owned()),
                    last_activity: Timestamp::from_millis(2),
                    ..chat.clone()
                };
                chat.take_in(backup);
                assert_eq!(chat, expected, "{here:?} {there:?} {ours:?} {theirs:?}");
            }
        }
    }

    fn place(at: i64, id: &str) -> Place {
        Place {
            at: Timestamp::from_millis(at),
            id: MessageId::new(id),
        }
    }

    #[test]
    fn a_chat_takes_in_what_the_user_has_seen_on_the_other_phone() {
        for (here, there) in [(2, 5), (5, 2)] {
            let of = |last, late: &str| Chat {
                read_to: Some(place(last, "last")),
                came_late: [(MessageId::new(late), Timestamp::from_millis(1))].into(),
                ..chat(ChatState::Active, registered("key", 1, false), 1)
            };
            let (mut ours, theirs) = (of(here, "here"), of(there, "there"));
            ours.past = Some(Past::before(Timestamp::from_millis(9)));
            ours.take_in(theirs);
            assert_eq!(ours.read_to, Some(place(5, "last")));
            let past = ours.past.clone().expect("there still");
            assert_eq!(past.read_to, Some(place(there, "last")));
            assert_eq!(ours.came_late.len(), 2);
        }
    }

    #[test]
    fn a_chat_notes_what_came_in_front_of_what_the_user_has_seen() {
        let mut chat = chat(ChatState::Active, registered("key", 1, false), 1);
        // Nothing is in front of what they have not seen.
        chat.note_unread(place(1, "a"));
        assert!(chat.came_late.is_empty() && !chat.has_read(&place(1, "a")));
        assert!(chat.read_up_to(place(5, "b")));
        for (at, id, has_read) in [(4, "c", true), (5, "b", true), (5, "c", false), (6, "a", false)] {
            assert_eq!(chat.has_read(&place(at, id)), has_read);
            chat.note_unread(place(at, id));
        }
        assert!(!chat.has_read(&place(4, "c")));
        assert_eq!(chat.came_late.len(), 2, "those behind are unread anyway");

        assert!(!chat.read_up_to(place(4, "b")), "that is in front of all of them");
        assert!(chat.read_up_to(place(4, "c")));
        assert!(!chat.read_up_to(place(4, "c")));
        assert_eq!(chat.read_to, Some(place(5, "b")));
        assert!(chat.note_gone(&place(5, "b")));
        assert!(!chat.note_gone(&place(5, "b")));
        assert!(chat.note_gone(&place(6, "a")));

        // A peer can send any number of them.
        for late in 0..=LATE_KEPT {
            chat.note_unread(place(4, &late.to_string()));
        }
        assert_eq!(chat.came_late.len(), LATE_KEPT);
    }

    /// The phone knows such a chat from the server alone.
    #[test]
    fn a_backup_says_how_far_a_chat_came_that_this_phone_only_found() {
        use ChatState::{Active, Declined, Incoming, PeerLeft, Requested};
        let at = Timestamp::from_millis;
        for here in [Requested, Active, PeerLeft] {
            for there in [Requested, Incoming, Active, Declined, PeerLeft] {
                for has_record in [true, false] {
                    let mut backup = chat(there, registered("key", 2, false), 2);
                    backup.requested.insert(DeviceKey::new("device"));
                    (backup.never_server, backup.hide_ip) = (Some(false), Some(true));
                    let registration = has_record.then(|| registered("key", 1, false));
                    let (room, peer) = (backup.room_id.clone(), backup.peer.clone());
                    let mut ours = Chat::found(room, peer, here, registration, at(3), policy(3));
                    assert_eq!(ours.waits_for_record(), !has_record);
                    ours.take_in(backup.clone());
                    assert_eq!((ours.state, &ours.request), (there, &backup.request));
                    assert_eq!(ours.requested, backup.requested);
                    assert_eq!((ours.never_server, ours.hide_ip), (Some(false), Some(true)));
                    assert_eq!(ours.last_activity, at(3));
                    // The record is there because the user accepted.
                    assert_eq!(ours.accepted, there == Incoming && has_record, "{here:?} {there:?}");
                    assert!(!ours.is_found);
                    // A second time it is a chat like any other.
                    let known = ours.clone();
                    ours.take_in(chat(Requested, registered("key", 1, false), 1));
                    assert_eq!(ours.state, known.state);
                    assert_eq!(ours.request, known.request);
                }
            }
        }
    }

    #[test]
    fn where_a_chat_stands_that_is_on_the_server() {
        use Membership::{Ban, Invite, Join, Leave};
        let stands = |memberships: &[Membership], own| {
            let members = memberships.iter().enumerate().map(|(number, membership)| Member {
                user_id: UserId::new(format!("@peer{number}:hs1.usir.test")),
                membership: *membership,
                display_name: None,
            });
            state_by(members.collect::<Vec<_>>().iter(), own)
        };
        for (memberships, own, expected) in [
            (&[Join][..], true, ChatState::Active),
            (&[Join], false, ChatState::Active),
            (&[Invite], true, ChatState::Requested),
            // Who started the chat has left it, and only the server can have
            // it invited.
            (&[Invite], false, ChatState::PeerLeft),
            (&[Leave], true, ChatState::PeerLeft),
            (&[Ban], false, ChatState::PeerLeft),
            (&[], false, ChatState::PeerLeft),
            // Nobody knows yet which of them the peer is.
            (&[Leave, Invite], true, ChatState::Requested),
            (&[Invite, Join], true, ChatState::Active),
        ] {
            assert_eq!(stands(memberships, own), expected, "{memberships:?} {own}");
        }
    }

    #[test]
    fn a_chat_goes_by_the_latest_settings_that_either_side_told() {
        let at = |state| chat(state, registered("key", 1, false), 1);
        let phone = |name: &str| Some(DeviceKey::new(name));
        for state in [ChatState::Requested, ChatState::Active] {
            for (here, there, told_there) in [(1, 2, true), (2, 1, false), (1, 1, false)] {
                let (mut ours, mut theirs) = (at(state), at(ChatState::Active));
                (ours.policy, theirs.policy) = (policy(here), policy(there));
                (ours.policy_at, theirs.policy_at) = (phone("ours"), phone("theirs"));
                (ours.policy_due, theirs.policy_due) = (!told_there, told_there);
                ours.take_in(theirs);
                let expected = (
                    policy(here.max(there)),
                    phone(if told_there { "theirs" } else { "ours" }),
                );
                assert_eq!((ours.policy, ours.policy_at), expected, "{state:?} {here} {there}");
                assert!(ours.policy_due, "{state:?} {here} {there}");
            }
        }
        let (mut ours, mut theirs) = (at(ChatState::Active), at(ChatState::Active));
        for (here, there, later) in [
            (None, None, None),
            (None, Some(1), Some(1)),
            (Some(2), Some(1), Some(2)),
            (Some(2), Some(3), Some(3)),
            (Some(2), None, Some(2)),
        ] {
            (ours.peer_policy, theirs.peer_policy) = (here.map(policy), there.map(policy));
            ours.take_in(theirs.clone());
            assert_eq!(ours.peer_policy, later.map(policy));
        }
    }

    #[test]
    fn a_chat_that_goes_by_another_registration_forgets_the_devices_of_the_former() {
        for (state, tells) in [(ChatState::Requested, true), (ChatState::Incoming, false)] {
            for (theirs, is_new) in [("key", false), ("another", true)] {
                let mut ours = chat(state, registered("key", 2, false), 1);
                ours.requested.insert(DeviceKey::new("device"));
                ours.looked = Some(Timestamp::UNIX_EPOCH);
                ours.take_in(chat(state, registered(theirs, 1, false), 1));
                assert_eq!(ours.registration, Some(registered(theirs, 1, false)));
                assert_eq!(ours.requested.is_empty(), is_new);
                assert_eq!((ours.looked, ours.record_due), (None, tells));
            }
        }
        // The same registration once more is nothing new.
        let mut ours = chat(ChatState::Requested, registered("key", 1, false), 1);
        ours.looked = Some(Timestamp::UNIX_EPOCH);
        let before = ours.clone();
        ours.take_in(chat(ChatState::Requested, registered("another", 2, false), 1));
        assert_eq!(ours, before);
    }

    #[test]
    fn what_the_members_of_the_room_mean() {
        use Membership::{Invite, Join, Leave};
        let (me, peer) = (UserId::new("@me:hs1.usir.test"), UserId::new("@peer:hs1.usir.test"));
        let change = |state, accepted, mine: Option<Membership>, theirs: Option<Membership>| {
            let mut chat = chat(state, registered("key", 0, false), 0);
            chat.accepted = accepted;
            let listed = [(&me, mine), (&peer, theirs)];
            let members: Vec<_> = listed
                .into_iter()
                .filter_map(|(user, membership)| {
                    Some(Member {
                        user_id: user.clone(),
                        membership: membership?,
                        display_name: None,
                    })
                })
                .collect();
            chat.change(&me, &members)
        };
        let incoming = |accepted, mine, theirs| change(ChatState::Incoming, accepted, mine, theirs);
        assert_eq!(incoming(false, Some(Invite), Some(Join)), Change::None);
        assert_eq!(incoming(false, Some(Invite), None), Change::None);
        assert_eq!(incoming(false, Some(Leave), Some(Join)), Change::Withdrawn);
        assert_eq!(
            incoming(false, Some(Join), Some(Join)),
            Change::None,
            "only the user accepts"
        );
        // Turning the invitation down would be an answer.
        assert_eq!(incoming(false, Some(Invite), Some(Leave)), Change::Withdrawn);
        assert_eq!(incoming(false, None, Some(Leave)), Change::Withdrawn);
        // The user accepted, and this account may be in the room by now.
        assert_eq!(incoming(true, Some(Invite), Some(Leave)), Change::Deserted);
        assert_eq!(incoming(false, Some(Join), Some(Leave)), Change::Deserted);

        let requested = |mine, theirs| change(ChatState::Requested, false, mine, theirs);
        assert_eq!(requested(Some(Join), Some(Invite)), Change::None);
        assert_eq!(requested(Some(Join), Some(Join)), Change::Joined);
        assert_eq!(requested(Some(Join), Some(Leave)), Change::Declined);
        assert_eq!(requested(Some(Leave), Some(Invite)), Change::Declined);

        let active = |mine, theirs| change(ChatState::Active, false, mine, theirs);
        assert_eq!(active(Some(Join), Some(Join)), Change::None);
        assert_eq!(active(Some(Join), Some(Leave)), Change::Left);
        assert_eq!(active(Some(Leave), Some(Join)), Change::Left);

        let left = |mine, theirs| change(ChatState::PeerLeft, false, mine, theirs);
        assert_eq!(left(Some(Join), Some(Leave)), Change::None);
        assert_eq!(left(Some(Join), Some(Join)), Change::Joined);
        assert_eq!(left(Some(Leave), Some(Join)), Change::None);
    }
}
