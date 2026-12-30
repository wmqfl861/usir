// SPDX-License-Identifier: AGPL-3.0-only

//! The community view: what the app shows of one community, computed from
//! the community events in its space, the reconciler's result and the
//! current user's own memberships.
//!
//! [`SpaceState`] is the space as read from Matrix. [`compute`] turns it and
//! the user's [`ChannelState`]s into a [`CommunityView`]: the community,
//! its channels with how much history each shows, the actions the user may
//! take and the hints the view carries. [`members`] gives the member list;
//! ordinary members get entries without account IDs. How many messages are
//! unread is not in it: the archive counts those of every conversation.
//! Every type here is plain data, serialisable for the archive's module
//! records and for C1.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::{Deserialize, Serialize};
use serde_json::Value;
pub use usir_types::CommunityRef;
use usir_types::matrix::RoomEvent;
use usir_types::{EventId, JoinMode, RoomCreation, RoomId, Timestamp, UserId};

use crate::events::{
    self, Blocked, ChannelKind, ChannelSpec, FileUploaders, JoinLimit, JoinUndone, Listing, Mute, RejectReason,
    Settings, Status,
};
use crate::invites::{self, Membership, Waiting};
use crate::roles::{self, Action, MemberAction, Role, Situation};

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
    /// The content of the one that it took the place of, where the account's
    /// own server gave it ([`RoomEvent::replaces`]): only to show, and to tell
    /// since when somebody is in the room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<Value>,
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
    /// The name of the sender of an invitation, as it came along with that:
    /// it can be anybody's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_name: Option<String>,
    /// The reconciler's `org.usir.cause`, when it made the change. For the
    /// end of an application, also the event that ended it once the
    /// community's server said an owner or admin sent it
    /// (`org.usir.community.application_closed`): the applicant cannot see
    /// the roles.
    pub cause: Option<EventId>,
    /// When. For somebody who is in: since when, whatever other name or
    /// picture they took meanwhile.
    pub since: Option<Timestamp>,
    /// `since` is when this device did it, by its own clock: the event with
    /// the server's time has not come yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub assumed: bool,
    /// The reason given with the change: for a knock, the answer to the
    /// join question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The membership before the last change, as this device saw it: a
    /// leave right after a knock is a turned-down application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous: Option<Membership>,
    /// How somebody who is banned was out before that, as this device saw it:
    /// it is so again once the ban is lifted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_ban: Option<Box<SpaceMember>>,
    /// The leave says that a server undid the join, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undone: Option<JoinUndone>,
    /// The space is no longer there: see [`SpaceState::gone`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    /// They were in the space, or it was there, and nobody has said how that
    /// ended. The community's server can: see [`SpaceState::explain`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unexplained: bool,
}

impl SpaceMember {
    /// Whether they are out, banned or not.
    fn is_out(&self) -> bool {
        matches!(self.membership, Membership::Leave | Membership::Ban)
    }

    /// How they were out before the ban, if this is one that finds them so or
    /// that comes once more.
    fn out_before(&self) -> Option<Box<Self>> {
        match self.membership {
            Membership::Ban => self.before_ban.clone(),
            _ => Some(Box::new(self.clone())),
        }
    }

    /// How somebody who is out stands without the ban: as before it, or put
    /// out by it.
    fn without_ban(&self) -> Self {
        match &self.before_ban {
            Some(before) => Self::clone(before),
            None => Self {
                membership: Membership::Leave,
                ..self.clone()
            },
        }
    }
}

/// What a server says has become of a community that an account is out of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// It was dissolved.
    Dissolved,
    /// The account's server does not deal with it any more.
    Blocked(Blocked),
    /// Neither: it goes on without the account.
    Left,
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
    /// `org.usir.community.frozen`: when it will be dissolved, while the
    /// operator of its server is closing it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frozen: Option<Timestamp>,
    /// `org.usir.community.listing`.
    pub listing: Option<Listing>,
    /// `org.usir.community.join_question`.
    pub join_question: Option<String>,
    /// `m.room.member`, by user.
    pub members: BTreeMap<UserId, SpaceMember>,
    /// The service account: the creator of the community's rooms, as the ID
    /// of the space proves it ([`Self::created`]). `None` until this device
    /// has read the space, which it can once the account is in.
    pub service: Option<UserId>,
    /// The account that created the space by the word of the servers that
    /// passed on an invitation or an application ([`Self::show`]): only to
    /// tell what the operator of the community's server does to somebody who
    /// is not in. Everything else goes by [`Self::service`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creator: Option<UserId>,
    /// The name, the picture, the description and the settings are what came
    /// with an invitation or an application ([`Self::show`]), not what the
    /// space says.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outside: bool,
    /// This device saw the community ask for approval or an invitation: in
    /// its settings, or by a knock on its space; or one of its rooms was
    /// created when it did. See [`Self::encrypted`].
    #[serde(default)]
    pub seen_encrypted: bool,
}

fn membership(content: &Value) -> Option<Membership> {
    serde_json::from_value(content.get("membership")?.clone()).ok()
}

/// When an account joined that was in a room at both times: a later member
/// event of the same membership only changes the name or the picture. If it
/// left in between and nothing says so ([`StateEntry::enters`]), the first
/// time counts on.
pub(crate) fn earlier(one: Option<Timestamp>, other: Option<Timestamp>) -> Option<Timestamp> {
    match (one, other) {
        (Some(one), Some(other)) => Some(one.min(other)),
        (one, other) => one.or(other),
    }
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
            replaced: event.replaces.as_ref().and_then(|before| before.content.clone()),
        })
    }

    /// Whether this member event only lifts a ban.
    fn lifts_ban(&self) -> bool {
        let before = self.replaced.as_ref().and_then(membership);
        before == Some(Membership::Ban) && membership(&self.content) == Some(Membership::Leave)
    }

    /// Whether this member event is a join of somebody who was not in the
    /// room before it.
    pub fn enters(&self) -> bool {
        let before = self.replaced.as_ref().and_then(membership);
        membership(&self.content) == Some(Membership::Join) && before.is_some_and(|before| before != Membership::Join)
    }
}

impl SpaceState {
    /// Reads the space from its state events; events that do not parse are
    /// left out, and so is who created it ([`Self::created`]).
    pub fn from_entries(entries: impl IntoIterator<Item = StateEntry>) -> Self {
        let mut space = Self::default();
        for entry in entries {
            space.apply(&entry);
        }
        space
    }

    /// [`Self::apply`]. Whether `entry` can have changed anything: a member
    /// event that this device has already does not.
    pub(crate) fn take_in(&mut self, entry: &StateEntry) -> bool {
        if entry.event_type != "m.room.member" {
            self.apply(entry);
            return true;
        }
        let user = UserId::new(entry.state_key.as_str());
        let before = self.members.get(&user).cloned();
        self.apply(entry);
        self.members.get(&user) != before.as_ref()
    }

