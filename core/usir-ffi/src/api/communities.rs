// SPDX-License-Identifier: AGPL-3.0-only

//! [`CommunitiesApi`]: The communities the account belongs to; creating, previewing, joining, applying and leaving.
//!
//! Defined and implemented by WP6, which adds the functions with their
//! mock in `app/lib/core_api/mock/`.
//!
//! A community lives on the server it was created on, the owner's. The
//! app finds one by its link or QR code (`LinkTarget::Community` of
//! [`crate::api::app::UsirApp::open_link`]), in the directory
//! ([`crate::api::directory::DirectoryApi`]) or by an invitation, and
//! refers to it by the opaque `community_id` these give. Whether the
//! account can join right away depends on the community's [`JoinMode`]: an
//! open community it joins, one that asks for approval it applies to, and
//! an invite-only one only shows its preview until an admin invites the
//! account.
//!
//! A `community_id` is made by the core. It carries the community's server
//! and its space, which the server's interfaces need, and the app never
//! takes it apart. It is the same string wherever C1 names a community:
//! the list and the view ([`CommunityView::community_id`]), previews,
//! directory cards, `LinkTarget::Community`, the `subject_id` of notices
//! about a community, and private chat requests through a member list
//! (`ChatTarget::Member`, `ChatRequest::source_community_id`).
//!
//! Errors besides those of every module (`USIR_CLIENT_*`): the server's
//! codes pass through, such as `USIR_COMMUNITY_NOT_FOUND` and
//! `USIR_COMMUNITY_DISSOLVED` (both `NotFound`),
//! `USIR_COMMUNITY_REMOTE_UNREACHABLE` (the community's server cannot be
//! reached; retrying later may help), `USIR_GOVERNANCE_SERVER_BLOCKED` and
//! `USIR_GOVERNANCE_COMMUNITY_BLOCKED` (this account's server does not deal
//! with that server or community), and `USIR_COMMUNITY_LIMIT_EXCEEDED`: a
//! limit of the server, such as the communities one account may own, where
//! [`UsirError::params`] says which it is and how many there can be.
//! `M_FORBIDDEN` (`Forbidden`): the join mode or the account's state in the
//! community does not allow the call. The app goes by the code.
//!
//! The functions with a stream never fail; what ends each stream is in its
//! documentation.

use std::sync::Arc;

use flutter_rust_bridge::frb;
use usir_core::online::{InUse, Modules};
use usir_types::UsirError;

use crate::api::community::{Community, CommunityView, JoinMode};
use crate::communities;
use crate::core::Core;
use crate::frb_generated::StreamSink;

/// A change to the list of communities; see the rules of lists in
/// `crate::api`. The list has every community the account belongs to,
/// applied to or was invited to, on whichever device, and those it left or
/// was removed from or that were dissolved, whose content stays on the
/// phone: first the communities the account is a member of, then the others,
/// each group by name. An invitation that ends, declined or taken back,
/// takes a community that the account was never in off the list, and any
/// other that the account is out of goes when the user deletes it from the
/// phone ([`CommunitiesApi::forget_community`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommunityListDiff {
    /// The whole list; the first batch is this alone.
    Reset {
        /// Every community, in order.
        items: Vec<CommunityView>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The new community.
        item: CommunityView,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The community as it is now.
        item: CommunityView,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// What the app shows of a community before joining it: what is in effect
/// on the community's server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityPreview {
    /// The community; opaque.
    pub community_id: String,
    /// The server it was created on.
    pub server_name: String,
    /// Its name, at most 64 characters.
    pub name: String,
    /// Its picture, an `mxc://` URI.
    pub avatar: Option<String>,
    /// Joined members, without the service account; at most a minute old.
    pub member_count: u32,
    /// The most members its server lets in: with `member_count` at it the
    /// community is full, and joining fails. `None` when that server does
    /// not say.
    pub max_members: Option<u32>,
    /// How people join. With [`JoinMode::Open`] the app says that anyone
    /// can join and the content is not end-to-end encrypted.
    pub join_mode: JoinMode,
    /// The join question, at most 500 characters: only while the community
    /// takes applications ([`JoinMode::Approval`]) and has one.
    pub join_question: Option<String>,
    /// When the community will be dissolved, while the operator of its
    /// server is closing it (see [`crate::api::community`]): until then
    /// nobody joins or applies, whatever `join_mode` says, but for somebody
    /// who was invited before.
    pub dissolves_at_ms: Option<i64>,
}

/// What [`CommunitiesApi::create_community`] sends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCommunity {
    /// The name, 1 to 64 characters.
    pub name: String,
    /// The description, at most 1000 characters.
    pub description: Option<String>,
    /// How people join.
    pub join_mode: JoinMode,
    /// How many days the server keeps chat channel messages, within the
    /// range the account's server allows (`ServerInfo::retention`, from
    /// `SettingsApi::server`); `None` takes the server's default.
    pub retention_days: Option<u32>,
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct CommunitiesApi {
    core: Arc<Core>,
}

