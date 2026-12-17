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
//!   server joins them itself, by the restricted rule, waiting out the
//!   refusals of #76.
//! - It accepts the invitation to a space the member applied to, and every
//!   invitation to a room that a joined space lists as a channel; any other
//!   invitation is left to the user. An invitation that comes before the
//!   space lists its room is accepted once the space does.
//! - In an encrypted community, a chat channel still without an invitation
//!   24 hours after the member joined the space is joined without the
//!   history ([`Engine::tick`]); announcements and group files wait for an
//!   admin.
//! - It sets [`KeyRule::Community`] on every channel the member is in, after
//!   each start and each join, so that the service account never gets a
//!   room key, and passes the rule's alerts on for the user.
//! - When the member joins a room it does not know, it checks whether the
//!   room is a community's space and follows it if so, for example after an
//!   invitation was accepted outside the engine.
//!
//! The engine keeps its communities in the archive's module records
//! ([`ARCHIVE_MODULE`]): the community, its space without the ordinary
//! members, and the member's own state in each channel. After a restart
//! [`Engine::start`] reads them back, reads each space again and sets the key
//! rules anew; a space it cannot read keeps what the archive had.
//!
//! One operation runs at a time, so that reading a space never overwrites a
//! change that a sync item brought meanwhile. [`Engine::handle`] may wait
//! out rate limits, so it should run on the engine's own subscription to the
//! gateway, where it holds up no other module.
//!
//! For the owner and admins it lists the applications, approves and
//! rejects them, invites people and completes the channel invitations the
//! reconciler's waiting list names, handing over each channel's earlier
//! messages with the invitation (WP3's `invite_with_history`): all of them
//! in announcements and group files, those of the retention period in chat
//! channels.
//!
//! Still to come: creating and previewing communities (WP3's `ServerApi`),
//! and the unread counts of the channels (WP3's channel conversations).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures::lock::Mutex as OpLock;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use usir_types::archive::Mutation;
use usir_types::error::codes;
use usir_types::matrix::{KeyRule, KeyRuleAlert, RoomEvent, SyncItem};
use usir_types::{Archive, Clock, ErrorKind, MatrixGateway, Result, Rng, RoomId, Timestamp, UserId, UsirError};

use crate::events::{self, ChannelKind, PendingInvite};
use crate::flows::{self, Sent};
use crate::invites::{self, InviteDecision, ListedChannel, Membership, PlannedInvite, Waiting};
use crate::retry::{RetryPolicy, RetryStats, with_retries};
use crate::roles::Action;
use crate::view::{
    self, Application, ChannelAccess, ChannelState, CommunityRef, CommunityView, Context, JoinedVia, MemberEntry,
    SpaceMember, SpaceState, StateEntry,
};

/// The archive module of the engine's records: one per community, keyed
/// `space/` followed by the room ID of its space.
pub const ARCHIVE_MODULE: &str = "community";

const RECORD_PREFIX: &str = "space/";
const RECORD_VERSION: u32 = 1;

/// How long the engine waits before it tries again an invitation or a join
/// that failed for a reason that passes, such as the network.
pub const RETRY_AFTER: Duration = Duration::from_secs(60);

/// Something for the C1 objects to pass on to the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The view, the channels or the members of the community with this
    /// space changed, or the engine started following it.
    Changed(RoomId),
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
    /// Invitations to the space and its channels not accepted yet: room to
    /// inviter. The server does not send them again after a restart.
    #[serde(default)]
    invitations: BTreeMap<RoomId, Option<UserId>>,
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
}

impl Followed {
    fn new(community: CommunityRef) -> Self {
        Self {
            community,
            space: SpaceState::default(),
            channels: BTreeMap::new(),
            loaded: false,
        }
    }

