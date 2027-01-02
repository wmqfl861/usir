// SPDX-License-Identifier: AGPL-3.0-only

//! The community engine: follows the communities of the logged-in account
//! on Matrix (C2) and acts for the member as ADR 0002 and [`crate::invites`]
//! say.
//!
//! [`Engine`] reads the space of each community, as the last sync left it on
//! this device, and keeps it current from the sync items it is handed,
//! together with the account's own membership in every channel. From that it
//! computes the [`CommunityView`]s and member lists behind C1's
//! `CommunitiesApi` and `Community`. What it does on its own:
//!
//! - After an open community is joined, the reconciler joins a member of the
//!   community's server to the channels and invites one of another server,
//!   whose app accepts. The channels that no invitation came for in time
//!   ([`INVITED_WITHIN`]) that app joins itself, by the restricted rule.
//!   Until the community's server has heard of the member it refuses them
//!   (#76), in a community of thousands for minutes: the app tries again,
//!   less and less often, for as long as it takes.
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
//! A channel is a room that the space's status lists and that was created as
//! that channel of the community, which the ID of the room proves
//! ([`origin`]). What a server has the status say beyond that, the engine
//! strikes off.
//!
//! The engine keeps its communities in the archive's module records
//! ([`ARCHIVE_MODULE`]): the community, its space without the ordinary
//! members, and the member's own state in each channel; how those show whose
//! messages the device has ([`Engine::keep_people`]); and apart from that,
//! for this device alone, what it has at hand there. After a restart
//! [`Engine::start`] reads them back and sets the key rules anew, and
//! [`Engine::recall`] brings the other members back. Neither needs a
//! network. The server is asked for the whole space only when it knows more
//! than the last sync brought: right after the account joined, unless the
//! next sync is faster, when the device has never synced it, and before a
//! report goes out, which is for those who run the community now. A space
//! that cannot be read keeps what the archive had.
//!
//! A device does not have all members of a community at once: a sync names
//! only some of them, and the list of thousands takes a while. The community
//! shows without the others until they come ([`SyncItem::Members`]). Where it
//! matters whether somebody is a member, the engine asks for this one: before
//! their channel invitations go out, and when a report of theirs comes in.
//!
//! A community that asked for approval or an invitation once stays encrypted
//! for good (R09-11). The engine keeps that it saw one do so, or that one of
//! its rooms was created when it did ([`SpaceState::encrypted`]), also over
//! restarts. From then on it believes no server that says anyone may join:
//! the server would only have to withhold the encryption of the channels
//! too, and the member's messages would go out readable for it.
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
//! The nickname of the account in a community ([`Engine::set_nickname`]) and
//! its picture there ([`Engine::set_avatar`]) are kept in the account data of
//! the space; the engine writes them into the account's member events in the
//! space and its channels, and again when the server put the global ones
//! there. It has the server keep the pictures that show, and delete those
//! that do not any more: see [`pictures`].
//!
//! What takes the modules of the account's server (C3) it asks through WP3's
//! [`ServerApi`]: to create a community ([`Engine::create`]), how much space
//! the files of the members take ([`Engine::file_usage`]), whether another
//! server answers ([`Engine::check_server`]), and what became of a community
//! that the account is out of while no sync says why.
//!
//! A member reports another one, or a message, to the owner and admins with
//! [`Engine::report`], from phone to phone: see [`reports`].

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
use usir_types::archive::Mutation;
use usir_types::error::codes;
use usir_types::identity::{IdentityProvider, ShownIdentity};
use usir_types::matrix::codes::{PEER_KEY_CHANGED, RESTRICTED_JOIN_DENIED, ROOM_CREATION_UNPROVEN};
use usir_types::matrix::{KeyRule, KeyRuleAlert, RoomEvent, RoomProfile, SyncItem, SyncPosition, ToDeviceEvent};
use usir_types::{
    Archive, Clock, CommunityRef, ErrorKind, EventId, MasterKey, MatrixGateway, Result, Rng, RoomCreation, RoomId,
    ServerApi, Timestamp, UserId, UsirError,
};

use crate::codes::{ALREADY_MEMBER, BANNED, CHANNEL_NOT_HERE, IDENTITY_CHANGED};
use crate::events::{
    self, ApplicationClosed, ApplicationOutcome, ChannelKind, ChannelMarker, PendingInvite, RejectReason,
};
use crate::flows::{self, Batch, Reporter, Sent, Step};
use crate::invites::{self, InviteDecision, ListedChannel, Membership, PlannedInvite, Waiting};
use crate::ops::{Changes, Unheard};
use crate::retry::{RetryPolicy, with_retries};
use crate::roles::{Action, Role};
use crate::view::{
    self, Application, BannedAccount, ChannelAccess, ChannelState, CommunityState, CommunityView, Context, Hint,
    JoinedVia, MemberEntry, SpaceMember, SpaceState, StateEntry, WaitingMember, earlier,
};

mod comeback;
mod identity;
mod manage;
mod operator;
mod origin;
mod outside;
mod people;
mod pictures;
mod pins;
mod profile;
mod records;
mod reports;
mod server;

use identity::identity_changed;
pub use identity::{DirectContacts, Registered};
use manage::Permission;
pub use manage::{CONFIRM_WITHIN, Change, Effect};
pub use operator::ByOperator;
use origin::{Created, read_space};
pub use outside::Forgetting;
use outside::at_hand;
use people::{Person, read_people, read_person};
use pictures::Pictures;
pub use pins::{AnnouncementState, MAX_PINNED};
use profile::{Look, OwnProfile};
pub use records::{ARCHIVE_MODULE, KeptCommunities, KeptCommunity};
use records::{DEVICE_RECORD_PREFIX, RECORD_PREFIX, RECORD_VERSION, from_record, read_records, to_record};
use reports::Reports;
pub use reports::{
    REPORT_SEEN_TO_FOR, REPORTS_PER_DAY, ReceivedReport, ReportDelivery, ReportTarget, SentReport, SentReportState,
};
pub use server::FileUsage;
use server::{Asked, Creation};

/// How long the engine waits before it tries again an invitation or a join
/// that failed for a reason that passes, such as the network.
pub const RETRY_AFTER: Duration = Duration::from_secs(60);

/// How long the engine waits for members of a space whom this device does not
/// have yet. The account's server takes a moment for those of a large
/// community. It has to get them from the others itself after the account was
/// the first there to join.
const MEMBERS_WITHIN: Duration = Duration::from_secs(1);

/// How often the engine looks whether a sync has brought the space that the
/// account has just come into ([`Engine::load_entered`]).
const LOOK_AGAIN: Duration = Duration::from_millis(200);

/// How long the app of a member on another server than an open community
/// leaves it to the service account to invite them into the channels, before
/// it joins what is left on its own: from the join on, from when a channel
/// is new, and from the last invitation on. An invited member's own server
/// lets them in. On their own they need the community's server for every
/// channel, at the same time as that invites them.
const INVITED_WITHIN: Duration = Duration::from_secs(10);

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

/// How long one call of [`Engine::tick`] begins with other members whose
/// channel invitations this device goes on with. Everything else that is due
/// waits for them.
const INVITING_AT_ONCE: Duration = Duration::from_secs(10);

/// How long it holds that a server does not answer. Somebody who looks at one
/// of its communities has it asked again before ([`Engine::check_server`]).
const REACHABILITY_KNOWN: Duration = Duration::from_secs(2 * 60);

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
    /// The reports of the community with this space changed, those that the
    /// account sent or those that came in: [`Engine::sent_reports`] and
    /// [`Engine::received_reports`] have them.
    Reports(RoomId),
    /// A key rule of one of the community's channels guarded against
    /// something the user should know about.
    Alert {
        /// The community's space.
        space: RoomId,
        /// What the rule guarded against.
        alert: KeyRuleAlert,
    },
    /// The operator of a community's server took somebody into it or out of
    /// it: a line in one of the channels says so. This comes again when the
    /// sync item does, and it is the same line then.
    ByOperator(ByOperator),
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
#[derive(Clone)]
struct PendingClosing {
    sender: UserId,
    closed: ApplicationClosed,
    received: Timestamp,
    /// When to look again.
    again_at: Timestamp,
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

/// Where what the engine knows of a space comes from, since it started or
/// the member joined the community.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    /// The archive, which has only some of the members, or an action of the
    /// app.
    Archive,
    /// The device itself ([`Engine::space_here`]), as of its last sync: maybe
    /// without some of the members, who follow ([`Engine::on_members`]). That
    /// sync may have been days ago, when the app has just started.
    Device,
    /// The server.
    Server,
}