    /// Takes in one state event of the space, the newest for its type and
    /// state key. Content that does not parse counts as absent, except a
    /// membership event, which then changes nothing.
    pub fn apply(&mut self, entry: &StateEntry) {
        let c = &entry.content;
        match entry.event_type.as_str() {
            "m.room.name" => self.name = c.get("name").and_then(Value::as_str).map(ToOwned::to_owned),
            "m.room.avatar" => self.avatar = c.get("url").and_then(Value::as_str).map(ToOwned::to_owned),
            // Matrix has no way to take a topic away but an empty one.
            "m.room.topic" => {
                let topic = c.get("topic").and_then(Value::as_str).filter(|t| !t.is_empty());
                self.description = topic.map(ToOwned::to_owned);
            }
            "m.room.member" => {
                if let Some(m) = membership(c) {
                    // Only a community that asks for approval can be
                    // knocked on.
                    self.seen_encrypted |= m == Membership::Knock;
                    let user = UserId::new(entry.state_key.clone());
                    let old = self.members.get(&user);
                    let out = matches!(m, Membership::Leave | Membership::Ban);
                    let before = entry.replaced.as_ref().filter(|_| out);
                    // Since this device heard of them last they can have been
                    // in or waited to be.
                    let missed = before.and_then(membership);
                    let missed = missed.filter(|before| !matches!(before, Membership::Leave | Membership::Ban));
                    // The same membership read again keeps what came before.
                    let previous = missed.or_else(|| match old {
                        Some(old) if old.membership == m => old.previous,
                        old => old.map(|old| old.membership),
                    });
                    // Who goes, or is taken out, leaves the nickname and the
                    // picture out of the event: those from before stay.
                    let old_shown = old.filter(|_| out);
                    let shown = |key: &str, old: Option<&String>| {
                        let given = [Some(c), before].into_iter().flatten().find_map(|c| c.get(key));
                        given.map_or_else(|| old.cloned(), |given| given.as_str().map(ToOwned::to_owned))
                    };
                    let display_name = shown("displayname", old_shown.and_then(|old| old.display_name.as_ref()));
                    let avatar = shown("avatar_url", old_shown.and_then(|old| old.avatar.as_ref()));
                    let was_in = old.filter(|old| m == Membership::Join && old.membership == m && !old.assumed);
                    // They can have been out since, which no sync said.
                    let was_in = was_in.filter(|_| !entry.enters());
                    let was_out = old.filter(|old| old.is_out() && !old.unexplained);
                    let member = match was_out.filter(|_| entry.lifts_ban()) {
                        // Whoever lifts a ban puts nobody out.
                        Some(old) => SpaceMember {
                            display_name,
                            avatar,
                            ..old.without_ban()
                        },
                        None => SpaceMember {
                            membership: m,
                            display_name,
                            avatar,
                            sender: entry.sender.clone(),
                            sender_name: None,
                            cause: events::parse_cause(c),
                            since: earlier(entry.ts, was_in.and_then(|old| old.since)),
                            assumed: false,
                            reason: c.get("reason").and_then(Value::as_str).map(ToOwned::to_owned),
                            previous,
                            before_ban: was_out
                                .filter(|_| m == Membership::Ban && missed.is_none())
                                .and_then(SpaceMember::out_before),
                            undone: events::parse_join_undone(c).filter(|_| m == Membership::Leave),
                            gone: false,
                            unexplained: false,
                        },
                    };
                    self.members.insert(user, member);
                }
            }
            events::SETTINGS => {
                self.settings = events::parse_settings(c);
                self.seen_encrypted |= self.settings.as_ref().is_some_and(|s| s.join_mode.encrypted());
            }
            events::ROLES => self.admins = events::parse_roles(c).unwrap_or_default(),
            events::CHANNELS => self.channels = events::parse_channels(c).unwrap_or_default(),
            events::STATUS => self.status = events::parse_status(c),
            events::MUTE => {
                let target = events::mute_target(&entry.state_key);
                match events::parse_mute(c) {
                    Some(mute) => self.mutes.insert(target, mute),
                    None => self.mutes.remove(&target),
                };
            }
            events::MUTE_ALL => self.mute_all = events::parse_mute_all(c),
            events::DISSOLVED => self.dissolved = events::parse_dissolved(c),
            events::FROZEN => self.frozen = events::parse_frozen(c),
            events::LISTING => self.listing = events::parse_listing(c),
            events::JOIN_QUESTION => self.join_question = events::parse_join_question(c),
            _ => {}
        }
    }

    /// The server of the account `user` has the space no longer, and nobody
    /// said why: whatever happened, it did while this device was off. A
    /// server deletes the space of a community days after the community was
    /// dissolved, and for no other reason unless its operator does so by
    /// hand, so the community counts as dissolved. One that went back to a
    /// backup can miss it as well, but then the account gets back into the
    /// space first. Until a server knows better ([`Self::explain`]), or the
    /// account is in the space again, or waits outside it.
    pub fn gone(&mut self, user: &UserId) {
        self.lose(user, true);
    }

    /// The account `user` is not in the space, nor invited to it, any more,
    /// and nobody has said how that came about. It shows as left.
    pub fn out(&mut self, user: &UserId) {
        self.lose(user, false);
    }

    fn lose(&mut self, user: &UserId, gone: bool) {
        let Some(member) = self.members.get_mut(user) else {
            return;
        };
        if member.is_out() {
            return;
        }
        *member = SpaceMember {
            membership: Membership::Leave,
            display_name: member.display_name.take(),
            avatar: member.avatar.take(),
            sender: user.clone(),
            sender_name: None,
            cause: None,
            since: None,
            assumed: false,
            reason: None,
            previous: Some(member.membership),
            before_ban: None,
            undone: None,
            gone,
            unexplained: gone || member.membership == Membership::Join,
        };
    }

    /// Whether nobody has said how the account `user` got out of the space.
    pub fn is_unexplained(&self, user: &UserId) -> bool {
        self.members.get(user).is_some_and(|m| m.unexplained)
    }

    /// Takes in what a server says about that; `None` when it does not know
    /// the community, and then this shows as it did. Whatever comes with a
    /// sync counts for more, also later.
    pub fn explain(&mut self, user: &UserId, ended: Option<Ended>) {
        let Some(member) = self.members.get_mut(user).filter(|m| m.unexplained) else {
            return;
        };
        member.unexplained = false;
        if let Some(ended) = ended {
            member.gone = ended == Ended::Dissolved;
            member.undone = match ended {
                Ended::Blocked(blocked) => Some(JoinUndone {
                    blocked: Some(blocked),
                    ..JoinUndone::default()
                }),
                Ended::Dissolved | Ended::Left => None,
            };
        }
    }

    /// Takes in what came with an invitation to the space or an application:
    /// some of its state, and who created it, which nobody signed. The
    /// servers that passed it on may have made it up, so it is only to show
    /// until the account is in ([`Self::enter`]).
    pub fn show(&mut self, creator: UserId, came_along: impl IntoIterator<Item = StateEntry>) {
        let shown = Self::from_entries(came_along);
        self.creator = Some(creator);
        self.name = shown.name;
        self.avatar = shown.avatar;
        self.description = shown.description;
        self.settings = shown.settings;
        self.outside = true;
    }

    /// The account joined the space: the settings that came along no longer
    /// count. The rest goes on showing until the space is read.
    pub fn enter(&mut self) {
        if self.outside {
            self.settings = None;
        }
    }

    /// The space was created as `creation` says, which its ID proves: by the
    /// service account, and for good encrypted if it was by then.
    pub fn created(&mut self, creation: &RoomCreation) {
        self.service = Some(creation.creator.clone());
        let origin = events::parse_origin(&creation.content);
        self.seen_encrypted |= origin.is_some_and(|origin| origin.encrypted);
    }

