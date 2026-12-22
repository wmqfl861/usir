// SPDX-License-Identifier: AGPL-3.0-only

//! The community view: what the app shows of one community, computed from
//! the community events in its space, the reconciler's result and the
//! current user's own memberships.
//!
//! [`SpaceState`] is the space as read from Matrix. [`compute`] turns it and
//! the user's [`ChannelState`]s into a [`CommunityView`]: the community,
//! its channels with how much history each shows, the unread total, the
//! actions the user may take and the hints the view carries. [`members`]
//! gives the member list; ordinary members get entries without account IDs.
//! Every type here is plain data, serialisable for the archive's module
//! records and for C1.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use usir_types::matrix::RoomEvent;
use usir_types::{EventId, RoomId, Timestamp, UserId};

use crate::events::{
    self, ChannelKind, ChannelSpec, FileUploaders, JoinMode, Listing, Mute, RejectReason, Settings, Status,
};
use crate::invites::{self, Membership, Waiting};
use crate::roles::{self, Action, MemberAction, Role, Situation};

/// A community: the server it was created on and the room ID of its space
/// (room IDs of room version 12 carry no server name).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CommunityRef {
    /// The community's server.
    pub server_name: String,
    /// Its space.
    pub space_id: RoomId,
}

/// One state event of a room, as the app reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateEntry {
    /// The event type.
    pub event_type: String,
    /// The state key.
    pub state_key: String,
    /// Who sent it.
    pub sender: UserId,
    /// The event, when known.
    pub event_id: Option<EventId>,
    /// When it was sent.
    pub ts: Option<Timestamp>,
    /// Its content.
    pub content: Value,
}

/// A member of the space.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceMember {
    /// The membership.
    pub membership: Membership,
    /// The nickname in this community.
    pub display_name: Option<String>,
    /// The picture in this community.
    pub avatar: Option<String>,
    /// Who sent the membership event.
    pub sender: UserId,
    /// The reconciler's `org.usir.cause`, when it made the change. For the
    /// end of an application, also the event that ended it once the
    /// community's server said an owner or admin sent it
    /// (`org.usir.community.application_closed`): the applicant cannot see
    /// the roles.
    pub cause: Option<EventId>,
    /// When.
    pub since: Option<Timestamp>,
    /// The reason given with the change: for a knock, the answer to the
    /// join question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The membership before the last change, as this device saw it: a
    /// leave right after a knock is a turned-down application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Membership>,
}

/// The space of a community as the app reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceState {
    /// `m.room.name`.
    pub name: Option<String>,
    /// `m.room.avatar`.
    pub avatar: Option<String>,
    /// `m.room.topic`: the description.
    pub description: Option<String>,
    /// `org.usir.community`.
    pub settings: Option<Settings>,
    /// `org.usir.community.roles`.
    pub admins: BTreeSet<UserId>,
    /// `org.usir.community.channels`, in order.
    pub channels: Vec<ChannelSpec>,
    /// `org.usir.community.status`.
    pub status: Option<Status>,
    /// `org.usir.community.mute`, by muted user.
    pub mutes: BTreeMap<UserId, Mute>,
    /// `org.usir.community.mute_all`.
    pub mute_all: bool,
    /// `org.usir.community.dissolved`: when.
    pub dissolved: Option<Timestamp>,
    /// `org.usir.community.listing`.
    pub listing: Option<Listing>,
    /// `org.usir.community.join_question`.
    pub join_question: Option<String>,
    /// `m.room.member`, by user.
    pub members: BTreeMap<UserId, SpaceMember>,
    /// The service account: the creator of the community's rooms.
    pub service: Option<UserId>,
    /// This device saw the community ask for approval or an invitation: in
    /// its settings, or by a knock on its space. See [`Self::encrypted`].
    #[serde(default)]
    pub seen_encrypted: bool,
    /// Rooms the status listed as channels before; it may list some of them
    /// again now. See [`Self::had_channel`].
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub past_channels: BTreeSet<RoomId>,
}

fn membership(content: &Value) -> Option<Membership> {
    serde_json::from_value(content.get("membership")?.clone()).ok()
}

impl StateEntry {
    /// The state event `event` as the app reads it; `None` for an event
    /// that is not a state event.
    pub fn from_event(event: &RoomEvent) -> Option<Self> {
        Some(Self {
            event_type: event.event_type.clone(),
            state_key: event.state_key.clone()?,
            sender: event.sender.clone(),
            event_id: Some(event.event_id.clone()),
            ts: Some(event.origin_server_ts),
            content: event.content.clone(),
        })
    }
}

impl SpaceState {
    /// Reads the space from its state events; events that do not parse are
    /// left out. `service`: the community server's service account, which
    /// creates every room of the community; without it, the sender of
    /// `m.room.create`.
    pub fn from_entries(entries: impl IntoIterator<Item = StateEntry>, service: Option<UserId>) -> Self {
        let mut space = Self {
            service,
            ..Self::default()
        };
        for entry in entries {
            space.apply(&entry);
        }
        space
    }