/// One community the engine follows.
struct Followed {
    community: CommunityRef,
    space: SpaceState,
    /// The member's own state in the channel rooms.
    channels: BTreeMap<RoomId, ChannelState>,
    /// This device knows itself which channels the member is in. Otherwise a
    /// backup brought `channels`, and they may be out of some by now
    /// ([`Engine::check_channels`]).
    knows_channels: bool,
    /// Where `space` was last read from.
    known: Known,
    /// Until then the app leaves the channels of an open community to the
    /// service account's invitations ([`INVITED_WITHIN`]).
    invited_until: Timestamp,
    /// Members this device approved, invited or completed whose channel
    /// invitations have not all gone out. It goes on with them on its own
    /// ([`Engine::tick`]).
    inviting: BTreeMap<UserId, Invitee>,
    /// How the member's last application ended, as the community's server
    /// said.
    closed: Option<Closed>,
    /// The last event that a sync brought of those by which somebody else put
    /// the member out or ended what they waited for. A notice about that one
    /// ([`Engine::close_application`]) says nothing about an application that
    /// waits now.
    ended_by: Option<EventId>,
    /// The member left, or withdrew the application, on this device, and
    /// the event has not come with a sync yet. It may come after the member
    /// applied again, and no sync item tells of the newer application: see
    /// [`Engine::is_outdated`].
    left: bool,
    /// When the account last did something about its membership in the space
    /// that this device has heard of, before the member the space has now:
    /// see [`Followed::own_until`].
    own_until: Option<Timestamp>,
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
    /// The people whose messages this device has, as the archive has them
    /// ([`Engine::keep_people`]).
    people: BTreeMap<UserId, Person>,
    /// How the account wants to show in the community.
    profile: OwnProfile,
    /// The pictures that the account has on its server for the community.
    pictures: Pictures,
    /// When this device sees to it that the account shows so, and to those
    /// pictures.
    look: Look,
    /// Whether this device asked what has become of the community, for an
    /// account that is out of it ([`Engine::explain_an_end`]), or whether the
    /// account can come back ([`Engine::bring_back`]).
    asked: Asked,
    /// The rooms of the community that the account's server has no more,
    /// although the account was in there as far as this device knew
    /// ([`Engine::bring_back`]). What of that still counts, says
    /// [`Self::still_lost`].
    lost: BTreeSet<RoomId>,
    /// The service account showed a device with encryption keys since the
    /// start ([`KeyRuleAlert::CreatorDevice`]).
    service_device: bool,
    /// Who was in which channel for a while without being in the space, by
    /// the alerts since the start ([`KeyRuleAlert::OutsideCommunity`]). They
    /// come once, so this keeps whether the account is in the channel now.
    outsiders: BTreeMap<(RoomId, UserId), bool>,
}

impl Followed {
    fn new(community: CommunityRef) -> Self {
        Self {
            community,
            space: SpaceState::default(),
            channels: BTreeMap::new(),
            knows_channels: true,
            known: Known::Archive,
            invited_until: Timestamp::UNIX_EPOCH,
            inviting: BTreeMap::new(),
            closed: None,
            ended_by: None,
            left: false,
            own_until: None,
            waits: false,
            changes: Changes::default(),
            refused: BTreeMap::new(),
            pins: Changes::default(),
            people: BTreeMap::new(),
            profile: OwnProfile::default(),
            pictures: Pictures::default(),
            look: Look::default(),
            asked: Asked::default(),
            lost: BTreeSet::new(),
            service_device: false,
            outsiders: BTreeMap::new(),
        }
    }

    /// The account is in the space, and the engine has not read it since it
    /// started: what the archive has may be out of date.
    fn unread(&self, me: &UserId) -> bool {
        self.known == Known::Archive && self.space.membership_of(me) == Some(Membership::Join)
    }

    /// The account is in the space, and what the engine has of it may be from
    /// before the app was off: only the server can say who runs the community
    /// now.
    fn may_be_outdated(&self, me: &UserId) -> bool {
        self.known != Known::Server && self.space.membership_of(me) == Some(Membership::Join)
    }

    /// When the account last did something about its membership in the space
    /// that this device has heard of, by the clock of the account's server.
    /// What it did before that counts no more.
    fn own_until(&self, me: &UserId) -> Option<Timestamp> {
        let own = self.space.members.get(me);
        let own = own.filter(|own| !own.assumed && own.sender == *me);
        self.own_until.max(own.and_then(|own| own.since))
    }

    /// Whether the account was out of the space and came back by `entry`, an
    /// event of its own membership, without this device having had a part in
    /// it, or having heard that the account was out.
    fn came_back(&self, me: &UserId, entry: &StateEntry) -> bool {
        let joined_here = self.space.members.get(me).is_some_and(|own| own.assumed);
        entry.enters() && !joined_here && entry.ts > self.own_until(me)
    }

    /// The view of it, without a handle for whoever sent an invitation.
    fn view(&self, me: &UserId, context: &Context) -> CommunityView {
        let mut view = view::compute(&self.community, &self.space, me, &self.channels, context);
        let refused = self.refused.iter().map(|(event_type, reason)| Hint::ChangeRejected {
            event_type: event_type.clone(),
            reason: *reason,
        });
        view.hints.extend(refused);
        if self.service_device {
            view.hints.push(Hint::ServiceDevice);
        }
        view.hints.extend(self.outsiders_hint(view.role));
        view.nickname = self.profile.wanted.displayname.clone();
        view.own_avatar = self.profile.wanted.avatar_url.clone();
        view
    }

    /// Tells of those who are in a channel that the account is in as well,
    /// and not in the community.
    fn outsiders_hint(&self, role: Role) -> Option<Hint> {
        let joined = |room: &RoomId| {
            let channel = self.channels.get(room);
            channel.is_some_and(|channel| channel.membership == Some(Membership::Join))
        };
        let there = self.outsiders.iter().filter(|(_, there)| **there);
        let outsiders: BTreeSet<&UserId> = there
            .filter(|((room, user), _)| joined(room) && !is_in(self.space.membership_of(user)))
            .map(|((_, user), _)| user)
            .collect();
        if outsiders.is_empty() {
            return None;
        }
        let user_ids = if role.is_admin() {
            outsiders.into_iter().cloned().collect()
        } else {
            Vec::new()
        };
        Some(Hint::Outsiders { user_ids })
    }

    /// Who is in `channel` by now, of those that were outsiders there;
    /// `there` tells of an account, and says nothing of those it does not
    /// know. Tells whether anything changed.
    fn note_outsiders(&mut self, channel: &RoomId, there: impl Fn(&UserId) -> Option<bool>) -> bool {
        let mut is_news = false;
        for ((room, user), is_there) in &mut self.outsiders {
            if room == channel
                && let Some(now) = there(user)
            {
                is_news |= std::mem::replace(is_there, now) != now;
            }
        }
        is_news
    }

    fn refuse(&mut self, unheard: Vec<Unheard>) {
        self.refused
            .extend(unheard.into_iter().map(|u| (u.event_type, u.reason)));
    }

    /// When to ask what has become of the community, if nobody has said.
    fn explain_at(&self, me: &UserId) -> Option<Timestamp> {
        let unexplained = self.space.is_unexplained(me);
        unexplained.then(|| self.asked.again_at.unwrap_or(Timestamp::UNIX_EPOCH))
    }

    /// The service account is likely to invite the member into channels now.
    fn await_invitations(&mut self, now: Timestamp) {
        self.invited_until = now.saturating_add(INVITED_WITHIN);
    }

    /// The member is on another server than the community.
    fn remote(&self, me: &UserId) -> bool {
        me.server_name() != Some(self.community.server_name.as_str())
    }
}

/// The member's state in a channel nothing is known of yet.
const UNKNOWN_CHANNEL: ChannelState = ChannelState {
    membership: None,
    joined_at: None,
    joined_via: JoinedVia::Reconciler,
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
    /// Those of `invitations` to listed channels that the app does not accept
    /// as long as they do not say that they are from the community. They do
    /// not keep it from joining these channels on its own.
    doubtful: BTreeSet<RoomId>,
    /// Listed channels whose membership the engine asked the server about.
    probed: BTreeSet<RoomId>,
    /// Channels the app could not join on its own for good: not tried again
    /// until the member joins the community anew, or the next start.
    gave_up: BTreeSet<RoomId>,
    /// The communities whose channels the app could not join on its own for
    /// a reason that passes.
    own_joins_put_off: BTreeMap<RoomId, PutOff>,
    /// The rooms that the account's server had lost, and the event by which
    /// the account was in there until it came back ([`Engine::come_back`]).
    back_from: BTreeMap<RoomId, EventId>,
    /// The spaces that the account has left on this device, or where it took
    /// back an application or declined an invitation, and how far the syncs
    /// had come by then ([`Engine::ended_here`]).
    left_at: BTreeMap<RoomId, SyncPosition>,
    /// Rooms the member joined that are no community's space.
    not_spaces: BTreeSet<RoomId>,
    /// When the member joined the rooms that the engine did not know then.
    /// Some of them turn out to be channels: a new phone hears of them in no
    /// set order.
    joined_at: BTreeMap<RoomId, Timestamp>,
    /// What this device found out about rooms that were listed as channels:
    /// `None` for one that was not created as a channel of any community.
    created: BTreeMap<RoomId, Option<Created>>,
    /// The communities of which something was corrected by that
    /// ([`Inner::correct`]), for [`Engine::finish`].
    corrected: BTreeSet<RoomId>,
    /// The communities that could not be written into the archive as they are
    /// now, for the next call to do so.
    unsaved: BTreeSet<RoomId>,
    /// Whose messages came before the engine knew their community: one sync
    /// can bring both ([`Engine::keep_people`]).
    early: BTreeMap<RoomId, BTreeSet<UserId>>,
    /// What changed in a call that failed after that, or that gives no
    /// updates, for the next one to tell ([`Engine::tell_later`]).
    untold: Vec<Update>,
    /// The mutes that ended until then were told ([`Engine::mutes_over`]).
    mutes_told: Timestamp,
    /// Rooms that the app joined for channels and that are none.
    to_leave: BTreeSet<RoomId>,
    /// Servers that did not answer lately (C3 reachability), and when that
    /// was.
    unreachable: BTreeMap<String, Timestamp>,
    /// The communities that the archive had, until [`Engine::recall`] has read
    /// them.
    to_recall: BTreeSet<RoomId>,
    /// When to try again what failed for a passing reason.
    retry_at: Option<Timestamp>,
    /// The community at which the last round of that ended early.
    retried_until: Option<RoomId>,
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
    /// The reports that the account sent, and those that came in for it.
    reports: Reports,
    /// Opaque member handles, to (space, account) and back.
    handles: BTreeMap<String, (RoomId, UserId)>,
    handle_of: BTreeMap<(RoomId, UserId), String>,
}

