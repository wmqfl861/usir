// SPDX-License-Identifier: AGPL-3.0-only

//! [`Community`]: A community: its profile, channels and members, every management action, resending invites, nicknames, files, pinned announcements and reports.
//!
//! Defined and implemented by WP6, which adds the functions with their
//! mock in `app/lib/core_api/mock/`. Opened with
//! [`crate::api::communities::CommunitiesApi::open_community`].
//!
//! The data types mirror the view of `usir-community`
//! (`core/usir-community/src/view.rs`), which the community engine
//! computes from the community's space, the reconciler's results and the
//! account's own memberships. The functions are what the engine does now:
//! the view, the member list, reviewing applications and completing the
//! channel invitations of the reconciler's waiting list; and each
//! channel's conversation. Inviting by a user's link or QR code, managing
//! the community, nicknames, files, pinned announcements and reports come
//! later.
//!
//! The member list gives every member an opaque handle and shows account
//! IDs only to the owner and admins, so that the list does not hand out
//! what a private chat request by account ID needs: a request through the
//! list names the handle (`ChatTarget::Member`). The owner and admins
//! review applications and the waiting list by account.
//!
//! The notices of [`crate::api::app::UsirApp`] about a community,
//! `NoticeKind::JoinRequest` and `NoticeKind::Report`, have its
//! `community_id` as their `subject_id`.
//!
//! Errors besides those of every module (`USIR_CLIENT_*`): `M_FORBIDDEN`
//! (`Forbidden`) when the account may not do this in the community, by its
//! role, the join mode or because the community was dissolved. The
//! server's codes pass through.
//!
//! The functions with a stream never fail. Their streams end only when the
//! core library closes; nothing comes after the end, and what the app shows
//! stays as it is.
//!
//! Approving an application and completing invitations can take minutes.
//! They return an [`InviteTask`] at once, a task of `crate::api::task` with
//! a result.

use std::sync::{Arc, Mutex};

use flutter_rust_bridge::frb;
use usir_types::UsirError;

use crate::api::conversation::Conversation;
use crate::api::task::{TaskHandle, TaskProgress};
use crate::core::Core;
use crate::frb_generated::StreamSink;

/// The role of an account in a community.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommunityRole {
    /// An ordinary member.
    Member,
    /// An admin.
    Admin,
    /// The owner.
    Owner,
}

/// How people join a community.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinMode {
    /// Anyone may join. The channels are not end-to-end encrypted, only the
    /// connections, and whoever joins reads them.
    Open,
    /// Applicants answer the join question and the owner or an admin
    /// approves; the channels are end-to-end encrypted.
    Approval,
    /// Only people the owner or an admin invites join; the channels are
    /// end-to-end encrypted.
    Invite,
}

/// The kind of a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelKind {
    /// Announcements: only the owner and admins post.
    Announcement,
    /// Group files: one message per file.
    Files,
    /// An ordinary channel.
    Chat,
}

/// Something the current user may do in a community. The view lists those
/// the role allows now; most of them are not functions of C1 yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommunityAction {
    /// Appoint and revoke admins.
    ManageAdmins,
    /// Create, rename, reorder and delete channels.
    ManageChannels,
    /// Change how people join.
    ChangeJoinMode,
    /// Change how long chat channel messages are kept.
    ChangeRetention,
    /// Turn on or off whether new members see chat channel messages from
    /// before they joined.
    ChangeHistoryVisibility,
    /// Change the community's name, picture and description.
    EditProfile,
    /// Change the directory listing.
    EditListing,
    /// Change the join question.
    EditJoinQuestion,
    /// Hand the community to another member.
    Transfer,
    /// Dissolve the community.
    Dissolve,
    /// Approve or reject applications.
    ReviewApplications,
    /// Invite people.
    Invite,
    /// Send the channel invitations a new member still waits for
    /// ([`Community::complete_invites`]).
    CompleteInvites,
    /// Mute everyone, or lift it.
    MuteAll,
    /// Post in the announcements channel and pin announcements.
    PostAnnouncement,
    /// Delete any group file and see each member's usage.
    ManageFiles,
    /// Upload a group file.
    UploadFile,
    /// Post in chat channels.
    PostInChat,
    /// Set one's nickname and picture in this community.
    SetCommunityProfile,
    /// Report a member or a message to the owner and admins.
    Report,
    /// Leave the community.
    Leave,
}