    /// Takes in one state event of the space, the newest for its type and
    /// state key. Content that does not parse counts as absent, except a
    /// membership event, which then changes nothing.
    pub fn apply(&mut self, entry: &StateEntry) {
        let c = &entry.content;
        match entry.event_type.as_str() {
            "m.room.create" => {
                if self.service.is_none() {
                    self.service = Some(entry.sender.clone());
                }
            }
            "m.room.name" => self.name = c.get("name").and_then(Value::as_str).map(ToOwned::to_owned),
            "m.room.avatar" => self.avatar = c.get("url").and_then(Value::as_str).map(ToOwned::to_owned),
            "m.room.topic" => self.description = c.get("topic").and_then(Value::as_str).map(ToOwned::to_owned),
            "m.room.member" => {
                if let Some(m) = membership(c) {
                    // Only a community that asks for approval can be
                    // knocked on.
                    self.seen_encrypted |= m == Membership::Knock;
                    let user = UserId::new(entry.state_key.clone());
                    // The same membership read again keeps what came before.
                    let previous = match self.members.get(&user) {
                        Some(old) if old.membership == m => old.previous,
                        old => old.map(|old| old.membership),
                    };
                    self.members.insert(
                        user,
                        SpaceMember {
                            membership: m,
                            display_name: c.get("displayname").and_then(Value::as_str).map(ToOwned::to_owned),
                            avatar: c.get("avatar_url").and_then(Value::as_str).map(ToOwned::to_owned),
                            sender: entry.sender.clone(),
                            cause: events::parse_cause(c),
                            since: entry.ts,
                            reason: c.get("reason").and_then(Value::as_str).map(ToOwned::to_owned),
                            previous,
                        },
                    );
                }
            }
            events::SETTINGS => {
                self.settings = events::parse_settings(c);
                self.seen_encrypted |= self.settings.as_ref().is_some_and(|s| s.join_mode.encrypted());
            }
            events::ROLES => self.admins = events::parse_roles(c).unwrap_or_default(),
            events::CHANNELS => self.channels = events::parse_channels(c).unwrap_or_default(),
            events::STATUS => {
                let before = std::mem::replace(&mut self.status, events::parse_status(c));
                self.past_channels
                    .extend(before.into_iter().flat_map(|s| s.channels.into_values()));
            }
            events::MUTE => {
                let target = events::mute_target(&entry.state_key);
                match events::parse_mute(c) {
                    Some(mute) => self.mutes.insert(target, mute),
                    None => self.mutes.remove(&target),
                };
            }
            events::MUTE_ALL => self.mute_all = events::parse_mute_all(c),
            events::DISSOLVED => self.dissolved = events::parse_dissolved(c),
            events::LISTING => self.listing = events::parse_listing(c),
            events::JOIN_QUESTION => self.join_question = events::parse_join_question(c),
            _ => {}
        }
    }

    /// Takes the state read anew in place of this one. What this device
    /// saw of the encryption stays, whatever the server shows now: that the
    /// community is encrypted, and which rooms were its channels.
    pub fn replace(&mut self, new: Self) {
        let old = std::mem::replace(self, new);
        self.seen_encrypted |= old.encrypted();
        self.past_channels.extend(old.past_channels);
        self.past_channels
            .extend(old.status.into_iter().flat_map(|s| s.channels.into_values()));
    }

    /// Whether the status lists `room` as a channel, or did since this
    /// device follows the community.
    pub fn had_channel(&self, room: &RoomId) -> bool {
        let mut listed = self.status.iter().flat_map(|s| s.channels.values());
        self.past_channels.contains(room) || listed.any(|r| r == room)
    }

    /// The membership of `user` in the space, if it has one.
    pub fn membership_of(&self, user: &UserId) -> Option<Membership> {
        self.members.get(user).map(|m| m.membership)
    }

    /// The role of `user`.
    pub fn role_of(&self, user: &UserId) -> Role {
        match &self.settings {
            Some(s) if &s.owner == user => Role::Owner,
            _ if self.admins.contains(user) => Role::Admin,
            _ => Role::Member,
        }
    }

    /// Whether `user` is muted at `now`. Mutes of the owner and admins are
    /// void (the reconciler ignores them too).
    pub fn muted_until(&self, user: &UserId, now: Timestamp) -> Option<Timestamp> {
        if self.role_of(user) != Role::Member {
            return None;
        }
        self.mutes.get(user).map(|m| m.until).filter(|until| *until > now)
    }

    /// Whether the channels are end-to-end encrypted: the community asks for
    /// approval or an invitation, or did when this device looked before. It
    /// cannot go back to open joining (R09-11), so a server that says it did
    /// is not believed.
    pub fn encrypted(&self) -> bool {
        self.seen_encrypted || self.settings.as_ref().is_some_and(|s| s.join_mode.encrypted())
    }

    /// Whether the channels are known not to be encrypted: anyone may join,
    /// and this device never saw it otherwise. While the settings cannot be
    /// read, neither this nor [`Self::encrypted`] holds.
    pub fn unencrypted(&self) -> bool {
        self.settings.is_some() && !self.encrypted()
    }

    /// The listed channels in approval order.
    pub fn approval_order(&self) -> Vec<invites::ListedChannel> {
        match &self.status {
            Some(status) => invites::approval_order(&self.channels, status),
            None => Vec::new(),
        }
    }

    /// Whether a membership change of `user` was made by the server's
    /// operator: neither the member, nor the owner or an admin, nor the
    /// reconciler on behalf of one of them (`org.usir.cause`).
    pub fn by_operator(&self, user: &UserId) -> bool {
        let Some(member) = self.members.get(user) else {
            return false;
        };
        if &member.sender == user || member.cause.is_some() {
            return false;
        }
        self.role_of(&member.sender) == Role::Member
    }
}

/// How the member came to be in a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinedVia {
    /// Accepted an invitation, which carried the history keys.
    Invitation,
    /// In the channel since it was created, or joined by the reconciler.
    Reconciler,
    /// Joined by the restricted rule: the 24-hour fallback in an encrypted
    /// community, or any join in an open one.
    OnTheirOwn,
}

/// The current user in one channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelState {
    /// The membership; `None` if there is no membership event.
    pub membership: Option<Membership>,
    /// When the user joined.
    pub joined_at: Option<Timestamp>,
    /// How the user joined.
    pub joined_via: JoinedVia,
    /// Unread messages.
    pub unread: u32,
}

/// Why a channel shows only messages from joining on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SinceJoinedReason {
    /// The owner turned off history for new members (chat channels).
    HistoryOff,
    /// The member joined without an invitation, so without the history keys
    /// (the 24-hour fallback).
    WithoutHistoryKeys,
}

/// How far back a joined channel shows messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum HistoryAccess {
    /// Everything the server keeps, and what the archive holds.
    Full,
    /// Only from joining on: the app does not fetch earlier messages from the
    /// server and does not show them; what the archive already held stays.
    SinceJoined {
        /// When the member joined.
        joined_at: Option<Timestamp>,
        /// Why.
        reason: SinceJoinedReason,
    },
}