impl Inner {
    /// To be called when what a space says of its channels changed, or what
    /// this device knows of them. The service account gets the time to invite
    /// the member into those that are new here.
    fn reindex(&mut self, now: Timestamp) {
        self.correct();
        let before = std::mem::take(&mut self.channel_of);
        for (space, f) in &mut self.followed {
            let listed: Vec<RoomId> = f.space.status.iter().flat_map(|s| s.rooms()).cloned().collect();
            if listed.iter().any(|room| !before.contains_key(room)) {
                f.await_invitations(now);
            }
            self.channel_of
                .extend(listed.into_iter().map(|room| (room, space.clone())));
        }
    }

    /// Whether the space is to be read by the next [`Engine::tick`]: from
    /// the server itself where a report waits to go out.
    fn is_to_read(&self, space: &RoomId, me: &UserId) -> bool {
        let f = self.followed.get(space);
        f.is_some_and(|f| f.unread(me) || self.waits_for_server(space, f, me))
    }

    /// The communities to catch up with if that is due, those first that the
    /// last round did not get to.
    fn take_due_retries(&mut self, now: Timestamp) -> Vec<RoomId> {
        if self.retry_at.take_if(|at| *at <= now).is_none() {
            return Vec::new();
        }
        let mut spaces: Vec<RoomId> = self.followed.keys().cloned().collect();
        if let Some(last) = self.retried_until.take() {
            let had_their_turn = spaces.partition_point(|space| *space <= last);
            spaces.rotate_left(had_their_turn);
        }
        spaces
    }

    fn joined(&self, space: &RoomId, me: &UserId) -> bool {
        self.followed
            .get(space)
            .is_some_and(|f| f.space.membership_of(me) == Some(Membership::Join))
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
    /// community on another server that no invitation came for, and in an
    /// encrypted community the chat channels that no admin invited the
    /// member to within 24 hours. The waiting list, as far as this device
    /// knows it, must still name the member with the channel, or be longer
    /// than what the server shows of it.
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
            let after = after.max(f.invited_until);
            channels.retain(|c| {
                let membership = f.channels.get(&c.room).and_then(|s| s.membership);
                let to_accept = self.invitations.contains_key(&c.room) && !self.doubtful.contains(&c.room);
                f.remote(me) && matches!(membership, None | Some(Membership::Invite)) && !to_accept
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
            server_reachable: !self.unreachable.contains_key(&f.community.server_name),
        }
    }

    fn view(&self, f: &Followed, me: &UserId, now: Timestamp) -> CommunityView {
        f.view(me, &self.context(f, now))
    }

    /// That the communities changed whose server is one of `those`.
    fn on_servers(&self, those: impl Fn(&str) -> bool) -> Vec<Update> {
        let communities = self.followed.iter();
        let communities = communities.filter(|(_, f)| those(&f.community.server_name));
        communities.map(|(space, _)| Update::Changed(space.clone())).collect()
    }

    /// When it is not known any more of one of the servers whether it
    /// answers ([`Engine::unasked_servers`]).
    fn unreachable_until(&self) -> Option<Timestamp> {
        let asked = self.unreachable.values().min();
        asked.map(|at| at.saturating_add(REACHABILITY_KNOWN))
    }

    /// When the next mute ends of which nobody has heard yet that it did
    /// ([`Engine::mutes_over`]).
    fn mute_ends(&self) -> Option<Timestamp> {
        let mutes = self.followed.values().flat_map(|f| f.space.mutes.values());
        let ends = mutes.map(|mute| mute.until);
        ends.filter(|until| *until > self.mutes_told).min()
    }
}

/// The member's own membership in a room, from the content of the
/// `m.room.member` event.
fn membership(content: &Value) -> Option<Membership> {
    serde_json::from_value(content.get("membership")?.clone()).ok()
}

/// Whether an account with this membership is in the room, or invited to it.
fn is_in(membership: Option<Membership>) -> bool {
    matches!(membership, Some(Membership::Join | Membership::Invite))
}

/// What sending invitations in one community needs, read under the lock.
struct Inviting {
    /// The listed channels in approval order.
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

/// Why a channel invitation stops for now: the channel's room has not
/// reached this device yet ([`Engine::own_channel`]). Unlike a stop of the
/// member's own, the batch retries this soon, as a sync may bring the room.
fn channel_not_here() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        CHANNEL_NOT_HERE,
        "a channel's room is not here yet",
    )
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

/// What an [`Engine`] works with, all of it for one logged-in account.
pub struct Parts {
    /// The account's device.
    pub matrix: Arc<dyn MatrixGateway>,
    /// The modules of the account's server.
    pub server: Arc<dyn ServerApi>,
    /// Tells who the people are that the engine hands keys to.
    pub identity: Arc<dyn IdentityProvider>,
    /// Who the user's direct chats say they are.
    pub contacts: Arc<dyn DirectContacts>,
    /// Where the engine keeps its records.
    pub archive: Arc<dyn Archive>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// Random numbers.
    pub rng: Arc<dyn Rng>,
}

/// The communities of one logged-in account. See the module documentation.
pub struct Engine {
    matrix: Arc<dyn MatrixGateway>,
    server: Arc<dyn ServerApi>,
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
    /// Whoever brings the account back into a room that its server has lost.
    comebacks: OpLock<()>,
    /// The community that the user set out to create, one at a time.
    creation: OpLock<Option<Creation>>,
    /// Whoever writes reports into the archive.
    report_writes: OpLock<()>,
    people_writes: OpLock<()>,
}

impl Engine {
    /// An engine for the account `me`.
    pub fn new(parts: Parts, me: UserId) -> Self {
        let Parts {
            matrix,
            server,
            identity,
            contacts,
            archive,
            clock,
            rng,
        } = parts;
        let inner = Inner {
            mutes_told: clock.now(),
            ..Inner::default()
        };
        Self {
            matrix,
            server,
            identity,
            contacts,
            archive,
            clock,
            rng,
            me,
            inner: Mutex::new(inner),
            ops: OpLock::new(()),
            batches: OpLock::new(()),
            comebacks: OpLock::new(()),
            creation: OpLock::new(None),
            report_writes: OpLock::new(()),
            people_writes: OpLock::new(()),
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

    /// Reads the communities back from the archive and sets the key rules of
    /// their channels. It waits for no server, so that the app can show them
    /// at once, as this device last knew them; [`Engine::recall`] is to
    /// follow, with everybody's names. [`Engine::tick`], which is due right
    /// after this, catches up with what the app does on its own.
    pub async fn start(&self) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let (communities, invitations) = read_records(&*self.archive).await?;
        let mut spaces: Vec<RoomId> = communities.keys().cloned().collect();
        {
            let mut inner = self.lock();
            inner.followed.extend(communities);
            inner.invitations.extend(invitations);
            inner.reindex(self.clock.now());
        }
        self.read_reports().await?;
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
            self.forget(space, Vec::new()).await?;
        }
        spaces.retain(|space| !ended.contains(space));
        // Until then the member can write in no channel.
        for space in &spaces {
            self.ensure_all_key_rules(space).await;
        }
        let mut updates: Vec<Update> = spaces.iter().cloned().map(Update::Changed).collect();
        for space in &spaces {
            if self.waits_unseen(space) {
                updates.extend(self.ended_unseen(space).await?);
            }
            self.look_after_start(space);
        }
        if !spaces.is_empty() {
            let mut inner = self.lock();
            inner.retry_at = Some(self.clock.now());
            inner.to_recall.extend(spaces);
        }
        self.finish(updates).await
    }

    /// Reads one more of the communities that the account is in from what
    /// this device has of it itself since the last sync, with no server;
    /// `None` once it has been through all of them. To be called after
    /// [`Self::start`] until then: the archive has only some of the members,
    /// and the others have no name before. One at a time, because a large
    /// community takes a while.
    pub async fn recall(&self) -> Option<Vec<Update>> {
        let space = self.lock().to_recall.pop_first()?;
        let _op = self.ops.lock().await;
        let unread = |inner: &Inner| inner.followed.get(&space).is_some_and(|f| f.unread(&self.me));
        if !unread(&self.lock()) {
            return Some(Vec::new());
        }
        let Ok(Some(read)) = self.space_here(&space).await else {
            return Some(Vec::new());
        };
        self.take_space(&space, read, Known::Device);
        self.check_channels(&space).await;
        // What the archive does not take now it gets with the next call, which
        // also tells what this one could not.
        let _ = self.persist(&space).await;
        Some(self.finish(vec![Update::Changed(space)]).await.unwrap_or_default())
    }

