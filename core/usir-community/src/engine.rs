// SPDX-License-Identifier: AGPL-3.0-only

//! The community engine: follows the communities of the logged-in account
//! on Matrix (C2) and acts for the member as ADR 0002 and [`crate::invites`]
//! say.
//!
//! [`Engine`] reads the space of each community with `room_state` and keeps
//! it current from the sync items it is handed, together with the account's
//! own membership in every channel. From that it computes the
//! [`CommunityView`]s and member lists behind C1's `CommunitiesApi` and
//! `Community`. What it does on its own:
//!
//! - After an open community is joined, the reconciler joins a member of the
//!   community's server to the channels; the app of a member on another
//!   server joins them itself, by the restricted rule. Until that server
//!   has heard of the member it refuses them (#76), in a community of
//!   thousands for minutes: the app tries again, less and less often, for as
//!   long as it takes.
//! - It accepts the invitation to a space the member applied to, on
//!   whichever device, and every invitation to a channel of a joined space;
//!   any other invitation is left to the user. An invitation that comes
//!   before the space lists its room is accepted once the space does.
//! - In an encrypted community, a chat channel still without an invitation
//!   24 hours after the member joined the space is joined without the
//!   history ([`Engine::tick`]), if the community's waiting list, read again
//!   for this, still names the member with it: an invitation sent while the
//!   phone was off comes with the next sync. Announcements and group files
//!   wait for an admin.
//! - It sets [`KeyRule::Community`] on every channel the member is in, after
//!   each start and each join, so that only the members of the space get
//!   room keys, and never the service account, and passes the rule's alerts
//!   on for the user. The channels of an open community get
//!   [`KeyRule::Unencrypted`].
//! - When the member joins a room it does not know, on another device for
//!   example, it checks whether the room is a community's space and follows
//!   it if so. It does the same when the account is invited to one, or
//!   applied to one on another device, with what came along to show.
//!
//! A channel is a room that the space's status lists and that the creator of
//! the space created, the service account. The status alone comes from a
//! server, which could list any room: a direct chat of the member, to get
//! the rule of a community's channel onto it and add a reader, or a channel
//! of another community, whose messages the next approval would then hand
//! over. So the engine strikes off what another account created and what
//! the archive has as a direct chat ([`SpaceState::disown`]): it sets no
//! key rule there, joins and invites nobody, and leaves again what it had
//! joined on the status's word. As long as it does not know who created a
//! room, the engine accepts no invitation to it and hands over nothing in
//! it, and the member can write nothing there. Two communities of one
//! server have the same creator: into a room that both of them have had,
//! this device invites nobody. Who created a room the member's own server
//! says, and the device cannot check it yet. It keeps what it heard first
//! ([`SpaceState::confirmed`]): a server that changes its word later takes
//! no channel from its community. One that never told the truth does.
//!
//! The engine keeps its communities in the archive's module records
//! ([`ARCHIVE_MODULE`]): the community, its space without the ordinary
//! members, and the member's own state in each channel; and apart from
//! that, for this device alone, what it has at hand there. After a restart
//! [`Engine::start`] reads them back, reads each space again and sets the key
//! rules anew; a space it cannot read keeps what the archive had.
//!
//! A community that asked for approval or an invitation once stays encrypted
//! for good (R09-11). The engine keeps that it saw one do so
//! ([`SpaceState::encrypted`]) and which channels it had, also over
//! restarts. From then on it believes no server that says anyone may join,
//! or that lists a channel in an open community: the server would only have
//! to withhold the channel's encryption too, and the member's messages would
//! go out readable for it.
//!
//! One operation runs at a time, so that reading a space never overwrites a
//! change that a sync item brought meanwhile. [`Engine::handle`] may wait
//! out rate limits, so it should run on the engine's own subscription to the
//! gateway, where it holds up no other module. Batches of channel
//! invitations, which can take minutes, run one at a time among themselves
//! and beside the operations: they hold up neither the sync nor what the
//! user does meanwhile.
//!
//! For the owner and admins it lists the applications, approves and
//! rejects them, invites people and completes the channel invitations the
//! reconciler's waiting list names, handing over each channel's earlier
//! messages with the invitation (WP3's `invite_with_history`): all of them
//! in announcements and group files, those of the retention period in chat
//! channels. In an encrypted community it first checks who each of these
//! people is, by WP4's identity rules, so that no server gets the messages
//! by putting devices of its own in their place: it refuses with one of
//! [`crate::codes`], or asks the user to confirm
//! ([`Engine::confirm_identity`]).
//!
//! The invitations a device started, by approving, inviting or completing,
//! it sees through on its own: the archive keeps the members, and
//! [`Engine::tick`] goes on with what the waiting list still names for
//! them, after a restart, once the network is back or the next day's
//! budget of system files is there. What another device started it
//! completes only when an admin asks ([`Engine::complete_invites`]): the
//! list comes from the server, and an operator who let an account in
//! itself, in the owner's name or not, would otherwise get the channels'
//! earlier messages for it from any admin's phone. That keeps the privacy
//! notes' promise (`docs/privacy/points.md`, 二.3) that such an account reads
//! only what comes after it.
//!
//! Approving, inviting and completing can take minutes: a channel's
//! earlier messages mean a bundle of keys to upload, and the server may ask
//! to wait. They tell a [`Reporter`] how far they have come, and stop when
//! that asks, with `ErrorKind::Cancelled`. What went out stays; this device
//! then no longer goes on with the member, so that an admin decides again.
//!
//! The owner and admins change the community with [`Engine::change`], from
//! its name to its end: it writes the desired state into the space and
//! waits for the reconciler's result ([`crate::ops`]), so that a change that
//! did not take effect fails with the reason. One that the community's
//! server rejects only after the wait shows in the view
//! ([`Hint::ChangeRejected`]). [`Engine::remove`] and [`Engine::ban`] take
//! people out.
//!
//! An applicant learns how an application ended from the community's
//! server: Matrix tells only the servers in the space, so the server's
//! service account sends `org.usir.community.application_closed` (C4) to
//! every device of the applicant, not encrypted (#296). Anyone can send an
//! unencrypted to-device message, so the engine takes it only from the
//! account that created the space (as the knock's stripped state says),
//! which must be on the community's server, for a space the member applied
//! to, for the application waiting now and once per event. The community
//! then shows as turned down, banned or dissolved, and an invitation to it
//! is no longer accepted on its own. The applicant's server goes on taking
//! the application for a waiting one, so the engine takes it back there.
//!
//! The nickname of the account in a community ([`Engine::set_nickname`]) is
//! kept in the account data of its space; the engine writes it into the
//! account's member events in the space and its channels, and again when the
//! server put the global name there.
//!
//! Still to come: creating and previewing communities (WP3's `ServerApi`),
//! and the unread counts of the channels (WP3's channel conversations).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;
use std::time::Duration;

use futures::future::{Either, select};
use futures::lock::{Mutex as OpLock, MutexGuard as OpGuard};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use usir_types::archive::{ConversationKind, Mutation};
use usir_types::error::codes;
use usir_types::identity::{IdentityProvider, ShownIdentity};
use usir_types::matrix::codes::{PEER_KEY_CHANGED, RESTRICTED_JOIN_DENIED};
use usir_types::matrix::{KeyRule, KeyRuleAlert, RoomEvent, RoomProfile, SyncItem, ToDeviceEvent};
use usir_types::{
    Archive, Clock, ErrorKind, EventId, MasterKey, MatrixGateway, Result, Rng, RoomId, Timestamp, UserId, UsirError,
};

use crate::codes::{ALREADY_MEMBER, BANNED, IDENTITY_CHANGED};
use crate::events::{self, ApplicationClosed, ApplicationOutcome, ChannelKind, PendingInvite, RejectReason};
use crate::flows::{self, Batch, Reporter, Sent, Step};
use crate::invites::{self, InviteDecision, ListedChannel, Membership, PlannedInvite, Waiting};
use crate::ops::{Changes, Unheard};
use crate::retry::{RetryPolicy, with_retries};
use crate::roles::Action;
use crate::view::{
    self, Application, BannedAccount, ChannelAccess, ChannelState, CommunityRef, CommunityView, Context, Hint,
    JoinedVia, MemberEntry, SpaceMember, SpaceState, StateEntry, WaitingMember, earlier,
};

mod identity;
mod manage;
mod outside;
mod pins;
mod profile;

use identity::identity_changed;
pub use identity::{DirectContacts, Registered};
pub use manage::{CONFIRM_WITHIN, Change, Effect};
pub use pins::MAX_PINNED;
use profile::{Look, OwnProfile};

/// The archive module of the engine's records. Each community has one keyed
/// `space/` and the room ID of its space, with what the account knows of the
/// community, and, while there is something in it, one keyed `device/` and
/// the same ID, with what this device has at hand. A backup or a new phone
/// takes only the first along.
pub const ARCHIVE_MODULE: &str = "community";

const RECORD_PREFIX: &str = "space/";
const DEVICE_RECORD_PREFIX: &str = "device/";
const RECORD_VERSION: u32 = 1;

/// How long the engine waits before it tries again an invitation or a join
/// that failed for a reason that passes, such as the network.
pub const RETRY_AFTER: Duration = Duration::from_secs(60);

/// The longest the app waits before it asks again to be let into the
/// channels of a community whose server has not heard of the member yet,
/// doubling from [`RETRY_AFTER`].
const MAX_JOIN_WAIT: Duration = Duration::from_secs(60 * 60);

/// How long this device goes on with the channel invitations of a member it
/// approved, invited or completed, while some have not gone out: a month.
pub const CONTINUE_FOR: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The longest a member's invitations are put off after they failed for a
/// reason of the member's own, doubling from [`RETRY_AFTER`].
const MAX_BACKOFF: Duration = Duration::from_secs(24 * 60 * 60);

/// The server counts the budget of system files per day in UTC
/// (`usir_synapse/media/uploads.py`).
const BUDGET_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Devices waiting for the next day's budget spread their tries over this
/// long after midnight UTC.
const NEXT_DAY_SPREAD: Duration = Duration::from_secs(10 * 60);

/// How far the phone's clock may be ahead of the community server's: a
/// notice that an application ended, sent for an event this much older than
/// the application, concerns an earlier one.
const CLOCK_SKEW: Duration = Duration::from_secs(2 * 60);

/// How long a notice that an application ended waits for the device to
/// learn who created the space, after which it is dropped.
const CLOSING_KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// Something for the C1 objects to pass on to the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The view, the channels or the members of the community with this
    /// space changed, or the engine started following it, or stopped:
    /// [`Engine::view`] then has none.
    Changed(RoomId),
    /// The pinned announcements of the community with this space changed:
    /// [`Engine::pinned`] has them.
    Pinned(RoomId),
    /// A key rule of one of the community's channels guarded against
    /// something the user should know about.
    Alert {
        /// The community's space.
        space: RoomId,
        /// What the rule guarded against.
        alert: KeyRuleAlert,
    },
}

/// What the archive keeps of one community.
#[derive(Debug, Serialize, Deserialize)]
struct Record {
    v: u32,
    community: CommunityRef,
    /// Without the ordinary members, which the next read of the space
    /// brings back.
    space: SpaceState,
    channels: BTreeMap<RoomId, ChannelState>,
    /// How the member's last application ended, as the community's server
    /// said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    closed: Option<Closed>,
}

/// What the archive keeps of what this device has at hand in a community.
/// It stays on the device: the phone that has it goes on with it, and a new
/// one with an older backup would invite people whose approval was taken
/// back since.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct DeviceRecord {
    v: u32,
    /// Invitations to the space and its channels not accepted yet: room to
    /// inviter. The server does not send them again after a restart.
    #[serde(default)]
    invitations: BTreeMap<RoomId, Option<UserId>>,
    /// See [`Followed::inviting`].
    #[serde(default)]
    inviting: BTreeMap<UserId, Invitee>,
    /// See [`Followed::left`].
    #[serde(default)]
    left: bool,
    /// See [`Followed::waits`].
    #[serde(default)]
    waits: bool,
    /// See [`Followed::profile`].
    #[serde(default, skip_serializing_if = "OwnProfile::is_empty")]
    profile: OwnProfile,
}

impl DeviceRecord {
    /// The record as the archive keeps it: none when nothing is at hand.
    fn bytes(&self) -> Result<Option<Vec<u8>>> {
        let lists_empty = self.invitations.is_empty() && self.inviting.is_empty() && self.profile.is_empty();
        let nothing = lists_empty && !self.left && !self.waits;
        (!nothing).then(|| to_record(self)).transpose()
    }
}

/// A member this device approved, invited or completed, until all of their
/// channel invitations went out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Invitee {
    /// When this device started on them: the last time an admin approved,
    /// invited or completed them here.
    since: Timestamp,
    /// The master key of the member when this device checked who they are
    /// ([`Engine::checked_key`]): only devices it vouches for get the keys
    /// of earlier messages.
    master_key: MasterKey,
    /// The member uses another master key by now: this device stopped, and
    /// goes on only when an admin decides again.
    #[serde(default)]
    changed: bool,
}

fn to_record(record: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(record).map_err(|e| UsirError::internal(format!("community record: {e}")))
}

/// The record in `bytes`; `None` for one of another version, which is left
/// for that version.
fn from_record<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    #[derive(Deserialize)]
    struct Version {
        v: u32,
    }
    let version = serde_json::from_slice::<Version>(bytes).ok()?;
    serde_json::from_slice(bytes)
        .ok()
        .filter(|_| version.v == RECORD_VERSION)
}