/// Where the current user is with a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum ChannelAccess {
    /// In the channel.
    Joined {
        /// How much history it shows.
        history: HistoryAccess,
    },
    /// Invited; the app accepts listed channels on its own.
    Invited,
    /// Encrypted community: waiting for an admin's app to invite and hand
    /// over the history.
    Waiting {
        /// What the wait is for.
        waiting: Waiting,
    },
    /// Not in the channel: left it, or the reconciler has not created it.
    NotJoined,
}

/// One channel of the view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelView {
    /// The key.
    pub key: String,
    /// The name.
    pub name: String,
    /// The kind.
    pub kind: ChannelKind,
    /// The order.
    pub order: u32,
    /// The room, once the reconciler has created it.
    pub room: Option<RoomId>,
    /// Where the user is with it.
    pub access: ChannelAccess,
    /// Unread messages.
    pub unread: u32,
}

/// Where the current user is with the community.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum CommunityState {
    /// A member.
    Member,
    /// Invited to the space.
    Invited,
    /// Applied, waiting for approval.
    Applied,
    /// Applied and turned down by the owner or an admin; may apply again.
    Rejected,
    /// Left on their own.
    Left,
    /// Removed; content on the phone stays.
    Removed {
        /// Done by the server's operator, not by an admin.
        by_operator: bool,
    },
    /// Banned; content on the phone stays.
    Banned {
        /// Done by the server's operator, not by an admin.
        by_operator: bool,
    },
    /// Dissolved; content on the phone stays.
    Dissolved {
        /// When.
        at: Timestamp,
    },
}

/// What else the view says about the community.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Hint {
    /// The community's server cannot be reached; members elsewhere can
    /// still talk.
    ServerUnreachable,
    /// Chat channel messages are kept this many days on the community's
    /// server; other servers may drop them sooner.
    Retention {
        /// Days.
        days: u32,
    },
    /// Whether the channels are end-to-end encrypted.
    Encryption {
        /// Encrypted.
        encrypted: bool,
    },
    /// New members do not see chat channel history from before they joined.
    HistoryOffForNewMembers,
    /// Everyone is muted.
    MutedAll,
    /// The current user is muted.
    Muted {
        /// Until.
        until: Timestamp,
    },
    /// Admins: members waiting for channel invitations from an admin's app.
    MembersWaiting {
        /// How many.
        count: u32,
    },
    /// A desired-state change did not take effect.
    ChangeRejected {
        /// The event type that was written.
        event_type: String,
        /// Why.
        reason: RejectReason,
    },
}

/// The view of one community.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityView {
    /// The community.
    pub community: CommunityRef,
    /// Its name.
    pub name: String,
    /// Its picture.
    pub avatar: Option<String>,
    /// Its description.
    pub description: Option<String>,
    /// Where the current user is with it.
    pub state: CommunityState,
    /// The reason given when the application was turned down or the user
    /// was removed or banned, if any; `None` in every other state.
    pub reason: Option<String>,
    /// The current user's role.
    pub role: Role,
    /// How people join; `None` until the settings are known.
    pub join_mode: Option<JoinMode>,
    /// The channels, in order.
    pub channels: Vec<ChannelView>,
    /// Unread messages over the channels the user is in.
    pub unread: u32,
    /// What the user may do now.
    pub actions: Vec<Action>,
    /// Admins: applications waiting for review.
    pub applications: u32,
    /// Hints.
    pub hints: Vec<Hint>,
}

/// Facts from outside the space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    /// Now.
    pub now: Timestamp,
    /// The community's server answers (C3 reachability).
    pub server_reachable: bool,
}

fn community_state(space: &SpaceState, me: &UserId) -> CommunityState {
    if let Some(at) = space.dissolved {
        return CommunityState::Dissolved { at };
    }
    let Some(member) = space.members.get(me) else {
        return CommunityState::Left;
    };
    match member.membership {
        Membership::Join => CommunityState::Member,
        Membership::Invite => CommunityState::Invited,
        Membership::Knock => CommunityState::Applied,
        Membership::Ban => CommunityState::Banned {
            by_operator: space.by_operator(me),
        },
        Membership::Leave if &member.sender == me => CommunityState::Left,
        Membership::Leave if member.previous == Some(Membership::Knock) => CommunityState::Rejected,
        Membership::Leave => CommunityState::Removed {
            by_operator: space.by_operator(me),
        },
    }
}

fn channel_access(
    space: &SpaceState,
    spec: &ChannelSpec,
    room: Option<&RoomId>,
    state: Option<&ChannelState>,
    joined_space_at: Option<Timestamp>,
    waiting_keys: Option<&[String]>,
) -> ChannelAccess {
    let history_off = spec.kind == ChannelKind::Chat && space.settings.as_ref().is_some_and(|s| !s.history_visible);
    match state.and_then(|s| s.membership) {
        Some(Membership::Join) => {
            let state = state.copied();
            let joined_at = state.and_then(|s| s.joined_at);
            let history = if history_off {
                HistoryAccess::SinceJoined {
                    joined_at,
                    reason: SinceJoinedReason::HistoryOff,
                }
            } else if space.encrypted() && state.is_some_and(|s| s.joined_via == JoinedVia::OnTheirOwn) {
                HistoryAccess::SinceJoined {
                    joined_at,
                    reason: SinceJoinedReason::WithoutHistoryKeys,
                }
            } else {
                HistoryAccess::Full
            };
            ChannelAccess::Joined { history }
        }
        Some(Membership::Invite) => ChannelAccess::Invited,
        Some(Membership::Leave | Membership::Ban | Membership::Knock) => ChannelAccess::NotJoined,
        None => {
            let waits = room.is_some()
                && space.encrypted()
                && waiting_keys.is_none_or(|keys| keys.iter().any(|k| k == &spec.key));
            match (waits, joined_space_at) {
                (true, Some(since)) => ChannelAccess::Waiting {
                    waiting: invites::waiting(spec.kind, since),
                },
                _ => ChannelAccess::NotJoined,
            }
        }
    }
}