    /// Starts following a community the account is in. If its server has not
    /// joined the account to the space yet, the join event brings the space
    /// in later.
    pub async fn adopt(&self, community: CommunityRef) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let space = community.space_id.clone();
        self.follow(community);
        let _ = self.load_from_server(&space).await;
        self.persist(&space).await?;
        let mut updates = vec![Update::Changed(space.clone())];
        updates.extend(self.follow_up(&space).await?);
        self.finish(updates).await
    }

    /// Joins an open community, or accepts an invitation to a community.
    /// The server is asked even when this device takes the account for a
    /// member: another client may have left.
    pub async fn join(&self, community: CommunityRef) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let space = community.space_id.clone();
        let via = [community.server_name.clone()];
        with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.matrix.join_via(&space, &via)
        })
        .await?;
        self.enter(community).await
    }

    /// The account has just come to be in `community`: follows it.
    async fn enter(&self, community: CommunityRef) -> Result<Vec<Update>> {
        let space = community.space_id.clone();
        self.follow(community);
        self.set_own_space_membership(&space, Membership::Join);
        let _ = self.load_entered(&space).await;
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
    /// phone holds stays; the community shows as left. A room that this
    /// device does not know for a channel of the community
    /// ([`Self::own_channel`]) is not touched.
    /// Withdraws an application and declines an invitation the same way,
    /// also one that ended already without this device hearing of it. Of a
    /// community that this device knows only by the invitation nothing
    /// stays: the engine no longer follows it. Not for the owner, and does
    /// nothing for somebody who is out of it already.
    pub async fn leave(&self, space: &RoomId) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let state = self.view(space).ok_or_else(not_followed)?.state;
        let waits = matches!(state, CommunityState::Invited | CommunityState::Applied);
        match state {
            CommunityState::Member => {
                self.may(space, &Permission::Community(Action::Leave))?;
                // What the account leaves in a room that its server has lost,
                // nobody else hears of, and the server does not say so. If
                // the community's own cannot be reached, that has to do.
                match self.come_back(space).await {
                    Err(e) if e.kind == ErrorKind::Network => return Err(e),
                    _ => {}
                }
            }
            _ if waits => {}
            _ => return Ok(Vec::new()),
        }
        let is_out = !waits && !self.lock().joined(space, &self.me);
        for room in self.joined_channels(space) {
            // The reconciler takes the member out of a channel left in now,
            // and takes back the invitations to others, once the member is
            // out of the space.
            if self.own_channel(space, &room).await.is_ok() && self.matrix.leave(&room).await.is_ok() {
                self.set_channel_membership(space, &room, Membership::Leave, None, None);
                // Also when it goes no further.
                self.lock().unsaved.insert(space.clone());
            }
        }
        let ended = match self.matrix.leave(space).await {
            Ok(()) => is_out,
            // Nothing waits there any more: it came with a backup.
            Err(e) if waits && matches!(e.kind, ErrorKind::Forbidden | ErrorKind::NotFound) => true,
            Err(e) => return Err(e),
        };
        self.has_left(space);
        if self.lock().followed.get(space).is_some_and(|f| self.only_invited(f)) {
            return self.forget(space, Vec::new()).await;
        }
        self.set_own_space_membership(space, Membership::Leave);
        {
            let mut inner = self.lock();
            if let Some(f) = inner.followed.get_mut(space) {
                f.left = !ended;
            }
            inner.unsaved.insert(space.clone());
        }
        self.finish(Vec::new()).await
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
            self.in_room(space, || self.matrix.kick(space, user, reason))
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
        let mut plan = self.inviting(space, Action::Invite, Some(user))?;
        plan.target = self.find_membership(space, user).await?;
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

    /// Takes in one sync item: state changes of followed spaces, that the
    /// device has their members anew, the member's own memberships in their
    /// channels, invitations, the account's applications, key rule alerts,
    /// the notice that an application ended, and that the server has a room
    /// no more. May wait out rate limits while it accepts invitations or
    /// joins channels.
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
            SyncItem::Members { room_id } => self.on_members(room_id).await?,
            SyncItem::Gone { room_id } => self.on_gone(room_id).await?,
            SyncItem::Gap { .. } | SyncItem::OwnDevices | SyncItem::PushRules | SyncItem::PeerDevices { .. } => {
                Vec::new()
            }
        };
        self.finish(updates).await
    }

    /// Does what is due:
    ///
    /// - tells where a mute has ended, and that nobody knows any more whether
    ///   a server that did not answer still does not;
    /// - reads the communities that could not be read, and tries again the
    ///   invitations and joins that failed for a passing reason;
    /// - joins the chat channels whose 24-hour fallback is due, without their
    ///   history;
    /// - shows the account with its nickname where it does not show so;
    /// - comes back into a community that the account's server has lost
    ///   ([`Engine::come_back`]);
    /// - asks what has become of a community that the account is out of while
    ///   nobody said why;
    /// - sends the reports that are due and checks those that came in;
    /// - goes on with the channel invitations this device started for members
    ///   the waiting list still names, after another look at who they are:
    ///   after a restart straight away, a minute after the network or the
    ///   rate limits stopped them, after midnight UTC when the budget of
    ///   system files was spent, and after a wait that doubles up to a day
    ///   for other reasons. While another batch of invitations runs it leaves
    ///   those to a later call. After [`INVITING_AT_ONCE`] it begins with no
    ///   other member: whoever is left is due at once, and what else is due
    ///   comes first.
    ///
    /// Run it at [`Engine::next_deadline`]; the invitations of one member can
    /// take a minute or more, during which [`Engine::handle`] may run beside
    /// it. After an error, what was due still is.
    pub async fn tick(&self) -> Result<Vec<Update>> {
        let mut updates = Vec::new();
        let done = self.do_what_is_due(self.clock.now(), &mut updates).await;
        let _op = self.ops.lock().await;
        let updates = self.finish(updates).await?;
        if done.is_err() {
            self.lock().untold.extend(updates.iter().cloned());
        }
        done.map(|()| updates)
    }

    /// The parts of [`Self::tick`], one after the other. What changed goes
    /// into `updates`, also before something fails.
    async fn do_what_is_due(&self, now: Timestamp, updates: &mut Vec<Update>) -> Result<()> {
        updates.extend(self.mutes_over(now));
        updates.extend(self.unasked_servers(now));
        self.catch_up_all(now, updates).await?;
        updates.extend(self.look_over_profiles(now).await?);
        self.bring_back(now).await?;
        updates.extend(self.explain_an_end(now).await?);
        self.see_to_reports(now, updates).await?;
        self.go_on_inviting(now, updates).await
    }

    /// The communities in which a mute has ended since the last call. No
    /// event comes for that: a mute says when it ends.
    fn mutes_over(&self, now: Timestamp) -> Vec<Update> {
        let mut inner = self.lock();
        let told = std::mem::replace(&mut inner.mutes_told, now);
        let over = |f: &Followed| {
            let mut mutes = f.space.mutes.values();
            mutes.any(|mute| told < mute.until && mute.until <= now)
        };
        let communities = inner.followed.iter().filter(|(_, f)| over(f));
        communities.map(|(space, _)| Update::Changed(space.clone())).collect()
    }

    /// The part of [`Self::tick`] about the member's own channels.
    async fn catch_up_all(&self, now: Timestamp, updates: &mut Vec<Update>) -> Result<()> {
        let retry = self.lock().take_due_retries(now);
        let mut unanswered = 0;
        for space in retry {
            // Whatever the user does goes in between.
            let _op = self.ops.lock().await;
            let was_to_read = self.lock().is_to_read(&space, &self.me);
            let caught_up = self.catch_up(&space).await;
            let mut inner = self.lock();
            if was_to_read {
                let is_to_read = inner.is_to_read(&space, &self.me);
                unanswered = if is_to_read { unanswered + 1 } else { 0 };
            }
            // For a server that does not answer now, two are enough.
            let ends = caught_up.is_err() || unanswered >= 2 && inner.retry_at.is_some();
            if ends {
                // The others have their turn before this one then.
                Self::retry_later(&mut inner, now);
                inner.retried_until = Some(space);
            }
            updates.extend(caught_up?);
            if ends {
                break;
            }
        }
        let _op = self.ops.lock().await;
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
        Ok(())
    }

    /// When [`Engine::tick`] has something to do next: the earliest 24-hour
    /// fallback, retry, nickname to show, question to ask, report to see to,
    /// end of a mute or of what is known of a server, or invitation to go on
    /// with, still ahead or due; at once when there is something that no call
    /// could tell or store. It changes with every call of the engine and
    /// once a batch of invitations ends, during which the invitations to go on
    /// with do not count: another call of `tick` may then run beside the one
    /// that sends them.
    pub fn next_deadline(&self) -> Option<Timestamp> {
        let now = self.clock.now();
        let idle = self.batches.try_lock().is_some();
        let inner = self.lock();
        let inviting = if idle {
            Self::inviting_deadlines(&inner, &self.me)
        } else {
            Vec::new()
        };
        let is_told = inner.untold.is_empty() && inner.corrected.is_empty();
        let is_behind = !(is_told && inner.unsaved.is_empty() && inner.reports.are_saved());
        inner
            .followed
            .keys()
            .flat_map(|space| inner.own_joins(space, &self.me, now))
            .map(|(at, _)| at)
            .chain(is_behind.then_some(now))
            .chain(inner.retry_at)
            .chain(inner.followed.values().filter_map(|f| f.look.at))
            .chain(inner.followed.values().filter_map(|f| f.come_back_at(&self.me)))
            .chain(inner.followed.values().filter_map(|f| f.explain_at(&self.me)))
            .chain(inviting.into_iter().map(|d| d.at))
            .chain(inner.closings.values().map(|p| p.again_at))
            .chain(inner.reports_deadline(&self.me))
            .chain(inner.mute_ends())
            .chain(inner.unreachable_until())
            .min()
    }

    /// Records whether a community's server answers, which holds until it is
    /// asked again, for at most [`REACHABILITY_KNOWN`].
    pub fn set_server_reachable(&self, server_name: &str, reachable: bool) -> Vec<Update> {
        let now = self.clock.now();
        let mut inner = self.lock();
        let changed = if reachable {
            inner.unreachable.remove(server_name).is_some()
        } else {
            inner.unreachable.insert(server_name.to_owned(), now).is_none()
        };
        if !changed {
            return Vec::new();
        }
        inner.on_servers(|server| server == server_name)
    }

    /// The communities on servers that did not answer, when nobody asked
    /// again: they may answer by now.
    fn unasked_servers(&self, now: Timestamp) -> Vec<Update> {
        let mut inner = self.lock();
        let mut unasked = BTreeSet::new();
        inner.unreachable.retain(|server, at| {
            let holds = at.saturating_add(REACHABILITY_KNOWN) > now;
            if !holds {
                unasked.insert(server.clone());
            }
            holds
        });
        inner.on_servers(|server| unasked.contains(server))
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
        Some(f.sender(user, handle))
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
        if !self.accept(space, space).await {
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
        let _ = self.load_entered(space).await;
        self.persist(space).await?;
        let mut updates = vec![Update::Changed(space.clone())];
        updates.extend(self.follow_up(space).await?);
        Ok(updates)
    }

    /// Catches up with one community. Accepts the approval that is at hand of
    /// an application. Of a community that the account is in, reads the space
    /// unless that was done since the start ([`Inner::is_to_read`]), and goes
    /// on with [`Self::follow_up`].
    async fn catch_up(&self, space: &RoomId) -> Result<Vec<Update>> {
        let (own, unread, waits_for_server, approved) = {
            let inner = self.lock();
            let Some(f) = inner.followed.get(space) else {
                return Ok(Vec::new());
            };
            let own = f.space.membership_of(&self.me);
            let waits_for_server = inner.waits_for_server(space, f, &self.me);
            (
                own,
                f.unread(&self.me),
                waits_for_server,
                inner.invitations.contains_key(space),
            )
        };
        match own {
            Some(Membership::Join) => {}
            Some(Membership::Knock) if approved => return self.accept_space(space).await,
            _ => return Ok(Vec::new()),
        }
        let mut updates = Vec::new();
        if unread || waits_for_server {
            let read = match waits_for_server {
                true => self.load_from_server(space).await,
                false => self.load_space(space).await,
            };
            match read {
                Ok(()) => {
                    self.persist(space).await?;
                    updates.push(Update::Changed(space.clone()));
                }
                Err(e) => {
                    let refused = matches!(e.kind, ErrorKind::Forbidden | ErrorKind::NotFound);
                    if refused && self.never_saw(space).await {
                        return self.ended_unseen(space).await;
                    }
                }
            }
        }
        updates.extend(self.follow_up(space).await?);
        Ok(updates)
    }

    /// Whether the account waits outside `space` by the word of a backup
    /// alone. What still stands comes with the first sync.
    fn waits_unseen(&self, space: &RoomId) -> bool {
        let inner = self.lock();
        let Some(f) = inner.followed.get(space) else {
            return false;
        };
        match f.space.membership_of(&self.me) {
            Some(Membership::Knock) if inner.invitations.contains_key(space) => false,
            Some(Membership::Invite | Membership::Knock) => !f.waits,
            _ => false,
        }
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

    /// Accepts an invitation to `space` or one of its channels; false if it
    /// did not work.
    ///
    /// Names the servers to ask: the one of whoever sent the invitation has
    /// it for sure. While the member's own server still loads the room for
    /// somebody else who has just joined, it may not find the invitation, and
    /// without a name it would refuse.
    async fn accept(&self, space: &RoomId, room: &RoomId) -> bool {
        let via = {
            let inner = self.lock();
            let inviter = inner.invitations.get(room).and_then(Option::as_ref);
            let community = inner.followed.get(space).map(|f| f.community.server_name.as_str());
            let servers = inviter.and_then(UserId::server_name).into_iter().chain(community);
            let mut servers: Vec<String> = servers.map(str::to_owned).collect();
            servers.dedup();
            servers
        };
        let joined = with_retries(self.clock.as_ref(), &RetryPolicy::INVITATIONS, || {
            self.matrix.join_via(room, &via)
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
        let own = event.event_type == "m.room.member" && event.state_key.as_deref() == Some(self.me.as_str());
        if own {
            self.found(room);
        }
        // Several communities may list it.
        let listed = self.lock().channel_of.contains_key(room);
        if listed {
            self.sort_out(std::slice::from_ref(room)).await;
        }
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
            Of::Space => {
                let mut updates = self.on_space_event(room, event).await?;
                let entry = StateEntry::from_event(event);
                updates.extend(self.by_operator(room, entry.as_slice()).await?);
                Ok(updates)
            }
            Of::Channel(space) => self.on_channel_event(&space, event).await,
            Of::Unknown => {
                let Some(now) = membership(&event.content).filter(|_| own) else {
                    return Ok(Vec::new());
                };
                let is_in = now == Membership::Join;
                {
                    let mut inner = self.lock();
                    // What the engine found out when a status listed the room
                    // is over. It looks again if one lists it once more.
                    inner.probed.remove(room);
                    if is_in {
                        let at = event.origin_server_ts;
                        inner.joined_at.entry(room.clone()).or_insert(at);
                    } else {
                        inner.joined_at.remove(room);
                    }
                }
                if is_in {
                    self.discover(event).await
                } else {
                    Ok(Vec::new())
                }
            }
        }
    }

    async fn on_space_event(&self, space: &RoomId, event: &RoomEvent) -> Result<Vec<Update>> {
        let Some(entry) = StateEntry::from_event(event) else {
            return Ok(Vec::new());
        };
        self.check_channels(space).await;
        let own = entry.event_type == "m.room.member" && entry.state_key == self.me.as_str();
        let community_event = entry.event_type != "m.room.member";
        if own && (self.is_outdated(space, &entry) || self.is_history(space, &entry).await?) {
            self.persist(space).await?;
            return self.follow_up(space).await;
        }
        if own && self.ends_invitation(space, &entry) {
            return self.forget(space, Vec::new()).await;
        }
        if own && self.only_taken_back(space, &entry) {
            self.persist(space).await?;
            return Ok(Vec::new());
        }
        let member = (!community_event).then_some(&entry.state_key);
        let member = member.map(|member| UserId::new(member.clone()));
        let (joined, load, kept) = {
            let mut inner = self.lock();
            let inner = &mut *inner;
            let me = self.me.clone();
            let Some(f) = inner.followed.get_mut(space) else {
                return Ok(Vec::new());
            };
            let before = f.space.membership_of(&me);
            let came_back = own && f.came_back(&me, &entry);
            let is_news = f.space.take_in(&entry);
            if own && entry.sender == me {
                f.own_until = f.own_until.max(entry.ts);
            } else if own && matches!(membership(&entry.content), Some(Membership::Leave | Membership::Ban)) {
                f.ended_by.clone_from(&entry.event_id);
            }
            let by_service = f.space.service.as_ref() == Some(&entry.sender);
            let unheard = f
                .changes
                .take_in(&entry, by_service, f.space.status.as_ref(), self.clock.now());
            f.refuse(unheard);
            if entry.event_type == pictures::AVATAR && !f.pictures.is_empty() {
                // The account's picture shows now, or another one instead.
                f.look.by(self.clock.now());
            }
            if own {
                Self::mark_closed(f, &me);
            }
            let after = f.space.membership_of(&me);
            if own && after != Some(Membership::Invite) {
                inner.invitations.remove(space);
            }
            if own && after == Some(Membership::Join) {
                let anew = came_back || before != Some(Membership::Join);
                if anew {
                    Self::new_membership_period(f, &mut inner.gave_up, self.clock.now());
                }
                // The device is back online, and its last sync has the member
                // in the space; that the community's server does too it does
                // not say.
                let put_off = inner.own_joins_put_off.get(space);
                if anew || put_off.is_some_and(|p| p.refusals == 0) {
                    inner.own_joins_put_off.remove(space);
                }
            }
            // Of the other members the archive has those who run the
            // community, and those that this device is inviting. When one of
            // these left or was banned, there is nothing more to send them.
            let is_out = |member| matches!(f.space.membership_of(member), Some(Membership::Leave | Membership::Ban));
            let gone = member.as_ref().filter(|member| is_out(member));
            let let_go = gone.is_some_and(|member| f.inviting.remove(member).is_some());
            let runs_it = member.as_ref().is_some_and(|member| f.space.role_of(member).is_admin());
            let joined = after == Some(Membership::Join);
            let load = f.unread(&me);
            if community_event {
                inner.reindex(self.clock.now());
            }
            if !(is_news || own || load || let_go) {
                // The sync only says once more who wrote something. No change
                // is refused with that.
                return Ok(Vec::new());
            }
            (joined, load, let_go || runs_it)
        };
        if own {
            self.check_shown(space, space, &event.content, event.replaces.as_ref());
        }
        if load {
            let _ = self.load_space(space).await;
        }
        if own || community_event || load || kept {
            self.persist(space).await?;
        }
        if let Some(member) = member.filter(|member| self.is_kept(space, member)) {
            self.keep_people(space, &BTreeSet::from([member])).await?;
        }
        let mut updates = vec![Update::Changed(space.clone())];
        if joined && (own || community_event || load) {
            updates.extend(self.follow_up(space).await?);
        }
        Ok(updates)
    }

    /// The device has the members of a room anew, those of a space among
    /// others before a message in one of its channels.
    async fn on_members(&self, room: &RoomId) -> Result<Vec<Update>> {
        let own = |f: &Followed| f.space.membership_of(&self.me);
        if self.lock().followed.get(room).and_then(own) != Some(Membership::Join) {
            return self.look_for_outsiders(room).await;
        }
        let mut news = self.members_here(room).await?;
        if let Some(f) = self.lock().followed.get_mut(room) {
            news.retain(|member| f.space.take_in(member));
            if f.pictures.unconfirmed().is_some() {
                // The event that shows it is among them.
                f.look.by(self.clock.now());
            }
        }
        if news.is_empty() {
            return Ok(Vec::new());
        }
        self.persist(room).await?;
        let mut updates = vec![Update::Changed(room.clone())];
        updates.extend(self.by_operator(room, &news).await?);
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

    /// Whether this event of the member's own membership was over before what
    /// the engine has of it. For some time after an account came to a room
    /// its server may take it for new there once more, and gives it the
    /// room's last events again: how it applied, was invited, or was in the
    /// room before and left. The device has the last of these events by now,
    /// and hands it over after them.
    async fn is_history(&self, space: &RoomId, entry: &StateEntry) -> Result<bool> {
        let told = membership(&entry.content);
        let is_in = self.is_in_by_now(space).await?;
        let mut inner = self.lock();
        let Some(f) = inner.followed.get_mut(space) else {
            return Ok(false);
        };
        if told != Some(Membership::Join) {
            // Only a community that asks for approval can be applied to.
            f.space.seen_encrypted |= is_in && told == Some(Membership::Knock);
            return Ok(is_in);
        }
        let until = f.own_until(&self.me);
        let own = f.space.members.get(&self.me);
        Ok(own.is_some_and(|own| match own.membership {
            // Of a join that it made itself this device does not have the
            // event yet.
            Membership::Join => entry.ts < until || own.assumed && entry.ts == until,
            // The account came in and is out by now: before it applied (again),
            // or its end comes next and says so.
            Membership::Knock => !is_in,
            // It is out, and in now as far as anybody can tell: the clock of
            // its server may have gone back since it left.
            _ => false,
        }))
    }

    /// Goes once by the rooms that this device has, where a backup says which
    /// channels the member is in: of those that they are out of by now no sync
    /// tells a new phone, and to one that they seem to be in the app would
    /// accept no invitation. The sync that brings the space brings the rooms
    /// of its channels too.
    async fn check_channels(&self, space: &RoomId) {
        let channels: Vec<(RoomId, Option<Membership>)> = match self.lock().followed.get(space) {
            Some(f) if !f.knows_channels => {
                let there = f.channels.iter().filter(|(_, state)| is_in(state.membership));
                there.map(|(room, state)| (room.clone(), state.membership)).collect()
            }
            _ => return,
        };
        let mut unknown = Vec::new();
        for (room, before) in channels {
            let own = self.matrix.state(&room, "m.room.member", self.me.as_str()).await;
            let Ok(own) = at_hand(own) else {
                return;
            };
            if own.flatten().as_ref().and_then(membership) != before {
                unknown.push(room);
            }
        }
        let mut inner = self.lock();
        let inner = &mut *inner;
        if let Some(f) = inner.followed.get_mut(space) {
            f.knows_channels = true;
            f.channels
                .extend(unknown.into_iter().map(|room| (room, UNKNOWN_CHANNEL)));
            inner.corrected.insert(space.clone());
        }
    }

    /// Whether the account is in `room` by the last sync, which can be ahead
    /// of the item that the engine is at.
    async fn is_in_by_now(&self, room: &RoomId) -> Result<bool> {
        let own = self.matrix.state(room, "m.room.member", self.me.as_str()).await;
        let own = at_hand(own)?.flatten();
        Ok(own.as_ref().and_then(membership) == Some(Membership::Join))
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
            if event.event_type == "m.room.member" {
                return Ok(self.on_member_of_channel(space, event));
            }
            return Ok(self.on_pinned(space, event));
        }
        let Some(m) = membership(&event.content) else {
            return Ok(Vec::new());
        };
        // How they were out before they came back, as in the space.
        if m != Membership::Join && self.is_in_by_now(room).await? {
            return Ok(Vec::new());
        }
        if m == Membership::Leave && !self.stays_out(space, event) {
            self.await_channel(space, room);
        } else {
            let replaced = event.replaces.as_ref().and_then(|before| before.content.as_ref());
            let before = replaced.and_then(membership);
            self.set_channel_membership(space, room, m, Some(event.origin_server_ts), before);
        }
        self.check_shown(space, room, &event.content, event.replaces.as_ref());
        if m == Membership::Join {
            self.ensure_key_rule(room).await;
        }
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    /// Somebody else came into a channel or is out of it. Who is in the
    /// community goes by the space; this counts for those who are only here.
    fn on_member_of_channel(&self, space: &RoomId, event: &RoomEvent) -> Vec<Update> {
        let there = |user: &UserId| {
            let is_theirs = event.state_key.as_deref() == Some(user.as_str());
            is_theirs.then(|| is_in(membership(&event.content)))
        };
        let mut inner = self.lock();
        let followed = inner.followed.get_mut(space);
        let is_news = followed.is_some_and(|f| f.note_outsiders(&event.room_id, there));
        is_news.then(|| Update::Changed(space.clone())).into_iter().collect()
    }

    /// The device has all members of `channel` anew: some may have come or
    /// gone without a word of it in a sync.
    async fn look_for_outsiders(&self, channel: &RoomId) -> Result<Vec<Update>> {
        let noted = |f: &Followed| f.outsiders.keys().any(|(room, _)| room == channel);
        let space = {
            let inner = self.lock();
            let space = inner.channel_of.get(channel);
            space
                .filter(|space| inner.followed.get(space).is_some_and(noted))
                .cloned()
        };
        let Some(space) = space else {
            return Ok(Vec::new());
        };
        let members = self.members_here(channel).await?;
        if members.is_empty() {
            // They did not come in time.
            return Ok(Vec::new());
        }
        let here = members.iter().filter(|member| is_in(membership(&member.content)));
        let here: BTreeSet<&str> = here.map(|member| member.state_key.as_str()).collect();
        let mut inner = self.lock();
        let followed = inner.followed.get_mut(&space);
        let is_news = followed.is_some_and(|f| f.note_outsiders(channel, |user| Some(here.contains(user.as_str()))));
        Ok(is_news.then_some(Update::Changed(space)).into_iter().collect())
    }

    /// Whether the member is out of a channel by `event` for good, as for the
    /// reconciler (ADR 0002): they left it themselves after they joined the
    /// space. Whoever left before, or was taken out by somebody else, is let
    /// in again once they are in the space, and a sync can bring how they
    /// got out after the join. The times compare: what the account does
    /// itself has that of its own server.
    fn stays_out(&self, space: &RoomId, event: &RoomEvent) -> bool {
        let inner = self.lock();
        let own = inner.followed.get(space).and_then(|f| f.space.members.get(&self.me));
        let since = own.filter(|own| !own.assumed).and_then(|own| own.since);
        event.sender == self.me && since.is_some_and(|since| event.origin_server_ts >= since)
    }

    async fn on_to_device(&self, event: &ToDeviceEvent) -> Result<Vec<Update>> {
        match event.event_type.as_str() {
            // The gateway delivers this type only unencrypted, anyone may
            // send it: the checks below decide.
            events::APPLICATION_CLOSED => {
                let Some(closed) = events::parse_application_closed(&event.content) else {
                    return Ok(Vec::new());
                };
                self.close_application(&event.sender, closed, self.clock.now()).await
            }
            events::REPORT => self.on_report(event).await.map(|()| Vec::new()),
            events::REPORT_ACK => self.on_report_ack(event).await,
            _ => Ok(Vec::new()),
        }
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
                        again_at: self.clock.now().saturating_add(RETRY_AFTER),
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
    /// unless the event is older than it by more than the clocks may differ,
    /// or a sync brought the event before it told of this one (it ended an
    /// earlier one); that one after another device took it back
    /// for the same notice; or one whose end a sync brought already, as for
    /// an applicant of the community's own server, which it then tells more
    /// about. `None` for anything else.
    fn ending(f: &Followed, me: &UserId, closed: &ApplicationClosed) -> Option<Ending> {
        let own = f.space.members.get(me)?;
        match own.membership {
            Membership::Knock if f.ended_by.as_ref() == Some(&closed.event_id) => None,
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
            inner.closings.values().cloned().collect()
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
        let mut inner = self.lock();
        let Some(space) = inner.channel_of.get(room).cloned() else {
            return Vec::new();
        };
        let mut updates = Vec::new();
        if let Some(f) = inner.followed.get_mut(&space) {
            let is_news = match alert {
                KeyRuleAlert::CreatorDevice { .. } => !std::mem::replace(&mut f.service_device, true),
                KeyRuleAlert::OutsideCommunity { user_id, .. } => {
                    f.outsiders.insert((room.clone(), user_id.clone()), true) != Some(true)
                }
                KeyRuleAlert::ExtraMember { .. } | KeyRuleAlert::PeerKeyChanged { .. } => false,
            };
            if is_news {
                updates.push(Update::Changed(space.clone()));
            }
        }
        let alert = alert.clone();
        updates.push(Update::Alert { space, alert });
        updates
    }

    /// The member joined a room that the engine does not know, by the event
    /// `own`: follows it if it is a community's space. The community's server
    /// is that of the service account, which created the space, as the ID of
    /// the space proves.
    async fn discover(&self, own: &RoomEvent) -> Result<Vec<Update>> {
        let room = &own.room_id;
        if self.lock().not_spaces.contains(room) {
            return Ok(Vec::new());
        }
        match at_hand(self.is_space(room).await)? {
            Some(true) => {}
            Some(false) => {
                self.lock().not_spaces.insert(room.clone());
                return Ok(Vec::new());
            }
            // The account is out again.
            None => return Ok(Vec::new()),
        }
        // Or it is out again.
        let Some(mut space) = at_hand(self.space_here(room).await)?.flatten() else {
            return Ok(Vec::new());
        };
        if space.membership_of(&self.me).is_none() {
            // It comes with the others.
            StateEntry::from_event(own).iter().for_each(|own| space.apply(own));
        }
        let Some(server_name) = space.service.as_ref().and_then(UserId::server_name) else {
            return Ok(Vec::new());
        };
        self.follow(CommunityRef {
            server_name: server_name.to_owned(),
            space_id: room.clone(),
        });
        self.take_space(room, space, Known::Device);
        self.persist(room).await?;
        let mut updates = vec![Update::Changed(room.clone())];
        updates.extend(self.follow_up(room).await?);
        Ok(updates)
    }

    // -- what the app does on its own -----------------------------------------

    /// Catches up with what the member's app does on its own in a joined
    /// space: finds out its membership in channels it has not seen, accepts
    /// the invitations to listed channels, joins those of an open community
    /// on another server that no invitation came for in time, and sets the
    /// key rule of every channel it is in.
    async fn follow_up(&self, space: &RoomId) -> Result<Vec<Update>> {
        let listed: Vec<RoomId> = {
            let inner = self.lock();
            let status = inner.followed.get(space).and_then(|f| f.space.status.as_ref());
            status.iter().flat_map(|s| s.rooms()).cloned().collect()
        };
        self.sort_out(&listed).await;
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

        let (accept, service, server) = {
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
            (accept, f.space.service.clone(), f.community.server_name.clone())
        };
        for (room, inviter) in accept {
            if !self.invited_to_channel(space, &room).await {
                self.lock().doubtful.insert(room);
                continue;
            }
            self.lock().doubtful.remove(&room);
            if self.accept(space, &room).await {
                let via = if inviter.is_some() && inviter == service {
                    JoinedVia::Reconciler
                } else {
                    JoinedVia::Invitation
                };
                self.joined_channel(space, &room, via);
                changed = true;
            }
        }
        // The 24-hour fallback of an encrypted one is up to `tick`.
        let join = {
            let inner = self.lock();
            let open = inner.followed.get(space).is_some_and(|f| !f.space.encrypted());
            open.then(|| inner.own_joins_due(space, &self.me, self.clock.now()))
        };
        if let Some(join) = join.filter(|join| !join.is_empty()) {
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
                // How the member left before they joined the space again is
                // no membership to see either.
                let m = membership(&content).filter(|m| matches!(m, Membership::Join | Membership::Invite));
                let Some(m) = m else {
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
                self.set_channel_membership(space, room, m, at, None);
                self.check_shown(space, room, &content, None);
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
            if self.load_from_server(space).await.is_err() {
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
        Ok(Inviting {
            order: f.space.approval_order(),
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
        let used = self.sees_through(space, user);
        let check = pin!(self.checked_key(user, used.as_ref()));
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
                self.in_room(space, || self.matrix.invite(space, user)).await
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

    /// [`SpaceState::is_running`] of `space`.
    fn is_running(&self, space: &RoomId) -> bool {
        self.lock().followed.get(space).is_some_and(|f| f.space.is_running())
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
        let there = match just_invited.is_none() {
            true => match self.find_membership(space, user).await {
                Ok(there) => there,
                Err(error) => return Ok(Err(error)),
            },
            false => self.membership_in(space, user),
        };
        {
            let mut inner = self.lock();
            let Some(f) = inner.followed.get_mut(space) else {
                return Ok(Err(gone()));
            };
            let is = f.space.members.get(user);
            if !is_in(there) && just_invited.is_none_or(|j| j.before.as_ref() != is) {
                return Ok(Err(gone()));
            }
            let invitee = Invitee {
                since: self.clock.now(),
                master_key,
                changed: false,
            };
            f.inviting.insert(user.clone(), invitee);
        }
        self.tell_later(Update::Changed(space.clone()));
        self.persist(space).await?;
        Ok(Ok(()))
    }

    /// Looks again who `user` is before this device goes on with their
    /// channel invitations in `space`, by itself or after the gateway found
    /// other keys than the ones checked: by now the user may have met them,
    /// or a direct chat registered them. The invitations go on for the
    /// master key that passes.
    async fn check_again(&self, space: &RoomId, user: &UserId) -> Result<()> {
        let used = self.sees_through(space, user);
        let master_key = self.checked_key(user, used.as_ref()).await?;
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
                self.tell_later(Update::Changed(space.clone()));
                self.persist(space).await?;
            }
            return Ok(());
        };
        let mut inner = self.lock();
        if error.code == CHANNEL_NOT_HERE {
            // A channel's room has not synced to this device yet: look again
            // as a sync may bring it (a few hundred milliseconds), doubling
            // toward the usual minute only if it keeps not coming, so a room
            // that never arrives does not wake the device without end.
            let stops = inner.backoff.get(&key).map_or(0, |(n, _)| *n).saturating_add(1);
            let factor = 1u32.checked_shl(stops.saturating_sub(1)).unwrap_or(u32::MAX);
            let at = now.saturating_add(LOOK_AGAIN.saturating_mul(factor).min(RETRY_AFTER));
            inner.backoff.insert(key, (stops, at));
            return Ok(());
        }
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
                && f.space.is_running()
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
            self.tell_later(Update::Changed(space.clone()));
            self.persist(space).await?;
        }
        Ok(())
    }

    /// Goes on with the channel invitations due now ([`Self::tick`]), the
    /// members that stopped least often first, unless another batch runs.
    async fn go_on_inviting(&self, now: Timestamp, updates: &mut Vec<Update>) -> Result<()> {
        self.let_go(now).await?;
        let Some(_turn) = self.batches.try_lock() else {
            return Ok(());
        };
        let mut due: Vec<GoOn> = Self::inviting_deadlines(&self.lock(), &self.me)
            .into_iter()
            .filter(|d| d.at <= now)
            .collect();
        due.sort_by(|a, b| (a.stops, a.since, &a.user).cmp(&(b.stops, b.since, &b.user)));
        let begun = self.clock.now();
        for d in due {
            if self.clock.now().saturating_duration_since(begun) >= INVITING_AT_ONCE {
                break;
            }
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
        Ok(())
    }

    /// Sends planned channel invitations to `user`: with the keys of every
    /// earlier message in announcements and group files, of the retention
    /// period in chat channels, or plain where the plan hands over nothing.
    /// Stops once `user` is out of the space ([`gone`]) or the operator of
    /// the community's server is closing it, and at a room that this device
    /// does not know for a channel of the community, of the kind planned
    /// ([`Self::own_channel`]): the member would get in there, or get more of
    /// its history than is for them.
    ///
    /// When `user` uses another master key than the one checked, it checks
    /// once more. Mostly that stops the batch, and has the question ready
    /// that the user answers ([`Self::confirm_identity`]).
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
            let ListedChannel { room, kind, .. } = p.channel.clone();
            let share = p.share_history;
            let since = match kind {
                ChannelKind::Chat => chat_since,
                ChannelKind::Announcement | ChannelKind::Files => Timestamp::from_millis(0),
            };
            async move {
                let signed_by = || self.sees_through(space, user).ok_or_else(gone);
                signed_by()?;
                if !self.is_running(space) {
                    return Err(not_allowed());
                }
                let channel = match self.own_channel(space, &room).await {
                    Ok(channel) => channel,
                    // The room may simply not have reached this device yet
                    // (`own_channel` leaves its creation out of `created`
                    // then): tell the batch to look again soon instead of
                    // waiting out a person-related backoff. A room this device
                    // does know but that is no channel of ours keeps its error.
                    Err(error) if self.lock().created.contains_key(&room) => return Err(error),
                    Err(_) => return Err(channel_not_here()),
                };
                if channel.kind != kind {
                    return Err(UsirError::not_found("the room is another kind of channel"));
                }
                if !share {
                    return self.in_room(&room, || self.matrix.invite(&room, user)).await;
                }
                self.ensure_key_rule(&room).await;
                let invite = async || {
                    let signed_by = Some(signed_by()?);
                    let invite = || self.matrix.invite_with_history(&room, user, since, signed_by.as_ref());
                    self.in_room(&room, invite).await
                };
                let other_keys = |e: &UsirError| e.code == PEER_KEY_CHANGED;
                let mut invited = invite().await;
                if invited.as_ref().is_err_and(other_keys) {
                    self.check_again(space, user).await?;
                    invited = invite().await;
                }
                invited.map_err(|e| if other_keys(&e) { identity_changed() } else { e })
            }
        })
        .await
    }

    // -- state ----------------------------------------------------------------

    /// The community as the account knows it, if the engine follows it.
    fn community(&self, space: &RoomId) -> Option<CommunityRef> {
        self.lock().followed.get(space).map(|f| f.community.clone())
    }

    fn follow(&self, community: CommunityRef) {
        let mut inner = self.lock();
        let space = community.space_id.clone();
        inner.not_spaces.remove(&space);
        inner.followed.entry(space).or_insert_with(|| Followed::new(community));
    }

    /// Reads the whole space: from what this device has of it itself since
    /// the last sync, or from the server where that does not show the account
    /// in it.
    async fn load_space(&self, space: &RoomId) -> Result<()> {
        match self.space_here(space).await {
            Ok(Some(read)) => {
                self.take_space(space, read, Known::Device);
                Ok(())
            }
            Ok(None) | Err(_) => self.load_from_server(space).await,
        }
    }

    /// Reads the space that the account has just come into, from the server
    /// or from what the next sync brings of it. Where that server has nobody
    /// else in the community, it gives the whole state only once the others
    /// have given it all members, which takes it a while for thousands of
    /// them. What the community is a sync brings long before that.
    async fn load_entered(&self, space: &RoomId) -> Result<()> {
        let brought = async {
            loop {
                self.clock.sleep(LOOK_AGAIN).await;
                if let Ok(Some(read)) = self.space_here(space).await {
                    return read;
                }
            }
        };
        // The other one ends here: nobody polls it any more, and it can have
        // the turn at the stores that `take_answer` waits for.
        let first = {
            let brought = pin!(brought);
            match select(self.matrix.room_state(space), brought).await {
                Either::Left((answer, _)) => Either::Left(answer),
                Either::Right((read, _)) => Either::Right(read),
            }
        };
        match first {
            Either::Left(answer) => self.take_answer(space, answer).await,
            Either::Right(read) => {
                self.take_space(space, read, Known::Device);
                Ok(())
            }
        }
    }

    /// Reads the whole space from the server, which knows already what the
    /// next sync will bring, such as that the account has just joined. One
    /// that has not been read since the start and cannot be now is read with
    /// its next event, or in a minute.
    async fn load_from_server(&self, space: &RoomId) -> Result<()> {
        let answer = self.matrix.room_state(space).await;
        self.take_answer(space, answer).await
    }

    /// Takes in what the server answered when asked for the whole state of
    /// `space`.
    async fn take_answer(&self, space: &RoomId, answer: Result<Vec<RoomEvent>>) -> Result<()> {
        match answer {
            Ok(state) => {
                let mut read = read_space(space, &state);
                // Whoever gets the room keys shows, also when the server does
                // not name them here.
                for member in self.members_here(space).await.unwrap_or_default() {
                    let user = UserId::new(member.state_key.as_str());
                    if is_in(membership(&member.content)) && !is_in(read.membership_of(&user)) {
                        read.apply(&member);
                    }
                }
                self.take_space(space, read, Known::Server);
                Ok(())
            }
            Err(e) => {
                if e.kind.is_retryable() {
                    Self::retry_later(&mut self.lock(), self.clock.now());
                }
                Err(e)
            }
        }
    }

    /// Puts what was read of a space in place of what the engine has
    /// ([`SpaceState::replace`]); the member's own channel states stay.
    fn take_space(&self, space: &RoomId, read: SpaceState, known: Known) {
        let mut inner = self.lock();
        if let Some(f) = inner.followed.get_mut(space) {
            let outside = f.space.outside;
            f.space.replace(read);
            // What came along said whose server this is on. The space knows.
            let server = f.space.service.as_ref().and_then(UserId::server_name);
            if let Some(server) = server.filter(|_| outside) {
                f.community.server_name = server.to_owned();
            }
            f.known = known;
            let unheard = f.changes.settle(f.space.status.as_ref());
            f.refuse(unheard);
        }
        let now = self.clock.now();
        inner.reindex(now);
        let f = inner.followed.get(space);
        if f.is_some_and(|f| inner.waits_for_server(space, f, &self.me)) {
            Self::retry_later(&mut inner, now);
        }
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
        if membership == Membership::Join {
            f.lost.clear();
        }
        let before = f.space.membership_of(&me);
        if before == Some(membership) && !f.space.is_unexplained(&me) {
            return;
        }
        // Only a community that asks for approval can be applied to.
        f.space.seen_encrypted |= membership == Membership::Knock;
        f.own_until = f.own_until(&me);
        let old = f.space.members.remove(&me);
        let (display_name, avatar) = old.map_or((None, None), |old| (old.display_name, old.avatar));
        let member = SpaceMember {
            membership,
            display_name,
            avatar,
            sender: me.clone(),
            sender_name: None,
            cause: None,
            since: Some(now),
            assumed: true,
            reason: None,
            previous: before,
            before_ban: None,
            undone: None,
            gone: false,
            unexplained: false,
        };
        f.space.members.insert(me, member);
        if membership != Membership::Invite {
            inner.invitations.remove(space);
        }
        if membership == Membership::Join {
            inner.own_joins_put_off.remove(space);
            Self::new_membership_period(f, &mut inner.gave_up, now);
            f.show_after_join(space, now);
        }
    }

    /// The member joined the space again: what happened in the channels
    /// before no longer counts, as for the reconciler (ADR 0002), nor that
    /// the app could not join them. Nor do the settings count that an
    /// invitation came with. How the account wants to show is read again.
    fn new_membership_period(f: &mut Followed, gave_up: &mut BTreeSet<RoomId>, now: Timestamp) {
        f.space.enter();
        f.profile.joined_again();
        f.await_invitations(now);
        gave_up.retain(|room| !f.space.lists(room));
        for state in f.channels.values_mut() {
            if matches!(state.membership, Some(Membership::Leave | Membership::Ban)) {
                *state = UNKNOWN_CHANNEL;
            }
        }
        f.known = Known::Archive;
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
                },
            );
            f.show_after_join(room, now);
            // More invitations may come.
            if via != JoinedVia::OnTheirOwn {
                f.await_invitations(now);
            }
        }
    }

    /// The member's membership in a channel as an event or the server says;
    /// `at`: the time of the event, `before`: the membership that it ended. A
    /// join the engine did not make itself was made by the reconciler. One of
    /// a channel the member is in is about another name or picture, and does
    /// not change since when they are, unless they were out in between.
    fn set_channel_membership(
        &self,
        space: &RoomId,
        room: &RoomId,
        membership: Membership,
        at: Option<Timestamp>,
        before: Option<Membership>,
    ) {
        let mut inner = self.lock();
        if membership != Membership::Invite {
            inner.invitations.remove(room);
        }
        let Some(f) = inner.followed.get_mut(space) else {
            return;
        };
        let state = f.channels.entry(room.clone()).or_insert(UNKNOWN_CHANNEL);
        if membership == Membership::Join {
            let was_in = state.membership == Some(Membership::Join);
            let came_back = before.is_some_and(|before| before != Membership::Join) && at > state.joined_at;
            if !was_in {
                state.joined_via = JoinedVia::Reconciler;
            } else if came_back && before == Some(Membership::Invite) && state.joined_via == JoinedVia::OnTheirOwn {
                // The history came with that.
                state.joined_via = JoinedVia::Invitation;
            }
            state.joined_at = if was_in && !came_back {
                earlier(at, state.joined_at)
            } else {
                at.or(state.joined_at)
            };
        }
        state.membership = Some(membership);
    }

    /// The member is out of a channel, and an invitation to it is to come.
    fn await_channel(&self, space: &RoomId, room: &RoomId) {
        let now = self.clock.now();
        let mut inner = self.lock();
        inner.invitations.remove(room);
        if let Some(f) = inner.followed.get_mut(space) {
            f.channels.insert(room.clone(), UNKNOWN_CHANNEL);
            f.await_invitations(now);
        }
    }

    /// Keeps an update for the next call that gives any: this one may fail,
    /// or has none to give.
    fn tell_later(&self, update: Update) {
        let mut inner = self.lock();
        if !inner.untold.contains(&update) {
            inner.untold.push(update);
        }
    }

    /// The updates of an operation, each once, with those of the
    /// communities that it corrected the channels of, and with what an
    /// operation before it could not save or tell.
    async fn finish(&self, updates: Vec<Update>) -> Result<Vec<Update>> {
        let (changed, mut untold) = {
            let mut inner = self.lock();
            let mut changed = std::mem::take(&mut inner.corrected);
            changed.append(&mut inner.unsaved);
            (changed, std::mem::take(&mut inner.untold))
        };
        let mut saved = Ok(());
        for space in &changed {
            saved = saved.and(self.persist(space).await);
        }
        saved = saved.and(self.write_unsaved_reports(&mut untold).await);
        let mut out: Vec<Update> = Vec::with_capacity(changed.len() + untold.len() + updates.len());
        for update in changed.into_iter().map(Update::Changed).chain(untold).chain(updates) {
            if !out.contains(&update) {
                out.push(update);
            }
        }
        if saved.is_err() {
            self.lock().untold.append(&mut out);
        }
        saved.map(|()| out)
    }
}

#[cfg(test)]
mod tests;