    /// Takes the state read anew in place of this one. What this device
    /// knows for good stays, whatever the server shows now: who created the
    /// space, and that the community is encrypted. So does since when the
    /// members are in: the state has only the last event of each, which may
    /// be about another name. And so do the members whom `new` does not name:
    /// a device does not have all of them at once, and a server can keep quiet
    /// about one who gets the room keys.
    pub fn replace(&mut self, new: Self) {
        let old = std::mem::replace(self, new);
        for (user, member) in &mut self.members {
            let was_in = old.members.get(user).filter(|old| {
                let both = [old.membership, member.membership];
                both == [Membership::Join; 2] && !old.assumed
            });
            member.since = earlier(member.since, was_in.and_then(|old| old.since));
        }
        self.service = self.service.take().or(old.service.clone());
        self.seen_encrypted |= old.encrypted();
        for (user, member) in old.members {
            self.members.entry(user).or_insert(member);
        }
    }

    /// Whether the status lists `room` as a channel.
    pub fn lists(&self, room: &RoomId) -> bool {
        let mut listed = self.status.iter().flat_map(|s| s.channels.values());
        listed.any(|r| r == room)
    }

    /// The room of the first channel of this kind: of the announcements and
    /// the group files there is one each. `None` while the community's server
    /// has not created it.
    pub fn channel_of_kind(&self, kind: ChannelKind) -> Option<&RoomId> {
        let rooms = &self.status.as_ref()?.channels;
        let channel = self.channels.iter().find(|c| c.kind == kind)?;
        rooms.get(&channel.key)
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

    /// Whether the owner and the admins can manage it: not once it was
    /// dissolved, nor while the operator of its server is closing it.
    pub fn is_running(&self) -> bool {
        self.dissolved.is_none() && self.frozen.is_none()
    }

    /// Whether the channels are end-to-end encrypted: the community asks for
    /// approval or an invitation, or did when this device looked before or
    /// when one of its rooms was created. It cannot go back to open joining
    /// (R09-11), so a server that says it did is not believed.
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

    /// Whether `account` is the service account, through which the operator
    /// of the community's server acts. `None` if this device cannot tell.
    fn is_service(&self, account: &UserId) -> Option<bool> {
        let service = self.service.as_ref().or(self.creator.as_ref())?;
        Some(service == account)
    }

    /// Whether a membership change of `user` was made by the server's
    /// operator: by the service account, and not on behalf of the owner or
    /// an admin (`org.usir.cause`). Who the admins are says nothing about
    /// it: somebody who is not in does not know them, or not any more.
    pub fn by_operator(&self, user: &UserId) -> bool {
        let member = self.members.get(user).filter(|member| member.cause.is_none());
        member.is_some_and(|member| self.is_service(&member.sender) == Some(true))
    }

    /// Why a server undid the last join of `user`, if one did: the
    /// community's, which removes them, or their own, which leaves in their
    /// name. Not on the word of the owner or an admin, who removed the
    /// member themselves.
    pub fn join_undone(&self, user: &UserId) -> Option<JoinUndone> {
        let member = self.members.get(user)?;
        let is_nobody = || self.role_of(&member.sender) == Role::Member;
        let by_a_server = &member.sender == user || self.is_service(&member.sender).unwrap_or_else(is_nobody);
        member.undone.filter(|_| by_a_server)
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
}

/// Which side does not deal with which, by a decision of an operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommunityBlock {
    /// The user's own server blocks the community.
    CommunityHere,
    /// The user's own server does not deal with the community's.
    ServerHere,
    /// The community's server does not deal with the user's.
    ServerThere,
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
    /// Left on their own, or invited again after that and not in.
    Left,
    /// Joined, and right after that a server undid it, for a limit that
    /// neither the owner nor an admin has a hand in; may join again later.
    JoinUndone {
        /// Which limit; `None` for one this version does not know.
        limit: Option<JoinLimit>,
        /// The most the server allows, if it said so.
        max: Option<u32>,
    },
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
    /// Out by a decision of an operator about a server or the community,
    /// not about the user; content on the phone stays.
    Blocked {
        /// Which.
        block: CommunityBlock,
    },
    /// Dissolved; content on the phone stays.
    Dissolved {
        /// When; `None` if the phone was off, and the account's server has
        /// the community no longer ([`SpaceState::gone`]).
        at: Option<Timestamp>,
    },
}

impl CommunityState {
    /// The account is not in the community, and waits for nothing there.
    pub fn is_out(&self) -> bool {
        match self {
            Self::Member | Self::Invited | Self::Applied => false,
            Self::Rejected
            | Self::Left
            | Self::JoinUndone { .. }
            | Self::Removed { .. }
            | Self::Banned { .. }
            | Self::Blocked { .. }
            | Self::Dissolved { .. } => true,
        }
    }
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
    /// The community's server rejected a change of this device after the
    /// app had stopped waiting for the outcome. Shown until this device
    /// writes that event again.
    ChangeRejected {
        /// The event type that was written.
        event_type: String,
        /// Why.
        reason: RejectReason,
    },
    /// The service account, which never has a device, showed one with
    /// encryption keys. It gets no keys of the channels
    /// (`KeyRuleAlert::CreatorDevice`). Shown until the engine starts anew.
    ServiceDevice,
    /// Somebody has been in an encrypted channel for a while without being
    /// in the community (`KeyRuleAlert::OutsideCommunity`): the member list
    /// does not have them, and they get no keys. Shown until they are out of
    /// the channel or in the community.
    Outsiders {
        /// Who. Empty for ordinary members, who see no account IDs.
        user_ids: Vec<UserId>,
    },
}

/// Who invited the user to a community.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inviter {
    /// An opaque handle of the account, as in [`MemberEntry::handle`].
    /// [`compute`] leaves it empty.
    pub handle: String,
    /// The account, which the app does not show.
    pub user_id: UserId,
    /// The name it gives itself; `None` if none came with the invitation.
    pub display_name: Option<String>,
}

/// The view of one community.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommunityView {
    /// The community.
    pub community: CommunityRef,
    /// Its name.
    pub name: String,
    /// Its picture; `None` without one, and while an invitation is all this
    /// device knows of the community.
    pub avatar: Option<String>,
    /// Its description.
    pub description: Option<String>,
    /// Where the current user is with it.
    pub state: CommunityState,
    /// Who sent the invitation, while it stands and this device knows.
    pub invited_by: Option<Inviter>,
    /// Since when; `None` for a member, and when this device does not know.
    pub since: Option<Timestamp>,
    /// The reason given when the application was turned down or the user
    /// was removed or banned, if any; `None` in every other state.
    pub reason: Option<String>,
    /// For a member: when the community will be dissolved, while the operator
    /// of its server is closing it. They can still take that back, and it can
    /// come a few minutes later than this.
    pub dissolves: Option<Timestamp>,
    /// The current user's role.
    pub role: Role,
    /// The nickname the user set for this community; `None` when they show
    /// there as in their global profile, and until this device knows.
    /// [`compute`] leaves it out.
    pub nickname: Option<String>,
    /// The picture the user set for this community, an `mxc://` URI; as
    /// `nickname`.
    pub own_avatar: Option<String>,
    /// How people join; `None` until the settings are known.
    pub join_mode: Option<JoinMode>,
    /// The other settings; `None` until they are known.
    pub settings: Option<SettingsView>,
    /// The channels, in order.
    pub channels: Vec<ChannelView>,
    /// What the user may do now.
    pub actions: Vec<Action>,
    /// Admins: applications waiting for review, as many as [`applications`]
    /// lists.
    pub applications: u32,
    /// Hints.
    pub hints: Vec<Hint>,
}