/// Computes the view of a community for the user `me`. `channels`: the
/// user's own state in each channel room the app knows.
pub fn compute(
    community: &CommunityRef,
    space: &SpaceState,
    me: &UserId,
    channels: &BTreeMap<RoomId, ChannelState>,
    context: &Context,
) -> CommunityView {
    let state = community_state(space, me);
    let role = space.role_of(me);
    let is_member = state == CommunityState::Member;
    let joined_space_at = space
        .members
        .get(me)
        .filter(|m| m.membership == Membership::Join)
        .and_then(|m| m.since);
    // The reconciler's waiting list is the authority while it names the
    // user; beyond its first 100 entries the app goes by its own rooms.
    let waiting_keys = space
        .status
        .as_ref()
        .and_then(|s| s.pending_for(me))
        .map(|p| p.channels.as_slice());
    let joined_space_at = space
        .status
        .as_ref()
        .and_then(|s| s.pending_for(me))
        .map(|p| p.since)
        .or(joined_space_at);

    let mut channel_views = Vec::new();
    for spec in &space.channels {
        let room = space.status.as_ref().and_then(|s| s.channels.get(&spec.key));
        let own = room.and_then(|r| channels.get(r));
        let access = if is_member {
            channel_access(space, spec, room, own, joined_space_at, waiting_keys)
        } else {
            ChannelAccess::NotJoined
        };
        channel_views.push(ChannelView {
            key: spec.key.clone(),
            name: spec.name.clone(),
            kind: spec.kind,
            order: spec.order,
            room: room.cloned(),
            unread: if matches!(access, ChannelAccess::Joined { .. }) {
                own.map_or(0, |s| s.unread)
            } else {
                0
            },
            access,
        });
    }
    let unread = channel_views.iter().map(|c| c.unread).sum();

    let muted_until = space.muted_until(me, context.now);
    let situation = Situation {
        join_mode: space.settings.as_ref().map_or(JoinMode::Open, |s| s.join_mode),
        file_uploaders: space
            .settings
            .as_ref()
            .map_or(FileUploaders::Members, |s| s.file_uploaders),
        mute_all: space.mute_all,
        muted: muted_until.is_some(),
        dissolved: space.dissolved.is_some(),
    };
    let actions = if is_member {
        Action::ALL
            .into_iter()
            .filter(|a| roles::allowed(role, *a, &situation))
            .collect()
    } else {
        Vec::new()
    };

    let mut hints = Vec::new();
    if !context.server_reachable {
        hints.push(Hint::ServerUnreachable);
    }
    if let Some(settings) = &space.settings {
        hints.push(Hint::Encryption {
            encrypted: space.encrypted(),
        });
        hints.push(Hint::Retention {
            days: settings.retention_days,
        });
        if !settings.history_visible {
            hints.push(Hint::HistoryOffForNewMembers);
        }
    }
    if space.mute_all {
        hints.push(Hint::MutedAll);
    }
    if let Some(until) = muted_until {
        hints.push(Hint::Muted { until });
    }
    let applications = if is_member && role.is_admin() {
        u32::try_from(
            space
                .members
                .values()
                .filter(|m| m.membership == Membership::Knock)
                .count(),
        )
        .unwrap_or(u32::MAX)
    } else {
        0
    };
    if is_member
        && role.is_admin()
        && let Some(status) = &space.status
        && status.pending_total > 0
    {
        hints.push(Hint::MembersWaiting {
            count: status.pending_total,
        });
    }

    CommunityView {
        community: community.clone(),
        name: space.name.clone().unwrap_or_default(),
        avatar: space.avatar.clone(),
        description: space.description.clone(),
        state,
        reason: match state {
            CommunityState::Rejected | CommunityState::Removed { .. } | CommunityState::Banned { .. } => {
                space.members.get(me).and_then(|m| m.reason.clone())
            }
            _ => None,
        },
        role,
        join_mode: space.settings.as_ref().map(|s| s.join_mode),
        channels: channel_views,
        unread,
        actions,
        applications,
        hints,
    }
}

/// One entry of the member list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemberEntry {
    /// An opaque handle the app passes back for actions on this member.
    pub handle: String,
    /// The account ID: only in the lists of the owner and admins.
    pub user_id: Option<UserId>,
    /// The nickname in this community.
    pub display_name: Option<String>,
    /// The picture in this community.
    pub avatar: Option<String>,
    /// The role.
    pub role: Role,
    /// Muted until.
    pub muted_until: Option<Timestamp>,
    /// What the viewer may do to this member.
    pub actions: Vec<MemberAction>,
}

/// The joined members of the community as `viewer` may see them, the owner
/// first, then admins, then members, each by nickname. `handle` gives the
/// opaque handle of an account; `server_name` is the community's server.
pub fn members(
    space: &SpaceState,
    viewer: &UserId,
    server_name: &str,
    now: Timestamp,
    handle: impl Fn(&UserId) -> String,
) -> Vec<MemberEntry> {
    let viewer_role = space.role_of(viewer);
    let dissolved = space.dissolved.is_some();
    let mut entries: Vec<MemberEntry> = space
        .members
        .iter()
        .filter(|(user, m)| m.membership == Membership::Join && space.service.as_ref() != Some(*user))
        .map(|(user, m)| {
            let role = space.role_of(user);
            let same_server = user.server_name() == Some(server_name);
            let actions = if user == viewer {
                Vec::new()
            } else {
                [
                    MemberAction::Remove,
                    MemberAction::Ban,
                    MemberAction::Mute,
                    MemberAction::Unmute,
                    MemberAction::MakeAdmin,
                    MemberAction::RevokeAdmin,
                    MemberAction::TransferTo,
                ]
                .into_iter()
                .filter(|a| roles::allowed_on(viewer_role, role, *a, same_server, dissolved))
                .collect()
            };
            MemberEntry {
                handle: handle(user),
                user_id: viewer_role.is_admin().then(|| user.clone()),
                display_name: m.display_name.clone(),
                avatar: m.avatar.clone(),
                role,
                muted_until: space.muted_until(user, now),
                actions,
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        b.role
            .cmp(&a.role)
            .then_with(|| a.display_name.cmp(&b.display_name))
            .then_with(|| a.handle.cmp(&b.handle))
    });
    entries
}

/// One application waiting for review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Application {
    /// The applicant's account: the owner and admins review by it.
    pub user_id: UserId,
    /// The nickname the applicant knocked with.
    pub display_name: Option<String>,
    /// The answer to the join question, sent with the knock: not
    /// encrypted, the reviewers and the servers involved see it.
    pub answer: Option<String>,
    /// When the applicant knocked.
    pub since: Option<Timestamp>,
}