impl CommunitiesApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// The communities: the whole list first, then every change. Never
    /// fails: without communities, or without an account on this device,
    /// the list is empty. The stream ends only when the core library
    /// closes; nothing comes after the end, and the list stays as it is.
    ///
    /// What a function below changes, the list gives before that function
    /// returns: a community just created, joined or applied to is there.
    pub fn community_list(&self, sink: StreamSink<Vec<CommunityListDiff>>) -> Result<(), UsirError> {
        self.core.forward(communities::list(&self.core), sink);
        Ok(())
    }

    /// What a community shows before joining, fetched from its server
    /// through this account's server. A link to a community on another
    /// server says so in `ask_first` of `LinkTarget::Community`: the app asks
    /// the user before it calls this.
    pub async fn preview_community(&self, community_id: String) -> Result<CommunityPreview, UsirError> {
        let community = communities::named(&community_id)?;
        let shown = self.core.ask_server(|server| {
            let community = community.clone();
            async move { server.preview_community(&community).await }
        });
        Ok(communities::preview(&community, shown.await?))
    }

    /// Creates a community on the account's server, with the account as
    /// its owner, and gives its `community_id`. The server sets up the
    /// announcements, the group files and a chat channel, and the
    /// community joins the list. Fails with `USIR_CLIENT_INVALID_INPUT` for
    /// a name or description out of bounds, which the core checks before it
    /// asks the server, and with `USIR_COMMUNITY_LIMIT_EXCEEDED` when the
    /// account owns as many communities as the server allows (dissolved ones
    /// do not count) or is in as many, or when the retention is outside the
    /// server's range.
    ///
    /// The core asks again for up to half a minute when no answer comes.
    /// After an error that may pass (`Network`, `Unavailable`,
    /// `RateLimited`) nobody knows whether there is a community now. The
    /// same call then goes on with it and never makes a second one, unless
    /// something in `community` is different or the app was closed in
    /// between. A community that the server did create shows in the list as
    /// soon as the phone hears of it.
    pub async fn create_community(&self, community: NewCommunity) -> Result<String, UsirError> {
        let new = community.into();
        let create = |engine: InUse| async move {
            let (community, updates) = engine.create(new).await?;
            Ok((community.id(), updates))
        };
        communities::act(&self.core, create).await
    }

    /// Joins an open community, or accepts an invitation to a community.
    /// Joining a community the account is a member of does nothing. A
    /// removed account may join an open community again; a banned one may
    /// not. While a community is being closed ([`CommunityPreview`]), it
    /// lets in only those whom it has invited.
    /// `USIR_COMMUNITY_LIMIT_EXCEEDED` means that the account is in as
    /// many communities as its server allows or that the community is full;
    /// which of the two, the app cannot tell yet (see the module
    /// documentation). Where the community is on another server the call may
    /// succeed all the same and the join be undone a moment later: the
    /// community then shows
    /// [`crate::api::community::CommunityState::JoinUndone`].
    pub async fn join_community(&self, community_id: String) -> Result<(), UsirError> {
        let community = communities::named(&community_id)?;
        let join = |engine: InUse| async move { Ok(((), engine.join(community).await?)) };
        communities::act(&self.core, join).await
    }

    /// Applies to a community that asks for approval, with the answer to
    /// its join question. The answer is not encrypted: while the
    /// application waits, the phones of all members and the servers
    /// involved get it, although the app shows it to the owner and the
    /// admins only. The community's server erases it once the application
    /// is over. The app tells the applicant so first. The approver's
    /// invitation is accepted on its own. While the application waits,
    /// applying again only replaces the answer; after a refusal, a
    /// withdrawal or a removal it is a new application. A banned account
    /// may not apply, and nobody to a community that is being closed.
    pub async fn apply_to_community(&self, community_id: String, answer: Option<String>) -> Result<(), UsirError> {
        let community = communities::named(&community_id)?;
        let apply = |engine: InUse| async move { Ok(((), engine.apply(community, answer.as_deref()).await?)) };
        communities::act(&self.core, apply).await
    }

    /// Leaves a community, its channels first, then the community itself;
    /// withdraws an application or declines an invitation the same way.
    /// What the phone holds stays ([`CommunitiesApi::forget_community`]
    /// deletes it), and the community shows as left; only a declined
    /// invitation to a community that the account was never in takes it off
    /// the list. The owner cannot leave: the call fails with
    /// `M_FORBIDDEN` before it leaves any channel, and the owner hands the
    /// community over or dissolves it instead. Leaving again does nothing.
    ///
    /// The reviewers no longer see an application that was withdrawn, unless
    /// the community is on another server that could not be reached at that
    /// moment: then approving it brings an invitation, for the user to
    /// accept or decline.
    pub async fn leave_community(&self, community_id: String) -> Result<(), UsirError> {
        let community = communities::named(&community_id)?;
        let leave = |engine: InUse| async move { Ok(((), engine.leave(&community.space_id).await?)) };
        communities::act(&self.core, leave).await
    }

    /// Deletes a community that the account is out of from this phone: the
    /// messages of its channels and everything else that the phone has of
    /// it, and its place in the list. The copies of all pictures of
    /// [`UsirApp::picture`](crate::api::app::UsirApp::picture) go as well,
    /// because nobody can tell which are from there; the app gets the others
    /// anew when it shows them. There is no way back, so the app asks first.
    /// It works without a network; the servers and the other members keep
    /// what they have, and hear nothing of it. If the account joins the
    /// community again one day, that begins anew here.
    ///
    /// Fails with `M_FORBIDDEN` while the account is a member, is invited or
    /// has applied: it leaves first ([`CommunitiesApi::leave_community`]).
    /// Doing it again fails with `USIR_CLIENT_NOT_FOUND`, as the community
    /// is not in the list any more.
    pub async fn forget_community(&self, community_id: String) -> Result<(), UsirError> {
        let community = communities::named(&community_id)?;
        let forget = |modules: Modules| async move { modules.forget_community(&community.space_id).await };
        self.core.online.with(forget).await
    }

    /// One community of the list. As long as it is open, the phone asks
    /// about once a minute whether the community's server answers
    /// ([`crate::api::community::CommunityHint::ServerUnreachable`]).
    pub async fn open_community(&self, community_id: String) -> Result<Community, UsirError> {
        let community = communities::named(&community_id)?;
        Community::open(self.core.clone(), community).await
    }
}