/// How an application ended, from `org.usir.community.application_closed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Closed {
    /// The event that ended it: each counts once.
    event_id: EventId,
    /// When that event was sent.
    ts: Timestamp,
    outcome: ApplicationOutcome,
    /// The account's own server knows of the end as well, by itself or
    /// because the application was taken back there
    /// ([`Engine::take_back`]): one that waits there now is a newer one.
    #[serde(default)]
    known_here: bool,
}

/// A notice that an application ended, waiting for the device to learn who
/// created the space.
struct PendingClosing {
    sender: UserId,
    closed: ApplicationClosed,
    received: Timestamp,
}

/// Which application a notice ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    /// The one waiting now.
    Waiting,
    /// The one waiting last, which another device, told before this one,
    /// took back at the account's own server.
    TakenBack,
    /// One whose end a sync brought already.
    Ended,
}

/// The applicant's membership in the space after an application ended so.
fn closed_membership(outcome: ApplicationOutcome) -> Membership {
    match outcome {
        ApplicationOutcome::Banned => Membership::Ban,
        ApplicationOutcome::Refused | ApplicationOutcome::Dissolved => Membership::Leave,
    }
}

/// One community the engine follows.
struct Followed {
    community: CommunityRef,
    space: SpaceState,
    /// The member's own state in the channel rooms.
    channels: BTreeMap<RoomId, ChannelState>,
    /// The space was read in full since the engine started or the member
    /// joined it.
    loaded: bool,
    /// Members this device approved, invited or completed whose channel
    /// invitations have not all gone out. It goes on with them on its own
    /// ([`Engine::tick`]).
    inviting: BTreeMap<UserId, Invitee>,
    /// How the member's last application ended, as the community's server
    /// said.
    closed: Option<Closed>,
    /// The member left, or withdrew the application, on this device, and
    /// the event has not come with a sync yet. It may come after the member
    /// applied again, and no sync item tells of the newer application: see
    /// [`Engine::is_outdated`].
    left: bool,
    /// The application or the invitation that waits is one that this device
    /// made or heard of from the server. Otherwise a backup brought it, and
    /// it may be over.
    waits: bool,
    /// What this device changed in the community, until the reconciler said
    /// what became of it ([`Engine::change`]).
    changes: Changes,
    /// Changes of this device that the reconciler rejected after
    /// [`Engine::change`] had stopped waiting: event type to reason, until
    /// this device writes that event again.
    refused: BTreeMap<String, RejectReason>,
    /// What this device pinned, until a sync brings it ([`Engine::pin`]).
    pins: Changes,
    /// How the account wants to show in the community.
    profile: OwnProfile,
    /// When this device sees to it that the account does.
    look: Look,
}

impl Followed {
    fn new(community: CommunityRef) -> Self {
        Self {
            community,
            space: SpaceState::default(),
            channels: BTreeMap::new(),
            loaded: false,
            inviting: BTreeMap::new(),
            closed: None,
            left: false,
            waits: false,
            changes: Changes::default(),
            refused: BTreeMap::new(),
            pins: Changes::default(),
            profile: OwnProfile::default(),
            look: Look::default(),
        }
    }

    fn refuse(&mut self, unheard: Vec<Unheard>) {
        self.refused
            .extend(unheard.into_iter().map(|u| (u.event_type, u.reason)));
    }

    /// The member is on another server than the community.
    fn remote(&self, me: &UserId) -> bool {
        me.server_name() != Some(self.community.server_name.as_str())
    }

    /// Whether `room` is a channel of the community, or was one since this
    /// device follows it.
    fn has_channel(&self, room: &RoomId) -> bool {
        self.channels.contains_key(room) || self.space.had_channel(room)
    }

    /// `room` is no channel of the community ([`SpaceState::disown`]).
    /// Whether the app had joined it as one.
    fn disown(&mut self, room: &RoomId) -> bool {
        self.space.disown(room);
        self.channels
            .remove(room)
            .is_some_and(|s| s.membership == Some(Membership::Join) && s.joined_via != JoinedVia::Reconciler)
    }
}

/// The member's state in a channel nothing is known of yet.
const UNKNOWN_CHANNEL: ChannelState = ChannelState {
    membership: None,
    joined_at: None,
    joined_via: JoinedVia::Reconciler,
    unread: 0,
};

/// The app joins no channel of a community on its own for a while
/// ([`Inner::own_joins`]).
#[derive(Clone, Copy, Debug)]
struct PutOff {
    /// Rounds in a row that got the member into no channel, because the
    /// community's server has not heard of them yet.
    refusals: u32,
    /// Until then.
    until: Timestamp,
}

#[derive(Default)]
struct Inner {
    followed: BTreeMap<RoomId, Followed>,
    /// Room the status of a followed space lists as a channel, to the space.
    channel_of: BTreeMap<RoomId, RoomId>,
    /// Invitations not accepted (yet): room to inviter.
    invitations: BTreeMap<RoomId, Option<UserId>>,
    /// Listed channels whose membership the engine asked the server about.
    probed: BTreeSet<RoomId>,
    /// Rooms the member's app could not join for good: not tried again until
    /// the member joins the community anew, or the next start.
    gave_up: BTreeSet<RoomId>,
    /// The communities whose channels the app could not join on its own for
    /// a reason that passes.
    own_joins_put_off: BTreeMap<RoomId, PutOff>,
    /// Rooms the member joined that are no community's space.
    not_spaces: BTreeSet<RoomId>,
    /// When the member joined the rooms that the engine did not know then.
    /// Some of them turn out to be channels: a new phone hears of them in no
    /// set order.
    joined_at: BTreeMap<RoomId, Timestamp>,
    /// The communities that a room was struck off, or confirmed as a channel
    /// of ([`Engine::disown_foreign`]), for [`Engine::finish`].
    sorted_out: BTreeSet<RoomId>,
    /// Servers that did not answer lately (C3 reachability).
    unreachable: BTreeSet<String>,
    /// When to try again what failed for a passing reason.
    retry_at: Option<Timestamp>,
    /// No channel invitations are continued before this: no network, rate
    /// limits, or the account's budget of system files spent for the day.
    continue_after: Option<Timestamp>,
    /// Members whose invitations stopped for a reason of their own, by
    /// (space, account): stops in a row and when to go on.
    backoff: BTreeMap<(RoomId, UserId), (u32, Timestamp)>,
    /// Accounts whose encryption identity the user was asked to confirm,
    /// and the one they were shown ([`Engine::confirm_identity`]).
    asked: BTreeMap<UserId, ShownIdentity>,
    /// Key identities that seem to be renewing their encryption identity,
    /// and since when this device sees it ([`Engine::updating`]).
    updating: BTreeMap<UserId, Timestamp>,
    /// Notices that an application ended whose sender cannot be checked
    /// yet, by space ([`CLOSING_KEPT`]).
    closings: BTreeMap<RoomId, PendingClosing>,
    /// Opaque member handles, to (space, account) and back.
    handles: BTreeMap<String, (RoomId, UserId)>,
    handle_of: BTreeMap<(RoomId, UserId), String>,
}

impl Inner {
    fn reindex(&mut self) {
        self.channel_of = self
            .followed
            .iter()
            .flat_map(|(space, f)| {
                f.space
                    .status
                    .iter()
                    .flat_map(|s| s.channels.values())
                    .map(move |room| (room.clone(), space.clone()))
            })
            .collect();
    }

    fn joined(&self, space: &RoomId, me: &UserId) -> bool {
        self.followed
            .get(space)
            .is_some_and(|f| f.space.membership_of(me) == Some(Membership::Join))
    }

    /// Whether `room`, which the service account of the community created,
    /// may be another community's of the same server all the same: that one
    /// has or had it as a channel too, or it is a community's space. Nothing
    /// tells which of the two statuses is wrong.
    fn disputed(&self, space: &RoomId, room: &RoomId) -> bool {
        let mut others = self.followed.iter().filter(|(other, _)| *other != space);
        self.followed.contains_key(room) || others.any(|(_, f)| f.has_channel(room))
    }

    /// What the member's app does with an invitation to `room`, by the
    /// statuses of the spaces the member has joined.
    fn channel_decision(&self, room: &RoomId, me: &UserId) -> InviteDecision {
        let statuses = self
            .followed
            .iter()
            .filter(|(space, _)| self.joined(space, me))
            .filter_map(|(_, f)| f.space.status.as_ref());
        invites::channel_invite_decision(room, statuses)
    }

    /// The channels of `space` that the app joins on its own, by the
    /// restricted rule, and from when on each: every channel of an open
    /// community on another server, and in an encrypted community the chat
    /// channels that no admin invited the member to within 24 hours. The
    /// waiting list, as far as this device knows it, must still name the
    /// member with the channel, or be longer than what the server shows of
    /// it.
    fn own_joins(&self, space: &RoomId, me: &UserId, now: Timestamp) -> Vec<(Timestamp, ListedChannel)> {
        let Some(f) = self.followed.get(space) else {
            return Vec::new();
        };
        if !self.joined(space, me) || f.space.dissolved.is_some() {
            return Vec::new();
        }
        let after = self
            .own_joins_put_off
            .get(space)
            .map_or(Timestamp::UNIX_EPOCH, |p| p.until);
        let mut channels = f.space.approval_order();
        channels.retain(|c| !self.gave_up.contains(&c.room));
        if !f.space.encrypted() {
            channels.retain(|c| {
                let membership = f.channels.get(&c.room).and_then(|s| s.membership);
                f.remote(me) && membership.is_none() && !self.invitations.contains_key(&c.room)
            });
            return channels.into_iter().map(|c| (after, c)).collect();
        }
        if !f.space.status.as_ref().is_some_and(|s| s.may_wait(me)) {
            return Vec::new();
        }
        // Of a member on the list, the view has only the channels it names
        // as waiting.
        let view = view::compute(&f.community, &f.space, me, &f.channels, &self.context(f, now));
        let fallback_at = |c: &ListedChannel| match view.channels.iter().find(|v| v.key == c.key)?.access {
            ChannelAccess::Waiting {
                waiting: Waiting::Chat { fallback_at },
            } => Some(fallback_at.max(after)),
            _ => None,
        };
        channels
            .into_iter()
            .filter_map(|c| Some((fallback_at(&c)?, c)))
            .collect()
    }

    /// Those of [`Self::own_joins`] that are due.
    fn own_joins_due(&self, space: &RoomId, me: &UserId, now: Timestamp) -> Vec<ListedChannel> {
        self.own_joins(space, me, now)
            .into_iter()
            .filter_map(|(at, channel)| (at <= now).then_some(channel))
            .collect()
    }

    fn context(&self, f: &Followed, now: Timestamp) -> Context {
        Context {
            now,
            server_reachable: !self.unreachable.contains(&f.community.server_name),
        }
    }

    fn view(&self, f: &Followed, me: &UserId, now: Timestamp) -> CommunityView {
        let mut view = view::compute(&f.community, &f.space, me, &f.channels, &self.context(f, now));
        let refused = f.refused.iter().map(|(event_type, reason)| Hint::ChangeRejected {
            event_type: event_type.clone(),
            reason: *reason,
        });
        view.hints.extend(refused);
        view.nickname = f.profile.wanted.displayname.clone();
        view
    }
}

/// The member's own membership in a room, from the content of the
/// `m.room.member` event.
fn membership(content: &Value) -> Option<Membership> {
    serde_json::from_value(content.get("membership")?.clone()).ok()
}

/// The space as the archive keeps it: the member, the owner, the admins and
/// the service account; the other members come back with the next read.
fn kept(space: &SpaceState, me: &UserId) -> SpaceState {
    let mut space = space.clone();
    let owner = space.settings.as_ref().map(|s| s.owner.clone());
    let admins = space.admins.clone();
    let service = space.service.clone();
    space.members.retain(|user, _| {
        user == me || Some(user) == owner.as_ref() || admins.contains(user) || Some(user) == service.as_ref()
    });
    space
}

/// What sending invitations in one community needs, read under the lock.
struct Inviting {
    /// The listed channels in approval order, without those that may be
    /// another community's ([`Inner::disputed`]).
    order: Vec<ListedChannel>,
    encrypted: bool,
    history_visible: bool,
    retention_days: u32,
    /// What the member is doing.
    action: Action,
    /// The invitee's membership in the space.
    target: Option<Membership>,
    /// The reconciler's waiting list.
    waiting: Vec<PendingInvite>,
}

impl Inviting {
    /// The invitations the entry `entry` of the waiting list names. Nobody
    /// waits for any in an open community.
    fn waited_for(&self, entry: &PendingInvite) -> Vec<PlannedInvite> {
        if !self.encrypted {
            return Vec::new();
        }
        invites::invites_for_waiting(&self.order, entry, self.history_visible)
    }
}

/// The invitation into the space just went out. Until the sync brings it
/// back, this device has the invitee as they were before.
struct JustInvited {
    /// What it had of them when it sent the invitation.
    before: Option<SpaceMember>,
}

/// A member whose channel invitations this device goes on with.
struct GoOn {
    /// When.
    at: Timestamp,
    /// Stops in a row for reasons of the member's own.
    stops: u32,
    /// When this device started on them.
    since: Timestamp,
    space: RoomId,
    user: UserId,
}

fn not_followed() -> UsirError {
    UsirError::not_found("not a community of this account")
}

fn not_allowed() -> UsirError {
    UsirError::new(
        ErrorKind::Forbidden,
        codes::M_FORBIDDEN,
        "the account may not do this in the community",
    )
}

/// Why an application cannot be reviewed that is not there (any more):
/// withdrawn, or reviewed by another admin.
fn not_applied() -> UsirError {
    UsirError::not_found("no application from this account")
}