    /// The member is on another server than the community.
    fn remote(&self, me: &UserId) -> bool {
        me.server_name() != Some(self.community.server_name.as_str())
    }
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
    /// Rooms the member's app could not join for good, until the next start.
    gave_up: BTreeSet<RoomId>,
    /// Rooms the member joined that are no community's space.
    not_spaces: BTreeSet<RoomId>,
    /// Servers that did not answer lately (C3 reachability).
    unreachable: BTreeSet<String>,
    /// When to try again what failed for a passing reason.
    retry_at: Option<Timestamp>,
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

    fn context(&self, f: &Followed, now: Timestamp) -> Context {
        Context {
            now,
            server_reachable: !self.unreachable.contains(&f.community.server_name),
        }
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

fn dedup(updates: Vec<Update>) -> Vec<Update> {
    let mut out: Vec<Update> = Vec::with_capacity(updates.len());
    for update in updates {
        if !out.contains(&update) {
            out.push(update);
        }
    }
    out
}

/// What sending invitations in one community needs, read under the lock.
struct Inviting {
    /// The listed channels in approval order.
    order: Vec<ListedChannel>,
    encrypted: bool,
    history_visible: bool,
    retention_days: u32,
    /// The invitee's membership in the space.
    target: Option<Membership>,
    /// The reconciler's waiting list.
    waiting: Vec<PendingInvite>,
}

/// Whether an invitation that failed this way would fail for every later
/// member too: no network, the rate limits not waited out, or the account's
/// daily budget of system files spent (413 `M_TOO_LARGE`, for the key
/// bundles).
fn stops_every_invitation(error: &UsirError) -> bool {
    matches!(error.kind, ErrorKind::Network | ErrorKind::RateLimited) || error.code == "M_TOO_LARGE"
}

/// The communities of one logged-in account. See the module documentation.
pub struct Engine {
    matrix: Arc<dyn MatrixGateway>,
    archive: Arc<dyn Archive>,
    clock: Arc<dyn Clock>,
    rng: Arc<dyn Rng>,
    me: UserId,
    inner: Mutex<Inner>,
    /// One operation at a time.
    ops: OpLock<()>,
}

impl Engine {
    /// An engine for the account `me`, logged in on `matrix`, keeping its
    /// records in `archive`.
    pub fn new(
        matrix: Arc<dyn MatrixGateway>,
        archive: Arc<dyn Archive>,
        clock: Arc<dyn Clock>,
        rng: Arc<dyn Rng>,
        me: UserId,
    ) -> Self {
        Self {
            matrix,
            archive,
            clock,
            rng,
            me,
            inner: Mutex::new(Inner::default()),
            ops: OpLock::new(()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // -- operations -----------------------------------------------------------

    /// Reads the communities back from the archive, reads each joined space
    /// again, sets the key rules of their channels and catches up with what
    /// the app does on its own. A space that cannot be read now keeps what
    /// the archive had.
    pub async fn start(&self) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let records = self.archive.records(ARCHIVE_MODULE, RECORD_PREFIX).await?;
        let mut spaces = Vec::new();
        {
            let mut inner = self.lock();
            for (_, bytes) in records {
                // A record of another version is left for that version.
                let Ok(record) = serde_json::from_slice::<Record>(&bytes) else {
                    continue;
                };
                if record.v != RECORD_VERSION {
                    continue;
                }
                let space = record.community.space_id.clone();
                let mut followed = Followed::new(record.community);
                followed.space = record.space;
                followed.channels = record.channels;
                inner.followed.insert(space.clone(), followed);
                inner.invitations.extend(record.invitations);
                spaces.push(space);
            }
            inner.reindex();
        }
        let mut updates: Vec<Update> = spaces.iter().cloned().map(Update::Changed).collect();
        for space in &spaces {
            updates.extend(self.catch_up(space, true).await?);
        }
        Ok(dedup(updates))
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
        Ok(dedup(updates))
    }

    /// Joins an open community, or accepts an invitation to a community.
    pub async fn join(&self, community: CommunityRef) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let space = community.space_id.clone();
        let via = [community.server_name.clone()];
        with_retries(
            self.clock.as_ref(),
            &RetryPolicy::INVITATIONS,
            || self.matrix.join_via(&space, &via),
            |_, _| {},
        )
        .await?;
        self.follow(community);
        self.set_own_space_membership(&space, Membership::Join);
        // Read again on the next event of the space if it cannot be now.
        let _ = self.load_space(&space).await;
        self.persist(&space).await?;
        let mut updates = vec![Update::Changed(space.clone())];
        updates.extend(self.follow_up(&space).await?);
        Ok(dedup(updates))
    }

    /// Applies to a community that asks for approval, with the answer to
    /// its join question. The approver's invitation is accepted on its own.
    pub async fn apply(&self, community: CommunityRef, answer: Option<&str>) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let space = community.space_id.clone();
        let via = [community.server_name.clone()];
        with_retries(
            self.clock.as_ref(),
            &RetryPolicy::INVITATIONS,
            || self.matrix.knock(&space, &via, answer),
            |_, _| {},
        )
        .await?;
        self.follow(community);
        self.set_own_space_membership(&space, Membership::Knock);
        self.persist(&space).await?;
        Ok(vec![Update::Changed(space)])
    }

    /// Leaves a community: its channels first, then its space. What the
    /// phone holds stays; the community shows as left.
    pub async fn leave(&self, space: &RoomId) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let rooms: Vec<RoomId> = {
            let inner = self.lock();
            let f = inner
                .followed
                .get(space)
                .ok_or_else(|| UsirError::not_found("not a community of this account"))?;
            f.channels
                .iter()
                .filter(|(_, s)| matches!(s.membership, Some(Membership::Join | Membership::Invite)))
                .map(|(room, _)| room.clone())
                .collect()
        };
        for room in rooms {
            // A channel left in now is left by the reconciler once the
            // member is out of the space.
            if self.matrix.leave(&room).await.is_ok() {
                self.set_channel_membership(space, &room, Membership::Leave, None);
            }
        }
        self.matrix.leave(space).await?;
        self.set_own_space_membership(space, Membership::Leave);
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    /// Approves `user`'s application: invites them into the space, then into
    /// every channel in approval order, announcements and group files
    /// first, each with the keys of its earlier messages ([`Self::invite`]).
    /// For the owner and admins of a community that asks for approval.
    pub async fn approve(&self, space: &RoomId, user: &UserId) -> Result<Sent> {
        let _op = self.ops.lock().await;
        let plan = self.inviting(space, Action::ReviewApplications, Some(user))?;
        if plan.target != Some(Membership::Knock) {
            return Err(UsirError::not_found("no application from this account"));
        }
        self.invite_everywhere(space, user, &plan).await
    }

    /// Rejects `user`'s application: the knock is withdrawn, with `reason`
    /// for the applicant. For the owner and admins of a community that asks
    /// for approval.
    pub async fn reject(&self, space: &RoomId, user: &UserId, reason: Option<&str>) -> Result<()> {
        let _op = self.ops.lock().await;
        let plan = self.inviting(space, Action::ReviewApplications, Some(user))?;
        if plan.target != Some(Membership::Knock) {
            return Err(UsirError::not_found("no application from this account"));
        }
        with_retries(
            self.clock.as_ref(),
            &RetryPolicy::INVITATIONS,
            || self.matrix.kick(space, user, reason),
            |_, _| {},
        )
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
    /// The caller checks the account first by WP4's identity rules
    /// (`contracts/formats/identity.md`), as for a direct chat: no
    /// invitation where the check refuses, and only after the user
    /// confirmed where it asks.
    pub async fn invite(&self, space: &RoomId, user: &UserId) -> Result<Sent> {
        let _op = self.ops.lock().await;
        let plan = self.inviting(space, Action::Invite, Some(user))?;
        match plan.target {
            Some(Membership::Join) => return Err(UsirError::invalid_input("already a member")),
            Some(Membership::Ban) => return Err(UsirError::invalid_input("banned from the community")),
            _ => {}
        }
        self.invite_everywhere(space, user, &plan).await
    }

    /// Sends the channel invitations members of an encrypted community
    /// still wait for, by the reconciler's waiting list, with the history
    /// as [`Self::invite`] hands it over: what an approver could not finish,
    /// for any admin's app. Stops after the first member whose batch
    /// stopped for a reason that would stop every later one too: no
    /// network, rate limits, a spent budget of system files.
    pub async fn complete_invites(&self, space: &RoomId) -> Result<Vec<(UserId, Sent)>> {
        let _op = self.ops.lock().await;
        let plan = self.inviting(space, Action::CompleteInvites, None)?;
        let mut out = Vec::new();
        for entry in &plan.waiting {
            if entry.user_id == self.me {
                continue;
            }
            let planned = invites::invites_for_waiting(&plan.order, entry, plan.history_visible);
            if planned.is_empty() {
                continue;
            }
            let sent = self.send_planned(&entry.user_id, &planned, plan.retention_days).await;
            let stop = sent.stopped.as_ref().is_some_and(|(_, e)| stops_every_invitation(e));
            out.push((entry.user_id.clone(), sent));
            if stop {
                break;
            }
        }
        Ok(out)
    }

    /// Takes in one sync item: state changes of followed spaces, the
    /// member's own memberships in their channels, invitations and key rule
    /// alerts. May wait out rate limits while it accepts invitations or
    /// joins channels.
    pub async fn handle(&self, item: &SyncItem) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let updates = match item {
            SyncItem::Invited { room_id, inviter } => self.on_invited(room_id, inviter.as_ref()).await?,
            SyncItem::Timeline(event) => self.on_event(event).await?,
            SyncItem::KeyRuleAlert(alert) => self.on_alert(alert),
            SyncItem::RoomAccountData { .. } | SyncItem::ToDevice(_) => Vec::new(),
        };
        Ok(dedup(updates))
    }

    /// Joins the chat channels whose 24-hour fallback is due, without their
    /// history, and tries again the invitations and joins that failed for a
    /// passing reason. Run it at [`Engine::next_deadline`].
    pub async fn tick(&self) -> Result<Vec<Update>> {
        let _op = self.ops.lock().await;
        let now = self.clock.now();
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
        let due: Vec<(RoomId, String, Vec<ListedChannel>)> = {
            let inner = self.lock();
            inner
                .followed
                .iter()
                .filter(|(space, f)| inner.joined(space, &self.me) && f.space.encrypted())
                .filter_map(|(space, f)| {
                    let view = view::compute(&f.community, &f.space, &self.me, &f.channels, &inner.context(f, now));
                    let listed = f.space.approval_order();
                    let channels: Vec<ListedChannel> = view
                        .channels
                        .iter()
                        .filter(|c| {
                            matches!(c.access, ChannelAccess::Waiting { waiting: Waiting::Chat { fallback_at } } if fallback_at <= now)
                        })
                        .filter_map(|c| listed.iter().find(|l| l.key == c.key).cloned())
                        .filter(|l| !inner.gave_up.contains(&l.room))
                        .collect();
                    (!channels.is_empty()).then(|| (space.clone(), f.community.server_name.clone(), channels))
                })
                .collect()
        };
        for (space, server, channels) in due {
            self.join_on_their_own(&space, &server, &channels).await;
            self.persist(&space).await?;
            updates.push(Update::Changed(space));
        }
        Ok(dedup(updates))
    }

    /// When [`Engine::tick`] has something to do next: the earliest 24-hour
    /// fallback still ahead or due.
    pub fn next_deadline(&self) -> Option<Timestamp> {
        let now = self.clock.now();
        let inner = self.lock();
        inner
            .followed
            .iter()
            .filter(|(space, f)| inner.joined(space, &self.me) && f.space.encrypted())
            .flat_map(|(_, f)| {
                let view = view::compute(&f.community, &f.space, &self.me, &f.channels, &inner.context(f, now));
                let listed = f.space.approval_order();
                let gave_up = &inner.gave_up;
                view.channels
                    .into_iter()
                    .filter(move |c| {
                        listed
                            .iter()
                            .find(|l| l.key == c.key)
                            .is_some_and(|l| !gave_up.contains(&l.room))
                    })
                    .filter_map(|c| match c.access {
                        ChannelAccess::Waiting {
                            waiting: Waiting::Chat { fallback_at },
                        } => Some(fallback_at),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .chain(inner.retry_at)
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
        let now = self.clock.now();
        let inner = self.lock();
        inner
            .followed
            .values()
            .map(|f| view::compute(&f.community, &f.space, &self.me, &f.channels, &inner.context(f, now)))
            .collect()
    }

    /// The view of one community.
    pub fn view(&self, space: &RoomId) -> Option<CommunityView> {
        let now = self.clock.now();
        let inner = self.lock();
        let f = inner.followed.get(space)?;
        Some(view::compute(
            &f.community,
            &f.space,
            &self.me,
            &f.channels,
            &inner.context(f, now),
        ))
    }

    /// The member list of one community as the member may see it: without
    /// account IDs unless the member is the owner or an admin. Each entry
    /// carries an opaque handle for [`Engine::member`].
    pub fn members(&self, space: &RoomId) -> Option<Vec<MemberEntry>> {
        let now = self.clock.now();
        let mut inner = self.lock();
        let users: Vec<UserId> = inner
            .followed
            .get(space)?
            .space
            .members
            .iter()
            .filter(|(_, m)| m.membership == Membership::Join)
            .map(|(user, _)| user.clone())
            .collect();
        for user in users {
            let key = (space.clone(), user);
            if !inner.handle_of.contains_key(&key) {
                let handle = self.new_handle();
                inner.handles.insert(handle.clone(), key.clone());
                inner.handle_of.insert(key, handle);
            }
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

    /// The account behind a handle of [`Engine::members`], for actions on
    /// that member.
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

    async fn on_invited(&self, room: &RoomId, inviter: Option<&UserId>) -> Result<Vec<Update>> {
        enum Target {
            /// The space the member applied to: the approval.
            AppliedSpace,
            /// A room a followed space lists as a channel.
            Channel(RoomId),
            Other,
        }
        let target = {
            let mut inner = self.lock();
            inner.invitations.insert(room.clone(), inviter.cloned());
            match (inner.followed.get(room), inner.channel_of.get(room)) {
                (Some(f), _) => {
                    let knocked = f.space.membership_of(&self.me) == Some(Membership::Knock);
                    match invites::space_invite_decision(knocked) {
                        InviteDecision::Accept => Target::AppliedSpace,
                        InviteDecision::Ask => Target::Other,
                    }
                }
                (None, Some(space)) => Target::Channel(space.clone()),
                (None, None) => Target::Other,
            }
        };
        match target {
            Target::AppliedSpace => self.accept_space(room).await,
            Target::Channel(space) => {
                self.persist(&space).await?;
                self.follow_up(&space).await
            }
            Target::Other => Ok(Vec::new()),
        }
    }

    /// Accepts the approver's invitation to a space the member applied to.
    async fn accept_space(&self, space: &RoomId) -> Result<Vec<Update>> {
        if !self.accept(space).await {
            self.persist(space).await?;
            return Ok(Vec::new());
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
        let (joined, approval) = {
            let inner = self.lock();
            let applied = inner
                .followed
                .get(space)
                .is_some_and(|f| f.space.membership_of(&self.me) == Some(Membership::Knock));
            (
                inner.joined(space, &self.me),
                applied && inner.invitations.contains_key(space),
            )
        };
        if approval {
            return self.accept_space(space).await;
        }
        if !joined {
            return Ok(Vec::new());
        }
        if reload && self.load_space(space).await.is_ok() {
            self.persist(space).await?;
        }
        self.follow_up(space).await
    }

    /// Accepts an invitation; false if it did not work.
    async fn accept(&self, room: &RoomId) -> bool {
        let joined = with_retries(
            self.clock.as_ref(),
            &RetryPolicy::INVITATIONS,
            || self.matrix.join(room),
            |_, _| {},
        )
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
                let own_join = event.event_type == "m.room.member"
                    && event.state_key.as_deref() == Some(self.me.as_str())
                    && membership(&event.content) == Some(Membership::Join);
                if own_join {
                    self.discover(room).await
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
        let own = entry.event_type == "m.room.member" && entry.state_key == self.me.as_str();
        let community_event = entry.event_type != "m.room.member";
        let (joined, load) = {
            let mut inner = self.lock();
            let me = self.me.clone();
            let Some(f) = inner.followed.get_mut(space) else {
                return Ok(Vec::new());
            };
            let before = f.space.membership_of(&me);
            f.space.apply(&entry);
            let after = f.space.membership_of(&me);
            if own && after == Some(Membership::Join) && before != Some(Membership::Join) {
                Self::new_membership_period(f);
            }
            let joined = after == Some(Membership::Join);
            let load = joined && !f.loaded;
            if community_event {
                inner.reindex();
            }
            (joined, load)
        };
        if load {
            let _ = self.load_space(space).await;
        }
        if own || community_event {
            self.persist(space).await?;
        }
        let mut updates = vec![Update::Changed(space.clone())];
        if joined && (own || community_event || load) {
            updates.extend(self.follow_up(space).await?);
        }
        Ok(updates)
    }

    async fn on_channel_event(&self, space: &RoomId, event: &RoomEvent) -> Result<Vec<Update>> {
        let room = &event.room_id;
        let own = event.event_type == "m.room.member" && event.state_key.as_deref() == Some(self.me.as_str());
        if !own {
            // Any event of a channel the member is in: its key rule must be
            // set by now; the gateway may not have known the room before.
            let joined = self
                .lock()
                .followed
                .get(space)
                .and_then(|f| f.channels.get(room))
                .is_some_and(|s| s.membership == Some(Membership::Join));
            if joined {
                self.ensure_key_rule(room).await;
            }
            return Ok(Vec::new());
        }
        let Some(m) = membership(&event.content) else {
            return Ok(Vec::new());
        };
        self.set_channel_membership(space, room, m, Some(event.origin_server_ts));
        if m == Membership::Join {
            self.ensure_key_rule(room).await;
        }
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    fn on_alert(&self, alert: &KeyRuleAlert) -> Vec<Update> {
        let room = match alert {
            KeyRuleAlert::CreatorDevice { room_id, .. }
            | KeyRuleAlert::ExtraMember { room_id, .. }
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
        let settings = match self.matrix.state(room, events::SETTINGS, "").await {
            Ok(content) => content.as_ref().and_then(events::parse_settings),
            // Offline: not checked again before the next join of this room.
            Err(_) => return Ok(Vec::new()),
        };
        if settings.is_none() {
            self.lock().not_spaces.insert(room.clone());
            return Ok(Vec::new());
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
        let mut changed = false;
        for room in probe {
            changed |= self.probe(space, &room).await;
        }

        let (accept, join, server, rules) = {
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
            let join: Vec<ListedChannel> = if f.remote(&self.me) && !f.space.encrypted() {
                listed
                    .iter()
                    .filter(|c| state(&c.room).is_none())
                    .filter(|c| !inner.invitations.contains_key(&c.room) && !inner.gave_up.contains(&c.room))
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            let rules: Vec<RoomId> = listed
                .iter()
                .filter(|c| state(&c.room) == Some(Membership::Join))
                .map(|c| c.room.clone())
                .collect();
            (accept, join, f.community.server_name.clone(), rules)
        };

        let service = self.lock().followed.get(space).and_then(|f| f.space.service.clone());
        for (room, inviter) in accept {
            if self.accept(&room).await {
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
        for room in rules {
            self.ensure_key_rule(&room).await;
        }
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
                self.lock().probed.insert(room.clone());
                match content.as_ref().and_then(membership) {
                    Some(m) => {
                        self.set_channel_membership(space, room, m, None);
                        true
                    }
                    None => false,
                }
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
    async fn join_on_their_own(&self, space: &RoomId, server: &str, channels: &[ListedChannel]) {
        let joined = flows::join_channels(self.clock.as_ref(), channels, |c| {
            let (matrix, room, via) = (self.matrix.clone(), c.room.clone(), [server.to_owned()]);
            async move { matrix.join_via(&room, &via).await }
        })
        .await;
        for j in joined {
            match j.outcome {
                Ok(_) => {
                    self.joined_channel(space, &j.channel.room, JoinedVia::OnTheirOwn);
                    self.ensure_key_rule(&j.channel.room).await;
                }
                Err(e) if e.kind.is_retryable() => {
                    let now = self.clock.now();
                    Self::retry_later(&mut self.lock(), now);
                }
                Err(_) => {
                    self.lock().gave_up.insert(j.channel.room.clone());
                }
            }
        }
    }

    /// Sets the key rule of a channel unless it has one. Until the gateway
    /// knows the room this fails, and sending there fails closed; the next
    /// event of the room tries again.
    async fn ensure_key_rule(&self, room: &RoomId) {
        if self.matrix.key_rule(room).is_none() {
            let _ = self.matrix.set_key_rule(room, KeyRule::Community).await;
        }
    }

    // -- invitations ----------------------------------------------------------

    /// What inviting in `space` needs; fails unless the member may take
    /// `action` there now.
    fn inviting(&self, space: &RoomId, action: Action, user: Option<&UserId>) -> Result<Inviting> {
        let now = self.clock.now();
        let inner = self.lock();
        let f = inner
            .followed
            .get(space)
            .ok_or_else(|| UsirError::not_found("not a community of this account"))?;
        let view = view::compute(&f.community, &f.space, &self.me, &f.channels, &inner.context(f, now));
        if !view.actions.contains(&action) {
            return Err(UsirError::new(
                ErrorKind::Forbidden,
                codes::M_FORBIDDEN,
                "the account may not do this in the community",
            ));
        }
        let settings = f.space.settings.as_ref();
        Ok(Inviting {
            order: f.space.approval_order(),
            encrypted: f.space.encrypted(),
            history_visible: settings.is_none_or(|s| s.history_visible),
            retention_days: settings.map_or(u32::MAX, |s| s.retention_days),
            target: user.and_then(|u| f.space.membership_of(u)),
            waiting: f
                .space
                .status
                .as_ref()
                .map(|s| s.pending_invites.clone())
                .unwrap_or_default(),
        })
    }

    /// Invites `user` into the space unless already invited, then, in an
    /// encrypted community, into the channels.
    async fn invite_everywhere(&self, space: &RoomId, user: &UserId, plan: &Inviting) -> Result<Sent> {
        if plan.target != Some(Membership::Invite) {
            with_retries(
                self.clock.as_ref(),
                &RetryPolicy::INVITATIONS,
                || self.matrix.invite(space, user),
                |_, _| {},
            )
            .await?;
        }
        if !plan.encrypted {
            return Ok(Sent {
                invited: Vec::new(),
                stopped: None,
                waits: RetryStats::default(),
            });
        }
        // From an earlier membership the account may still be in a channel,
        // invited or banned there; a channel it left before counts as none.
        let mut memberships = BTreeMap::new();
        for channel in &plan.order {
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
        let planned = invites::invites_to_send(&plan.order, &memberships, plan.history_visible);
        Ok(self.send_planned(user, &planned, plan.retention_days).await)
    }

    /// Sends planned channel invitations to `user`: with the keys of every
    /// earlier message in announcements and group files, of the retention
    /// period in chat channels, or plain where the plan hands over nothing.
    async fn send_planned(&self, user: &UserId, planned: &[PlannedInvite], retention_days: u32) -> Sent {
        let retention = Duration::from_secs(u64::from(retention_days) * 24 * 60 * 60);
        let chat_since = self.clock.now().saturating_sub(retention);
        flows::send_invites(
            self.clock.as_ref(),
            planned,
            |p| {
                let (matrix, room, user) = (self.matrix.clone(), p.channel.room.clone(), user.clone());
                let share = p.share_history;
                let since = match p.channel.kind {
                    ChannelKind::Chat => chat_since,
                    ChannelKind::Announcement | ChannelKind::Files => Timestamp::from_millis(0),
                };
                async move {
                    if !share {
                        return matrix.invite(&room, &user).await;
                    }
                    if matrix.key_rule(&room).is_none() {
                        let _ = matrix.set_key_rule(&room, KeyRule::Community).await;
                    }
                    matrix.invite_with_history(&room, &user, since).await
                }
            },
            |_| {},
        )
        .await
    }

    // -- state ----------------------------------------------------------------

    fn follow(&self, community: CommunityRef) {
        let mut inner = self.lock();
        let space = community.space_id.clone();
        inner.not_spaces.remove(&space);
        inner.followed.entry(space).or_insert_with(|| Followed::new(community));
    }

    /// Reads the whole space. The engine's state of the space is replaced,
    /// the member's own channel states stay.
    async fn load_space(&self, space: &RoomId) -> Result<()> {
        let state = self.matrix.room_state(space).await?;
        let mut inner = self.lock();
        if let Some(f) = inner.followed.get_mut(space) {
            let service = f.space.service.clone();
            f.space = SpaceState::from_entries(state.iter().filter_map(StateEntry::from_event), service);
            f.loaded = true;
        }
        inner.reindex();
        Ok(())
    }

    /// The member's own membership in the space after an action of the
    /// engine; the sync brings the event later.
    fn set_own_space_membership(&self, space: &RoomId, membership: Membership) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let me = self.me.clone();
        let Some(f) = inner.followed.get_mut(space) else {
            return;
        };
        let before = f.space.membership_of(&me);
        if before == Some(membership) {
            return;
        }
        let member = f.space.members.entry(me.clone()).or_insert_with(|| SpaceMember {
            membership,
            display_name: None,
            avatar: None,
            sender: me.clone(),
            cause: None,
            since: Some(now),
            reason: None,
            previous: None,
        });
        member.previous = before;
        member.membership = membership;
        member.sender = me;
        member.cause = None;
        member.since = Some(now);
        member.reason = None;
        if membership == Membership::Join && before != Some(Membership::Join) {
            Self::new_membership_period(f);
        }
    }

    /// The member joined the space again: what happened in the channels
    /// before no longer counts, as for the reconciler (ADR 0002).
    fn new_membership_period(f: &mut Followed) {
        f.channels
            .retain(|_, s| !matches!(s.membership, Some(Membership::Leave | Membership::Ban)));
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
        }
    }

    /// The member's membership in a channel as an event or the server says;
    /// `at`: the time of the event. A join the engine did not make itself
    /// was made by the reconciler.
    fn set_channel_membership(&self, space: &RoomId, room: &RoomId, membership: Membership, at: Option<Timestamp>) {
        let mut inner = self.lock();
        if membership != Membership::Invite {
            inner.invitations.remove(room);
        }
        let Some(f) = inner.followed.get_mut(space) else {
            return;
        };
        let state = f.channels.entry(room.clone()).or_insert(ChannelState {
            membership: None,
            joined_at: None,
            joined_via: JoinedVia::Reconciler,
            unread: 0,
        });
        if membership == Membership::Join {
            if state.membership != Some(Membership::Join) {
                state.joined_via = JoinedVia::Reconciler;
            }
            state.joined_at = at.or(state.joined_at);
        }
        state.membership = Some(membership);
    }

    async fn persist(&self, space: &RoomId) -> Result<()> {
        let value = {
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
                invitations,
            };
            serde_json::to_vec(&record).map_err(|e| UsirError::internal(format!("community record: {e}")))?
        };
        self.archive
            .commit(vec![Mutation::SetRecord {
                module: ARCHIVE_MODULE.to_owned(),
                key: format!("{RECORD_PREFIX}{space}"),
                value: Some(value),
            }])
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