/// The settings in effect besides how people join, for the page on which the
/// owner changes them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsView {
    /// How many days the community's server keeps chat channel messages.
    pub retention_days: u32,
    /// Whether new members may see chat channel messages sent before they
    /// joined.
    pub history_visible: bool,
    /// Who may upload group files.
    pub file_uploaders: FileUploaders,
    /// The question applicants answer.
    pub join_question: Option<String>,
    /// What the community says in the directory; `None` if it never was in
    /// it.
    pub listing: Option<Listing>,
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
    if space.dissolved.is_some() {
        return CommunityState::Dissolved { at: space.dissolved };
    }
    let Some(member) = space.members.get(me) else {
        return CommunityState::Left;
    };
    if member.gone {
        return CommunityState::Dissolved { at: None };
    }
    if let Some(JoinUndone { limit, max, blocked }) = space.join_undone(me) {
        // The user's own server leaves in their name, the community's
        // removes them. The latter does not block its own community.
        let block = match (blocked, member.sender == *me) {
            (Some(Blocked::Server), true) => CommunityBlock::ServerHere,
            (Some(Blocked::Community), true) => CommunityBlock::CommunityHere,
            (Some(Blocked::Server), false) => CommunityBlock::ServerThere,
            (Some(Blocked::Community), false) | (None, _) => return CommunityState::JoinUndone { limit, max },
        };
        return CommunityState::Blocked { block };
    }
    match member.membership {
        Membership::Join => CommunityState::Member,
        Membership::Invite => CommunityState::Invited,
        Membership::Knock => CommunityState::Applied,
        Membership::Ban => CommunityState::Banned {
            by_operator: space.by_operator(me),
        },
        Membership::Leave if &member.sender == me => CommunityState::Left,
        Membership::Leave if member.previous == Some(Membership::Knock) => CommunityState::Rejected,
        // An invitation taken back removed nobody.
        Membership::Leave if member.previous == Some(Membership::Invite) => CommunityState::Left,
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
            access,
        });
    }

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
        frozen: space.frozen.is_some(),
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
    let applications = if actions.contains(&Action::ReviewApplications) {
        u32::try_from(applicants(space).count()).unwrap_or(u32::MAX)
    } else {
        0
    };
    if is_member
        && space.is_running()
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
        invited_by: match (state, space.members.get(me)) {
            (CommunityState::Invited, Some(own)) if own.sender != *me => Some(Inviter {
                handle: String::new(),
                user_id: own.sender.clone(),
                display_name: own.sender_name.clone(),
            }),
            _ => None,
        },
        since: match state {
            CommunityState::Member => None,
            CommunityState::Dissolved { at } => at,
            _ => space.members.get(me).and_then(|m| m.since),
        },
        reason: match state {
            CommunityState::Rejected | CommunityState::Removed { .. } | CommunityState::Banned { .. } => {
                space.members.get(me).and_then(|m| m.reason.clone())
            }
            _ => None,
        },
        dissolves: space.frozen.filter(|_| is_member),
        role,
        nickname: None,
        own_avatar: None,
        join_mode: space.settings.as_ref().map(|s| s.join_mode),
        settings: space.settings.as_ref().map(|s| SettingsView {
            retention_days: s.retention_days,
            history_visible: s.history_visible,
            file_uploaders: s.file_uploaders,
            join_question: space.join_question.clone(),
            listing: space.listing.clone(),
        }),
        channels: channel_views,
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
    /// The viewer's own entry.
    pub is_me: bool,
    /// Invited and not joined yet. In an encrypted community the keys of
    /// new messages go to such an account as well once a channel has
    /// invited it, so every member sees it in the list.
    pub invited: bool,
    /// The nickname in this community.
    pub display_name: Option<String>,
    /// The picture in this community.
    pub avatar: Option<String>,
    /// The role.
    pub role: Role,
    /// Muted until.
    pub muted_until: Option<Timestamp>,
    /// What the viewer may do to this member; to one who is invited, only
    /// take the invitation back ([`MemberAction::Remove`]) or ban.
    pub actions: Vec<MemberAction>,
}

/// Who sent a message in a channel.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sender {
    /// An opaque handle of the account, as in [`MemberEntry::handle`].
    pub handle: String,
    /// The nickname in this community. For somebody who is out, the one they
    /// left with, if this device knows it.
    pub display_name: Option<String>,
    /// The picture in this community.
    pub avatar: Option<String>,
    /// The role; `None` for somebody who is not in the community (any more).
    pub role: Option<Role>,
}

/// A handle that only tells an account apart from others, for a phone on
/// which nobody can do anything to it.
pub fn opaque(user: &UserId) -> String {
    let mut hasher = DefaultHasher::new();
    user.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// `user` as the sender of a message, whom `handle` stands for.
pub fn sender(space: &SpaceState, user: &UserId, handle: String) -> Sender {
    let known = space.members.get(user);
    let is_in = known.is_some_and(|m| m.membership == Membership::Join);
    Sender {
        handle,
        display_name: known.and_then(|m| m.display_name.clone()),
        avatar: known.and_then(|m| m.avatar.clone()),
        role: is_in.then(|| space.role_of(user)),
    }
}

/// The members of the community as `viewer` may see them, the owner first,
/// then admins, then members, each by nickname; after them those who are
/// invited and have not joined yet, in the same order. `handle` gives the
/// opaque handle of an account; `server_name` is the community's server.
pub fn members(
    space: &SpaceState,
    viewer: &UserId,
    server_name: &str,
    now: Timestamp,
    handle: impl Fn(&UserId) -> String,
) -> Vec<MemberEntry> {
    let viewer_role = space.role_of(viewer);
    let mut entries: Vec<MemberEntry> = space
        .members
        .iter()
        .filter(|(user, m)| listed(m) && space.service.as_ref() != Some(*user))
        .map(|(user, m)| MemberEntry {
            handle: handle(user),
            user_id: viewer_role.is_admin().then(|| user.clone()),
            is_me: user == viewer,
            invited: m.membership == Membership::Invite,
            display_name: m.display_name.clone(),
            avatar: m.avatar.clone(),
            role: space.role_of(user),
            muted_until: space.muted_until(user, now),
            actions: actions_on(space, viewer, user, server_name),
        })
        .collect();
    entries.sort_by(|a, b| {
        a.invited
            .cmp(&b.invited)
            .then_with(|| b.role.cmp(&a.role))
            .then_with(|| a.display_name.cmp(&b.display_name))
            .then_with(|| a.handle.cmp(&b.handle))
    });
    entries
}

/// What `viewer` may do to the account `user` now: to a member what the
/// roles allow; to one who is invited, take the invitation back or ban; to
/// anybody else who is not banned yet, an applicant for example, ban. To
/// oneself nothing: the roles give nobody anything over their own.
/// `server_name` is the community's server.
pub fn actions_on(space: &SpaceState, viewer: &UserId, user: &UserId, server_name: &str) -> Vec<MemberAction> {
    if space.service.as_ref() == Some(user) || space.membership_of(viewer) != Some(Membership::Join) {
        return Vec::new();
    }
    let (actor, target) = (space.role_of(viewer), space.role_of(user));
    let same_server = user.server_name() == Some(server_name);
    let membership = space.membership_of(user);
    MemberAction::ALL
        .into_iter()
        .filter(|action| match membership {
            Some(Membership::Join) => true,
            Some(Membership::Invite) => matches!(action, MemberAction::Remove | MemberAction::Ban),
            Some(Membership::Knock | Membership::Leave) | None => *action == MemberAction::Ban,
            Some(Membership::Ban) => false,
        })
        .filter(|action| roles::allowed_on(actor, target, *action, same_server, !space.is_running()))
        .collect()
}

/// Whether the member list shows this member: joined or invited.
pub(crate) fn listed(member: &SpaceMember) -> bool {
    matches!(member.membership, Membership::Join | Membership::Invite)
}

/// One account that is banned from the community, for the owner and admins.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BannedAccount {
    /// The account.
    pub user_id: UserId,
    /// Its last nickname in this community, if this device knows it: the
    /// ban itself does not name it.
    pub display_name: Option<String>,
    /// When it was banned.
    pub since: Option<Timestamp>,
    /// The reason given.
    pub reason: Option<String>,
    /// Who banned it; `None`: the server's operator, through the service
    /// account.
    pub by: Option<UserId>,
}