/// Why an account cannot be invited.
fn not_invitable(code: &'static str, why: &str) -> UsirError {
    UsirError::new(ErrorKind::Conflict, code, why)
}

/// Why the channel invitations of a member stop who left the community, or
/// was removed or banned, while they went out.
fn gone() -> UsirError {
    UsirError::not_found("the member is no longer in the community")
}

/// The batch of a member that `error` stopped before it came to their first
/// invitation, into `first`.
fn stopped_ahead(first: Option<&ListedChannel>, error: UsirError) -> Sent {
    Sent {
        stopped: first.map(|c| (c.key.clone(), error)),
        ..Sent::default()
    }
}

/// The outcome of a batch: what was sent, or `ErrorKind::Cancelled` if its
/// [`Reporter`] stopped it.
fn unless_cancelled(sent: Sent) -> Result<Sent> {
    match sent.stopped {
        Some((_, error)) if error.kind == ErrorKind::Cancelled => Err(error),
        _ => Ok(sent),
    }
}

/// Whether an invitation that failed this way would fail for every later
/// member too: no network, the rate limits not waited out, or the account's
/// daily budget of system files spent (413 `M_TOO_LARGE`, for the key
/// bundles).
fn stops_every_invitation(error: &UsirError) -> bool {
    passes_soon(error) || over_budget(error)
}

/// No network, or the rate limits not waited out: a minute later may do.
fn passes_soon(error: &UsirError) -> bool {
    matches!(error.kind, ErrorKind::Network | ErrorKind::RateLimited)
}

/// The server refused a key bundle (413 `M_TOO_LARGE`): the account's budget
/// of system files is spent until the next day, or, rarely, the bundle is
/// larger than a system file may be.
fn over_budget(error: &UsirError) -> bool {
    error.code == "M_TOO_LARGE"
}

/// Midnight UTC after `now`, when the server starts the next day's budget.
fn next_budget_day(now: Timestamp) -> Timestamp {
    let day = i64::try_from(BUDGET_DAY.as_millis()).unwrap_or(i64::MAX);
    Timestamp::from_millis(now.as_millis().div_euclid(day).saturating_add(1).saturating_mul(day))
}

/// How long a member's invitations wait after `stops` stops in a row for a
/// reason of their own.
fn backoff(stops: u32) -> Duration {
    let factor = 1u32.checked_shl(stops.saturating_sub(1)).unwrap_or(u32::MAX);
    RETRY_AFTER.saturating_mul(factor).min(MAX_BACKOFF)
}

/// `mutex`, locked also after a panic of an earlier holder.
fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The communities of one logged-in account. See the module documentation.
pub struct Engine {
    matrix: Arc<dyn MatrixGateway>,
    identity: Arc<dyn IdentityProvider>,
    contacts: Arc<dyn DirectContacts>,
    archive: Arc<dyn Archive>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    me: UserId,
    inner: Mutex<Inner>,
    /// One operation at a time.
    ops: OpLock<()>,
    /// One batch of invitations at a time, so that two of them never send
    /// the same invitation. A batch takes [`Self::ops`] only to note
    /// something, never the other way round.
    batches: OpLock<()>,
}

impl Engine {
    /// An engine for the account `me`, logged in on `matrix`, keeping its
    /// records in `archive`. `identity` tells who the people are it hands
    /// keys to, and `contacts` who the user's direct chats say they are.
    pub fn new(
        matrix: Arc<dyn MatrixGateway>,
        identity: Arc<dyn IdentityProvider>,
        contacts: Arc<dyn DirectContacts>,
        archive: Arc<dyn Archive>,
        clock: Arc<dyn Clock>,
        rng: Arc<dyn Rng>,
        me: UserId,
    ) -> Self {
        Self {
            matrix,
            identity,
            contacts,
            archive,
            clock,
            rng,
            me,
            inner: Mutex::new(Inner::default()),
            ops: OpLock::new(()),
            batches: OpLock::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        guard(&self.inner)
    }

    /// The turn of a batch of invitations: once the batches before it are
    /// done, unless it is cancelled while it waits for them.
    async fn turn(&self, reporter: &dyn Reporter) -> Result<OpGuard<'_, ()>> {
        match select(self.batches.lock(), reporter.cancelled()).await {
            Either::Left((turn, _)) => Ok(turn),
            Either::Right(_) => Err(flows::cancelled()),
        }
    }

    // -- operations -----------------------------------------------------------