/// Something the viewer of the member list may do to a member.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberAction {
    /// Remove from the community.
    Remove,
    /// Ban.
    Ban,
    /// Mute for a while.
    Mute,
    /// Lift a mute.
    Unmute,
    /// Make an admin.
    MakeAdmin,
    /// Revoke the admin role.
    RevokeAdmin,
    /// Make the owner: only a member on the community's server.
    TransferTo,
}

/// A limit of a server that a join can run into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinLimit {
    /// Members of one community: it is full.
    Members,
    /// Communities one account is in at the same time.
    JoinedCommunities,
}

/// Where the current user is with a community.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommunityState {
    /// A member.
    Member,
    /// Invited. Also once an application was approved that this device could
    /// not accept on its own, for example because the account is in as many
    /// communities as its server allows:
    /// [`crate::api::communities::CommunitiesApi::join_community`] accepts
    /// the invitation, or says what is in the way.
    Invited,
    /// Applied, waiting for approval.
    Applied,
    /// Applied and turned down by the owner or an admin; may apply again.
    Rejected,
    /// Left on their own.
    Left,
    /// Joined, and right after that a server undid it, for a limit that
    /// neither the owner nor an admin has a hand in. The server of the
    /// community and that of the account each know their own limits, so
    /// between two servers a join can succeed first
    /// ([`crate::api::communities::CommunitiesApi::join_community`]). The
    /// user may try again later.
    JoinUndone {
        /// Which limit; `None` for one this version does not know.
        limit: Option<JoinLimit>,
        /// The most the server allows, if it said so.
        max: Option<u32>,
    },
    /// Removed; what the phone holds stays.
    Removed {
        /// Done by the server's operator, not by the owner or an admin.
        by_operator: bool,
    },
    /// Banned; what the phone holds stays.
    Banned {
        /// Done by the server's operator, not by the owner or an admin.
        by_operator: bool,
    },
    /// Dissolved; what the phone holds stays.
    Dissolved {
        /// When, milliseconds since the Unix epoch.
        at_ms: i64,
    },
}

/// Why a joined channel shows only the messages from joining on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SinceJoinedReason {
    /// The owner turned off history for new members (chat channels).
    HistoryOff,
    /// The member joined without an invitation, so without the keys of
    /// the earlier messages: the 24-hour fallback of chat channels.
    WithoutHistoryKeys,
}

/// How far back a joined channel shows messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryAccess {
    /// Everything the server keeps, and what the phone holds.
    Full,
    /// Only from joining on: the app does not fetch or show earlier
    /// messages; what the phone held already stays.
    SinceJoined {
        /// When the member joined, milliseconds since the Unix epoch.
        joined_at_ms: Option<i64>,
        /// Why.
        reason: SinceJoinedReason,
    },
}

/// What a channel of an encrypted community waits for before the member is
/// in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelWait {
    /// A chat channel: an admin's app invites the member with the earlier
    /// messages; at `fallback_at_ms` the member's app joins on its own
    /// instead, without them.
    Chat {
        /// When the member's app joins without the earlier messages,
        /// milliseconds since the Unix epoch.
        fallback_at_ms: i64,
    },
    /// Announcements or group files: waits for an admin's app, however long
    /// it takes.
    ForAdmin,
}

/// Where the current user is with a channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelAccess {
    /// In the channel.
    Joined {
        /// How much of the history it shows.
        history: HistoryAccess,
    },
    /// Invited; the app accepts invitations to listed channels on its own.
    Invited,
    /// Encrypted community: waiting for an admin's app to invite the member
    /// and hand over the earlier messages.
    Waiting {
        /// What for.
        wait: ChannelWait,
    },
    /// Not in the channel: left it, or the reconciler has not created it.
    NotJoined,
}