/// The applications `viewer` may review, the oldest first: for the owner
/// and admins of a community that asks for approval, while it is not
/// dissolved.
pub fn applications(space: &SpaceState, viewer: &UserId) -> Vec<Application> {
    let situation = Situation {
        join_mode: space.settings.as_ref().map_or(JoinMode::Open, |s| s.join_mode),
        file_uploaders: FileUploaders::Members,
        mute_all: false,
        muted: false,
        dissolved: space.dissolved.is_some(),
    };
    let reviewer = space.membership_of(viewer) == Some(Membership::Join)
        && roles::allowed(space.role_of(viewer), Action::ReviewApplications, &situation);
    if !reviewer {
        return Vec::new();
    }
    let mut out: Vec<Application> = space
        .members
        .iter()
        .filter(|(_, m)| m.membership == Membership::Knock)
        .map(|(user, m)| Application {
            user_id: user.clone(),
            display_name: m.display_name.clone(),
            answer: m.reason.clone(),
            since: m.since,
        })
        .collect();
    out.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.user_id.cmp(&b.user_id)));
    out
}

/// One member on the reconciler's waiting list, for the owner and admins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingMember {
    /// The member's account.
    pub user_id: UserId,
    /// The member's nickname in this community.
    pub display_name: Option<String>,
    /// When the member joined the space.
    pub since: Timestamp,
    /// Keys of the channels without an invitation yet, in approval order.
    pub channels: Vec<String>,
    /// This device approved, invited or completed the member and goes on
    /// with the invitations on its own; for the others an admin decides.
    pub continued_here: bool,
}