/// The accounts banned from the community as `viewer` may see them, the
/// latest ban first: for the owner and admins while the community is neither
/// dissolved nor being closed.
pub fn banned(space: &SpaceState, viewer: &UserId) -> Vec<BannedAccount> {
    let admin =
        space.membership_of(viewer) == Some(Membership::Join) && space.is_running() && space.role_of(viewer).is_admin();
    if !admin {
        return Vec::new();
    }
    let mut out: Vec<BannedAccount> = space
        .members
        .iter()
        .filter(|(_, m)| m.membership == Membership::Ban)
        .map(|(user, m)| BannedAccount {
            user_id: user.clone(),
            display_name: m.display_name.clone(),
            since: m.since,
            reason: m.reason.clone(),
            by: Some(m.sender.clone()).filter(|by| space.service.as_ref() != Some(by)),
        })
        .collect();
    out.sort_by(|a, b| b.since.cmp(&a.since).then_with(|| a.user_id.cmp(&b.user_id)));
    out
}

/// One application waiting for review.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Application {
    /// The applicant's account: the owner and admins review by it.
    pub user_id: UserId,
    /// The nickname the applicant knocked with.
    pub display_name: Option<String>,
    /// The answer to the join question, sent with the knock: not
    /// encrypted. The devices of all members and the servers involved get
    /// it, until the community's server erases it once the application is
    /// over.
    pub answer: Option<String>,
    /// When the applicant knocked.
    pub since: Option<Timestamp>,
}

/// Whoever knocked and has no answer yet. They stay there when the owner
/// changes how people join, and nobody can approve them until the community
/// asks for approval again.
fn applicants(space: &SpaceState) -> impl Iterator<Item = (&UserId, &SpaceMember)> {
    let members = space.members.iter();
    members.filter(|(_, m)| m.membership == Membership::Knock)
}

/// The applications `viewer` may review, the oldest first: for the owner
/// and admins of a community that asks for approval, while it is neither
/// dissolved nor being closed.
pub fn applications(space: &SpaceState, viewer: &UserId) -> Vec<Application> {
    let situation = Situation {
        join_mode: space.settings.as_ref().map_or(JoinMode::Open, |s| s.join_mode),
        file_uploaders: FileUploaders::Members,
        mute_all: false,
        muted: false,
        dissolved: space.dissolved.is_some(),
        frozen: space.frozen.is_some(),
    };
    let reviewer = space.membership_of(viewer) == Some(Membership::Join)
        && roles::allowed(space.role_of(viewer), Action::ReviewApplications, &situation);
    if !reviewer {
        return Vec::new();
    }
    let mut out: Vec<Application> = applicants(space)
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
    /// This device did, but stopped: the member's encryption identity is
    /// another one by now. An admin who completes the member confirms it
    /// first.
    pub identity_changed: bool,
}