/// One channel of a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelView {
    /// The channel's stable key in the community.
    pub key: String,
    /// Its name.
    pub name: String,
    /// Its kind.
    pub kind: ChannelKind,
    /// Its position; the view lists the channels by it.
    pub order: u32,
    /// The channel's room once the reconciler has created it; opaque.
    pub room_id: Option<String>,
    /// Where the current user is with it.
    pub access: ChannelAccess,
    /// Unread messages.
    pub unread: u32,
}

/// Why a change of the community's settings did not take effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RejectReason {
    /// The change was malformed.
    InvalidFormat,
    /// The writer may not change this.
    InsufficientPower,
    /// A mute of the owner or an admin.
    InvalidMuteTarget,
    /// Over a limit of the server, for example the number of channels.
    LimitExceeded,
    /// A change the server does not take, for example back to open.
    UnsupportedChange,
    /// A reason this version does not know.
    Other,
}

/// Something else the view says about a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommunityHint {
    /// The community's server cannot be reached; members on other servers
    /// can still talk.
    ServerUnreachable,
    /// The community's server keeps chat channel messages this many days;
    /// other servers may drop them sooner.
    Retention {
        /// Days.
        days: u32,
    },
    /// Whether the channels are end-to-end encrypted.
    Encryption {
        /// Encrypted.
        encrypted: bool,
    },
    /// New members do not see chat channel messages from before they joined.
    HistoryOffForNewMembers,
    /// Everyone is muted; the owner and admins still post.
    MutedAll,
    /// The current user is muted.
    Muted {
        /// Until when, milliseconds since the Unix epoch.
        until_ms: i64,
    },
    /// For the owner and admins: members wait for channel invitations from
    /// an admin's app ([`Community::waiting`]).
    MembersWaiting {
        /// How many, also beyond the first 100 that the waiting list names.
        count: u32,
    },
    /// A change of the community's settings did not take effect.
    ChangeRejected {
        /// The event type that was written.
        event_type: String,
        /// Why.
        reason: RejectReason,
    },
    /// The service account, which creates every room of the community and
    /// never has a device, showed a device with encryption keys: someone
    /// logged in as it, or the server made the device up. The device gets
    /// no keys of the channels. The hint stays from the warning until the
    /// app closes; at every start the app sets the channels' key rules
    /// anew, and the warning comes again while the device is there.
    ServiceDevice,
}

/// What the app shows of one community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityView {
    /// The community; opaque, stable.
    pub community_id: String,
    /// The server it was created on, which it stays on.
    pub server_name: String,
    /// Its name.
    pub name: String,
    /// Its picture, an `mxc://` URI.
    pub avatar: Option<String>,
    /// Its description.
    pub description: Option<String>,
    /// Where the current user is with it.
    pub state: CommunityState,
    /// Since when, milliseconds since the Unix epoch: when the user
    /// applied, was invited, left, was turned down, removed or banned, when
    /// the join was undone, or when the community was dissolved. `None` for
    /// a member, and when the device does not know. While an application
    /// waits the app shows it and offers to withdraw or to apply again: that
    /// it was turned down reaches the applicant on a best-effort basis only.
    pub since_ms: Option<i64>,
    /// The reason given when the application was turned down or the user
    /// was removed or banned, if any; `None` in every other state.
    pub reason: Option<String>,
    /// The current user's role.
    pub role: CommunityRole,
    /// How people join; `None` until the settings are known.
    pub join_mode: Option<JoinMode>,
    /// The channels, by their order.
    pub channels: Vec<ChannelView>,
    /// Unread messages over the channels the user is in.
    pub unread: u32,
    /// What the user may do now; empty unless a member.
    pub actions: Vec<CommunityAction>,
    /// For the owner and admins: applications waiting for review.
    pub applications: u32,
    /// What else the view says.
    pub hints: Vec<CommunityHint>,
}