    /// Reads the communities back from the archive, reads each joined space
    /// again, sets the key rules of their channels and catches up with what
    /// the app does on its own. A space that cannot be read now keeps what
    /// the archive had.
    pub async fn start(&self) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let records = self.archive.records(ARCHIVE_MODULE, RECORD_PREFIX).await?;
        let at_hand = self.archive.records(ARCHIVE_MODULE, DEVICE_RECORD_PREFIX).await?;
        let mut spaces = Vec::new();
        {
            let mut inner = self.lock();
            for (_, bytes) in records {
                let Some(record) = from_record::<Record>(&bytes) else {
                    continue;
                };
                let space = record.community.space_id.clone();
                let mut followed = Followed::new(record.community);
                followed.space = record.space;
                followed.channels = record.channels;
                followed.closed = record.closed;
                inner.followed.insert(space.clone(), followed);
                spaces.push(space);
            }
            for (key, bytes) in at_hand {
                let space = key.strip_prefix(DEVICE_RECORD_PREFIX).map(RoomId::new);
                let Some(record) = from_record::<DeviceRecord>(&bytes) else {
                    continue;
                };
                if let Some(followed) = space.and_then(|space| inner.followed.get_mut(&space)) {
                    followed.inviting = record.inviting;
                    followed.left = record.left;
                    followed.waits = record.waits;
                    followed.profile = record.profile;
                    inner.invitations.extend(record.invitations);
                }
            }
            inner.reindex();
        }
        // An invitation that a backup brought may have ended since, and no
        // sync says so. One that stands comes with the first sync.
        let ended: Vec<RoomId> = {
            let inner = self.lock();
            let over = |space: &&RoomId| {
                let invited = inner.followed.get(*space).is_some_and(|f| self.only_invited(f));
                invited && !inner.invitations.contains_key(*space)
            };
            spaces.iter().filter(over).cloned().collect()
        };
        for space in &ended {
            self.forget(space).await?;
        }
        spaces.retain(|space| !ended.contains(space));
        // Before anything that needs the server: until then the member can
        // write in no channel.
        for space in &spaces {
            self.ensure_all_key_rules(space).await;
        }
        let mut updates: Vec<Update> = spaces.iter().cloned().map(Update::Changed).collect();
        for space in &spaces {
            updates.extend(self.catch_up(space, true).await?);
            self.look_after_start(space);
        }
        self.finish(updates).await
    }

    /// Starts following a community the account is in, for example one it
    /// has just created. If the server has not joined the owner to the new
    /// space yet, the owner's join event brings the space in later.
    pub async fn adopt(&self, community: CommunityRef) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let space = community.space_id.clone();
        self.follow(community);
        let _ = self.load_space(&space).await;
        self.persist(&space).await?;
        let mut updates = vec![Update::Changed(space.clone())];
        updates.extend(self.follow_up(&space).await?);
        self.finish(updates).await
    }

    /// Joins an open community, or accepts an invitation to a community.
    pub async fn join(&self, community: CommunityRef) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let space = community.space_id.clone();
        let via = [community.server_name.clone()];
        with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.matrix.join_via(&space, &via)
        })
        .await?;
        self.follow(community);
        self.set_own_space_membership(&space, Membership::Join);
        // Read again on the next event of the space if it cannot be now.
        let _ = self.load_space(&space).await;
        self.persist(&space).await?;
        let mut updates = vec![Update::Changed(space.clone())];
        updates.extend(self.follow_up(&space).await?);
        self.finish(updates).await
    }

    /// Applies to a community that asks for approval, with the answer to
    /// its join question. The approver's invitation is accepted on its own.
    pub async fn apply(&self, community: CommunityRef, answer: Option<&str>) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let space = community.space_id.clone();
        let via = [community.server_name.clone()];
        with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.matrix.knock(&space, &via, answer)
        })
        .await?;
        self.follow(community);
        self.set_own_space_membership(&space, Membership::Knock);
        if let Some(f) = self.lock().followed.get_mut(&space) {
            f.waits = true;
        }
        self.persist(&space).await?;
        Ok(vec![Update::Changed(space)])
    }

    /// Leaves a community: its channels first, then its space. What the
    /// phone holds stays; the community shows as left. A room that may be
    /// another community's channel ([`Self::own_channel`]) is not touched.
    /// Withdraws an application and declines an invitation the same way,
    /// also one that ended already without this device hearing of it. Of a
    /// community that this device knows only by the invitation nothing
    /// stays: the engine no longer follows it.
    pub async fn leave(&self, space: &RoomId) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let (rooms, waits): (Vec<RoomId>, bool) = {
            let inner = self.lock();
            let f = inner.followed.get(space).ok_or_else(not_followed)?;
            let own = f.space.membership_of(&self.me);
            let waits = matches!(own, Some(Membership::Invite | Membership::Knock));
            let rooms = f
                .channels
                .iter()
                .filter(|(_, s)| matches!(s.membership, Some(Membership::Join | Membership::Invite)))
                .map(|(room, _)| room.clone())
                .collect();
            (rooms, waits)
        };
        for room in rooms {
            // A channel left in now is left by the reconciler once the
            // member is out of the space.
            if self.own_channel(space, &room).await.is_ok() && self.matrix.leave(&room).await.is_ok() {
                self.set_channel_membership(space, &room, Membership::Leave, None);
            }
        }
        let ended = match self.matrix.leave(space).await {
            Ok(()) => false,
            // Nothing waits there any more: it came with a backup.
            Err(e) if waits && matches!(e.kind, ErrorKind::Forbidden | ErrorKind::NotFound) => true,
            Err(e) => return Err(e),
        };
        if self.lock().followed.get(space).is_some_and(|f| self.only_invited(f)) {
            return self.forget(space).await;
        }
        self.set_own_space_membership(space, Membership::Leave);
        if let Some(f) = self.lock().followed.get_mut(space) {
            f.left = !ended;
        }
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    /// Approves `user`'s application: invites them into the space, then into
    /// every channel in approval order, announcements and group files
    /// first, each with the keys of its earlier messages ([`Self::invite`]).
    /// Cancelled before the invitation into the space went out, it leaves
    /// the application waiting; so does an applicant whose identity does not
    /// pass or has to be confirmed first ([`crate::codes`],
    /// [`Self::confirm_identity`]), and a server that lets nobody in any
    /// more because the community is full. For the owner and admins of a
    /// community that asks for approval.
    pub async fn approve(&self, space: &RoomId, user: &UserId, reporter: &dyn Reporter) -> Result<Sent> {
        let _turn = self.turn(reporter).await?;
        let plan = self.inviting(space, Action::ReviewApplications, Some(user))?;
        if plan.target != Some(Membership::Knock) {
            return Err(not_applied());
        }
        self.invite_everywhere(space, user, &plan, reporter).await
    }

    /// Rejects `user`'s application: the knock is withdrawn, with `reason`
    /// for the applicant. For the owner and admins of a community that asks
    /// for approval.
    pub async fn reject(&self, space: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let _op = self.ops.lock().await;
        let plan = self.inviting(space, Action::ReviewApplications, Some(user))?;
        if plan.target != Some(Membership::Knock) {
            return Err(not_applied());
        }
        with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.matrix.kick(space, user, reason)
        })
        .await?;
        Ok(())
    }

    /// Invites `user` into the community, for the owner and admins. In an
    /// encrypted community, also into every channel in approval order,
    /// announcements and group files first, each with the keys of its
    /// earlier messages: every message of announcements and group files,
    /// the chat messages of the retention period, and in chat channels none
    /// while the owner has turned history off for new members. The
    /// invitee's app accepts on its own. The batch stops at the first error
    /// that waiting does not cure, for example a spent daily budget of
    /// system files; what did not go out stays on the reconciler's waiting
    /// list for [`Self::complete_invites`]. In an open community the
    /// reconciler or the member's own app takes care of the channels.
    ///
    /// The batch also stops once the account is out of the space again: it
    /// withdrew, left or was banned meanwhile.
    ///
    /// `reporter` hears of every invitation, the one into the space
    /// included; those not needed, into channels the account is in already,
    /// count as dealt with. When it cancels the batch, the call fails with
    /// `ErrorKind::Cancelled` and this device does not go on with the rest
    /// on its own.
    ///
    /// Before it invites anyone into an encrypted community, it checks who
    /// the account is by WP4's identity rules
    /// (`contracts/formats/identity.md`), and fails with one of
    /// [`crate::codes`] when the check refuses, or asks and the user has
    /// not confirmed yet ([`Self::confirm_identity`]). There are codes as
    /// well for a member and for somebody banned.
    pub async fn invite(&self, space: &RoomId, user: &UserId, reporter: &dyn Reporter) -> Result<Sent> {
        let _turn = self.turn(reporter).await?;
        let plan = self.inviting(space, Action::Invite, Some(user))?;
        match plan.target {
            Some(Membership::Join) => return Err(not_invitable(ALREADY_MEMBER, "already a member")),
            Some(Membership::Ban) => return Err(not_invitable(BANNED, "banned from the community")),
            _ => {}
        }
        self.invite_everywhere(space, user, &plan, reporter).await
    }

    /// Sends the channel invitations that `users` still wait for in an
    /// encrypted community, by the reconciler's waiting list
    /// ([`Self::waiting`]), with the history as [`Self::invite`] hands it
    /// over: what an approver could not finish, for any admin who decides
    /// to. Invitations that went out meanwhile are left out. Members not on
    /// the list are skipped. A member whose identity does not pass, has to
    /// be confirmed first ([`crate::codes`]) or cannot be checked now gets
    /// none, and this device does not start on them; the next ones do.
    /// Stops after the first member whose invitations stopped for a reason
    /// that would stop every later one too: no network, rate limits, a
    /// spent budget of system files. What did not go out this device goes
    /// on with on its own, as for its approvals.
    ///
    /// `reporter` hears of the invitations of all of them together; those
    /// that went out meanwhile count as dealt with. When it cancels the
    /// batch, the call fails with `ErrorKind::Cancelled`: the members before
    /// are complete, this device does not go on with the one it was at, and
    /// those after stay as they were.
    ///
    /// The app does not do this unasked for members another device
    /// approved: the server says who waits, and the operator of the
    /// community's server can put on the list an account it let in itself,
    /// in the owner's name if it likes. The admin who completes knows the
    /// member or asked whoever approved them.
    pub async fn complete_invites(
        &self,
        space: &RoomId,
        users: &[UserId],
        reporter: &dyn Reporter,
    ) -> Result<Vec<(UserId, Sent)>> {
        let _turn = self.turn(reporter).await?;
        let plan = self.inviting(space, Action::CompleteInvites, None)?;
        let chosen: Vec<(&UserId, Vec<PlannedInvite>)> = plan
            .waiting
            .iter()
            .filter(|e| e.user_id != self.me && users.contains(&e.user_id))
            .map(|e| (&e.user_id, plan.waited_for(e)))
            .filter(|(_, named)| !named.is_empty())
            .collect();
        let total = chosen.iter().map(|(_, named)| named.len()).sum();
        let mut batch = Batch::new(self.clock.as_ref(), reporter, total);
        let mut out = Vec::new();
        for (user, named) in chosen {
            if reporter.is_cancelled() {
                return Err(flows::cancelled());
            }
            let started = match self.checked_invitee(space, user, reporter).await {
                Ok(master_key) => self.start_inviting(space, user, master_key, None).await?,
                Err(error) if error.kind == ErrorKind::Cancelled => return Err(error),
                Err(error) => Err(error),
            };
            // The next one may be on another server.
            if let Err(error) = started {
                batch.advance(Step::Channels, named.len());
                out.push((user.clone(), stopped_ahead(named.first().map(|p| &p.channel), error)));
                continue;
            }
            let sent = self.complete_member(space, user, named, &plan, &mut batch).await;
            self.end_batch(space, user, &sent).await?;
            let sent = unless_cancelled(sent)?;
            let stop = sent.stopped.as_ref().is_some_and(|(_, e)| stops_every_invitation(e));
            out.push((user.clone(), sent));
            if stop {
                break;
            }
        }
        Ok(out)
    }

    /// Takes in one sync item: state changes of followed spaces, the
    /// member's own memberships in their channels, invitations, the
    /// account's applications, key rule alerts, the notice that an
    /// application ended, and that the server deleted a room. May wait out
    /// rate limits while it accepts invitations or joins channels.
    pub async fn handle(&self, item: &SyncItem) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let updates = match item {
            SyncItem::Invited { room_id, inviter } => self.on_invited(room_id, inviter.as_ref()).await?,
            SyncItem::Knocked { room_id } => self.on_knocked(room_id).await?,
            // A state change that the sync left out of the timeline counts as
            // much as one in it.
            SyncItem::Timeline(event) | SyncItem::State(event) => self.on_event(event).await?,
            SyncItem::KeyRuleAlert(alert) => self.on_alert(alert),
            SyncItem::ToDevice(event) => self.on_to_device(event).await?,
            SyncItem::RoomAccountData {
                room_id,
                event_type,
                content,
            } => self.on_account_data(room_id, event_type, content).await?,
            SyncItem::Gone { room_id } => self.on_gone(room_id).await?,
            SyncItem::Gap { .. } => Vec::new(),
        };
        self.finish(updates).await
    }

    /// Joins the chat channels whose 24-hour fallback is due, without their
    /// history, tries again the invitations and joins that failed for a
    /// passing reason, shows the account with its nickname where it does not
    /// show so, and goes on with the channel invitations this device
    /// started for members the waiting list still names, after another look
    /// at who they are: after a restart straight away, a minute after the
    /// network or the rate limits stopped them, after midnight UTC when the
    /// budget of system files was spent, and after a wait that doubles up to
    /// a day for other reasons. While another batch of invitations runs it
    /// leaves those to a later call. Run it at [`Engine::next_deadline`];
    /// the invitations can take minutes, during which [`Engine::handle`] may
    /// run beside it.
    pub async fn tick(&self) -> Result<Vec<Update>> {
        let now = self.clock.now();
        let mut updates = self.catch_up_all(now).await?;
        updates.extend(self.look_over_profiles(now).await?);
        updates.extend(self.go_on_inviting(now).await?);
        self.finish(updates).await
    }

    /// The part of [`Self::tick`] about the member's own channels.
    async fn catch_up_all(&self, now: Timestamp) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let mut updates = Vec::new();
        let retry = {
            let mut inner = self.lock();
            let due = inner.retry_at.is_some_and(|at| at <= now);
            if due {
                inner.retry_at = None;
            }
            due.then(|| inner.followed.keys().cloned().collect::<Vec<_>>())
        };
        for space in retry.into_iter().flatten() {
            updates.extend(self.catch_up(&space, false).await?);
        }
        let due: Vec<RoomId> = {
            let inner = self.lock();
            let spaces = inner.followed.keys();
            spaces
                .filter(|space| !inner.own_joins_due(space, &self.me, now).is_empty())
                .cloned()
                .collect()
        };
        for space in due {
            updates.extend(self.join_due(&space, now).await?);
        }
        updates.extend(self.retry_closings(now).await?);
        Ok(updates)
    }

    /// When [`Engine::tick`] has something to do next: the earliest 24-hour
    /// fallback, retry, nickname to show or invitation to go on with, still
    /// ahead or due. It changes with every call of the engine and once a
    /// batch of invitations ends, during which the invitations to go on with
    /// do not count: another call of `tick` may then run beside the one that
    /// sends them.
    pub fn next_deadline(&self) -> Option<Timestamp> {
        let now = self.clock.now();
        let idle = self.batches.try_lock().is_some();
        let inner = self.lock();
        let inviting = if idle {
            Self::inviting_deadlines(&inner, &self.me)
        } else {
            Vec::new()
        };
        inner
            .followed
            .keys()
            .flat_map(|space| inner.own_joins(space, &self.me, now))
            .map(|(at, _)| at)
            .chain(inner.retry_at)
            .chain(inner.followed.values().filter_map(|f| f.look.at))
            .chain(inviting.into_iter().map(|d| d.at))
            .chain(inner.closings.values().map(|p| p.received.saturating_add(RETRY_AFTER)))
            .min()
    }

    /// Records whether a community's server answered lately (C3
    /// reachability, at most a minute old).
    pub fn set_server_reachable(&self, server_name: &str, reachable: bool) -> Vec<Update> {
        let mut inner = self.lock();
        let changed = if reachable {
            inner.unreachable.remove(server_name)
        } else {
            inner.unreachable.insert(server_name.to_owned())
        };
        if !changed {
            return Vec::new();
        }
        inner
            .followed
            .iter()
            .filter(|(_, f)| f.community.server_name == server_name)
            .map(|(space, _)| Update::Changed(space.clone()))
            .collect()
    }

    // -- views ----------------------------------------------------------------

    /// The views of every community the engine follows, by space.
    pub fn communities(&self) -> Vec<CommunityView> {
        let mut inner = self.lock();
        let spaces: Vec<RoomId> = inner.followed.keys().cloned().collect();
        let views = spaces.iter().map(|space| self.view_with_handle(&mut inner, space));
        views.flatten().collect()
    }

    /// The view of one community.
    pub fn view(&self, space: &RoomId) -> Option<CommunityView> {
        self.view_with_handle(&mut self.lock(), space)
    }

    fn view_with_handle(&self, inner: &mut Inner, space: &RoomId) -> Option<CommunityView> {
        let f = inner.followed.get(space)?;
        let mut view = inner.view(f, &self.me, self.clock.now());
        if let Some(by) = &mut view.invited_by {
            by.handle = self.handle_for(inner, space, &by.user_id);
        }
        Some(view)
    }

    /// The member list of one community as the member may see it: those
    /// invited come after the joined, and account IDs are left out unless
    /// the member is the owner or an admin. Each entry carries an opaque
    /// handle for [`Engine::member`].
    pub fn members(&self, space: &RoomId) -> Option<Vec<MemberEntry>> {
        let now = self.clock.now();
        let mut inner = self.lock();
        let users: Vec<UserId> = inner
            .followed
            .get(space)?
            .space
            .members
            .iter()
            .filter(|(_, m)| view::listed(m))
            .map(|(user, _)| user.clone())
            .collect();
        for user in users {
            self.handle_for(&mut inner, space, &user);
        }
        let f = inner.followed.get(space)?;
        let handle = |user: &UserId| {
            inner
                .handle_of
                .get(&(space.clone(), user.clone()))
                .cloned()
                .unwrap_or_default()
        };
        Some(view::members(&f.space, &self.me, &f.community.server_name, now, handle))
    }

    /// The handle of `user` in `space`, a new one if there is none.
    fn handle_for(&self, inner: &mut Inner, space: &RoomId, user: &UserId) -> String {
        let key = (space.clone(), user.clone());
        if let Some(handle) = inner.handle_of.get(&key) {
            return handle.clone();
        }
        let handle = self.new_handle();
        inner.handles.insert(handle.clone(), key.clone());
        inner.handle_of.insert(key, handle.clone());
        handle
    }

    /// Who sent a message in one of the channels, as the app shows it; also
    /// for somebody who is no longer in the community. `None` for a
    /// community the engine does not follow.
    pub fn sender(&self, space: &RoomId, user: &UserId) -> Option<view::Sender> {
        let mut inner = self.lock();
        inner.followed.get(space)?;
        let handle = self.handle_for(&mut inner, space, user);
        let f = inner.followed.get(space)?;
        Some(view::sender(&f.space, user, handle))
    }

    /// The account behind a handle of [`Engine::members`], of
    /// [`Engine::sender`] or of who sent an invitation, for actions on it. A
    /// handle stands for its account until the engine starts anew, also
    /// after that left; one of an invitation goes with the invitation.
    pub fn member(&self, space: &RoomId, handle: &str) -> Option<UserId> {
        let inner = self.lock();
        inner
            .handles
            .get(handle)
            .filter(|(s, _)| s == space)
            .map(|(_, user)| user.clone())
    }

    /// The applications the member may review in one community, the oldest
    /// first; none unless the member is the owner or an admin of a community
    /// that asks for approval.
    pub fn applications(&self, space: &RoomId) -> Option<Vec<Application>> {
        let inner = self.lock();
        let f = inner.followed.get(space)?;
        Some(view::applications(&f.space, &self.me))
    }

    /// Who in one community still waits for channel invitations, by the
    /// reconciler's waiting list, the longest waiting first, with whether
    /// this device goes on with them on its own; empty unless the member is
    /// the owner or an admin. At most the 100 the list names; the view's
    /// [`Hint::MembersWaiting`](crate::view::Hint::MembersWaiting) counts
    /// them all.
    pub fn waiting(&self, space: &RoomId) -> Option<Vec<WaitingMember>> {
        let inner = self.lock();
        let f = inner.followed.get(space)?;
        Some(view::waiting(&f.space, &self.me, |user| {
            f.inviting.get(user).map(|invitee| invitee.changed)
        }))
    }

    fn new_handle(&self) -> String {
        let mut bytes = [0u8; 16];
        self.rng.fill_bytes(&mut bytes);
        let mut handle = String::with_capacity(32);
        for b in bytes {
            let _ = write!(handle, "{b:02x}");
        }
        handle
    }

    // -- sync items -----------------------------------------------------------

    /// Accepts the approver's invitation to a space the member applied to.
    /// If that fails for good, for example because the account is in as many
    /// communities as its server lets it be, the application is over all the
    /// same: the view shows the invitation, for the member to accept once
    /// they can ([`Engine::join`]).
    async fn accept_space(&self, space: &RoomId) -> Result<Vec<Update>> {
        if !self.accept(space).await {
            let waits = self.lock().invitations.contains_key(space);
            if !waits {
                self.set_own_space_membership(space, Membership::Invite);
            }
            self.persist(space).await?;
            return Ok(if waits {
                Vec::new()
            } else {
                vec![Update::Changed(space.clone())]
            });
        }
        self.set_own_space_membership(space, Membership::Join);
        let _ = self.load_space(space).await;
        self.persist(space).await?;
        let mut updates = vec![Update::Changed(space.clone())];
        updates.extend(self.follow_up(space).await?);
        Ok(updates)
    }

    /// What the engine does for a followed community after a start
    /// (`reload`: read its space again) or once a retry is due: accept the
    /// approval if it is still open, otherwise catch up in a joined space.
    async fn catch_up(&self, space: &RoomId, reload: bool) -> Result<Vec<Update>> {
        let (own, waits, invitation) = {
            let inner = self.lock();
            let followed = inner.followed.get(space);
            let own = followed.and_then(|f| f.space.membership_of(&self.me));
            let waits = followed.is_some_and(|f| f.waits);
            (own, waits, inner.invitations.contains_key(space))
        };
        match own {
            Some(Membership::Join) => {}
            Some(Membership::Knock) if invitation => return self.accept_space(space).await,
            // One that still stands comes with the first sync.
            Some(Membership::Invite | Membership::Knock) if reload && !waits => {
                return self.ended_unseen(space).await;
            }
            _ => return Ok(Vec::new()),
        }
        if reload {
            match self.load_space(space).await {
                Ok(()) => self.persist(space).await?,
                Err(e) => {
                    let refused = matches!(e.kind, ErrorKind::Forbidden | ErrorKind::NotFound);
                    if refused && self.never_saw(space).await {
                        return self.ended_unseen(space).await;
                    }
                }
            }
        }
        self.follow_up(space).await
    }

    /// Whether no sync ever brought `space` to this phone, which then has
    /// the community from a backup.
    async fn never_saw(&self, space: &RoomId) -> bool {
        matches!(self.matrix.room_creator(space).await, Ok(None))
    }

    /// A backup says that the account is in `space`, invited to it or an
    /// applicant. The server does not let it in, or whether it still waits
    /// nobody has said: shows it as left. The first sync brings back what
    /// stands, and tells when others removed or banned the account.
    async fn ended_unseen(&self, space: &RoomId) -> Result<Vec<Update>> {
        if let Some(f) = self.lock().followed.get_mut(space) {
            f.space.out(&self.me);
        }
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    /// Accepts an invitation; false if it did not work.
    async fn accept(&self, room: &RoomId) -> bool {
        let joined = with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.matrix.join(room)
        })
        .await;
        let now = self.clock.now();
        let mut inner = self.lock();
        match joined {
            Ok(_) => {
                inner.invitations.remove(room);
                true
            }
            Err(e) if e.kind.is_retryable() => {
                Self::retry_later(&mut inner, now);
                false
            }
            Err(_) => {
                inner.invitations.remove(room);
                inner.gave_up.insert(room.clone());
                false
            }
        }
    }

    async fn on_event(&self, event: &RoomEvent) -> Result<Vec<Update>> {
        enum Of {
            Space,
            Channel(RoomId),
            Unknown,
        }
        let room = &event.room_id;
        let of = {
            let inner = self.lock();
            if inner.followed.contains_key(room) {
                Of::Space
            } else if let Some(space) = inner.channel_of.get(room) {
                Of::Channel(space.clone())
            } else {
                Of::Unknown
            }
        };
        match of {
            Of::Space => self.on_space_event(room, event).await,
            Of::Channel(space) => self.on_channel_event(&space, event).await,
            Of::Unknown => {
                let own = event.event_type == "m.room.member" && event.state_key.as_deref() == Some(self.me.as_str());
                match membership(&event.content).filter(|_| own) {
                    Some(Membership::Join) => {
                        let at = event.origin_server_ts;
                        self.lock().joined_at.entry(room.clone()).or_insert(at);
                        self.discover(room).await
                    }
                    Some(_) => {
                        self.lock().joined_at.remove(room);
                        Ok(Vec::new())
                    }
                    None => Ok(Vec::new()),
                }
            }
        }
    }

    async fn on_space_event(&self, space: &RoomId, event: &RoomEvent) -> Result<Vec<Update>> {
        let Some(entry) = StateEntry::from_event(event) else {
            return Ok(Vec::new());
        };
        let own = entry.event_type == "m.room.member" && entry.state_key == self.me.as_str();
        let community_event = entry.event_type != "m.room.member";
        if own && self.is_outdated(space, &entry) {
            self.persist(space).await?;
            return Ok(Vec::new());
        }
        if own && self.ends_invitation(space, &entry) {
            return self.forget(space).await;
        }
        if own && self.only_taken_back(space, &entry) {
            self.persist(space).await?;
            return Ok(Vec::new());
        }
        let (joined, load, gone) = {
            let mut inner = self.lock();
            let inner = &mut *inner;
            let me = self.me.clone();
            let Some(f) = inner.followed.get_mut(space) else {
                return Ok(Vec::new());
            };
            let before = f.space.membership_of(&me);
            f.space.apply(&entry);
            let by_service = f.space.service.as_ref() == Some(&entry.sender);
            let unheard = f
                .changes
                .take_in(&entry, by_service, f.space.status.as_ref(), self.clock.now());
            f.refuse(unheard);
            if own {
                Self::mark_closed(f, &me);
            }
            let after = f.space.membership_of(&me);
            if own && after != Some(Membership::Invite) {
                inner.invitations.remove(space);
            }
            if own && after == Some(Membership::Join) {
                let anew = before != Some(Membership::Join);
                if anew {
                    Self::new_membership_period(f, &mut inner.gave_up);
                }
                // The device is back online, and its last sync has the member
                // in the space; that the community's server does too it does
                // not say.
                let put_off = inner.own_joins_put_off.get(space);
                if anew || put_off.is_some_and(|p| p.refusals == 0) {
                    inner.own_joins_put_off.remove(space);
                }
            }
            // A member this device was inviting left or was banned: nothing
            // more to send them.
            let member = UserId::new(entry.state_key.clone());
            let gone = entry.event_type == "m.room.member"
                && matches!(
                    f.space.membership_of(&member),
                    Some(Membership::Leave | Membership::Ban)
                )
                && f.inviting.remove(&member).is_some();
            let joined = after == Some(Membership::Join);
            let load = joined && !f.loaded;
            if community_event {
                inner.reindex();
            }
            (joined, load, gone)
        };
        if own {
            self.check_shown(space, space, &event.content);
        }
        if load {
            let _ = self.load_space(space).await;
        }
        if own || community_event || gone {
            self.persist(space).await?;
        }
        let mut updates = vec![Update::Changed(space.clone())];
        if joined && (own || community_event || load) {
            updates.extend(self.follow_up(space).await?);
        }
        Ok(updates)
    }

    /// Whether this event of the member's own membership is one this device
    /// caused before what the engine shows by now ([`Followed::left`]): the
    /// leave, after the member applied again, or the application withdrawn
    /// by it. The first leave to come settles it, whoever made it: a sync
    /// may name only the last one.
    fn is_outdated(&self, space: &RoomId, entry: &StateEntry) -> bool {
        let mut inner = self.lock();
        let Some(f) = inner.followed.get_mut(space) else {
            return false;
        };
        let now = f.space.membership_of(&self.me);
        let own = f.left && entry.sender == self.me;
        match membership(&entry.content) {
            Some(Membership::Knock) => own && now == Some(Membership::Leave),
            Some(Membership::Leave | Membership::Ban) => {
                f.left = false;
                own && now == Some(Membership::Knock)
            }
            _ => false,
        }
    }

    async fn on_channel_event(&self, space: &RoomId, event: &RoomEvent) -> Result<Vec<Update>> {
        let room = &event.room_id;
        let own = event.event_type == "m.room.member" && event.state_key.as_deref() == Some(self.me.as_str());
        if !own {
            // Any event of a channel the member is in: its key rule must be
            // set by now; the gateway may not have known the room before.
            // The channel of an open community may have become encrypted.
            let joined = self
                .lock()
                .followed
                .get(space)
                .and_then(|f| f.channels.get(room))
                .is_some_and(|s| s.membership == Some(Membership::Join));
            if joined && (self.matrix.key_rule(room).is_none() || event.event_type == "m.room.encryption") {
                self.ensure_key_rule(room).await;
            }
            return Ok(self.on_pinned(space, event));
        }
        let Some(m) = membership(&event.content) else {
            return Ok(Vec::new());
        };
        self.set_channel_membership(space, room, m, Some(event.origin_server_ts));
        self.check_shown(space, room, &event.content);
        if m == Membership::Join {
            self.ensure_key_rule(room).await;
        }
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    /// The account's server has deleted `room`, the space of a community or
    /// a channel, while the member was in it as far as this device knew
    /// ([`SpaceState::gone`]).
    async fn on_gone(&self, room: &RoomId) -> Result<Vec<Update>> {
        let space = {
            let mut inner = self.lock();
            inner.joined_at.remove(room);
            let of = |(space, f): (&RoomId, &Followed)| f.channels.contains_key(room).then(|| space.clone());
            let channel_of = inner.followed.iter().find_map(of);
            if let Some(f) = inner.followed.get_mut(room) {
                f.space.gone(&self.me);
                f.left = false;
                room.clone()
            } else if let Some(space) = channel_of {
                space
            } else {
                return Ok(Vec::new());
            }
        };
        if space != *room {
            self.set_channel_membership(&space, room, Membership::Leave, None);
        }
        self.persist(&space).await?;
        Ok(vec![Update::Changed(space)])
    }

    async fn on_to_device(&self, event: &ToDeviceEvent) -> Result<Vec<Update>> {
        // The gateway delivers this type only unencrypted, anyone may send
        // it: the checks below decide.
        if event.event_type != events::APPLICATION_CLOSED {
            return Ok(Vec::new());
        }
        let Some(closed) = events::parse_application_closed(&event.content) else {
            return Ok(Vec::new());
        };
        self.close_application(&event.sender, closed, self.clock.now()).await
    }

    /// Takes a notice that an application ended, from `sender`: only for a
    /// space of that server the member applied to, from the account that
    /// created the space, which must be on that server (the service
    /// account), and for the application waiting now or the event that
    /// just ended it; each event once. The device learns who created the
    /// space with the sync after the knock: until it knows, the notice
    /// waits for [`Engine::tick`].
    async fn close_application(
        &self,
        sender: &UserId,
        closed: ApplicationClosed,
        received: Timestamp,
    ) -> Result<Vec<Update>> {
        let space = closed.space_id.clone();
        if !self.closes(sender, &closed) {
            self.lock().closings.remove(&space);
            return Ok(Vec::new());
        }
        match self.matrix.room_creator(&space).await {
            Ok(Some(creator)) if &creator == sender => {}
            Ok(None) => {
                self.lock().closings.insert(
                    space,
                    PendingClosing {
                        sender: sender.clone(),
                        closed,
                        received,
                    },
                );
                return Ok(Vec::new());
            }
            Ok(Some(_)) => {
                self.lock().closings.remove(&space);
                return Ok(Vec::new());
            }
            // A gateway that cannot tell: the notice cannot be checked.
            Err(e) if e.kind == ErrorKind::Unsupported => {
                self.lock().closings.remove(&space);
                return Ok(Vec::new());
            }
            Err(e) => return Err(e),
        }
        let (ending, remote) = {
            let mut inner = self.lock();
            inner.closings.remove(&space);
            let me = self.me.clone();
            let Some(f) = inner.followed.get_mut(&space) else {
                return Ok(Vec::new());
            };
            (Self::apply_closed(f, &me, sender, &closed), f.remote(&me))
        };
        if ending.is_none() {
            return Ok(Vec::new());
        }
        self.persist(&space).await?;
        if ending == Some(Ending::Waiting) && remote {
            self.take_back(&space).await?;
        }
        Ok(vec![Update::Changed(space)])
    }

    /// Whether a notice from `sender` may concern the member's current or
    /// just ended application (see [`Engine::close_application`]), before
    /// the space's creator is checked.
    fn closes(&self, sender: &UserId, closed: &ApplicationClosed) -> bool {
        let inner = self.lock();
        let Some(f) = inner.followed.get(&closed.space_id) else {
            return false;
        };
        f.community.server_name == closed.server_name
            && sender.server_name() == Some(closed.server_name.as_str())
            && f.closed.as_ref().is_none_or(|c| c.event_id != closed.event_id)
            && Self::ending(f, &self.me, closed).is_some()
    }

    /// Which application of the member a notice ends: the one waiting now,
    /// unless the event is older than it by more than the clocks may differ
    /// (it ended an earlier one); that one after another device took it back
    /// for the same notice; or one whose end a sync brought already, as for
    /// an applicant of the community's own server, which it then tells more
    /// about. `None` for anything else.
    fn ending(f: &Followed, me: &UserId, closed: &ApplicationClosed) -> Option<Ending> {
        let own = f.space.members.get(me)?;
        match own.membership {
            Membership::Knock => own
                .since
                .is_none_or(|since| closed.ts.saturating_add(CLOCK_SKEW) >= since)
                .then_some(Ending::Waiting),
            Membership::Leave
                if f.remote(me)
                    && own.sender == *me
                    && own.previous == Some(Membership::Knock)
                    && own
                        .since
                        .is_some_and(|since| since.saturating_add(CLOCK_SKEW) >= closed.ts) =>
            {
                Some(Ending::TakenBack)
            }
            Membership::Leave | Membership::Ban
                if own.previous == Some(Membership::Knock)
                    && own.since == Some(closed.ts)
                    && own.membership == closed_membership(closed.outcome) =>
            {
                Some(Ending::Ended)
            }
            _ => None,
        }
    }

    /// Ends the member's application as the notice says. Which one it was;
    /// `None` if it changes nothing.
    fn apply_closed(f: &mut Followed, me: &UserId, sender: &UserId, closed: &ApplicationClosed) -> Option<Ending> {
        let ending = Self::ending(f, me, closed)?;
        f.closed = Some(Closed {
            event_id: closed.event_id.clone(),
            ts: closed.ts,
            outcome: closed.outcome,
            known_here: ending != Ending::Waiting,
        });
        if ending != Ending::Ended
            && let Some(own) = f.space.members.get_mut(me)
        {
            own.previous = Some(Membership::Knock);
            own.membership = closed_membership(closed.outcome);
            own.sender = sender.clone();
            own.since = Some(closed.ts);
            own.reason = closed.reason.clone();
            own.cause = None;
        }
        if let Some(own) = f.space.members.get_mut(me)
            && own.reason.is_none()
        {
            own.reason = closed.reason.clone();
        }
        Self::mark_closed(f, me);
        Some(ending)
    }

    /// What the community's server said about the end of the member's
    /// application, while nothing happened since.
    fn ended_as_told<'a>(f: &'a Followed, me: &UserId) -> Option<&'a Closed> {
        let own = f.space.members.get(me)?;
        f.closed.as_ref().filter(|closed| {
            own.previous == Some(Membership::Knock)
                && own.since == Some(closed.ts)
                && own.membership == closed_membership(closed.outcome)
        })
    }

    /// What the community's server said about the end of the member's
    /// application, kept over the event itself when a sync brings it: the
    /// change came from the owner or an admin (C4 sends the notice only
    /// then), which an applicant cannot tell from the space, and the
    /// community may be dissolved.
    fn mark_closed(f: &mut Followed, me: &UserId) {
        let Some(closed) = Self::ended_as_told(f, me).cloned() else {
            return;
        };
        let Some(own) = f.space.members.get_mut(me) else {
            return;
        };
        own.cause.get_or_insert(closed.event_id);
        if closed.outcome == ApplicationOutcome::Dissolved {
            f.space.dissolved.get_or_insert(closed.ts);
        }
    }

    /// Checks again the notices that waited for the space's creator; drops
    /// those kept too long.
    async fn retry_closings(&self, now: Timestamp) -> Result<Vec<Update>> {
        let pending: Vec<PendingClosing> = {
            let mut inner = self.lock();
            inner
                .closings
                .retain(|_, p| p.received.saturating_add(CLOSING_KEPT) > now);
            std::mem::take(&mut inner.closings).into_values().collect()
        };
        let mut updates = Vec::new();
        for p in pending {
            updates.extend(self.close_application(&p.sender, p.closed, p.received).await?);
        }
        Ok(updates)
    }

    fn on_alert(&self, alert: &KeyRuleAlert) -> Vec<Update> {
        let room = match alert {
            KeyRuleAlert::CreatorDevice { room_id, .. }
            | KeyRuleAlert::ExtraMember { room_id, .. }
            | KeyRuleAlert::OutsideCommunity { room_id, .. }
            | KeyRuleAlert::PeerKeyChanged { room_id, .. } => room_id,
        };
        let inner = self.lock();
        inner
            .channel_of
            .get(room)
            .map(|space| Update::Alert {
                space: space.clone(),
                alert: alert.clone(),
            })
            .into_iter()
            .collect()
    }

    /// The member joined `room`, which the engine does not know: follows it
    /// if it is a community's space. The community's server is that of the
    /// service account, which created the space.
    async fn discover(&self, room: &RoomId) -> Result<Vec<Update>> {
        if self.lock().not_spaces.contains(room) {
            return Ok(Vec::new());
        }
        match self.is_space(room).await {
            Ok(true) => {}
            Ok(false) => {
                self.lock().not_spaces.insert(room.clone());
                return Ok(Vec::new());
            }
            // Offline: not checked again before the next join of this room.
            Err(_) => return Ok(Vec::new()),
        }
        let Ok(state) = self.matrix.room_state(room).await else {
            return Ok(Vec::new());
        };
        let space = SpaceState::from_entries(state.iter().filter_map(StateEntry::from_event), None);
        let Some(server_name) = space
            .service
            .as_ref()
            .and_then(UserId::server_name)
            .map(ToOwned::to_owned)
        else {
            self.lock().not_spaces.insert(room.clone());
            return Ok(Vec::new());
        };
        {
            let mut inner = self.lock();
            let mut followed = Followed::new(CommunityRef {
                server_name,
                space_id: room.clone(),
            });
            followed.space = space;
            followed.loaded = true;
            inner.followed.insert(room.clone(), followed);
            inner.reindex();
        }
        self.persist(room).await?;
        let mut updates = vec![Update::Changed(room.clone())];
        updates.extend(self.follow_up(room).await?);
        Ok(updates)
    }

    // -- what the app does on its own -----------------------------------------

    /// Catches up with what the member's app does on its own in a joined
    /// space: finds out its membership in channels it has not seen, accepts
    /// the invitations to listed channels, joins the channels of an open
    /// community on another server, and sets the key rule of every channel
    /// it is in.
    async fn follow_up(&self, space: &RoomId) -> Result<Vec<Update>> {
        let listed: Vec<RoomId> = {
            let inner = self.lock();
            let status = inner.followed.get(space).and_then(|f| f.space.status.as_ref());
            status.iter().flat_map(|s| s.rooms()).cloned().collect()
        };
        self.disown_foreign(&listed).await?;
        let mut changed = false;
        let probe: Vec<RoomId> = {
            let inner = self.lock();
            let Some(f) = inner.followed.get(space) else {
                return Ok(Vec::new());
            };
            if !inner.joined(space, &self.me) || f.space.dissolved.is_some() {
                return Ok(Vec::new());
            }
            f.space
                .approval_order()
                .into_iter()
                .map(|c| c.room)
                .filter(|room| {
                    f.channels.get(room).and_then(|s| s.membership).is_none()
                        && !inner.probed.contains(room)
                        && !inner.invitations.contains_key(room)
                })
                .collect()
        };
        for room in probe {
            changed |= self.probe(space, &room).await;
        }
        changed |= self.learn_profile(space).await?;

        let now = self.clock.now();
        let (accept, join, server) = {
            let inner = self.lock();
            let Some(f) = inner.followed.get(space) else {
                return Ok(Vec::new());
            };
            let listed = f.space.approval_order();
            let state = |room: &RoomId| f.channels.get(room).and_then(|s| s.membership);
            let accept: Vec<(RoomId, Option<UserId>)> = listed
                .iter()
                .filter(|c| matches!(state(&c.room), None | Some(Membership::Invite)))
                .filter(|c| inner.channel_decision(&c.room, &self.me) == InviteDecision::Accept)
                .filter_map(|c| Some((c.room.clone(), inner.invitations.get(&c.room)?.clone())))
                .collect();
            // The 24-hour fallback of an encrypted one is up to `tick`.
            let join: Vec<ListedChannel> = if f.space.encrypted() {
                Vec::new()
            } else {
                inner.own_joins_due(space, &self.me, now)
            };
            (accept, join, f.community.server_name.clone())
        };

        let service = self.lock().followed.get(space).and_then(|f| f.space.service.clone());
        for (room, inviter) in accept {
            if self.made_by_service(space, &room).await == Some(true) && self.accept(&room).await {
                let via = if inviter.is_some() && inviter == service {
                    JoinedVia::Reconciler
                } else {
                    JoinedVia::Invitation
                };
                self.joined_channel(space, &room, via);
                self.ensure_key_rule(&room).await;
                changed = true;
            }
        }
        if !join.is_empty() {
            self.join_on_their_own(space, &server, &join).await;
            changed = true;
        }
        self.ensure_all_key_rules(space).await;
        if changed {
            self.persist(space).await?;
            Ok(vec![Update::Changed(space.clone())])
        } else {
            Ok(Vec::new())
        }
    }

    /// Asks the server for the member's membership in a listed channel the
    /// engine has not seen it in. True if that changed the view.
    async fn probe(&self, space: &RoomId, room: &RoomId) -> bool {
        match self.matrix.state(room, "m.room.member", self.me.as_str()).await {
            Ok(content) => {
                let content = content.unwrap_or_default();
                let Some(m) = membership(&content) else {
                    self.lock().probed.insert(room.clone());
                    return false;
                };
                let at = {
                    let mut inner = self.lock();
                    inner.probed.insert(room.clone());
                    // It came while this device did not know the room for a
                    // channel, before a restart for example.
                    if m == Membership::Invite {
                        inner.invitations.entry(room.clone()).or_insert(None);
                    }
                    inner.joined_at.get(room).copied()
                };
                self.set_channel_membership(space, room, m, at);
                self.check_shown(space, room, &content);
                true
            }
            // Not in the room: no membership to see.
            Err(e) if matches!(e.kind, ErrorKind::Forbidden | ErrorKind::NotFound) => {
                self.lock().probed.insert(room.clone());
                false
            }
            Err(_) => false,
        }
    }

    /// Joins `channels` by the restricted rule: an open community's channels
    /// for a member on another server, or the chat channels of the 24-hour
    /// fallback.
    ///
    /// A channel refuses the member while its server has not heard of the
    /// join of the space, which passes, and once the member is out of the
    /// space again, for example because a server undid the join. Then the
    /// other channels would only refuse them too, each after the same long
    /// wait, so they are left alone.
    ///
    /// What could not be joined for a reason that passes is put off, so that
    /// the next event of the space does not start it all over.
    async fn join_on_their_own(&self, space: &RoomId, server: &str, channels: &[ListedChannel]) {
        let via = [server.to_owned()];
        let out = AtomicBool::new(false);
        let joined = flows::join_channels(self.clock.as_ref(), channels, |c| {
            let (room, via, out) = (c.room.clone(), &via, &out);
            async move {
                if !out.load(Ordering::Relaxed) {
                    match self.matrix.join_via(&room, via).await {
                        Err(e) if e.code == RESTRICTED_JOIN_DENIED && self.is_out(space).await => {
                            out.store(true, Ordering::Relaxed);
                        }
                        joined => return joined,
                    }
                }
                Err(gone())
            }
        })
        .await;
        let out = out.load(Ordering::Relaxed);
        let (mut joined_some, mut put_off, mut refused) = (false, out, false);
        for j in joined {
            match j.outcome {
                Ok(_) => {
                    joined_some = true;
                    self.joined_channel(space, &j.channel.room, JoinedVia::OnTheirOwn);
                    self.ensure_key_rule(&j.channel.room).await;
                }
                Err(e) if e.kind.is_retryable() => put_off = true,
                Err(_) if out => {}
                outcome if flows::refused(&outcome) => refused = true,
                Err(_) => {
                    self.lock().gave_up.insert(j.channel.room.clone());
                }
            }
        }
        let now = self.clock.now();
        let mut inner = self.lock();
        let before = inner.own_joins_put_off.remove(space).map_or(0, |p| p.refusals);
        let refusals = match (refused, joined_some) {
            (true, false) => before.saturating_add(1),
            (true, true) => 1,
            (false, _) => 0,
        };
        if refused || put_off {
            let wait = backoff(refusals.max(1)).min(MAX_JOIN_WAIT);
            let until = now.saturating_add(wait);
            inner
                .own_joins_put_off
                .insert(space.clone(), PutOff { refusals, until });
        }
    }

    /// Joins the channels of `space` that the app joins on its own and that
    /// are due. In an encrypted community it reads the space again first:
    /// while the app was off or the phone asleep, an admin's app may have
    /// invited the member after all, with the history. That comes with the
    /// next sync, but the waiting list says so already.
    async fn join_due(&self, space: &RoomId, now: Timestamp) -> Result<Vec<Update>> {
        let encrypted = {
            let inner = self.lock();
            inner.followed.get(space).is_some_and(|f| f.space.encrypted())
        };
        let mut updates = Vec::new();
        if encrypted {
            if self.load_space(space).await.is_err() {
                let until = now.saturating_add(RETRY_AFTER);
                let put_off = PutOff { refusals: 0, until };
                self.lock().own_joins_put_off.insert(space.clone(), put_off);
                return Ok(updates);
            }
            updates.extend(self.follow_up(space).await?);
        }
        let (server, channels) = {
            let inner = self.lock();
            let Some(f) = inner.followed.get(space) else {
                return Ok(updates);
            };
            (
                f.community.server_name.clone(),
                inner.own_joins_due(space, &self.me, now),
            )
        };
        self.join_on_their_own(space, &server, &channels).await;
        self.persist(space).await?;
        updates.push(Update::Changed(space.clone()));
        Ok(updates)
    }

    /// Whether the member is out of the space by what the last sync brought.
    /// Right after a join that may still be how they left it before. That
    /// does no harm: the sync with the join catches up ([`Self::follow_up`]).
    async fn is_out(&self, space: &RoomId) -> bool {
        match self.matrix.state(space, "m.room.member", self.me.as_str()).await {
            Ok(content) => matches!(
                content.as_ref().and_then(membership),
                Some(Membership::Leave | Membership::Ban)
            ),
            Err(e) => e.kind == ErrorKind::Forbidden,
        }
    }

    /// Whether the service account of the community, which created its
    /// space, also created `room`. `None` while this device does not know:
    /// before an invitation there, or the sync after joining it.
    async fn made_by_service(&self, space: &RoomId, room: &RoomId) -> Option<bool> {
        let creator = self.matrix.room_creator(room).await.ok()??;
        let inner = self.lock();
        let service = inner.followed.get(space)?.space.service.as_ref()?;
        Some(creator == *service)
    }

    /// Fails unless `room` is a channel of this community and of no other,
    /// for all this device knows: where it does something about a room for
    /// the community, on the status's word alone another's could be meant.
    /// Looks once more at whether it is a direct chat: nothing tells the
    /// engine of one that is new in the archive.
    async fn own_channel(&self, space: &RoomId, room: &RoomId) -> Result<()> {
        self.disown_foreign(std::slice::from_ref(room)).await?;
        if self.made_by_service(space, room).await != Some(true) {
            return Err(UsirError::not_found("who created the channel is not known"));
        }
        let inner = self.lock();
        let listed = inner.followed.get(space).is_some_and(|f| f.has_channel(room));
        if !listed || inner.disputed(space, room) {
            return Err(UsirError::not_found("the channel may be another community's"));
        }
        Ok(())
    }

    /// Strikes those of `rooms` that are no channels off the communities
    /// that list them: what another account created than their spaces, and
    /// the direct chats in the archive, whoever the server says created
    /// them. Leaves again those that the app had joined as channels.
    ///
    /// The word of the member's own server on who created a room counts only
    /// the first time ([`SpaceState::confirmed`]). It could otherwise take a
    /// channel from an encrypted community, for messages to go out
    /// unencrypted by another one's rule or its history to another one's
    /// applicants.
    ///
    /// Fails, and strikes off nothing, when the archive cannot be read: a
    /// direct chat would pass for a channel.
    async fn disown_foreign(&self, rooms: &[RoomId]) -> Result<()> {
        let chats: BTreeSet<RoomId> = {
            let all = self.archive.conversations().await?;
            let direct = all.into_iter().filter(|c| c.kind == ConversationKind::Direct);
            direct.filter_map(|c| c.room_id).collect()
        };
        let mut joined = BTreeSet::new();
        for room in rooms {
            let chat = chats.contains(room);
            let creator = self.matrix.room_creator(room).await.ok().flatten();
            let mut inner = self.lock();
            let inner = &mut *inner;
            for (space, f) in inner.followed.iter_mut().filter(|(_, f)| f.has_channel(room)) {
                let service = f.space.service.as_ref();
                let own = creator.as_ref().zip(service).map(|(by, s)| by == s);
                if chat || (own == Some(false) && !f.space.confirmed.contains(room)) {
                    inner.sorted_out.insert(space.clone());
                    if f.disown(room) && !chat {
                        joined.insert(room);
                    }
                } else if own == Some(true) && f.space.confirmed.insert(room.clone()) {
                    inner.sorted_out.insert(space.clone());
                }
            }
        }
        {
            let mut inner = self.lock();
            if !inner.sorted_out.is_empty() {
                inner.reindex();
            }
        }
        for room in joined {
            let _ = self.matrix.leave(room).await;
        }
        Ok(())
    }

    /// The key rule of a channel; none for a room that no community has or
    /// had. The channels of an open community are not encrypted, unless the
    /// server ever showed one as encrypted; there is no rule while this
    /// device does not know who created the channel. While the settings
    /// cannot be read, the channel counts as encrypted; so does one that
    /// several communities have or had, unless all of them are open. Its
    /// messages are for the members of one of these communities: of an
    /// encrypted one before an open one, then of one that is known to have
    /// created it.
    async fn key_rule(&self, room: &RoomId) -> Option<KeyRule> {
        let (space, open) = {
            let inner = self.lock();
            let of = inner.followed.iter().filter(|(_, f)| f.has_channel(room));
            let by = |(_, f): &(&RoomId, &Followed)| (f.space.unencrypted(), !f.space.confirmed.contains(room));
            let (space, f) = of.min_by_key(by)?;
            (space.clone(), f.space.unencrypted())
        };
        if !open {
            return Some(KeyRule::Community { space });
        }
        self.matrix.room_creator(room).await.ok()??;
        let encryption = self.matrix.state(room, "m.room.encryption", "").await.ok()?;
        Some(if encryption.is_none() {
            KeyRule::Unencrypted
        } else {
            KeyRule::Community { space }
        })
    }

    /// Sets the key rules of those of `rooms` that are channels, unless they
    /// have the right ones. Until the gateway knows a room this fails, and
    /// sending there fails closed; the next event of the room tries again.
    /// The rule of a direct chat stays: whoever set it knows the room better
    /// than the status of a space. While the archive cannot be read, no rule
    /// is set, as it cannot tell the direct chats.
    async fn ensure_key_rules(&self, rooms: &[RoomId]) {
        if self.disown_foreign(rooms).await.is_err() {
            return;
        }
        for room in rooms {
            let Some(rule) = self.key_rule(room).await else {
                continue;
            };
            let current = self.matrix.key_rule(room);
            if current.as_ref() != Some(&rule) && !matches!(current, Some(KeyRule::Direct { .. })) {
                let _ = self.matrix.set_key_rule(room, rule).await;
            }
        }
    }

    /// [`Self::ensure_key_rules`] for one channel.
    async fn ensure_key_rule(&self, room: &RoomId) {
        self.ensure_key_rules(std::slice::from_ref(room)).await;
    }

    /// The same for every channel of `space` the member is in.
    async fn ensure_all_key_rules(&self, space: &RoomId) {
        let rooms: Vec<RoomId> = {
            let inner = self.lock();
            let channels = inner.followed.get(space).map(|f| &f.channels);
            channels
                .into_iter()
                .flatten()
                .filter(|(_, state)| state.membership == Some(Membership::Join))
                .map(|(room, _)| room.clone())
                .collect()
        };
        self.ensure_key_rules(&rooms).await;
    }

    // -- invitations ----------------------------------------------------------

    /// What inviting in `space` needs; fails unless the member may take
    /// `action` there now.
    fn inviting(&self, space: &RoomId, action: Action, user: Option<&UserId>) -> Result<Inviting> {
        let now = self.clock.now();
        let inner = self.lock();
        let f = inner.followed.get(space).ok_or_else(not_followed)?;
        if !inner.view(f, &self.me, now).actions.contains(&action) {
            return Err(not_allowed());
        }
        let settings = f.space.settings.as_ref();
        let mut order = f.space.approval_order();
        order.retain(|c| !inner.disputed(space, &c.room));
        Ok(Inviting {
            order,
            encrypted: f.space.encrypted(),
            history_visible: settings.is_none_or(|s| s.history_visible),
            retention_days: settings.map_or(u32::MAX, |s| s.retention_days),
            action,
            target: user.and_then(|u| f.space.membership_of(u)),
            waiting: f
                .space
                .status
                .as_ref()
                .map(|s| s.pending_invites.clone())
                .unwrap_or_default(),
        })
    }

    /// [`Self::checked_key`] for a batch of invitations, which `reporter`
    /// can cancel meanwhile.
    async fn checked_invitee(&self, space: &RoomId, user: &UserId, reporter: &dyn Reporter) -> Result<MasterKey> {
        let check = pin!(self.checked_key(space, user));
        match select(check, reporter.cancelled()).await {
            Either::Left((master_key, _)) => master_key,
            Either::Right(_) => Err(flows::cancelled()),
        }
    }

    /// Invites `user` into the space unless already invited, then, in an
    /// encrypted community, into the channels. There it checks first who
    /// `user` is.
    async fn invite_everywhere(
        &self,
        space: &RoomId,
        user: &UserId,
        plan: &Inviting,
        reporter: &dyn Reporter,
    ) -> Result<Sent> {
        let master_key = if plan.encrypted {
            Some(self.checked_invitee(space, user, reporter).await?)
        } else {
            None
        };
        let channels: &[ListedChannel] = if plan.encrypted { &plan.order } else { &[] };
        let mut batch = Batch::new(self.clock.as_ref(), reporter, 1 + channels.len());
        let just_invited = if plan.target == Some(Membership::Invite) {
            batch.advance(Step::Space, 1);
            None
        } else {
            // The server may have asked to wait: an application withdrawn
            // or turned down meanwhile is not approved.
            let approves = plan.action == Action::ReviewApplications;
            let before = Mutex::new(None);
            let invite = || async {
                if approves && !self.applies(space, user) {
                    return Err(not_applied());
                }
                *guard(&before) = self.entry(space, user);
                self.matrix.invite(space, user).await
            };
            batch.send(Step::Space, invite).await?;
            let before = guard(&before).take();
            Some(JustInvited { before })
        };
        let Some(master_key) = master_key else {
            return Ok(Sent::default());
        };
        // From here on this device sees the channel invitations through,
        // also if the app stops halfway.
        if let Err(error) = self.start_inviting(space, user, master_key, just_invited).await? {
            return Ok(stopped_ahead(channels.first(), error));
        }
        // From an earlier membership the account may still be in a channel,
        // invited or banned there; a channel it left before counts as none.
        let memberships = self.channel_memberships(user, channels).await;
        let planned = invites::invites_to_send(channels, &memberships, plan.history_visible);
        batch.advance(Step::Channels, channels.len() - planned.len());
        let sent = self
            .send_planned(space, user, &planned, plan.retention_days, &mut batch)
            .await;
        self.end_batch(space, user, &sent).await?;
        unless_cancelled(sent)
    }

    /// Whether `user`'s application to `space` waits for review.
    fn applies(&self, space: &RoomId, user: &UserId) -> bool {
        self.entry(space, user)
            .is_some_and(|m| m.membership == Membership::Knock)
    }

    /// What the last sync has of `user` in `space`.
    fn entry(&self, space: &RoomId, user: &UserId) -> Option<SpaceMember> {
        self.lock().followed.get(space)?.space.members.get(user).cloned()
    }

    /// The memberships of `user` in `channels` that rule out a new
    /// invitation: joined, invited or banned. A channel the account left
    /// counts as none, as does one whose membership cannot be read now.
    async fn channel_memberships(&self, user: &UserId, channels: &[ListedChannel]) -> BTreeMap<RoomId, Membership> {
        let mut memberships = BTreeMap::new();
        for channel in channels {
            let current = self
                .matrix
                .state(&channel.room, "m.room.member", user.as_str())
                .await
                .ok()
                .flatten()
                .as_ref()
                .and_then(membership);
            if let Some(m @ (Membership::Join | Membership::Invite | Membership::Ban)) = current {
                memberships.insert(channel.room.clone(), m);
            }
        }
        memberships
    }

    /// Sends the invitations `named` that the waiting list names for `user`
    /// ([`Inviting::waited_for`]), leaving out those that went out
    /// meanwhile: the list lags behind the invitations.
    async fn complete_member(
        &self,
        space: &RoomId,
        user: &UserId,
        named: Vec<PlannedInvite>,
        plan: &Inviting,
        batch: &mut Batch<'_>,
    ) -> Sent {
        let channels: Vec<ListedChannel> = named.iter().map(|p| p.channel.clone()).collect();
        let out = self.channel_memberships(user, &channels).await;
        let planned: Vec<PlannedInvite> = named
            .into_iter()
            .filter(|p| !out.contains_key(&p.channel.room))
            .collect();
        batch.advance(Step::Channels, channels.len() - planned.len());
        self.send_planned(space, user, &planned, plan.retention_days, batch)
            .await
    }

    /// The master key for `user`'s channel invitations in `space` while this
    /// device sees them through: from [`Self::start_inviting`] until they
    /// are all out or the member is out of the space.
    fn sees_through(&self, space: &RoomId, user: &UserId) -> Option<MasterKey> {
        let inner = self.lock();
        let invitee = inner.followed.get(space)?.inviting.get(user)?;
        Some(invitee.master_key.clone())
    }

    /// Notes that this device sees `user`'s channel invitations in `space`
    /// through from now on, for devices that `master_key` vouches for: an
    /// admin just decided it, for the first time or again. The inner error
    /// is [`gone`]: they are out of the space, which may have happened while
    /// this device checked who they are.
    async fn start_inviting(
        &self,
        space: &RoomId,
        user: &UserId,
        master_key: MasterKey,
        just_invited: Option<JustInvited>,
    ) -> Result<Result<()>> {
        let _op = self.ops.lock().await;
        {
            let mut inner = self.lock();
            let Some(f) = inner.followed.get_mut(space) else {
                return Ok(Err(gone()));
            };
            let is = f.space.members.get(user);
            let in_space = is.is_some_and(|m| matches!(m.membership, Membership::Join | Membership::Invite));
            if !in_space && just_invited.is_none_or(|j| j.before.as_ref() != is) {
                return Ok(Err(gone()));
            }
            let invitee = Invitee {
                since: self.clock.now(),
                master_key,
                changed: false,
            };
            f.inviting.insert(user.clone(), invitee);
        }
        self.persist(space).await?;
        Ok(Ok(()))
    }

    /// Looks again who `user` is before this device goes on by itself with
    /// their channel invitations in `space`: by now the user may have met
    /// them, or a direct chat registered them. The invitations go on for the
    /// master key that passes.
    async fn check_again(&self, space: &RoomId, user: &UserId) -> Result<()> {
        let master_key = self.checked_key(space, user).await?;
        let mut inner = self.lock();
        let followed = inner.followed.get_mut(space);
        let invitee = followed.and_then(|f| f.inviting.get_mut(user)).ok_or_else(gone)?;
        invitee.master_key = master_key;
        Ok(())
    }

    /// Notes how a batch of `user`'s channel invitations ended. All out,
    /// cancelled, or the member out of the space: this device is done with
    /// them. Otherwise it goes on later. A stop that would stop every member
    /// puts off all of them: a minute for the network and the rate limits,
    /// until the next day's budget for a refused key bundle. Other stops, and
    /// refused bundles, count against the member: each one in a row doubles
    /// its wait, and it goes after the others when they are due together.
    ///
    /// A member who uses another master key by now it keeps in mind, for the
    /// admin who completes them to be asked, but does not go on with.
    async fn end_batch(&self, space: &RoomId, user: &UserId, sent: &Sent) -> Result<()> {
        let _op = self.ops.lock().await;
        let now = self.clock.now();
        let key = (space.clone(), user.clone());
        let stopped = sent.stopped.as_ref().map(|(_, error)| error);
        let changed = stopped.is_some_and(|e| e.code == IDENTITY_CHANGED);
        let goes_on =
            |e: &&UsirError| e.kind != ErrorKind::Cancelled && !changed && self.sees_through(space, user).is_some();
        let Some(error) = stopped.filter(goes_on) else {
            let noted = {
                let mut inner = self.lock();
                inner.backoff.remove(&key);
                inner
                    .followed
                    .get_mut(space)
                    .is_some_and(|f| match f.inviting.get_mut(user) {
                        Some(invitee) if changed => !std::mem::replace(&mut invitee.changed, true),
                        _ => f.inviting.remove(user).is_some(),
                    })
            };
            if noted {
                self.persist(space).await?;
            }
            return Ok(());
        };
        let mut inner = self.lock();
        if passes_soon(error) {
            let at = now.saturating_add(RETRY_AFTER);
            inner.continue_after = Some(inner.continue_after.map_or(at, |t| t.max(at)));
            return Ok(());
        }
        let stops = inner.backoff.get(&key).map_or(0, |(n, _)| *n).saturating_add(1);
        let mut at = now.saturating_add(backoff(stops));
        if over_budget(error) {
            let spread_ms = u64::try_from(NEXT_DAY_SPREAD.as_millis()).unwrap_or(u64::MAX).max(1);
            let spread = Duration::from_millis(self.rng.next_u64() % spread_ms);
            let day = next_budget_day(now).saturating_add(spread);
            inner.continue_after = Some(inner.continue_after.map_or(day, |t| t.max(day)));
            at = at.max(day);
        }
        inner.backoff.insert(key, (stops, at));
        Ok(())
    }

    /// When each member whose channel invitations this device sees through
    /// is due: those the waiting list names, in the encrypted communities
    /// where the account is the owner or an admin.
    fn inviting_deadlines(inner: &Inner, me: &UserId) -> Vec<GoOn> {
        let mut out = Vec::new();
        for (space, f) in &inner.followed {
            let admin = inner.joined(space, me)
                && f.space.encrypted()
                && f.space.dissolved.is_none()
                && f.space.role_of(me).is_admin();
            let Some(status) = f.space.status.as_ref().filter(|_| admin) else {
                continue;
            };
            for (user, invitee) in &f.inviting {
                if user == me || invitee.changed || status.pending_for(user).is_none() {
                    continue;
                }
                let (stops, put_off) = inner
                    .backoff
                    .get(&(space.clone(), user.clone()))
                    .copied()
                    .unwrap_or((0, Timestamp::UNIX_EPOCH));
                out.push(GoOn {
                    at: inner.continue_after.map_or(put_off, |t| t.max(put_off)),
                    stops,
                    since: invitee.since,
                    space: space.clone(),
                    user: user.clone(),
                });
            }
        }
        out
    }

    /// Forgets the members this device started on more than [`CONTINUE_FOR`]
    /// ago. One who uses another master key since then it keeps in mind for
    /// as long as they wait: an admin who completes them is asked.
    async fn let_go(&self, now: Timestamp) -> Result<()> {
        let _op = self.ops.lock().await;
        let expired: Vec<RoomId> = {
            let mut inner = self.lock();
            inner
                .followed
                .iter_mut()
                .filter_map(|(space, f)| {
                    let before = f.inviting.len();
                    let status = f.space.status.as_ref();
                    f.inviting.retain(|user, invitee| {
                        let waits = || status.is_some_and(|s| s.pending_for(user).is_some());
                        invitee.since.saturating_add(CONTINUE_FOR) > now || (invitee.changed && waits())
                    });
                    (f.inviting.len() < before).then(|| space.clone())
                })
                .collect()
        };
        for space in &expired {
            self.persist(space).await?;
        }
        Ok(())
    }

    /// Goes on with the channel invitations due now ([`Self::tick`]), the
    /// members that stopped least often first, unless another batch runs.
    async fn go_on_inviting(&self, now: Timestamp) -> Result<Vec<Update>> {
        self.let_go(now).await?;
        let Some(_turn) = self.batches.try_lock() else {
            return Ok(Vec::new());
        };
        let mut due: Vec<GoOn> = Self::inviting_deadlines(&self.lock(), &self.me)
            .into_iter()
            .filter(|d| d.at <= now)
            .collect();
        due.sort_by(|a, b| (a.stops, a.since, &a.user).cmp(&(b.stops, b.since, &b.user)));
        let mut updates = Vec::new();
        for d in due {
            let Ok(plan) = self.inviting(&d.space, Action::CompleteInvites, None) else {
                continue;
            };
            let Some(entry) = plan.waiting.iter().find(|e| e.user_id == d.user) else {
                continue;
            };
            let named = plan.waited_for(entry);
            let mut batch = Batch::new(self.clock.as_ref(), &(), named.len());
            let sent = match self.check_again(&d.space, &d.user).await {
                Ok(()) => self.complete_member(&d.space, &d.user, named, &plan, &mut batch).await,
                Err(error) => stopped_ahead(named.first().map(|p| &p.channel), error),
            };
            self.end_batch(&d.space, &d.user, &sent).await?;
            updates.push(Update::Changed(d.space.clone()));
            if sent.stopped.as_ref().is_some_and(|(_, e)| stops_every_invitation(e)) {
                break;
            }
        }
        Ok(updates)
    }

    /// Sends planned channel invitations to `user`: with the keys of every
    /// earlier message in announcements and group files, of the retention
    /// period in chat channels, or plain where the plan hands over nothing.
    /// Stops once `user` is out of the space ([`gone`]) or uses another
    /// master key than the one checked, and at a channel this device does
    /// not know to be the community's ([`Self::own_channel`]): it would let
    /// the member in there.
    async fn send_planned(
        &self,
        space: &RoomId,
        user: &UserId,
        planned: &[PlannedInvite],
        retention_days: u32,
        batch: &mut Batch<'_>,
    ) -> Sent {
        let retention = Duration::from_secs(u64::from(retention_days) * 24 * 60 * 60);
        let chat_since = self.clock.now().saturating_sub(retention);
        flows::send_invites(batch, planned, |p| {
            let signed_by = self.sees_through(space, user);
            let room = p.channel.room.clone();
            let share = p.share_history;
            let since = match p.channel.kind {
                ChannelKind::Chat => chat_since,
                ChannelKind::Announcement | ChannelKind::Files => Timestamp::from_millis(0),
            };
            async move {
                let signed_by = signed_by.ok_or_else(gone)?;
                self.own_channel(space, &room).await?;
                if !share {
                    return self.matrix.invite(&room, user).await;
                }
                self.ensure_key_rule(&room).await;
                let invited = self
                    .matrix
                    .invite_with_history(&room, user, since, Some(&signed_by))
                    .await;
                invited.map_err(|e| {
                    if e.code == PEER_KEY_CHANGED {
                        identity_changed()
                    } else {
                        e
                    }
                })
            }
        })
        .await
    }

    // -- state ----------------------------------------------------------------

    fn follow(&self, community: CommunityRef) {
        let mut inner = self.lock();
        let space = community.space_id.clone();
        inner.not_spaces.remove(&space);
        inner.followed.entry(space).or_insert_with(|| Followed::new(community));
    }

    /// Reads the whole space. The engine's state of the space is replaced
    /// ([`SpaceState::replace`]); the member's own channel states stay.
    async fn load_space(&self, space: &RoomId) -> Result<()> {
        let state = self.matrix.room_state(space).await?;
        let mut inner = self.lock();
        if let Some(f) = inner.followed.get_mut(space) {
            let service = f.space.service.clone();
            let entries = state.iter().filter_map(StateEntry::from_event);
            let outside = f.space.outside;
            f.space.replace(SpaceState::from_entries(entries, service));
            // What came along said whose server this is on. The space knows.
            let server = f.space.service.as_ref().and_then(UserId::server_name);
            if let Some(server) = server.filter(|_| outside) {
                f.community.server_name = server.to_owned();
            }
            f.loaded = true;
            let unheard = f.changes.settle(f.space.status.as_ref());
            f.refuse(unheard);
        }
        inner.reindex();
        Ok(())
    }

    /// The member's own membership in the space after an action of the
    /// engine; the sync brings the event later.
    fn set_own_space_membership(&self, space: &RoomId, membership: Membership) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let inner = &mut *inner;
        let me = self.me.clone();
        let Some(f) = inner.followed.get_mut(space) else {
            return;
        };
        let before = f.space.membership_of(&me);
        if before == Some(membership) {
            return;
        }
        // Only a community that asks for approval can be applied to.
        f.space.seen_encrypted |= membership == Membership::Knock;
        let member = f.space.members.entry(me.clone()).or_insert_with(|| SpaceMember {
            membership,
            display_name: None,
            avatar: None,
            sender: me.clone(),
            sender_name: None,
            cause: None,
            since: Some(now),
            reason: None,
            previous: None,
            undone: None,
            gone: false,
        });
        if membership != Membership::Invite {
            inner.invitations.remove(space);
        }
        member.previous = before;
        member.membership = membership;
        member.sender = me;
        member.sender_name = None;
        member.cause = None;
        member.since = Some(now);
        member.reason = None;
        member.undone = None;
        member.gone = false;
        if membership == Membership::Join {
            inner.own_joins_put_off.remove(space);
            Self::new_membership_period(f, &mut inner.gave_up);
            f.show_after_join(space, now);
        }
    }

    /// The member joined the space again: what happened in the channels
    /// before no longer counts, as for the reconciler (ADR 0002), nor that
    /// the app could not join them. That they were its channels does
    /// ([`Followed::has_channel`]). Nor do the settings count that an
    /// invitation came with. How the account wants to show is read again.
    fn new_membership_period(f: &mut Followed, gave_up: &mut BTreeSet<RoomId>) {
        f.space.enter();
        f.profile.joined_again();
        gave_up.retain(|room| !f.has_channel(room));
        for state in f.channels.values_mut() {
            if matches!(state.membership, Some(Membership::Leave | Membership::Ban)) {
                *state = UNKNOWN_CHANNEL;
            }
        }
        f.loaded = false;
    }

    fn retry_later(inner: &mut Inner, now: Timestamp) {
        let at = now.saturating_add(RETRY_AFTER);
        inner.retry_at = Some(inner.retry_at.map_or(at, |t| t.min(at)));
    }

    fn joined_channel(&self, space: &RoomId, room: &RoomId, via: JoinedVia) {
        let now = self.clock.now();
        let mut inner = self.lock();
        inner.invitations.remove(room);
        if let Some(f) = inner.followed.get_mut(space) {
            f.channels.insert(
                room.clone(),
                ChannelState {
                    membership: Some(Membership::Join),
                    joined_at: Some(now),
                    joined_via: via,
                    unread: 0,
                },
            );
            f.show_after_join(room, now);
        }
    }

    /// The member's membership in a channel as an event or the server says;
    /// `at`: the time of the event. A join the engine did not make itself
    /// was made by the reconciler. One of a channel the member is in is about
    /// another name or picture, and does not change since when they are.
    fn set_channel_membership(&self, space: &RoomId, room: &RoomId, membership: Membership, at: Option<Timestamp>) {
        let mut inner = self.lock();
        if membership != Membership::Invite {
            inner.invitations.remove(room);
        }
        let Some(f) = inner.followed.get_mut(space) else {
            return;
        };
        let state = f.channels.entry(room.clone()).or_insert(UNKNOWN_CHANNEL);
        if membership == Membership::Join {
            state.joined_at = if state.membership == Some(Membership::Join) {
                earlier(at, state.joined_at)
            } else {
                state.joined_via = JoinedVia::Reconciler;
                at.or(state.joined_at)
            };
        }
        state.membership = Some(membership);
    }

    /// The updates of an operation, each once, with those of the
    /// communities that it struck a room off or confirmed one of.
    async fn finish(&self, updates: Vec<Update>) -> Result<Vec<Update>> {
        let sorted_out = std::mem::take(&mut self.lock().sorted_out);
        let mut out: Vec<Update> = Vec::with_capacity(updates.len() + sorted_out.len());
        for space in sorted_out {
            self.persist(&space).await?;
            out.push(Update::Changed(space));
        }
        for update in updates {
            if !out.contains(&update) {
                out.push(update);
            }
        }
        Ok(out)
    }

    async fn persist(&self, space: &RoomId) -> Result<()> {
        let (record, at_hand) = {
            let inner = self.lock();
            let Some(f) = inner.followed.get(space) else {
                return Ok(());
            };
            let invitations = inner
                .invitations
                .iter()
                .filter(|(room, _)| *room == space || inner.channel_of.get(*room) == Some(space))
                .map(|(room, inviter)| (room.clone(), inviter.clone()))
                .collect();
            let record = Record {
                v: RECORD_VERSION,
                community: f.community.clone(),
                space: kept(&f.space, &self.me),
                channels: f.channels.clone(),
                closed: f.closed.clone(),
            };
            let own = f.space.membership_of(&self.me);
            let at_hand = DeviceRecord {
                v: RECORD_VERSION,
                invitations,
                inviting: f.inviting.clone(),
                left: f.left,
                waits: f.waits && matches!(own, Some(Membership::Invite | Membership::Knock)),
                profile: f.profile.clone(),
            };
            (to_record(&record)?, at_hand.bytes()?)
        };
        self.archive
            .commit(vec![
                Self::set_record(RECORD_PREFIX, space, Some(record)),
                Self::set_record(DEVICE_RECORD_PREFIX, space, at_hand),
            ])
            .await?;
        Ok(())
    }

    fn set_record(prefix: &str, space: &RoomId, value: Option<Vec<u8>>) -> Mutation {
        Mutation::SetRecord {
            module: ARCHIVE_MODULE.to_owned(),
            key: format!("{prefix}{space}"),
            value,
        }
    }
}

#[cfg(test)]
mod tests;
