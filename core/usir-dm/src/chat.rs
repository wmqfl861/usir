// SPDX-License-Identifier: AGPL-3.0-only

//! One direct chat as the archive keeps it, and the decisions about it that
//! need no I/O.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use usir_types::archive::{ConversationKind, ConversationRecord};
use usir_types::identity::{self, ChainEnd, ContactAction, DeclarationStatus, IdentityCheck, IdentityVerdict};
use usir_types::matrix::{Member, Membership};
use usir_types::{ConversationId, DeviceId, DeviceKey, MasterKey, Result, RoomId, Timestamp, UserId, UsirError};

use crate::events::{CommunityRef, PeerRecord};

/// The version of [`Chat`] in the archive.
const VERSION: u32 = 1;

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
}

/// The request that started a direct chat, while it waits or after it was
/// declined.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatRequest {
    /// The note, plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The community through whose member list the requester found the
    /// other account. On an incoming request this is only what the requester
    /// says.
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
    pub updated: Timestamp,
}

impl Registration {
    /// Registers the identity that `check` found; `None` when the account
    /// has none.
    pub fn from_check(check: &IdentityCheck, now: Timestamp) -> Option<Self> {
        Some(Self {
            master_key: check.master_key.clone()?,
            declared: accepted_declaration(check),
            updated: now,
        })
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
    /// The standing of an account that this phone registered with the master
    /// key `registered`, if it did. `overdue` when an earlier check already
    /// found that the account [`is_updating`], long enough ago.
    pub fn of(check: &IdentityCheck, registered: Option<&MasterKey>, overdue: bool) -> Self {
        let registered = registered.map_or(identity::Registration::None, identity::Registration::Key);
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
    /// The peer withdrew its request: this account is not invited any more.
    Withdrawn,
    /// The peer left before this account answered its request.
    Deserted,
}

/// A direct chat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Chat {
    v: u32,
    pub room_id: RoomId,
    pub peer: UserId,
    pub state: ChatState,
    /// This phone saw that the account that started the chat created the
    /// room. From then on the room is this chat's, whatever the server says.
    pub room_checked: bool,
    /// The name the app knew the peer by when it sent the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The peer's name in the room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<ChatRequest>,
    pub registration: Registration,
    /// The last word on the peer's identity.
    #[serde(default)]
    pub standing: Standing,
    /// When the peer's identity was last checked.
    pub checked: Timestamp,
    #[serde(default)]
    pub extra_account: bool,
    /// The peer's devices that have the request.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub requested: BTreeSet<DeviceKey>,
    /// The device of this account that sent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_from: Option<DeviceId>,
    /// When this phone last looked for devices of the peer that lack the
    /// request; `None` when it has to look now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looked: Option<Timestamp>,
    /// The user accepted the incoming request on this phone, and joining the
    /// room is under way. The server's word that this account joined never
    /// stands in for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accepted: bool,
    /// The peer record on the server is older than the registration.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub record_due: bool,
    pub last_activity: Timestamp,
}

impl Chat {
    /// A chat that starts with `request`: this account's own
    /// ([`ChatState::Requested`]) or the peer's ([`ChatState::Incoming`]).
    pub fn new(
        room_id: RoomId,
        peer: UserId,
        state: ChatState,
        registration: Registration,
        request: ChatRequest,
    ) -> Self {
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
            last_activity: request.at,
            request: Some(request),
            registration,
            standing: Standing::Proceed,
            extra_account: false,
            requested: BTreeSet::new(),
            requested_from: None,
            looked: None,
            accepted: false,
            record_due: false,
        }
    }

    /// The conversation of the direct chat in `room_id`.
    pub fn id_of(room_id: &RoomId) -> ConversationId {
        ConversationId::new(format!("dm/{room_id}"))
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

    /// The peer record that this registration gives.
    pub fn peer_record(&self) -> PeerRecord {
        PeerRecord::new(self.room_id.clone(), self.peer.clone(), &self.registration)
    }

    /// What `members` of the room mean for the chat, seen by `me`.
    ///
    /// The server makes the member list. What it says of the peer only ends
    /// a wait or the chat; that this account is in the room never accepts a
    /// request, which only the user does.
    pub fn change(&self, me: &UserId, members: &[Member]) -> Change {
        let membership = |user: &UserId| members.iter().find(|m| m.user_id == *user).map(|m| m.membership);
        let gone = |membership| matches!(membership, Some(Membership::Leave | Membership::Ban));
        let (mine, peer) = (membership(me), membership(&self.peer));
        match self.state {
            ChatState::Incoming if gone(mine) => Change::Withdrawn,
            ChatState::Incoming if gone(peer) => Change::Deserted,
            ChatState::Requested if gone(mine) || gone(peer) => Change::Declined,
            ChatState::Requested if peer == Some(Membership::Join) => Change::Joined,
            ChatState::Active if gone(mine) || gone(peer) => Change::Left,
            ChatState::PeerLeft if mine == Some(Membership::Join) && peer == Some(Membership::Join) => Change::Joined,
            _ => Change::None,
        }
    }

    /// Whether `members` has an account besides `me` and the peer.
    pub fn has_extra(&self, me: &UserId, members: &[Member]) -> bool {
        members
            .iter()
            .any(|m| m.membership.is_active() && m.user_id != *me && m.user_id != self.peer)
    }

    /// The alerts, in their order.
    pub fn alerts(&self) -> Vec<ChatAlert> {
        let identity = match self.standing {
            Standing::Proceed => None,
            Standing::Ask => Some(ChatAlert::IdentityChanged),
            Standing::Updating => Some(ChatAlert::IdentityUpdating),
            Standing::Refuse => Some(ChatAlert::IdentityRefused),
        };
        let extra = self.extra_account.then_some(ChatAlert::ExtraAccount);
        extra.into_iter().chain(identity).collect()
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

fn wrong_state() -> UsirError {
    UsirError::new(
        usir_types::ErrorKind::Conflict,
        crate::codes::WRONG_STATE,
        "the chat is not in the state the call needs",
    )
}