/// One entry of the member list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberEntry {
    /// An opaque handle of the member, for actions on it and for a private
    /// chat request through the list (`ChatTarget::Member`); stable while
    /// the app runs.
    pub handle: String,
    /// The account: only in the lists of the owner and admins.
    pub user_id: Option<String>,
    /// Whether this is the current user's own entry, which every viewer's
    /// list marks.
    pub is_me: bool,
    /// Invited and not joined yet: not a member, so the app offers no
    /// private chat with it. In an encrypted community it already gets the
    /// keys of the new messages of the channels it is invited to, which is
    /// why the list shows it to every member.
    pub invited: bool,
    /// The nickname in this community.
    pub display_name: Option<String>,
    /// The picture in this community, an `mxc://` URI, for fetching the
    /// picture only: its server part is the member's server, which the app
    /// does not show.
    pub avatar: Option<String>,
    /// The role.
    pub role: CommunityRole,
    /// Muted until, milliseconds since the Unix epoch.
    pub muted_until_ms: Option<i64>,
    /// What the viewer may do to this member; nothing on the viewer's own
    /// entry. To one who is invited, at most [`MemberAction::Remove`],
    /// which takes the invitation back, and [`MemberAction::Ban`].
    pub actions: Vec<MemberAction>,
}

/// A change to the member list; see the rules of lists in `crate::api`.
/// The list has the members without the service account: the owner first,
/// then the admins, then the members, each by nickname. After them come
/// those who are invited and have not joined yet, in the same order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MemberListDiff {
    /// The whole list; the first batch is this alone.
    Reset {
        /// Every member, in order.
        items: Vec<MemberEntry>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The new member.
        item: MemberEntry,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The member as it is now.
        item: MemberEntry,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// One application waiting for review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinApplication {
    /// The applicant's account: the owner and admins review by it.
    pub user_id: String,
    /// The nickname the applicant applied with.
    pub display_name: Option<String>,
    /// The answer to the join question. It went with the application
    /// unencrypted: the reviewers and the servers involved see it.
    pub answer: Option<String>,
    /// When the applicant applied, milliseconds since the Unix epoch.
    pub applied_at_ms: Option<i64>,
}

/// A change to the list of applications; see the rules of lists in
/// `crate::api`. The oldest application comes first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApplicationListDiff {
    /// The whole list; the first batch is this alone.
    Reset {
        /// Every application, in order.
        items: Vec<JoinApplication>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The new application.
        item: JoinApplication,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The application as it is now.
        item: JoinApplication,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// A member on the reconciler's waiting list of an encrypted community:
/// in the space, still without the invitations to some channels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitingMember {
    /// The member's account.
    pub user_id: String,
    /// The member's nickname in this community.
    pub display_name: Option<String>,
    /// When the member joined the space, milliseconds since the Unix epoch.
    pub since_ms: i64,
    /// Keys of the channels without an invitation yet, in the order the
    /// invitations go out.
    pub channels: Vec<String>,
    /// This device approved or completed the member and sends the rest on
    /// its own. For the others an admin decides
    /// ([`Community::complete_invites`]): another device started them, or
    /// the task was cancelled.
    pub continued_here: bool,
}

/// A change to the waiting list; see the rules of lists in `crate::api`.
/// The member who has waited longest comes first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitingListDiff {
    /// The whole list; the first batch is this alone.
    Reset {
        /// Every waiting member, in order.
        items: Vec<WaitingMember>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The new entry.
        item: WaitingMember,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The entry as it is now.
        item: WaitingMember,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// Where a batch of channel invitations stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteStop {
    /// The key of the channel whose invitation did not go out.
    pub channel: String,
    /// Why, for example the account's daily budget of system files.
    pub error: UsirError,
}