/// The waiting list as `viewer` may see it, the longest waiting first: for
/// the owner and admins while the community is not dissolved, without the
/// viewer. `continued_here`: the members this device goes on with.
pub fn waiting(space: &SpaceState, viewer: &UserId, continued_here: impl Fn(&UserId) -> bool) -> Vec<WaitingMember> {
    let admin = space.membership_of(viewer) == Some(Membership::Join)
        && space.dissolved.is_none()
        && space.role_of(viewer).is_admin();
    let Some(status) = space.status.as_ref().filter(|_| admin) else {
        return Vec::new();
    };
    let order = space.approval_order();
    status
        .pending_invites
        .iter()
        .filter(|p| &p.user_id != viewer)
        .map(|p| WaitingMember {
            user_id: p.user_id.clone(),
            display_name: space.members.get(&p.user_id).and_then(|m| m.display_name.clone()),
            since: p.since,
            channels: order
                .iter()
                .filter(|c| p.channels.contains(&c.key))
                .map(|c| c.key.clone())
                .collect(),
            continued_here: continued_here(&p.user_id),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SERVER: &str = "hs1.usir.test";

    fn user(name: &str) -> UserId {
        UserId::new(format!("@{name}:{SERVER}"))
    }

    fn entry(event_type: &str, state_key: &str, sender: &UserId, content: Value) -> StateEntry {
        StateEntry {
            event_type: event_type.into(),
            state_key: state_key.into(),
            sender: sender.clone(),
            event_id: None,
            ts: Some(Timestamp::from_millis(1_000)),
            content,
        }
    }

    fn member(target: &UserId, sender: &UserId, membership: &str) -> StateEntry {
        entry(
            "m.room.member",
            target.as_str(),
            sender,
            json!({ "membership": membership, "displayname": target.localpart() }),
        )
    }

    struct World {
        owner: UserId,
        admin: UserId,
        alice: UserId,
        bob: UserId,
        service: UserId,
        entries: Vec<StateEntry>,
    }

    fn world(join_mode: &str, history_visible: bool) -> World {
        let (owner, admin, alice, bob, service) = (
            user("owner"),
            user("admin"),
            user("alice"),
            user("bob"),
            user("usir-service"),
        );
        let mut entries = vec![
            entry("m.room.name", "", &owner, json!({ "name": "读书会" })),
            entry(
                events::SETTINGS,
                "",
                &owner,
                json!({ "v": 1, "owner": owner.as_str(), "join_mode": join_mode, "retention_days": 30,
                        "history_visible": history_visible, "file_uploaders": "members" }),
            ),
            entry(events::ROLES, "", &owner, json!({ "v": 1, "admins": [admin.as_str()] })),
            entry(
                events::CHANNELS,
                "",
                &owner,
                json!({ "v": 1, "channels": [
                    { "key": "general", "name": "综合", "kind": "chat", "order": 0 },
                    { "key": "announcements", "name": "群公告", "kind": "announcement", "order": 1 },
                    { "key": "files", "name": "群文件", "kind": "files", "order": 2 },
                    { "key": "later", "name": "还没建", "kind": "chat", "order": 3 },
                ]}),
            ),
            entry(
                events::STATUS,
                "",
                &service,
                json!({ "v": 1, "processed_event_id": "$p", "rejected": [],
                        "channels": { "general": "!g", "announcements": "!a", "files": "!f" } }),
            ),
            member(&service, &service, "join"),
            member(&owner, &owner, "join"),
            member(&admin, &admin, "join"),
            member(&alice, &alice, "join"),
        ];
        // Only a community that asks for approval can be applied to.
        if join_mode == "approval" {
            entries.push(member(&bob, &bob, "knock"));
        }
        World {
            owner,
            admin,
            alice,
            bob,
            service,
            entries,
        }
    }

    fn space_of(w: &World) -> SpaceState {
        SpaceState::from_entries(w.entries.clone(), Some(w.service.clone()))
    }

    fn reference() -> CommunityRef {
        CommunityRef {
            server_name: SERVER.into(),
            space_id: RoomId::new("!space"),
        }
    }

    fn context() -> Context {
        Context {
            now: Timestamp::from_millis(10_000),
            server_reachable: true,
        }
    }

    fn joined(via: JoinedVia, unread: u32) -> ChannelState {
        ChannelState {
            membership: Some(Membership::Join),
            joined_at: Some(Timestamp::from_millis(2_000)),
            joined_via: via,
            unread,
        }
    }

    #[test]
    fn a_community_seen_encrypted_is_never_unencrypted_again() {
        let owner = user("owner");
        let settings = |join_mode: &str| {
            entry(
                events::SETTINGS,
                "",
                &owner,
                json!({ "v": 1, "owner": owner.as_str(), "join_mode": join_mode, "retention_days": 30,
                        "history_visible": true, "file_uploaders": "members" }),
            )
        };
        let unreadable = entry(events::SETTINGS, "", &owner, json!({}));
        let state = |space: &SpaceState| (space.encrypted(), space.unencrypted());

        // Not known until the settings are read.
        let mut space = SpaceState::default();
        assert_eq!(state(&space), (false, false));
        space.apply(&settings("open"));
        assert_eq!(state(&space), (false, true));
        space.apply(&unreadable);
        assert_eq!(state(&space), (false, false));

        for mode in ["approval", "invite"] {
            let mut space = SpaceState::default();
            space.apply(&settings("open"));
            space.apply(&settings(mode));
            assert_eq!(state(&space), (true, false), "{mode}");
            space.apply(&settings("open"));
            assert_eq!(state(&space), (true, false), "{mode}");
            space.apply(&unreadable);
            assert_eq!(state(&space), (true, false), "{mode}");
        }

        // Somebody applied, whatever the settings say.
        let mut space = SpaceState::default();
        space.apply(&settings("open"));
        space.apply(&member(&user("bob"), &user("bob"), "knock"));
        assert_eq!(state(&space), (true, false));
    }

    #[test]
    fn a_channel_no_longer_listed_is_not_forgotten() {
        let service = user("usir-service");
        let status = |channels: serde_json::Value| {
            entry(
                events::STATUS,
                "",
                &service,
                json!({ "v": 1, "processed_event_id": "$p", "channels": channels, "rejected": [],
                        "pending_invites": [], "pending_total": 0 }),
            )
        };
        let had = |space: &SpaceState| ["!a", "!b", "!c"].map(|room| space.had_channel(&RoomId::new(room)));

        let mut space = SpaceState::default();
        assert_eq!(had(&space), [false; 3]);
        space.apply(&status(json!({ "a": "!a" })));
        assert_eq!(had(&space), [true, false, false]);
        space.apply(&status(json!({ "b": "!b" })));
        assert_eq!(had(&space), [true, true, false]);

        // Nor when the space is read anew, or its status cannot be read.
        space.replace(SpaceState::from_entries([status(json!({ "c": "!c" }))], None));
        assert_eq!(had(&space), [true; 3]);
        space.apply(&entry(events::STATUS, "", &service, json!({})));
        assert_eq!(space.status, None);
        assert_eq!(had(&space), [true; 3]);
        space.replace(SpaceState::default());
        assert_eq!(had(&space), [true; 3]);
    }

    #[test]
    fn a_member_sees_channels_unread_and_member_actions() {
        let w = world("open", true);
        let space = space_of(&w);
        let mut rooms = BTreeMap::new();
        rooms.insert(RoomId::new("!g"), joined(JoinedVia::OnTheirOwn, 3));
        rooms.insert(RoomId::new("!a"), joined(JoinedVia::Reconciler, 2));
        let view = compute(&reference(), &space, &w.alice, &rooms, &context());
        assert_eq!(view.name, "读书会");
        assert_eq!(view.state, CommunityState::Member);
        assert_eq!(view.role, Role::Member);
        assert_eq!(view.unread, 5);
        let general = &view.channels[0];
        // Open communities are not encrypted: a join by the rule loses nothing.
        assert_eq!(
            general.access,
            ChannelAccess::Joined {
                history: HistoryAccess::Full
            }
        );
        assert_eq!(view.channels[2].access, ChannelAccess::NotJoined);
        assert_eq!(view.channels[3].room, None);
        assert!(view.actions.contains(&Action::PostInChat));
        assert!(view.actions.contains(&Action::UploadFile));
        assert!(!view.actions.contains(&Action::Invite));
        assert_eq!(view.applications, 0);
        assert!(view.hints.contains(&Hint::Encryption { encrypted: false }));
    }

    #[test]
    fn a_new_member_of_an_encrypted_community_waits_for_invitations() {
        let mut w = world("approval", true);
        w.entries.push(entry(
            events::STATUS,
            "",
            &w.service.clone(),
            json!({ "v": 1, "processed_event_id": "$p", "rejected": [],
                    "channels": { "general": "!g", "announcements": "!a", "files": "!f" },
                    "pending_invites": [{ "user_id": w.alice.as_str(), "since_ts": 5_000,
                                          "channels": ["announcements", "general"] }],
                    "pending_total": 1 }),
        ));
        let space = space_of(&w);
        let mut rooms = BTreeMap::new();
        rooms.insert(RoomId::new("!f"), joined(JoinedVia::Invitation, 0));
        let view = compute(&reference(), &space, &w.alice, &rooms, &context());
        let access: BTreeMap<_, _> = view.channels.iter().map(|c| (c.key.as_str(), c.access)).collect();
        assert_eq!(
            access["general"],
            ChannelAccess::Waiting {
                waiting: Waiting::Chat {
                    fallback_at: Timestamp::from_millis(5_000).saturating_add(invites::CHAT_FALLBACK_AFTER)
                }
            }
        );
        assert_eq!(
            access["announcements"],
            ChannelAccess::Waiting {
                waiting: Waiting::ForAdmin
            }
        );
        assert_eq!(
            access["files"],
            ChannelAccess::Joined {
                history: HistoryAccess::Full
            }
        );
        assert_eq!(access["later"], ChannelAccess::NotJoined);

        // The admin sees the waiting member and the application.
        let admin_view = compute(&reference(), &space, &w.admin, &BTreeMap::new(), &context());
        assert!(admin_view.hints.contains(&Hint::MembersWaiting { count: 1 }));
        assert_eq!(admin_view.applications, 1);
        assert!(admin_view.actions.contains(&Action::CompleteInvites));
        assert!(admin_view.actions.contains(&Action::ReviewApplications));
    }

    #[test]
    fn the_waiting_list_is_for_admins() {
        let mut w = world("approval", true);
        w.entries.push(entry(
            events::STATUS,
            "",
            &w.service.clone(),
            json!({ "v": 1, "processed_event_id": "$p", "rejected": [],
                    "channels": { "general": "!g", "announcements": "!a", "files": "!f" },
                    "pending_invites": [
                        { "user_id": w.alice.as_str(), "since_ts": 5_000, "channels": ["general", "files"] },
                        { "user_id": w.admin.as_str(), "since_ts": 6_000, "channels": ["general"] },
                    ],
                    "pending_total": 2 }),
        ));
        let space = space_of(&w);
        // Announcements and group files first, as they are sent; the admin
        // is not shown waiting for themselves.
        let alice = w.alice.clone();
        assert_eq!(
            waiting(&space, &w.admin, |u| u == &alice),
            [WaitingMember {
                user_id: w.alice.clone(),
                display_name: Some("alice".into()),
                since: Timestamp::from_millis(5_000),
                channels: vec!["files".into(), "general".into()],
                continued_here: true,
            }]
        );
        assert_eq!(waiting(&space, &w.owner, |_| false).len(), 2);
        assert!(waiting(&space, &w.alice, |_| true).is_empty());
        assert!(waiting(&space, &w.bob, |_| true).is_empty());
    }

    #[test]
    fn history_rules_of_joined_channels() {
        let w = world("approval", true);
        let space = space_of(&w);
        let mut rooms = BTreeMap::new();
        rooms.insert(RoomId::new("!g"), joined(JoinedVia::OnTheirOwn, 0));
        rooms.insert(RoomId::new("!a"), joined(JoinedVia::Invitation, 0));
        let view = compute(&reference(), &space, &w.alice, &rooms, &context());
        assert_eq!(
            view.channels[0].access,
            ChannelAccess::Joined {
                history: HistoryAccess::SinceJoined {
                    joined_at: Some(Timestamp::from_millis(2_000)),
                    reason: SinceJoinedReason::WithoutHistoryKeys
                }
            }
        );
        assert_eq!(
            view.channels[1].access,
            ChannelAccess::Joined {
                history: HistoryAccess::Full
            }
        );

        // History off: chat channels from joining on, even unencrypted ones;
        // announcements keep their history.
        for mode in ["open", "approval"] {
            let w = world(mode, false);
            let space = space_of(&w);
            let mut rooms = BTreeMap::new();
            rooms.insert(RoomId::new("!g"), joined(JoinedVia::Invitation, 0));
            rooms.insert(RoomId::new("!a"), joined(JoinedVia::Invitation, 0));
            let view = compute(&reference(), &space, &w.alice, &rooms, &context());
            assert!(matches!(
                view.channels[0].access,
                ChannelAccess::Joined {
                    history: HistoryAccess::SinceJoined {
                        reason: SinceJoinedReason::HistoryOff,
                        ..
                    }
                }
            ));
            assert_eq!(
                view.channels[1].access,
                ChannelAccess::Joined {
                    history: HistoryAccess::Full
                }
            );
            assert!(view.hints.contains(&Hint::HistoryOffForNewMembers));
        }
    }

    #[test]
    fn removals_without_an_admin_cause_are_the_operators() {
        let mut w = world("open", true);
        let (alice, admin, service) = (w.alice.clone(), w.admin.clone(), w.service.clone());
        // An admin removed alice: not the operator.
        w.entries.push(member(&alice, &admin, "leave"));
        assert_eq!(
            community_state(&space_of(&w), &alice),
            CommunityState::Removed { by_operator: false }
        );
        // The service account banned her with an admin's event as the cause.
        w.entries.push(entry(
            "m.room.member",
            alice.as_str(),
            &service,
            json!({ "membership": "ban", events::CAUSE_FIELD: { "v": 1, "event_id": "$admin" } }),
        ));
        assert_eq!(
            community_state(&space_of(&w), &alice),
            CommunityState::Banned { by_operator: false }
        );
        // Without a cause: the operator.
        w.entries.push(entry(
            "m.room.member",
            alice.as_str(),
            &service,
            json!({ "membership": "ban" }),
        ));
        assert_eq!(
            community_state(&space_of(&w), &alice),
            CommunityState::Banned { by_operator: true }
        );
        // Left on her own.
        w.entries.push(member(&alice, &alice, "leave"));
        assert_eq!(community_state(&space_of(&w), &alice), CommunityState::Left);
    }

    #[test]
    fn the_reason_comes_with_a_refusal_a_removal_or_a_ban() {
        let mut w = world("approval", true);
        let (alice, admin) = (w.alice.clone(), w.admin.clone());
        let with_reason = |membership: &str, sender: &UserId| {
            entry(
                "m.room.member",
                alice.as_str(),
                sender,
                json!({ "membership": membership, "reason": "名额满了" }),
            )
        };
        let reason_of = |w: &World| compute(&reference(), &space_of(w), &alice, &BTreeMap::new(), &context()).reason;
        // A member: no reason, though the event that let her in had one.
        w.entries.push(with_reason("join", &alice));
        assert_eq!(reason_of(&w), None);
        w.entries.push(with_reason("leave", &admin));
        assert_eq!(reason_of(&w).as_deref(), Some("名额满了"), "removed");
        w.entries.push(with_reason("ban", &admin));
        assert_eq!(reason_of(&w).as_deref(), Some("名额满了"), "banned");
        w.entries.push(member(&alice, &alice, "knock"));
        assert_eq!(reason_of(&w), None, "applied");
        w.entries.push(with_reason("leave", &admin));
        assert_eq!(reason_of(&w).as_deref(), Some("名额满了"), "turned down");
        // Left on her own: whatever she wrote is not shown back to her.
        w.entries.push(with_reason("leave", &alice));
        assert_eq!(reason_of(&w), None, "left");
    }

    #[test]
    fn a_withdrawn_knock_is_a_turned_down_application() {
        let mut w = world("approval", true);
        let (alice, admin) = (w.alice.clone(), w.admin.clone());
        w.entries
            .retain(|e| !(e.event_type == "m.room.member" && e.state_key == alice.as_str()));
        w.entries.push(member(&alice, &alice, "knock"));
        assert_eq!(community_state(&space_of(&w), &alice), CommunityState::Applied);
        // An admin turned it down; reading the same leave again changes nothing.
        w.entries.push(member(&alice, &admin, "leave"));
        assert_eq!(community_state(&space_of(&w), &alice), CommunityState::Rejected);
        w.entries.push(member(&alice, &admin, "leave"));
        assert_eq!(community_state(&space_of(&w), &alice), CommunityState::Rejected);
        // She withdrew a new application herself.
        w.entries.push(member(&alice, &alice, "knock"));
        w.entries.push(member(&alice, &alice, "leave"));
        assert_eq!(community_state(&space_of(&w), &alice), CommunityState::Left);
        // Removed after she had joined: not an application.
        w.entries.push(member(&alice, &admin, "join"));
        w.entries.push(member(&alice, &admin, "leave"));
        assert_eq!(
            community_state(&space_of(&w), &alice),
            CommunityState::Removed { by_operator: false }
        );
    }

    #[test]
    fn dissolved_communities_offer_nothing() {
        let mut w = world("approval", true);
        let owner = w.owner.clone();
        w.entries.push(entry(
            events::DISSOLVED,
            "",
            &owner,
            json!({ "v": 1, "dissolved_ts": 9_000 }),
        ));
        let view = compute(&reference(), &space_of(&w), &owner, &BTreeMap::new(), &context());
        assert_eq!(
            view.state,
            CommunityState::Dissolved {
                at: Timestamp::from_millis(9_000)
            }
        );
        assert!(view.actions.is_empty());
    }

    #[test]
    fn mutes_of_admins_are_void_and_expire() {
        let mut w = world("open", true);
        let (owner, admin, alice) = (w.owner.clone(), w.admin.clone(), w.alice.clone());
        w.entries.push(entry(
            events::MUTE,
            events::mute_state_key(&alice),
            &admin,
            json!({ "v": 1, "until_ts": 20_000 }),
        ));
        w.entries.push(entry(
            events::MUTE,
            events::mute_state_key(&admin),
            &owner,
            json!({ "v": 1, "until_ts": 20_000 }),
        ));
        let space = space_of(&w);
        assert_eq!(
            space.muted_until(&alice, Timestamp::from_millis(10_000)),
            Some(Timestamp::from_millis(20_000))
        );
        assert_eq!(space.muted_until(&alice, Timestamp::from_millis(20_000)), None);
        assert_eq!(space.muted_until(&admin, Timestamp::from_millis(10_000)), None);
        let view = compute(&reference(), &space, &alice, &BTreeMap::new(), &context());
        assert!(!view.actions.contains(&Action::PostInChat));
        assert!(view.hints.contains(&Hint::Muted {
            until: Timestamp::from_millis(20_000)
        }));
        // A lifted mute (empty content) is gone.
        w.entries
            .push(entry(events::MUTE, events::mute_state_key(&alice), &admin, json!({})));
        assert_eq!(SpaceState::from_entries(w.entries.clone(), None).mutes.len(), 1);
    }

    #[test]
    fn ordinary_members_get_no_account_ids() {
        let w = world("approval", true);
        let space = space_of(&w);
        let handle = |u: &UserId| format!("h-{}", u.localpart().unwrap_or_default());
        let for_member = members(&space, &w.alice, SERVER, Timestamp::from_millis(0), handle);
        assert_eq!(for_member.len(), 3, "joined members only, without the service account");
        assert!(for_member.iter().all(|m| m.user_id.is_none()));
        assert!(for_member.iter().all(|m| m.actions.is_empty()));
        assert_eq!(for_member[0].role, Role::Owner);
        assert_eq!(for_member[1].role, Role::Admin);

        let for_admin = members(&space, &w.admin, SERVER, Timestamp::from_millis(0), handle);
        assert!(for_admin.iter().all(|m| m.user_id.is_some()));
        let owner_entry = for_admin.iter().find(|m| m.role == Role::Owner).unwrap();
        assert!(owner_entry.actions.is_empty(), "admins cannot act on the owner");
        let alice_entry = for_admin.iter().find(|m| m.handle == "h-alice").unwrap();
        assert!(alice_entry.actions.contains(&MemberAction::Mute));
        assert!(!alice_entry.actions.contains(&MemberAction::MakeAdmin));

        let for_owner = members(&space, &w.owner, SERVER, Timestamp::from_millis(0), handle);
        let admin_entry = for_owner.iter().find(|m| m.role == Role::Admin).unwrap();
        assert!(admin_entry.actions.contains(&MemberAction::RevokeAdmin));
        assert!(!admin_entry.actions.contains(&MemberAction::Mute));
        assert!(admin_entry.actions.contains(&MemberAction::TransferTo));
        let _ = &w.bob;
    }

    #[test]
    fn hints_for_an_unreachable_server_and_retention() {
        let w = world("approval", true);
        let ctx = Context {
            server_reachable: false,
            ..context()
        };
        let view = compute(&reference(), &space_of(&w), &w.alice, &BTreeMap::new(), &ctx);
        assert!(view.hints.contains(&Hint::ServerUnreachable));
        assert!(view.hints.contains(&Hint::Retention { days: 30 }));
        assert!(view.hints.contains(&Hint::Encryption { encrypted: true }));
    }
}