/// The waiting list as `viewer` may see it, the longest waiting first: for
/// the owner and admins while the community is neither dissolved nor being
/// closed, without the viewer. `started_here`: for the members this device
/// approved, invited or completed, whether it stopped because their
/// encryption identity changed.
pub fn waiting(
    space: &SpaceState,
    viewer: &UserId,
    started_here: impl Fn(&UserId) -> Option<bool>,
) -> Vec<WaitingMember> {
    let admin =
        space.membership_of(viewer) == Some(Membership::Join) && space.is_running() && space.role_of(viewer).is_admin();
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
            continued_here: started_here(&p.user_id) == Some(false),
            identity_changed: started_here(&p.user_id) == Some(true),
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
            replaced: None,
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
        SpaceState {
            service: Some(w.service.clone()),
            ..SpaceState::from_entries(w.entries.clone())
        }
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

    fn joined(via: JoinedVia) -> ChannelState {
        ChannelState {
            membership: Some(Membership::Join),
            joined_at: Some(Timestamp::from_millis(2_000)),
            joined_via: via,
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

    /// Whatever name or picture they take meanwhile; also when the space is
    /// read anew, which gives only the last event of each.
    #[test]
    fn members_are_in_since_they_joined() {
        let bob = user("bob");
        let at = |ms: i64, membership: &str| StateEntry {
            ts: Some(Timestamp::from_millis(ms)),
            ..member(&bob, &bob, membership)
        };
        let since = |space: &SpaceState| space.members[&bob].since.map(Timestamp::as_millis);
        let mut space = SpaceState::default();
        for (event, expected) in [
            (at(10, "invite"), 10),
            (at(15, "invite"), 15),
            (at(20, "join"), 20),
            (at(30, "join"), 20),
            (at(40, "leave"), 40),
            (at(50, "join"), 50),
            (at(60, "join"), 50),
        ] {
            space.apply(&event);
            assert_eq!(since(&space), Some(expected));
        }
        for (event, expected) in [
            (at(70, "join"), 50),
            (at(80, "leave"), 80),
            (at(90, "join"), 90),
            (at(95, "join"), 90),
        ] {
            space.replace(SpaceState::from_entries([event]));
            assert_eq!(since(&space), Some(expected));
        }
        let unknown = StateEntry {
            ts: None,
            ..at(0, "join")
        };
        space.apply(&unknown);
        assert_eq!(since(&space), Some(90));
    }

    /// Neither a device nor a server always names everybody.
    #[test]
    fn whoever_is_not_named_stays() {
        let users = ["bob", "eve"].map(user);
        let mut space = SpaceState::from_entries(users.iter().map(|user| member(user, user, "join")));
        space.replace(SpaceState::from_entries([member(&users[0], &users[0], "leave")]));
        let now = users.map(|user| space.membership_of(&user));
        assert_eq!(now, [Some(Membership::Leave), Some(Membership::Join)]);
    }

    /// Whatever the server shows of the space later, and when it is read anew.
    #[test]
    fn what_the_space_was_created_as_holds_for_good() {
        let w = world("open", true);
        let creation = |origin: serde_json::Value| RoomCreation {
            creator: w.service.clone(),
            content: json!({ "room_version": "12", events::ORIGIN_FIELD: origin }),
        };
        for (origin, encrypted) in [
            (json!({ "v": 1, "encrypted": true }), true),
            (json!({ "v": 1, "encrypted": false }), false),
            (json!({ "v": 1 }), false),
        ] {
            let mut space = SpaceState::from_entries(w.entries.clone());
            assert_eq!(space.service, None);
            space.created(&creation(origin));
            for _ in 0..2 {
                assert_eq!(space.service, Some(w.service.clone()));
                assert_eq!((space.encrypted(), space.unencrypted()), (encrypted, !encrypted));
                space.replace(SpaceState::from_entries(w.entries.clone()));
            }
        }

        // It may have become encrypted since: only then can anyone knock.
        let mut entries = w.entries.clone();
        let knock = json!({ "membership": "knock" });
        entries.push(entry("m.room.member", w.bob.as_str(), &w.bob, knock));
        let mut space = SpaceState::from_entries(entries);
        space.created(&creation(json!({ "v": 1, "encrypted": false })));
        assert!(space.encrypted());
    }

    #[test]
    fn the_status_lists_the_channels() {
        let mut space = space_of(&world("open", true));
        assert!(space.lists(&RoomId::new("!g")) && !space.lists(&RoomId::new("!x")));
        space.status = None;
        assert!(!space.lists(&RoomId::new("!g")));
    }

    #[test]
    fn a_member_sees_channels_and_member_actions() {
        let w = world("open", true);
        let space = space_of(&w);
        let mut rooms = BTreeMap::new();
        rooms.insert(RoomId::new("!g"), joined(JoinedVia::OnTheirOwn));
        rooms.insert(RoomId::new("!a"), joined(JoinedVia::Reconciler));
        let view = compute(&reference(), &space, &w.alice, &rooms, &context());
        assert_eq!(view.name, "读书会");
        assert_eq!(view.state, CommunityState::Member);
        assert_eq!(view.role, Role::Member);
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
        rooms.insert(RoomId::new("!f"), joined(JoinedVia::Invitation));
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

    /// The owner stops taking applications while one is open: it is counted
    /// where it can be reviewed, as the list has it.
    #[test]
    fn applications_count_only_where_they_can_be_reviewed() {
        for (join_mode, waiting) in [("approval", 1), ("invite", 0), ("open", 0)] {
            let mut w = world(join_mode, true);
            w.entries.push(member(&w.bob, &w.bob, "knock"));
            let mut space = space_of(&w);
            let count = |space: &SpaceState, viewer: &UserId| {
                let view = compute(&reference(), space, viewer, &BTreeMap::new(), &context());
                assert_eq!(view.applications as usize, applications(space, viewer).len());
                view.applications
            };
            assert_eq!(count(&space, &w.owner), waiting, "{join_mode}");
            assert_eq!(count(&space, &w.admin), waiting, "{join_mode}");
            assert_eq!(count(&space, &w.alice), 0, "{join_mode}");
            space.dissolved = Some(Timestamp::from_millis(9_000));
            assert_eq!(count(&space, &w.owner), 0, "{join_mode}, dissolved");
        }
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
            waiting(&space, &w.admin, |u| (u == &alice).then_some(false)),
            [WaitingMember {
                user_id: w.alice.clone(),
                display_name: Some("alice".into()),
                since: Timestamp::from_millis(5_000),
                channels: vec!["files".into(), "general".into()],
                continued_here: true,
                identity_changed: false,
            }]
        );
        // Started by another device, and stopped by this one.
        let seen = waiting(&space, &w.owner, |u| (u == &alice).then_some(true));
        let marks: Vec<_> = seen.iter().map(|m| (m.continued_here, m.identity_changed)).collect();
        assert_eq!(marks, [(false, true), (false, false)]);
        assert!(waiting(&space, &w.alice, |_| Some(false)).is_empty());
        assert!(waiting(&space, &w.bob, |_| Some(false)).is_empty());
    }

    #[test]
    fn history_rules_of_joined_channels() {
        let w = world("approval", true);
        let space = space_of(&w);
        let mut rooms = BTreeMap::new();
        rooms.insert(RoomId::new("!g"), joined(JoinedVia::OnTheirOwn));
        rooms.insert(RoomId::new("!a"), joined(JoinedVia::Invitation));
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
            rooms.insert(RoomId::new("!g"), joined(JoinedVia::Invitation));
            rooms.insert(RoomId::new("!a"), joined(JoinedVia::Invitation));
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

    /// Whoever lifts a ban puts nobody out: a member is out by the ban, and
    /// who was out before is so as before.
    #[test]
    fn whose_ban_is_lifted_is_out_as_before() {
        let w = world("approval", true);
        let (alice, admin, service) = (&w.alice, &w.admin, &w.service);
        let removed = |by_operator| CommunityState::Removed { by_operator };
        let cases = [
            (
                vec![(alice, "join"), (admin, "ban"), (service, "leave")],
                removed(false),
                2,
            ),
            (
                vec![(alice, "join"), (service, "ban"), (admin, "leave")],
                removed(true),
                2,
            ),
            (
                vec![(alice, "knock"), (admin, "ban"), (admin, "leave")],
                CommunityState::Rejected,
                2,
            ),
            (
                vec![(admin, "invite"), (admin, "ban"), (admin, "leave")],
                CommunityState::Left,
                2,
            ),
            (
                vec![(alice, "join"), (alice, "leave"), (admin, "ban"), (service, "leave")],
                CommunityState::Left,
                2,
            ),
            (
                vec![(alice, "join"), (service, "leave"), (admin, "ban"), (admin, "leave")],
                removed(true),
                2,
            ),
            (
                vec![(alice, "knock"), (admin, "leave"), (service, "ban"), (admin, "leave")],
                CommunityState::Rejected,
                2,
            ),
            // Let in after all, and out by the ban.
            (
                vec![
                    (alice, "knock"),
                    (admin, "leave"),
                    (admin, "invite"),
                    (service, "ban"),
                    (admin, "leave"),
                ],
                CommunityState::Left,
                4,
            ),
        ];
        for (events, state, out) in cases {
            // The device can have missed the ban of somebody who was out, or
            // that they were invited before it.
            let misses = if events.len() > 3 {
                vec![None, Some(2)]
            } else {
                vec![None]
            };
            for missed in misses {
                let mut space = SpaceState {
                    service: Some(service.clone()),
                    ..SpaceState::default()
                };
                let mut replaced = None;
                for (n, (sender, membership)) in (1..).zip(&events) {
                    let content = json!({ "membership": membership, "reason": format!("第 {n} 次") });
                    let entry = StateEntry {
                        ts: Some(Timestamp::from_millis(n * 1_000)),
                        replaced: replaced.replace(content.clone()),
                        ..entry("m.room.member", alice.as_str(), sender, content)
                    };
                    if missed == usize::try_from(n - 1).ok() {
                        continue;
                    }
                    space.apply(&entry);
                    let once = space.clone();
                    space.apply(&entry);
                    assert_eq!(space, once, "{events:?}: the same event again");
                }
                assert_eq!(community_state(&space, alice), state, "{events:?}, missed {missed:?}");
                let own = &space.members[alice];
                assert_eq!(own.since, Some(Timestamp::from_millis(out * 1_000)), "{events:?}");
                assert_eq!(own.reason, Some(format!("第 {out} 次")), "{events:?}");
            }
        }
    }

    /// A device can hear of the end of a ban alone. Then the member is out by
    /// that, and what they were before says how.
    #[test]
    fn a_ban_of_which_only_the_end_is_heard_put_the_member_out() {
        let w = world("approval", true);
        let (alice, admin) = (&w.alice, &w.admin);
        let removed = CommunityState::Removed { by_operator: false };
        for (sender, before, state) in [
            (alice, "join", removed),
            (alice, "knock", CommunityState::Rejected),
            (admin, "invite", CommunityState::Left),
        ] {
            for is_known_to_be_out in [false, true] {
                let mut space = SpaceState {
                    service: Some(w.service.clone()),
                    ..SpaceState::default()
                };
                let content = json!({ "membership": before });
                space.apply(&entry("m.room.member", alice.as_str(), sender, content));
                if is_known_to_be_out {
                    space.gone(alice);
                }
                let content = json!({ "membership": "leave", "reason": "算了" });
                space.apply(&StateEntry {
                    replaced: Some(json!({ "membership": "ban" })),
                    ..entry("m.room.member", alice.as_str(), admin, content)
                });
                assert_eq!(community_state(&space, alice), state, "{before}, {is_known_to_be_out}");
                assert_eq!(space.members[alice].reason.as_deref(), Some("算了"));
                assert!(!space.is_unexplained(alice));
            }
        }
    }

    /// A device can hear of the end of an invitation or an application alone,
    /// which both came and went while it was off.
    #[test]
    fn what_ended_is_shown_also_to_who_did_not_hear_of_it() {
        let w = world("approval", true);
        let (alice, admin, service) = (&w.alice, &w.admin, &w.service);
        for (missed, state) in [("invite", CommunityState::Left), ("knock", CommunityState::Rejected)] {
            let mut space = SpaceState {
                service: Some(service.clone()),
                ..SpaceState::default()
            };
            let events = [
                (alice, "join", None),
                (service, "leave", Some("join")),
                (admin, "leave", Some(missed)),
            ];
            for (sender, membership, replaced) in events {
                let content = json!({ "membership": membership });
                space.apply(&StateEntry {
                    replaced: replaced.map(|before| json!({ "membership": before })),
                    ..entry("m.room.member", alice.as_str(), sender, content)
                });
            }
            assert_eq!(community_state(&space, alice), state, "{missed}");
        }
    }

    #[test]
    fn a_join_that_a_server_undid_says_why() {
        let mut w = world("open", true);
        let (alice, admin, owner, service) = (w.alice.clone(), w.admin.clone(), w.owner.clone(), w.service.clone());
        let undone = |sender: &UserId, membership: &str, limit: &str, max: u32| {
            let error = json!({ "errcode": "USIR_COMMUNITY_LIMIT_EXCEEDED", "limit": limit, "max": max });
            let cause = json!({ "v": 1, "event_id": "$join", "error": error });
            entry(
                "m.room.member",
                alice.as_str(),
                sender,
                json!({ "membership": membership, "reason": "满了", events::CAUSE_FIELD: cause }),
            )
        };
        let state = |w: &World| community_state(&space_of(w), &alice);

        // The community's server: it is full.
        w.entries.push(undone(&service, "leave", "members", 5000));
        let full = CommunityState::JoinUndone {
            limit: Some(JoinLimit::Members),
            max: Some(5000),
        };
        assert_eq!(state(&w), full);
        let view = compute(&reference(), &space_of(&w), &alice, &BTreeMap::new(), &context());
        assert_eq!((view.state, view.reason), (full, None));
        assert!(view.actions.is_empty());
        // Joined after all.
        w.entries.push(member(&alice, &alice, "join"));
        assert_eq!(state(&w), CommunityState::Member);
        // Her own server, in her name: she did not leave herself.
        w.entries.push(undone(&alice, "leave", "joined_communities", 200));
        assert_eq!(
            state(&w),
            CommunityState::JoinUndone {
                limit: Some(JoinLimit::JoinedCommunities),
                max: Some(200),
            }
        );
        // The owner and admins remove members themselves, whatever they
        // write; and only a leave undoes a join.
        for who in [&admin, &owner] {
            w.entries.push(undone(who, "leave", "members", 5000));
            assert_eq!(state(&w), CommunityState::Removed { by_operator: false }, "{who}");
        }
        w.entries.push(undone(&service, "ban", "members", 5000));
        assert_eq!(state(&w), CommunityState::Banned { by_operator: false });
        // An admin's own server, in the admin's name.
        w.entries.push(StateEntry {
            state_key: admin.to_string(),
            ..undone(&admin, "leave", "joined_communities", 200)
        });
        assert!(matches!(
            community_state(&space_of(&w), &admin),
            CommunityState::JoinUndone { max: Some(200), .. }
        ));
        // It can be undone before this device reads the space, which says
        // who the service account is.
        let mut unread = SpaceState::default();
        unread.apply(&undone(&service, "leave", "members", 5000));
        assert_eq!(community_state(&unread, &alice), full);
        // The end of the community comes before how it was left.
        w.entries.push(undone(&service, "leave", "members", 5000));
        w.entries.push(entry(
            events::DISSOLVED,
            "",
            &owner,
            json!({ "v": 1, "dissolved_ts": 9_000 }),
        ));
        assert!(matches!(state(&w), CommunityState::Dissolved { .. }));
    }

    /// What the leave says of a blocked server or community counts for the
    /// server that sent it.
    #[test]
    fn a_member_who_is_out_because_of_a_block_learns_whose() {
        const SERVER: &str = "USIR_GOVERNANCE_SERVER_BLOCKED";
        const COMMUNITY: &str = "USIR_GOVERNANCE_COMMUNITY_BLOCKED";
        let mut w = world("approval", true);
        let (alice, admin, service) = (w.alice.clone(), w.admin.clone(), w.service.clone());
        let blocked = |block| CommunityState::Blocked { block };
        for (sender, code, expected) in [
            (&alice, COMMUNITY, blocked(CommunityBlock::CommunityHere)),
            (&alice, SERVER, blocked(CommunityBlock::ServerHere)),
            (&service, SERVER, blocked(CommunityBlock::ServerThere)),
            // It would have closed the community.
            (
                &service,
                COMMUNITY,
                CommunityState::JoinUndone { limit: None, max: None },
            ),
            (&admin, SERVER, CommunityState::Removed { by_operator: false }),
        ] {
            w.entries.push(member(&alice, &alice, "join"));
            assert_eq!(community_state(&space_of(&w), &alice), CommunityState::Member);
            w.entries.push(StateEntry {
                ts: Some(Timestamp::from_millis(7_000)),
                ..entry(
                    "m.room.member",
                    alice.as_str(),
                    sender,
                    json!({
                        "membership": "leave",
                        events::CAUSE_FIELD: { "v": 1, "event_id": "$join", "error": { "errcode": code } },
                    }),
                )
            });
            let view = compute(&reference(), &space_of(&w), &alice, &BTreeMap::new(), &context());
            assert_eq!(view.state, expected, "{sender} {code}");
            assert_eq!(view.since, Some(Timestamp::from_millis(7_000)));
            assert_eq!((view.reason, view.actions.len()), (None, 0));
        }
    }

    #[test]
    fn the_view_says_since_when() {
        let mut w = world("approval", true);
        let (alice, admin, owner) = (w.alice.clone(), w.admin.clone(), w.owner.clone());
        let since = |w: &World| {
            compute(&reference(), &space_of(w), &alice, &BTreeMap::new(), &context())
                .since
                .map(Timestamp::as_millis)
        };
        assert_eq!(since(&w), None, "a member");
        let steps = [
            (&admin, "leave"),
            (&alice, "knock"),
            (&admin, "leave"),
            (&admin, "invite"),
            (&alice, "leave"),
            (&admin, "ban"),
        ];
        for (at, (sender, membership)) in (2_000..).zip(steps) {
            w.entries.push(StateEntry {
                ts: Some(Timestamp::from_millis(at)),
                ..member(&alice, sender, membership)
            });
            assert_eq!(since(&w), Some(at), "{membership}");
        }
        w.entries.push(entry(
            events::DISSOLVED,
            "",
            &owner,
            json!({ "v": 1, "dissolved_ts": 9_000 }),
        ));
        let dissolved = space_of(&w).dissolved.expect("dissolved");
        assert_eq!(since(&w), Some(dissolved.as_millis()), "dissolved");
        // Nothing known of the account, and a community without her.
        w.entries.retain(|e| e.event_type != events::DISSOLVED);
        w.entries.retain(|e| e.state_key != alice.as_str());
        assert_eq!(since(&w), None, "never seen");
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
                at: Some(Timestamp::from_millis(9_000))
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
        assert_eq!(SpaceState::from_entries(w.entries.clone()).mutes.len(), 1);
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
    fn a_nickname_stays_with_who_is_taken_out() {
        let mut w = world("open", true);
        let own = |membership: &str| {
            let content = json!({ "membership": membership });
            entry("m.room.member", w.alice.as_str(), &w.alice, content)
        };
        // Who drops the nickname has none.
        let (unnamed, left) = (own("join"), own("leave"));
        let ban = |user: &UserId| {
            let content = json!({ "membership": "ban", "reason": "骚扰" });
            entry("m.room.member", user.as_str(), &w.admin, content)
        };
        let bans = [ban(&w.alice), ban(&user("stranger"))];
        let handle = |u: &UserId| u.localpart().unwrap_or_default().to_owned();
        let name = |w: &World| {
            let list = members(&space_of(w), &w.owner, SERVER, Timestamp::from_millis(0), handle);
            let alice = list.into_iter().find(|m| m.handle == "alice").unwrap();
            alice.display_name
        };
        assert_eq!(name(&w).as_deref(), Some("alice"));
        w.entries.push(unnamed);
        assert_eq!(name(&w), None);

        // A ban does not name whom it is for: the last nickname counts, of
        // an account that left before as well.
        w.entries.push(member(&w.alice, &w.alice, "join"));
        w.entries.push(left);
        w.entries.extend(bans);
        let banned = banned(&space_of(&w), &w.owner);
        let names: Vec<_> = banned
            .iter()
            .map(|b| (b.user_id.localpart(), b.display_name.as_deref()))
            .collect();
        assert_eq!(names, [(Some("alice"), Some("alice")), (Some("stranger"), None)]);
    }

    /// They may have taken the name while the app was off, and gone since.
    /// The event of that says how they showed before it.
    #[test]
    fn who_goes_shows_as_they_did_last() {
        let bob = user("bob");
        let shown =
            |name: &str, picture: &str| json!({ "membership": "join", "displayname": name, "avatar_url": picture });
        let with = |content: Value, replaced: Option<Value>| StateEntry {
            replaced,
            ..entry("m.room.member", bob.as_str(), &bob, content)
        };
        let out = |membership: &str| json!({ "membership": membership });
        let joined = with(shown("鲍勃", "mxc://a/1"), None);
        let newer = Some(shown("小鲍", "mxc://a/2"));
        let unnamed = Some(json!({ "membership": "join", "displayname": null }));
        let own = with(json!({ "membership": "leave", "displayname": "走了" }), newer.clone());
        for (events, name, picture) in [
            (
                vec![joined.clone(), with(out("leave"), None)],
                Some("鲍勃"),
                Some("mxc://a/1"),
            ),
            (
                vec![joined.clone(), with(out("leave"), newer.clone())],
                Some("小鲍"),
                Some("mxc://a/2"),
            ),
            (vec![with(out("ban"), newer.clone())], Some("小鲍"), Some("mxc://a/2")),
            (vec![joined.clone(), own], Some("走了"), Some("mxc://a/2")),
            (
                vec![joined.clone(), with(out("leave"), unnamed)],
                None,
                Some("mxc://a/1"),
            ),
            // A ban after that has nothing to add.
            (
                vec![with(out("leave"), newer.clone()), with(out("ban"), Some(out("leave")))],
                Some("小鲍"),
                Some("mxc://a/2"),
            ),
            // Whoever is in shows as the event says.
            (vec![joined.clone(), with(out("join"), newer)], None, None),
        ] {
            let space = SpaceState::from_entries(events);
            let sender = sender(&space, &bob, String::new());
            assert_eq!(
                (sender.display_name.as_deref(), sender.avatar.as_deref()),
                (name, picture)
            );
        }
    }

    #[test]
    fn those_invited_are_listed_after_the_members() {
        let mut w = world("approval", true);
        let (dave, erin) = (user("dave"), user("erin"));
        w.entries.extend([
            member(&w.bob, &w.admin, "invite"),
            // By the server's operator: members see that one too.
            member(&dave, &w.service, "invite"),
            member(&erin, &w.admin, "invite"),
            member(&erin, &erin, "leave"),
        ]);
        let space = space_of(&w);
        let handle = |u: &UserId| u.localpart().unwrap_or_default().to_owned();
        let list = |viewer: &UserId| members(&space, viewer, SERVER, Timestamp::from_millis(0), handle);
        for viewer in [&w.owner, &w.admin, &w.alice] {
            let shown: Vec<_> = list(viewer).into_iter().map(|m| (m.handle, m.invited)).collect();
            let expected = [
                ("owner", false),
                ("admin", false),
                ("alice", false),
                ("bob", true),
                ("dave", true),
            ];
            assert_eq!(shown, expected.map(|(handle, invited)| (handle.to_owned(), invited)));
        }
        let actions = |viewer: &UserId| list(viewer)[3].actions.clone();
        let take_back = [MemberAction::Remove, MemberAction::Ban];
        assert_eq!(actions(&w.owner), take_back);
        assert_eq!(actions(&w.admin), take_back);
        assert_eq!(actions(&w.alice), []);
        assert_eq!(list(&w.alice)[3].user_id, None);
    }

    #[test]
    fn the_view_has_the_settings_to_change() {
        let mut w = world("approval", false);
        let settings = |w: &World| compute(&reference(), &space_of(w), &w.owner, &BTreeMap::new(), &context()).settings;
        let at_first = SettingsView {
            retention_days: 30,
            history_visible: false,
            file_uploaders: FileUploaders::Members,
            join_question: None,
            listing: None,
        };
        assert_eq!(settings(&w), Some(at_first.clone()));

        let question = json!({ "v": 1, "question": "为什么？" });
        w.entries.push(entry(events::JOIN_QUESTION, "", &w.owner, question));
        let listing = json!({ "v": 1, "listed": false, "category": "reading", "tags": ["读书"], "lang": "zh-Hans" });
        w.entries.push(entry(events::LISTING, "", &w.owner, listing));
        let owner = w.owner.as_str();
        let content = json!({ "v": 1, "owner": owner, "join_mode": "approval", "retention_days": 7,
                              "history_visible": true, "file_uploaders": "admins" });
        w.entries.push(entry(events::SETTINGS, "", &w.owner, content));
        let changed = SettingsView {
            retention_days: 7,
            history_visible: true,
            file_uploaders: FileUploaders::Admins,
            join_question: Some("为什么？".into()),
            listing: Some(Listing {
                listed: false,
                category: Some("reading".into()),
                tags: vec!["读书".into()],
                lang: Some("zh-Hans".into()),
            }),
        };
        assert_eq!(settings(&w), Some(changed));

        // The question is taken back with empty content.
        w.entries.push(entry(events::JOIN_QUESTION, "", &w.owner, json!({})));
        assert_eq!(settings(&w).unwrap().join_question, None);
        // Not known, like how people join.
        w.entries.retain(|e| e.event_type != events::SETTINGS);
        assert_eq!(settings(&w), None);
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