/// How the channel invitations of one member went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InviteBatch {
    /// The member's account.
    pub user_id: String,
    /// Keys of the channels invited, in order; none in an open community,
    /// whose members join the channels by themselves.
    pub invited: Vec<String>,
    /// Where the batch stopped, if it did not finish. The rest stay on the
    /// waiting list, and this device sends them on its own later, unless the
    /// member is no longer in the community (`USIR_CLIENT_NOT_FOUND`).
    pub stopped: Option<InviteStop>,
}

/// Invitations going out, started by [`Community::approve_application`] or
/// [`Community::complete_invites`]. They go out also without this object:
/// the app keeps it to show how far they are and to stop them. One such task
/// runs at a time; the next one starts when it ends, and gives no progress
/// before.
#[frb(opaque)]
pub struct InviteTask {
    task: TaskHandle,
    batches: Arc<Mutex<Vec<InviteBatch>>>,
}

impl InviteTask {
    /// How far it is: the latest progress first, then every update until
    /// the task ends, when the stream closes. Never fails. `done` and
    /// `total` count invitations, the one into the community included; what
    /// is not needed (any more) counts as done. `stage` is
    ///
    /// - `space`: inviting into the community itself;
    /// - `channels`: inviting into the channels, which hands over their
    ///   earlier messages;
    /// - `rate_limited`: waiting because the server asked to.
    pub fn progress(&self, sink: StreamSink<TaskProgress>) -> Result<(), UsirError> {
        self.task.progress(sink)
    }

    /// Asks it to stop. The invitation that is on its way finishes, nothing
    /// more goes out, and the task ends with `ErrorKind::Cancelled`. What
    /// went out stays, and this device does not send the rest on its own:
    /// the member it was at waits for an admin to decide
    /// ([`WaitingMember::continued_here`]). Before the invitation into the
    /// community went out, nothing has changed, and the application still
    /// waits.
    pub async fn cancel(&self) -> Result<(), UsirError> {
        self.task.cancel().await
    }

    /// Waits until it ends and gives how the invitations of each member
    /// went; an approval gives one.
    pub async fn wait(&self) -> Result<Vec<InviteBatch>, UsirError> {
        self.task.wait().await?;
        Ok(self
            .batches
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone())
    }
}

/// See the module documentation.
#[frb(opaque)]
pub struct Community {
    core: Arc<Core>,
}

impl Community {
    fn not_yet(&self) -> UsirError {
        let _ = &self.core;
        UsirError::unsupported("communities are not implemented yet")
    }

    /// The view: the current one first, then every change. Never fails.
    pub fn view(&self, sink: StreamSink<CommunityView>) -> Result<(), UsirError> {
        // Not reachable before the engine is wired in: no community opens.
        let _ = sink;
        Ok(())
    }

    /// The member list as the current user may see it: the whole list
    /// first, then every change. Never fails.
    pub fn members(&self, sink: StreamSink<Vec<MemberListDiff>>) -> Result<(), UsirError> {
        let _ = sink;
        Ok(())
    }

    /// The applications the current user may review: the whole list
    /// first, then every change. Never fails: empty unless the user is the
    /// owner or an admin of a community that asks for approval.
    pub fn applications(&self, sink: StreamSink<Vec<ApplicationListDiff>>) -> Result<(), UsirError> {
        let _ = sink;
        Ok(())
    }

    /// Approves an application: invites the applicant into the community
    /// and into every channel, announcements and group files first, each
    /// with the keys of its earlier messages: all of them in announcements
    /// and group files, those of the retention period in chat channels, none
    /// in chat channels while the owner has turned history off for new
    /// members. The applicant's app accepts on its own.
    ///
    /// Returns at once with the task, which can take minutes: an invitation
    /// into the community and into up to 30 channels, each of those with a
    /// bundle of keys to upload, and the server may ask to wait. It stops at
    /// the first error that waiting does not cure
    /// ([`InviteBatch::stopped`]), and this device sends the rest later on
    /// its own. For the owner and admins; for anyone else, and for an
    /// application that is not there (any more), the task ends with
    /// `M_FORBIDDEN` and `USIR_CLIENT_NOT_FOUND`. When the community is full
    /// it ends with `USIR_COMMUNITY_LIMIT_EXCEEDED`, and the application
    /// still waits.
    pub async fn approve_application(&self, user_id: String) -> Result<InviteTask, UsirError> {
        let _ = user_id;
        Err(self.not_yet())
    }

    /// Turns an application down, with `reason` for the applicant, who
    /// may apply again. For the owner and admins; an application that is
    /// not there (any more) fails with `USIR_CLIENT_NOT_FOUND`.
    pub async fn reject_application(&self, user_id: String, reason: Option<String>) -> Result<(), UsirError> {
        let _ = (user_id, reason);
        Err(self.not_yet())
    }

    /// The reconciler's waiting list as the current user may see it, the
    /// longest waiting first, without the user: the whole list first, then
    /// every change. Never fails: empty unless the user is the owner or an
    /// admin of an encrypted community. At most the first 100 members
    /// waiting; [`CommunityHint::MembersWaiting`] counts them all.
    pub fn waiting(&self, sink: StreamSink<Vec<WaitingListDiff>>) -> Result<(), UsirError> {
        let _ = sink;
        Ok(())
    }

    /// Sends the channel invitations that the members `user_ids` of the
    /// waiting list still wait for, with the earlier messages as
    /// [`Self::approve_application`] hands them over. Only when an admin
    /// asks for it in the app, member by member: the app never calls this
    /// on its own. The waiting list comes from the server, and an account
    /// that the operator of the community's server let in, in the owner's
    /// name or not, would otherwise get the earlier messages of every
    /// channel from any admin's phone. What this device approved or
    /// completed it goes on with by itself
    /// ([`WaitingMember::continued_here`]).
    ///
    /// Returns at once with the task. Members not on the list, the user, and
    /// invitations that went out meanwhile are left out, so calling it again
    /// sends nothing twice. It stops after the first member whose batch
    /// stopped for a reason that would stop every later one too: no network,
    /// rate limits not waited out, or a spent budget of system files
    /// (`M_TOO_LARGE`); after any other stop it goes on with the next
    /// member. For the owner and admins; for anyone else the task ends with
    /// `M_FORBIDDEN`.
    pub async fn complete_invites(&self, user_ids: Vec<String>) -> Result<InviteTask, UsirError> {
        let _ = user_ids;
        Err(self.not_yet())
    }

    /// The conversation of a channel, by its key. Fails with
    /// `USIR_CLIENT_NOT_FOUND` for a channel the reconciler has not
    /// created. A channel the user is not in, or not yet, opens too: its
    /// conversation shows what the phone holds, which may be nothing.
    pub async fn open_channel(&self, key: String) -> Result<Conversation, UsirError> {
        let _ = key;
        Err(self.not_yet())
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use usir_types::ErrorKind;

    use super::*;
    use crate::task::cancelled_error;

    #[test]
    fn an_invite_task_gives_the_batches_or_why_it_ended() {
        let batch = InviteBatch {
            user_id: "@bob:hs2.usir.test".into(),
            invited: vec!["announcements".into()],
            stopped: None,
        };
        let (task, reporter) = TaskHandle::start();
        let invites = InviteTask {
            task,
            batches: Arc::default(),
        };
        invites.batches.lock().unwrap().push(batch.clone());
        reporter.finish(Ok(()));
        // Waiting again gives the same.
        for _ in 0..2 {
            assert_eq!(block_on(invites.wait()).unwrap(), vec![batch.clone()]);
        }

        let (task, reporter) = TaskHandle::start();
        let invites = InviteTask {
            task,
            batches: Arc::default(),
        };
        block_on(invites.cancel()).unwrap();
        assert!(reporter.is_cancelled());
        reporter.finish(Err(cancelled_error()));
        assert_eq!(block_on(invites.wait()).unwrap_err().kind, ErrorKind::Cancelled);
    }
}
