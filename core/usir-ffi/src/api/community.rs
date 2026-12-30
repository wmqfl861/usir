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
//! the view, the member list, reviewing applications, inviting accounts,
//! completing the channel invitations of the reconciler's waiting list,
//! managing the community and the user's nickname in it; and each channel's
//! conversation, with which the community shares its notifications. The
//! group files, the pinned announcements, the reports and the pictures of
//! the community and of the user in it are here so that the app can draw
//! them.
//!
//! The member list gives every member an opaque handle and shows account
//! IDs only to the owner and admins, so that the list does not hand out
//! what a private chat request by account ID needs: a request through the
//! list names the handle (`ChatTarget::Member`). The owner and admins
//! review applications and the waiting list by account, and manage members
//! by account.
//!
//! # Managing a community
//!
//! The view and the member list say what the user may do now
//! ([`CommunityView::actions`], [`MemberEntry::actions`]): the app offers
//! nothing else. A call that is not among them fails with `M_FORBIDDEN` and
//! changes nothing, and the servers refuse it as well.
//!
//! A change ([`Community::change`]) is in effect once the community's
//! server has checked it and applied it to every channel. The call waits
//! for that; the view and the lists then bring the new state. What a server
//! does not take fails with why, and nothing has changed:
//!
//! - `USIR_CLIENT_INVALID_INPUT`: a text or list out of the bounds that
//!   [`CommunityChange`] gives;
//! - `USIR_CLIENT_NOT_FOUND`: the member or channel is not there (any
//!   more);
//! - `USIR_COMMUNITY_LIMIT_EXCEEDED`: over a limit of the community's
//!   server, such as the number of channels or the range of retention days;
//! - `USIR_COMMUNITY_UNSUPPORTED_CHANGE`: for example an encrypted
//!   community becoming open, or a new owner on another server;
//! - `USIR_COMMUNITY_INVALID_MUTE_TARGET`: the member is an admin or the
//!   owner by now;
//! - `USIR_COMMUNITY_INVALID_STATE`: anything else a server refused.
//!
//! # While a community is being closed
//!
//! The operator of a community's server can close it. First it is frozen for
//! some days, in which the operator can take that back, and then it is
//! dissolved, at [`CommunityView::dissolves_at_ms`] or a few minutes later.
//! In those days the members read on, delete messages of their own, report
//! and leave, and the owner can dissolve it at once. Nobody does anything
//! else, the owner and the admins included: the actions do not have it, no
//! channel takes a message, and the lists of applications, of those who wait
//! and of the banned are empty. The channel invitations that have not gone
//! out yet wait. Taken back, everything is as it was.
//!
//! Why is between the operator and the owner: only the owner gets to know it
//! from the app ([`Community::closing`]), which also says how to appeal.
//!
//! Nobody joins or applies in those days
//! ([`crate::api::communities::CommunityPreview`]), but somebody who was
//! invited before can still come in.
//!
//! The notices of [`crate::api::app::UsirApp`] about a community,
//! `NoticeKind::JoinRequest`, `NoticeKind::Report` and
//! `NoticeKind::ReportUnanswered`, have its `community_id` as their
//! `subject_id`.
//!
//! # Pictures
//!
//! The community's picture ([`CommunityChange::Picture`]) and the user's own
//! in it ([`Community::set_avatar`]) come from an image file, which the app
//! has cut to a square; its path is as in [`crate::api::backup`]. The core
//! library scales the picture down, drops everything else that the file
//! says, such as where it was taken, and uploads it. Neither is encrypted:
//! whoever sees the community sees them.
//! Both count towards the community's file space ([`FileSpace`]). Besides
//! the errors above they fail with `USIR_COMMUNITY_PICTURE_UNSUPPORTED`
//! (`InvalidInput`) for a file that the core library cannot read as a
//! picture, and with `USIR_MEDIA_QUOTA_EXCEEDED` when there is no room.
//!
//! # Group files and pinned announcements
//!
//! Both are messages in a channel of their own ([`ChannelKind::Files`] and
//! [`ChannelKind::Announcement`]), which [`Community::group_files`] and
//! [`Community::pinned_announcements`] pick out. What one of them answers
//! shows only in the channel: here [`MessageView::quote`] is `None`.
//! Everything else goes through the conversation of that channel
//! ([`Community::open_channel`]), by their message ID. Sending a file there
//! uploads it (`NewContent::File`); the conversation brings a file to the
//! phone, writes it out for another app, sends it on, and takes it back or
//! deletes it, whatever [`MessageView::actions`] has. An announcement alerts
//! everyone when it mentions them (`MentionTarget::Everyone`).
//!
//! When there is no room for a file, sending it ends in
//! `SendState::Failed` with `USIR_MEDIA_QUOTA_EXCEEDED`. Its parameters say
//! what is used up: `scope` is `community`, `member` (what one member may
//! take in this community) or `account` (all files of the account), and
//! `limit_bytes` is how much there is. `USIR_MEDIA_TOO_LARGE` is a file over
//! the size that the server takes (`Conversation::file_route` tells before).
//!
//! # Reports to the owner and admins
//!
//! A member reports another one, or one message of theirs, to the owner and
//! the admins ([`Community::report`]). The app first shows who will get it
//! ([`Community::report_recipients`]) and says that they see who reports.
//! Whoever is reported is not among them, not even as the owner. Where
//! nobody is left, or the community itself is the trouble, the operators of
//! servers take a report ([`crate::api::reports::ReportsApi`]).
//!
//! The report goes from phone to phone, end-to-end encrypted: no server can
//! read it. It names the message and has nothing of it, because the
//! recipients see the channels themselves. The phone first makes sure who
//! each of them is, as under "Who gets the earlier messages" below, also in
//! an open community, and sends nothing to somebody it cannot be sure of
//! (`ReportDelivery::HeldBack`); the others get it all the same.
//!
//! The phone sends it again after an hour, after six and then every day, to
//! everyone whom it is for, so that it also reaches somebody who changed
//! phones in between. It stops once the app of one of them has confirmed
//! that it has the report, and after a week.
//!
//! The owner and the admins find the reports in
//! [`Community::received_reports`], each on their own phone: that one of
//! them has dealt with it does not show with the others. A report goes off
//! the list 30 days after it was dealt with, and all of them do once the
//! user is neither the owner nor an admin any more.
//!
//! Errors besides those of every module (`USIR_CLIENT_*`): `M_FORBIDDEN`
//! (`Forbidden`) when the account may not do this in the community, by its
//! role, the join mode or because the community was dissolved. The
//! server's codes pass through.
//!
//! The functions with a stream never fail. Their streams end only when the
//! core library closes, and that of [`Community::view`] also when the
//! community goes off the list; nothing comes after the end, and what the
//! app shows stays as it is.
//!
//! Approving an application, inviting an account and completing invitations
//! can take minutes. They return an [`InviteTask`] at once, a task of
//! `crate::api::task` with a result.
//!
//! # Who gets the earlier messages
//!
//! In an encrypted community those three hand over the keys of earlier
//! messages. So that no server can put itself in the place of an account
//! and get them, the core library first checks the account's encryption
//! identity, as for a private chat, and sends the account nothing unless it
//! passes. An approval or an invitation then ends with one of these codes;
//! the application still waits. Completing gives the code with the member
//! ([`InviteBatch::stopped`]) and goes on with the next one.
//!
//! - `USIR_COMMUNITY_IDENTITY_CHANGED` (`Conflict`): the identity is another
//!   one than this device knows from a private chat or an earlier
//!   invitation. Most often the person reset it; it could be somebody else.
//!   The app says so, advises to ask them in person or by phone, and once the
//!   user goes ahead calls [`Community::confirm_identity`] and then the same
//!   function again.
//! - `USIR_COMMUNITY_IDENTITY_NO_RECORD` (`Conflict`): there is a private
//!   chat with the account, but this device has lost who it was with, for
//!   example after a restore. Nothing says that the identity changed, only
//!   that this device cannot tell. The app says that, and goes on as with
//!   `_CHANGED`.
//! - `USIR_COMMUNITY_IDENTITY_NOT_SET_UP` (`Conflict`): the account has none
//!   yet. Its app sets one up when the person logs in.
//! - `USIR_COMMUNITY_IDENTITY_UPDATING` (`Unavailable`): a key identity that
//!   seems to be renewing it. Try again a minute later.
//! - `USIR_COMMUNITY_IDENTITY_UNPROVEN` (`Conflict`): a key identity whose
//!   app has not published yet that the encryption identity is its own. It
//!   does so on its own when it is online; or the user meets the person and
//!   scans their QR code.
//! - `USIR_COMMUNITY_IDENTITY_WARNING` (`Conflict`): a key identity whose
//!   encryption identity fails the check. Somebody may be posing as it, and
//!   there is nothing to confirm: only meeting them and scanning their QR
//!   code ends it.
//!
//! When the check needs a server that does not answer, they end with
//! `USIR_CLIENT_NETWORK` or another retryable error. A regular account that
//! this device does not know passes: the servers alone say who it is, which
//! the privacy notes say. In an open community nothing is checked, because
//! nothing is handed over.

use std::fmt;
use std::sync::{Arc, OnceLock};

use flutter_rust_bridge::frb;
use futures::stream::BoxStream;
use usir_community::{Sent, Update};
use usir_core::online::InUse;
use usir_types::{CommunityRef, RoomId, ServerApi, UserId, UsirError};

use crate::api::conversation::{Conversation, MessageView, MuteState};
use crate::api::reports::{ReceivedReportListDiff, ReportPerson, ReportReason, ReportTarget, SentReport};
use crate::api::task::{TaskHandle, TaskProgress};
use crate::communities::{self, Batches, GroupFiles, Told, reports};
use crate::conversation::Channel;
use crate::core::{Core, Working};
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

/// Who may upload group files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileUploaders {
    /// The owner and admins.
    Admins,
    /// Every member.
    Members,
}

/// Something the current user may do in a community. The view lists those
/// the role allows now; some of them are not functions of C1 yet.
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
    /// Change who may upload group files.
    ChangeFileUploaders,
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
    /// See who is banned, and lift bans ([`Community::banned`]).
    ManageBans,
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
    /// Set one's nickname and picture in this community
    /// ([`Community::set_nickname`], [`Community::set_avatar`]).
    SetCommunityProfile,
    /// Report a member or a message to the owner and admins
    /// ([`Community::report`]).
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

/// Which server does not deal with which: a decision of an operator, who
/// blocked a server or a community, or does not interoperate with servers of
/// other software.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommunityBlock {
    /// The user's own server blocks this community.
    CommunityHere,
    /// The user's own server does not deal with the community's.
    ServerHere,
    /// The community's server does not deal with the user's own.
    ServerThere,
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
    /// Left on their own, or withdrew the application. Also once an
    /// invitation to come back ended.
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
    /// Out, because one of the two servers does not deal with the community
    /// or with the other server (any more). Nobody in the community removed
    /// the user; what the phone holds stays. Joining again fails with the
    /// same reason until the operator changes that.
    Blocked {
        /// Whose decision, and what about.
        block: CommunityBlock,
    },
    /// Dissolved; what the phone holds stays.
    Dissolved {
        /// When, milliseconds since the Unix epoch; `None` if the phone was
        /// off for so long that the servers had deleted the community when
        /// it came on again.
        at_ms: Option<i64>,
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

/// A part of a community that the owner or an admin changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommunityPart {
    /// The settings: how people join, how long messages are kept, whether
    /// new members see earlier ones, who uploads files, and who the owner
    /// is.
    Settings,
    /// The list of admins.
    Admins,
    /// The list of channels.
    Channels,
    /// The mute of a member.
    Mute,
    /// The mute of everyone.
    MuteAll,
    /// What it says in the directory.
    Listing,
    /// The join question.
    JoinQuestion,
    /// Its dissolution.
    Dissolution,
}

/// Something else the view says about a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommunityHint {
    /// The community's server cannot be reached; members on other servers
    /// can still talk. The phone finds out while the community is open
    /// ([`crate::api::communities::CommunitiesApi::open_community`]).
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
    /// A change of this device did not take effect, and
    /// [`Community::change`] had given up waiting for it before
    /// ([`ChangeEffect::Unconfirmed`]). It goes with the next change of the
    /// same part.
    ChangeRejected {
        /// What the change was about.
        about: CommunityPart,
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
    /// Somebody is in an encrypted channel without being in the community,
    /// since ten minutes or more: the server has not taken them out of it
    /// after they left, or let them in there. The list of members does not
    /// have them, and they get no keys, so they cannot read what the members
    /// write. It is about the channels that the user is in, and goes when
    /// nobody like that is there any more.
    Outsiders {
        /// Their accounts, for the owner and admins; empty for the others,
        /// who see no account IDs.
        user_ids: Vec<String>,
    },
}

/// What a community says of itself in the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryListing {
    /// Whether it is in the directory. Once it is taken out, the rest stays
    /// for the next time.
    pub listed: bool,
    /// The key of its interest category
    /// ([`crate::api::directory::DirectoryCategory::key`]).
    pub category: Option<String>,
    /// Its tags.
    pub tags: Vec<String>,
    /// Its language, a BCP 47 tag.
    pub lang: Option<String>,
}

/// What the operator of its server tells the owner of a community that they
/// are closing ([`Community::closing`]).
#[derive(Clone, PartialEq, Eq)]
pub struct CommunityClosing {
    /// Since when, milliseconds since the Unix epoch.
    pub since_ms: i64,
    /// Which rule the community broke, as the operator says; `None` when
    /// they named none.
    pub reason: Option<ReportReason>,
    /// What the operator wrote to the owner; `None` when they wrote nothing.
    /// To be shown like `AccountSuspension::message`.
    pub message: Option<String>,
}

// By hand, so that no log shows the message.
impl fmt::Debug for CommunityClosing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommunityClosing").finish_non_exhaustive()
    }
}

/// What the directory makes of a community that is listed, or was
/// ([`Community::listing_status`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListingStatus {
    /// Where the listing stands.
    pub state: ListingState,
    /// Since when: with [`ListingState::Waiting`] and
    /// [`ListingState::NoAnswer`] the time of the change that the directory
    /// has not answered yet, and else that of the first of its answers in a
    /// row that said so. `None` when the server does not say, as with
    /// [`ListingState::NotListed`].
    pub since_ms: Option<i64>,
    /// When the directory last answered about the community; `None` before
    /// it did for the first time.
    pub answered_at_ms: Option<i64>,
    /// What the directory's operators tell the owner, only with
    /// [`ListingRefusal::CommunityRemoved`]. `None` while the server does not
    /// know it, also because the server or the directory is too old.
    pub removal: Option<ListingRemoval>,
    /// The host name of the directory: whoever runs it decides about the
    /// listing. `None` when the server is too old to say.
    pub directory: Option<String>,
}

/// What the directory's operators tell the owner of a community that they
/// removed from it ([`ListingStatus::removal`]).
#[derive(Clone, PartialEq, Eq)]
pub struct ListingRemoval {
    /// When they did, milliseconds since the Unix epoch.
    pub removed_at_ms: i64,
    /// Which rule the community broke, as they say; `None` when they named
    /// none.
    pub reason: Option<ReportReason>,
    /// What they wrote to the owner; `None` when they wrote nothing. To be
    /// shown like `AccountSuspension::message`.
    pub message: Option<String>,
}

// By hand, so that no log shows the message.
impl fmt::Debug for ListingRemoval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ListingRemoval").finish_non_exhaustive()
    }
}

/// Where the listing of a community stands with the directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListingState {
    /// It is not listed, and the directory knows.
    NotListed,
    /// The community's server is about to tell the directory of the last
    /// change, which takes seconds, or the directory has not fetched it yet.
    Waiting,
    /// The directory could not be reached. The server tries again by itself.
    NoAnswer,
    /// The directory has the listing. That does not mean that people find
    /// the community: the directory's operators may look at it first, which
    /// the directory does not say. The app promises nothing.
    Taken,
    /// The directory could not get the listing from the community's server.
    /// Both try again by themselves.
    Unreachable,
    /// The directory does not take the community. The server submits it again
    /// every day.
    Refused {
        /// Why.
        reason: ListingRefusal,
    },
}

/// Why the directory does not take a community.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListingRefusal {
    /// The directory's operators removed this community.
    CommunityRemoved,
    /// They take no community of its server.
    ServerRefused,
    /// Nobody can ask to join it ([`JoinMode::Invite`]).
    InviteOnly,
    /// Something that the owner cannot change, such as how the server is set
    /// up: its operator sees more. Also what this version does not know.
    Other,
}

/// The settings of a community as they are in effect, for the page on which
/// the owner changes them ([`Community::change`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunitySettings {
    /// How many days the community's server keeps chat channel messages.
    pub retention_days: u32,
    /// Whether new members see chat channel messages from before they
    /// joined.
    pub history_visible: bool,
    /// Who may upload group files.
    pub file_uploaders: FileUploaders,
    /// The question applicants answer; `None` without one. It stays while
    /// people join in another way.
    pub join_question: Option<String>,
    /// The directory; `None` for a community that never was in it.
    pub listing: Option<DirectoryListing>,
}

/// Who invited the current user to a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityInviter {
    /// An opaque handle of the account, which the app does not show: for
    /// blocking it, with
    /// [`crate::api::chats::ChatTarget::Member`] and
    /// [`crate::api::chats::ChatsApi::block_account`]. It goes with the
    /// invitation, so the app blocks first and declines then.
    pub handle: String,
    /// The name the account gives itself, which can be anybody's; `None` if
    /// none came with the invitation.
    pub display_name: Option<String>,
}

/// What the app shows of one community.
///
/// Of a community that the user is invited to or applied to, and was never
/// in, the server name, the name, the picture, the description and the
/// settings are what came along with that. Nobody signed it: the servers it
/// passed through, among them that of whoever sent the invitation, can have
/// made it up. The app says so where the user decides about an invitation,
/// and gets no picture with one: the server that has it would learn that
/// somebody looks at it. Once the user is in, the community itself says
/// what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommunityView {
    /// The community; opaque, stable.
    pub community_id: String,
    /// The server it was created on, which it stays on.
    pub server_name: String,
    /// Its name.
    pub name: String,
    /// Its picture, an `mxc://` URI; `None` without one, and for a community
    /// that the user is invited to and was never in.
    pub avatar: Option<String>,
    /// Its description.
    pub description: Option<String>,
    /// The link by which others find the community and join or apply, to
    /// copy and as a QR code. Every member may pass it on. `None` unless the
    /// user is a member.
    pub link: Option<String>,
    /// Where the current user is with it.
    pub state: CommunityState,
    /// Who sent the invitation; `None` unless the user is invited, and if
    /// the device does not know. An invitation of an account that the user
    /// blocked does not show.
    pub invited_by: Option<CommunityInviter>,
    /// Since when, milliseconds since the Unix epoch: when the user
    /// applied, was invited, left, was turned down, removed or banned, when
    /// a server let them join no longer, or when the community was
    /// dissolved. `None` for
    /// a member, and when the device does not know. While an application
    /// waits the app shows it and offers to withdraw or to apply again: that
    /// it was turned down reaches the applicant on a best-effort basis only.
    pub since_ms: Option<i64>,
    /// The reason given when the application was turned down or the user
    /// was removed or banned, if any; `None` in every other state.
    pub reason: Option<String>,
    /// For a member: when the community will be dissolved, milliseconds
    /// since the Unix epoch, while the operator of its server is closing it.
    /// The app says so in the community and in its channels; see "While a
    /// community is being closed" above.
    pub dissolves_at_ms: Option<i64>,
    /// The current user's role.
    pub role: CommunityRole,
    /// The nickname the current user set for this community, which its
    /// members see instead of the name in the user's global profile; `None`
    /// without one, and until the device knows.
    pub nickname: Option<String>,
    /// The picture the current user set for this community, an `mxc://` URI,
    /// which its members see instead of the one in the user's global
    /// profile; `None` without one, and until the device knows.
    pub own_avatar: Option<String>,
    /// How people join; `None` until the settings are known.
    pub join_mode: Option<JoinMode>,
    /// The other settings; `None` until they are known.
    pub settings: Option<CommunitySettings>,
    /// The channels, by their order.
    pub channels: Vec<ChannelView>,
    /// Unread messages over the channels the user is in.
    pub unread: u32,
    /// The notifications of the community, all its channels together; `None`
    /// for somebody who is not a member, and until the device knows.
    pub mute: Option<MuteState>,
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
    /// unencrypted: who sees it is with
    /// [`crate::api::communities::CommunitiesApi::apply_to_community`].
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
    /// This device approved, invited or completed the member and sends the
    /// rest on its own. For the others an admin decides
    /// ([`Community::complete_invites`]): another device started them, the
    /// task was cancelled, or their encryption identity changed.
    pub continued_here: bool,
    /// This device stopped because the member's encryption identity is
    /// another one by now, and sends nothing more on its own. The app warns
    /// the admin; completing the member then ends with
    /// `USIR_COMMUNITY_IDENTITY_CHANGED` until the admin confirms
    /// ([`Community::confirm_identity`]).
    pub identity_changed: bool,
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

/// A change that the owner or an admin makes to a community
/// ([`Community::change`]). Texts count in characters, without the white
/// space around them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommunityChange {
    /// The name.
    Name {
        /// 1 to 64 characters.
        name: String,
    },
    /// The description.
    Description {
        /// At most 1000 characters; `None` takes it away.
        description: Option<String>,
    },
    /// The picture; see "Pictures" in the module documentation.
    Picture {
        /// The image file; `None` takes the picture away.
        path: Option<String>,
    },
    /// How people join. From [`JoinMode::Open`] to another every channel
    /// becomes end-to-end encrypted, and there is no way back to open, which
    /// the app says before it asks for this. For invited people only: also
    /// takes the community out of the directory.
    JoinMode {
        /// How people join from then on.
        join_mode: JoinMode,
    },
    /// How long the community's server keeps chat channel messages.
    Retention {
        /// Days, within the range that server allows.
        days: u32,
    },
    /// Whether new members see chat channel messages from before they
    /// joined. They see announcements and group files either way.
    HistoryVisible {
        /// Whether they do.
        visible: bool,
    },
    /// Who may upload group files.
    FileUploaders {
        /// Who may from then on.
        uploaders: FileUploaders,
    },
    /// A new chat channel after the others. Every member's app joins it.
    AddChannel {
        /// Its name, 1 to 64 characters.
        name: String,
    },
    /// Another name for a channel of any kind.
    RenameChannel {
        /// The channel's key.
        key: String,
        /// The new name, 1 to 64 characters.
        name: String,
    },
    /// Another place for a channel in the list.
    MoveChannel {
        /// The channel's key.
        key: String,
        /// Its position in [`CommunityView::channels`] afterwards; beyond
        /// the end: the last.
        position: u32,
    },
    /// Deletes a chat channel with its messages on the community's server,
    /// for good. The announcements and the group files stay.
    RemoveChannel {
        /// The channel's key.
        key: String,
    },
    /// Makes a member an admin ([`MemberAction::MakeAdmin`]).
    MakeAdmin {
        /// The member's account.
        user_id: String,
    },
    /// Makes an admin an ordinary member again
    /// ([`MemberAction::RevokeAdmin`]).
    RevokeAdmin {
        /// The admin's account.
        user_id: String,
    },
    /// Hands the community to a member ([`MemberAction::TransferTo`]). The
    /// user is an ordinary member from then on.
    TransferTo {
        /// The new owner's account.
        user_id: String,
    },
    /// Mutes a member in every channel ([`MemberAction::Mute`]).
    Mute {
        /// The member's account.
        user_id: String,
        /// When the mute ends, milliseconds since the Unix epoch.
        until_ms: i64,
    },
    /// Lifts a mute ([`MemberAction::Unmute`]).
    Unmute {
        /// The member's account.
        user_id: String,
    },
    /// Mutes everyone but the owner and admins, or lifts that.
    MuteAll {
        /// Whether everyone is muted from then on.
        muted: bool,
    },
    /// Puts the community into the directory, or changes what it says
    /// there. Not for a community that only invited people join.
    List {
        /// The key of an interest category
        /// ([`crate::api::directory::DirectoryApi::categories`]).
        category: String,
        /// 1 to 5 different tags of 1 to 32 characters each.
        tags: Vec<String>,
        /// The language, a BCP 47 tag such as `zh-Hans`.
        lang: String,
    },
    /// Takes the community out of the directory.
    Unlist,
    /// The question applicants answer.
    JoinQuestion {
        /// 1 to 500 characters; `None`: no question.
        question: Option<String>,
    },
    /// Dissolves the community, for good: the server takes everyone out and
    /// deletes the channels. What the members' phones hold stays.
    Dissolve,
}

/// Whether a change took effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeEffect {
    /// The community's server applied it, or the community was that way
    /// already.
    Applied,
    /// Sent, and not confirmed yet: the community's server is slow or cannot
    /// be reached. The app says so. The view brings the change once it is in
    /// effect, or [`CommunityHint::ChangeRejected`]. The same call again
    /// waits for the same change.
    Unconfirmed,
}

/// One account that is banned from a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannedAccount {
    /// The account.
    pub user_id: String,
    /// Its last nickname in this community, if this device knows it.
    pub display_name: Option<String>,
    /// When it was banned, milliseconds since the Unix epoch.
    pub banned_at_ms: Option<i64>,
    /// The reason given.
    pub reason: Option<String>,
    /// The account of the owner or admin who did it; `None`: the operator
    /// of the community's server.
    pub banned_by: Option<String>,
}

/// A change to the list of banned accounts; see the rules of lists in
/// `crate::api`. The latest ban comes first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BannedListDiff {
    /// The whole list; the first batch is this alone.
    Reset {
        /// Every banned account, in order.
        items: Vec<BannedAccount>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The account now banned.
        item: BannedAccount,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The entry as it is now.
        item: BannedAccount,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// A change to the list of group files; see the rules of lists in
/// `crate::api`. The latest file comes first.
///
/// An item is the message that brought the file: who sent it and when, the
/// file's name and size and whether it is on this phone, how far it is if
/// the user is uploading it, and what the user may do with it. A file that
/// was taken back or deleted goes off the list.
///
/// The content is a file, an image or a voice message. It can also be one
/// that this phone cannot read (`MessageContent::Unreadable`) or that nobody
/// vouches for (`MessageContent::Unvouched`): the app shows a line that says
/// so and offers nothing to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupFileListDiff {
    /// The whole list; the first batch is this alone.
    Reset {
        /// Every file, in order.
        items: Vec<MessageView>,
    },
    /// `item` goes in at position `index`.
    Insert {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The new file.
        item: MessageView,
    },
    /// The item at position `index` becomes `item`.
    Update {
        /// Position in the list as it is after the changes before this one.
        index: u32,
        /// The file as it is now.
        item: MessageView,
    },
    /// The item at position `index` goes away.
    Remove {
        /// Position in the list as it is after the changes before this one.
        index: u32,
    },
}

/// What the app shows of the group files besides the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupFilesState {
    /// Whether all of them are in the list.
    pub older: OlderFiles,
    /// The file space of the community on the server of the user's account.
    /// `None` until that server has said.
    pub space: Option<FileSpace>,
}

/// Whether the list of group files goes back to the first one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OlderFiles {
    /// It does.
    Complete,
    /// Older files are on their way. The core library fetches all there are
    /// without being asked: after the user joined, and after the phone was
    /// off for long.
    Loading,
    /// They did not come. The core library tries again once the phone is
    /// online, and whenever the app listens to the list anew.
    Failed {
        /// Why.
        error: UsirError,
    },
}

/// The space that a community has for files on one server.
///
/// Each server counts what its own accounts upload: the group files, the
/// files of announcements, and the images, voice messages and files of the
/// chat channels until they expire. Members with an account on another
/// server upload to that one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSpace {
    /// How much is taken, in bytes.
    pub used_bytes: u64,
    /// How much there is, in bytes. The operator can lower it below what is
    /// taken; then nothing goes in until enough was deleted.
    pub limit_bytes: u64,
}

/// How much of a [`FileSpace`] the files of one member take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberFileUsage {
    /// The member's handle, as in [`MemberEntry::handle`]; also of somebody
    /// who is no longer in the community.
    pub handle: String,
    /// The account, which the owner and admins see.
    pub user_id: String,
    /// The nickname in this community, if this phone knows it.
    pub display_name: Option<String>,
    /// How much the files take, in bytes.
    pub used_bytes: u64,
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
    /// member is no longer in the community (`USIR_CLIENT_NOT_FOUND`) or the
    /// check of who they are kept it from sending them (see "Who gets the
    /// earlier messages" above): then an admin decides again.
    pub stopped: Option<InviteStop>,
}

/// Invitations going out, started by [`Community::approve_application`],
/// [`Community::invite`] or [`Community::complete_invites`]. They go out also
/// without this object:
/// the app keeps it to show how far they are and to stop them. One such task
/// runs at a time; the next one starts when it ends, and gives no progress
/// before.
#[frb(opaque)]
pub struct InviteTask {
    task: TaskHandle,
    batches: Batches,
}

impl InviteTask {
    /// Starts `work`, which invites members and gives how that went for each.
    fn start<F>(core: &Core, work: impl FnOnce(InUse, Arc<Told>) -> F + Send + 'static) -> Self
    where
        F: Future<Output = Result<Vec<(UserId, Sent)>, UsirError>> + Send + 'static,
    {
        let (task, batches) = communities::invites(core, work);
        Self { task, batches }
    }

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
    /// went; an approval or an invitation gives one.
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
    community: CommunityRef,
    /// As it was when the app opened it.
    opened: CommunityView,
    /// Once the app wants to see them.
    files: OnceLock<GroupFiles>,
    _asking_its_server: Working,
}

impl Community {
    /// Opens `community`, which has to be in the list.
    pub(crate) async fn open(core: Arc<Core>, community: CommunityRef) -> Result<Self, UsirError> {
        let opened = communities::known(&core, &community).await;
        let opened = opened.ok_or_else(|| UsirError::not_found("not a community of this account"))?;
        let asking = core.runtime.spawn(communities::watch_server(&core, &community));
        Ok(Self {
            _asking_its_server: Working(asking.abort_handle()),
            core,
            community,
            opened,
            files: OnceLock::new(),
        })
    }

    fn space(&self) -> RoomId {
        self.community.space_id.clone()
    }

    fn files(&self) -> &GroupFiles {
        let open = || GroupFiles::open(&self.core, &self.community);
        self.files.get_or_init(open)
    }

    /// The view: the current one first, then every change. Never fails. A
    /// community that goes off the list shows as left, and nothing follows.
    pub fn view(&self, sink: StreamSink<CommunityView>) -> Result<(), UsirError> {
        self.core.forward(self.shown(), sink);
        Ok(())
    }

    /// What [`Self::view`] gives.
    pub(crate) fn shown(&self) -> BoxStream<'static, CommunityView> {
        communities::view(&self.core, &self.community, self.opened.clone())
    }

    /// The member list as the current user may see it: the whole list
    /// first, then every change. Never fails.
    pub fn members(&self, sink: StreamSink<Vec<MemberListDiff>>) -> Result<(), UsirError> {
        self.core
            .forward(communities::members(&self.core, &self.community), sink);
        Ok(())
    }

    /// The applications the current user may review: the whole list
    /// first, then every change. Never fails: empty unless the user is the
    /// owner or an admin of a community that asks for approval.
    pub fn applications(&self, sink: StreamSink<Vec<ApplicationListDiff>>) -> Result<(), UsirError> {
        self.core
            .forward(communities::applications(&self.core, &self.community), sink);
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
    /// it ends with `USIR_COMMUNITY_LIMIT_EXCEEDED`, and when the check of
    /// who the applicant is does not pass, with one of the codes under "Who
    /// gets the earlier messages" above; the application then still waits.
    pub async fn approve_application(&self, user_id: String) -> Result<InviteTask, UsirError> {
        let (space, user) = (self.space(), UserId::new(user_id));
        Ok(InviteTask::start(&self.core, |engine, app| async move {
            let sent = engine.approve(&space, &user, &*app).await?;
            Ok(vec![(user, sent)])
        }))
    }

    /// Invites an account, from the user's link or QR code
    /// (`LinkTarget::User`), into the community; an encrypted one also into
    /// every channel, with the earlier messages as
    /// [`Self::approve_application`] hands them over. The person decides:
    /// their app shows the invitation ([`CommunityState::Invited`]), and once
    /// they accept it goes into the channels on its own. An application of
    /// the account that waits counts as approved with it.
    ///
    /// Returns at once with the task. For the owner and admins
    /// ([`CommunityAction::Invite`]); for anyone else it ends with
    /// `M_FORBIDDEN`. It ends with `USIR_COMMUNITY_ALREADY_MEMBER` for a
    /// member, with `USIR_COMMUNITY_BANNED` for a banned account, which can
    /// be invited after [`Self::unban`] (both `Conflict`), with
    /// `USIR_COMMUNITY_LIMIT_EXCEEDED` when the community is full, and with
    /// the codes under "Who gets the earlier messages" above. Inviting again
    /// who has not accepted yet sends only what is missing.
    pub async fn invite(&self, user_id: String) -> Result<InviteTask, UsirError> {
        let (space, user) = (self.space(), UserId::new(user_id));
        Ok(InviteTask::start(&self.core, |engine, app| async move {
            let sent = engine.invite(&space, &user, &*app).await?;
            Ok(vec![(user, sent)])
        }))
    }

    /// The user confirms that the encryption identity of `user_id` is the
    /// person's own, after an approval, an invitation or a completion ended
    /// with `USIR_COMMUNITY_IDENTITY_CHANGED` or
    /// `USIR_COMMUNITY_IDENTITY_NO_RECORD`. Calling the same function again
    /// then goes on. Fails with the first of these codes when it changed
    /// (once more) since: call the function again and ask again. Fails with
    /// `USIR_CLIENT_NOT_FOUND` when nothing asked about this account since
    /// the app started, or it was answered already.
    pub async fn confirm_identity(&self, user_id: String) -> Result<(), UsirError> {
        let user = UserId::new(user_id);
        communities::ask(&self.core, |engine| async move { engine.confirm_identity(&user).await }).await
    }

    /// Turns an application down, with `reason` for the applicant, who
    /// may apply again. For the owner and admins; an application that is
    /// not there (any more) fails with `USIR_CLIENT_NOT_FOUND`.
    ///
    /// The reason is not encrypted, here and for [`Self::remove_member`] and
    /// [`Self::ban`], and nobody erases it: the phones of all members and the
    /// servers involved get it, although the app shows it to that account
    /// only, and the one of a ban to the owner and the admins.
    pub async fn reject_application(&self, user_id: String, reason: Option<String>) -> Result<(), UsirError> {
        let (space, user) = (self.space(), UserId::new(user_id));
        let reject = |engine: InUse| async move { engine.reject(&space, &user, reason.as_deref()).await };
        communities::ask(&self.core, reject).await
    }

    /// The reconciler's waiting list as the current user may see it, the
    /// longest waiting first, without the user: the whole list first, then
    /// every change. Never fails: empty unless the user is the owner or an
    /// admin of an encrypted community. At most the first 100 members
    /// waiting; [`CommunityHint::MembersWaiting`] counts them all.
    pub fn waiting(&self, sink: StreamSink<Vec<WaitingListDiff>>) -> Result<(), UsirError> {
        self.core
            .forward(communities::waiting(&self.core, &self.community), sink);
        Ok(())
    }

    /// Sends the channel invitations that the members `user_ids` of the
    /// waiting list still wait for, with the earlier messages as
    /// [`Self::approve_application`] hands them over. Only when an admin
    /// asks for it in the app, member by member: the app never calls this
    /// on its own. The waiting list comes from the server, and an account
    /// that the operator of the community's server let in, in the owner's
    /// name or not, would otherwise get the earlier messages of every
    /// channel from any admin's phone. What this device approved, invited or
    /// completed it goes on with by itself
    /// ([`WaitingMember::continued_here`]).
    ///
    /// Returns at once with the task. Members not on the list, the user, and
    /// invitations that went out meanwhile are left out, so calling it again
    /// sends nothing twice. It stops after the first member whose batch
    /// stopped for a reason that would stop every later one too: no network,
    /// rate limits not waited out, or a spent budget of system files
    /// (`M_TOO_LARGE`); after any other stop, and after a member whom the
    /// check of who they are kept from getting anything, it goes on with the
    /// next one. For the owner and admins; for anyone else the task ends
    /// with `M_FORBIDDEN`.
    pub async fn complete_invites(&self, user_ids: Vec<String>) -> Result<InviteTask, UsirError> {
        let space = self.space();
        let users: Vec<_> = user_ids.into_iter().map(UserId::new).collect();
        Ok(InviteTask::start(&self.core, |engine, app| async move {
            engine.complete_invites(&space, &users, &*app).await
        }))
    }

    /// Changes the community and waits for its server to apply the change,
    /// up to 20 seconds; see "Managing a community" above for how it fails.
    /// What the user may change now is in [`CommunityView::actions`] and,
    /// for a change to a member, in [`MemberEntry::actions`].
    ///
    /// Changes nothing twice: for what is so already, it gives
    /// [`ChangeEffect::Applied`] at once.
    pub async fn change(&self, change: CommunityChange) -> Result<ChangeEffect, UsirError> {
        let effect = communities::change(&self.core, &self.community, change).await?;
        Ok(effect.into())
    }

    /// What the directory makes of the community's listing
    /// ([`CommunitySettings::listing`]). The listing is in effect as soon as
    /// [`Self::change`] says so, but the directory decides for itself
    /// whether it takes the community, and in its own time. One that is
    /// being closed ([`CommunityView::dissolves_at_ms`]) is out of the
    /// directory meanwhile, whatever its settings say.
    ///
    /// Says what the community's server knows, without waiting for the
    /// directory. When the directory's last answer is more than ten minutes
    /// old, the server asks it again meanwhile. Nothing is pushed: the app
    /// asks when it shows the listing, and again some seconds later, also
    /// after a change.
    ///
    /// For the owner; anyone else gets `M_FORBIDDEN`. Fails with
    /// `USIR_DIRECTORY_UNAVAILABLE` (`Unavailable`) when the server has no
    /// directory.
    pub async fn listing_status(&self) -> Result<ListingStatus, UsirError> {
        let space = self.space();
        let request = |server: Arc<dyn ServerApi>| async move { server.listing_status(&space).await };
        Ok(self.core.ask_server(request).await?.into())
    }

    /// Why the operator of its server is closing the community, for its
    /// owner; see "While a community is being closed" above. The app asks
    /// when the owner wants to know, also while the operator has suspended
    /// their account; nothing is pushed. When it will be dissolved the app
    /// has from [`CommunityView::dissolves_at_ms`].
    ///
    /// `None` when nobody is closing it (any more), for everybody but the
    /// owner, and from a server that is too old to tell.
    pub async fn closing(&self) -> Result<Option<CommunityClosing>, UsirError> {
        let space = self.space();
        let request = |server: Arc<dyn ServerApi>| async move { server.closing(&space).await };
        Ok(self.core.ask_server(request).await?.map(Into::into))
    }

    /// Gives the user a nickname in this community, 1 to 64 characters, or
    /// takes it away for `None`: they then show with the name of their
    /// global profile again. That profile and the other communities stay as
    /// they are.
    ///
    /// Returns once the server keeps it, with the account: the other devices
    /// of the account know it as well, and it is back when the user leaves
    /// the community and returns. The view and the member list have it by
    /// then, unless the network failed in between; the channels follow
    /// within seconds, one after the other. When the user changes the name
    /// in the global profile or gets into a channel, that name shows there
    /// first, for some seconds.
    ///
    /// Fails with `USIR_CLIENT_INVALID_INPUT` for a nickname that is blank
    /// or too long, and with `M_FORBIDDEN` for somebody who is not a member;
    /// see [`CommunityAction::SetCommunityProfile`].
    pub async fn set_nickname(&self, nickname: Option<String>) -> Result<(), UsirError> {
        let space = self.space();
        let name = |engine: InUse| async move { Ok(((), engine.set_nickname(&space, nickname.as_deref()).await?)) };
        communities::act(&self.core, name).await
    }

    /// Gives the user a picture in this community, from the image file
    /// `path`, or takes it away for `None`: they then show with the picture
    /// of their global profile again. See "Pictures" above; otherwise as
    /// [`Self::set_nickname`].
    pub async fn set_avatar(&self, path: Option<String>) -> Result<(), UsirError> {
        communities::set_avatar(&self.core, &self.community, path.as_deref()).await
    }

    /// Who gets a report of `target`: the owner and the admins, the owner
    /// first, without the user and whoever is reported. Empty when nobody is
    /// left. For the members ([`CommunityAction::Report`]); anyone else gets
    /// `M_FORBIDDEN`. Fails with `USIR_CLIENT_NOT_FOUND` when the member or
    /// the message is not there.
    pub async fn report_recipients(&self, target: ReportTarget) -> Result<Vec<ReportPerson>, UsirError> {
        let space = self.space();
        let who = |engine: InUse| async move {
            let target = reports::target(&engine, &space, target)?;
            let users = engine.report_recipients(&space, &target).await?;
            Ok(reports::people(&engine, &space, &users))
        };
        communities::ask(&self.core, who).await
    }

    /// Reports a member or a message to the owner and admins, with a
    /// comment of at most 1000 characters.
    ///
    /// Returns once the phone has the report and has tried to send it to
    /// each of them, with how far it got: without a network it still
    /// succeeds, and the report goes out later. It then is in
    /// [`Self::sent_reports`].
    ///
    /// For the members ([`CommunityAction::Report`]). Fails, with nothing
    /// kept or sent, with `USIR_CLIENT_INVALID_INPUT` for a comment that is
    /// too long and for the user or a message of theirs, with
    /// `USIR_CLIENT_NOT_FOUND` when the member or the message is not there,
    /// with `USIR_COMMUNITY_REPORT_NO_RECIPIENT` (`Conflict`) when
    /// [`Self::report_recipients`] is empty, and with
    /// `USIR_COMMUNITY_TOO_MANY_REPORTS` (`RateLimited`) after 20 reports in
    /// this community within a day.
    pub async fn report(
        &self,
        target: ReportTarget,
        reason: ReportReason,
        comment: Option<String>,
    ) -> Result<SentReport, UsirError> {
        let space = self.space();
        let sends = |engine: InUse| async move {
            let target = reports::target(&engine, &space, target)?;
            let sent = engine
                .report(&space, &target, reason.into(), comment.as_deref())
                .await?;
            Ok((reports::sent_now(&engine, &space, sent), vec![Update::Reports(space)]))
        };
        communities::act(&self.core, sends).await
    }

    /// The reports that the user sent to the owner and admins, the latest
    /// first: those there are now, then all of them again after every
    /// change. Never fails. One goes off the list 30 days after it was sent,
    /// and with [`Self::dismiss_report`].
    pub fn sent_reports(&self, sink: StreamSink<Vec<SentReport>>) -> Result<(), UsirError> {
        self.core.forward(reports::sent(&self.core, &self.community), sink);
        Ok(())
    }

    /// Takes a report off [`Self::sent_reports`], for example once the user
    /// has seen that nobody confirmed it. The phone sends it no more; who has
    /// it keeps it. Does nothing for one that is not in the list.
    pub async fn dismiss_report(&self, report_id: String) -> Result<(), UsirError> {
        let space = self.space();
        let dismisses = |engine: InUse| async move {
            engine.dismiss_report(&space, &report_id).await?;
            Ok(((), vec![Update::Reports(space)]))
        };
        communities::act(&self.core, dismisses).await
    }

    /// The user is sure that the encryption identity of a recipient is the
    /// person's own, after a report was held back from them with
    /// `USIR_COMMUNITY_IDENTITY_CHANGED` or
    /// `USIR_COMMUNITY_IDENTITY_NO_RECORD`. `handle` is
    /// [`ReportPerson::handle`]. What was held back goes out to them right
    /// away. Fails as [`Self::confirm_identity`] does.
    pub async fn confirm_recipient(&self, handle: String) -> Result<(), UsirError> {
        let space = self.space();
        let confirms = |engine: InUse| async move {
            let user = reports::member(&engine, &space, &handle)?;
            engine.confirm_identity(&user).await
        };
        communities::ask(&self.core, confirms).await
    }

    /// The reports that the user got as the owner or an admin: the whole
    /// list first, then every change. Never fails: empty for anyone else.
    /// While one of them is not dealt with, there is a notice as well
    /// (`NoticeKind::Report`).
    pub fn received_reports(&self, sink: StreamSink<Vec<ReceivedReportListDiff>>) -> Result<(), UsirError> {
        self.core.forward(reports::received(&self.core, &self.community), sink);
        Ok(())
    }

    /// The user has dealt with a report that came in, or has not after all.
    /// Only this phone knows. Fails with `USIR_CLIENT_NOT_FOUND` for one
    /// that is not in the list (any more).
    pub async fn set_report_done(&self, report_id: String, done: bool) -> Result<(), UsirError> {
        let space = self.space();
        let notes = |engine: InUse| async move {
            engine.set_report_done(&space, &report_id, done).await?;
            Ok(((), vec![Update::Reports(space)]))
        };
        communities::act(&self.core, notes).await
    }

    /// Removes a member from the community, with `reason` for them, at most
    /// 500 characters; or takes the invitation back of one who has not
    /// joined yet. They may come back as the join mode allows, an admin as
    /// an ordinary member. In effect once the call returns; the server
    /// follows in every channel. For whom [`MemberAction::Remove`] is
    /// offered.
    pub async fn remove_member(&self, user_id: String, reason: Option<String>) -> Result<(), UsirError> {
        let (space, user) = (self.space(), UserId::new(user_id));
        let remove = |engine: InUse| async move { engine.remove(&space, &user, reason.as_deref()).await };
        communities::ask(&self.core, remove).await
    }

    /// Bans an account from the community, with `reason` for it, at most 500
    /// characters. For the owner and admins: a member for whom
    /// [`MemberAction::Ban`] is offered, an applicant, or any account that
    /// is not in the community. It may not come back before
    /// [`Self::unban`], and then as an ordinary member.
    pub async fn ban(&self, user_id: String, reason: Option<String>) -> Result<(), UsirError> {
        let (space, user) = (self.space(), UserId::new(user_id));
        let ban = |engine: InUse| async move { engine.ban(&space, &user, reason.as_deref()).await };
        communities::ask(&self.core, ban).await
    }

    /// Lifts a ban: the account may join, apply or be invited again. For
    /// the owner and admins ([`CommunityAction::ManageBans`]); fails with
    /// `USIR_CLIENT_NOT_FOUND` for an account that is not banned.
    pub async fn unban(&self, user_id: String) -> Result<(), UsirError> {
        let (space, user) = (self.space(), UserId::new(user_id));
        communities::ask(&self.core, |engine| async move { engine.unban(&space, &user).await }).await
    }

    /// The banned accounts, the latest ban first: the whole list first,
    /// then every change. Never fails: empty unless the user is the owner
    /// or an admin.
    pub fn banned(&self, sink: StreamSink<Vec<BannedListDiff>>) -> Result<(), UsirError> {
        self.core
            .forward(communities::banned(&self.core, &self.community), sink);
        Ok(())
    }

    /// The group files: the whole list first, then every change. Never
    /// fails. What is known of it besides the files is in
    /// [`Self::group_files_state`].
    ///
    /// What is left of a file of this account stays in the list when the
    /// operator of the community's server deleted it
    /// (`RecalledBy::Operator`), so that the user can ask why
    /// (`Conversation::deletion`).
    pub fn group_files(&self, sink: StreamSink<Vec<GroupFileListDiff>>) -> Result<(), UsirError> {
        self.core.forward(self.files().list(), sink);
        Ok(())
    }

    /// Whether the list of group files is complete, and how much space is
    /// left for files: the current state first, then every change. Never
    /// fails. After an upload or a deletion the space follows within
    /// seconds.
    pub fn group_files_state(&self, sink: StreamSink<GroupFilesState>) -> Result<(), UsirError> {
        self.core.watch(self.files().state(), GroupFilesState::clone, sink);
        Ok(())
    }

    /// How much space the files of each member take, the one with the most
    /// first, without those who have none. Asked of the server of the user's
    /// account, which knows the members with an account there and no others
    /// ([`FileSpace`]); the app says so. For the owner and admins
    /// ([`CommunityAction::ManageFiles`]); anyone else gets `M_FORBIDDEN`.
    pub async fn file_usage(&self) -> Result<Vec<MemberFileUsage>, UsirError> {
        let space = self.space();
        let usage = communities::ask(&self.core, |engine| async move { engine.file_usage(&space).await });
        Ok(usage.await?.into_iter().map(Into::into).collect())
    }

    /// The pinned announcements, the one pinned last first: those there are
    /// now, then all of them again after every change. Never fails. At most
    /// 10. One that was taken back or deleted is not among them, and one that
    /// this phone does not have comes a moment later, from the server.
    ///
    /// The server does not have it either when nobody from there was in the
    /// community yet at the time. Then the phone fetches older announcements
    /// until it comes: up to ten times 100 of them whenever this is called,
    /// and the next time it goes on from there.
    ///
    /// None once the login is over: the phone keeps the messages, but not
    /// which of them are pinned.
    pub fn pinned_announcements(&self, sink: StreamSink<Vec<MessageView>>) -> Result<(), UsirError> {
        self.core
            .forward(communities::pinned(&self.core, &self.community), sink);
        Ok(())
    }

    /// Pins an announcement for everyone in the community. Does nothing for
    /// one that is pinned. The pinned ones have it once the call returns.
    ///
    /// For the owner and admins ([`CommunityAction::PostAnnouncement`]);
    /// anyone else gets `M_FORBIDDEN`. Fails with `USIR_CLIENT_NOT_FOUND` for
    /// a message that is not in the announcements channel (any more) or has
    /// not left this phone, and with `USIR_COMMUNITY_TOO_MANY_PINNED`
    /// (`Conflict`) when 10 are pinned, also some that the list does not show
    /// yet: one of them has to go first.
    pub async fn pin_announcement(&self, message_id: String) -> Result<(), UsirError> {
        communities::pin(&self.core, self.space(), message_id, true).await
    }

    /// Takes an announcement off the pinned ones, for everyone; the message
    /// stays. Does nothing for one that is not pinned. For the owner and
    /// admins, as [`Self::pin_announcement`].
    pub async fn unpin_announcement(&self, message_id: String) -> Result<(), UsirError> {
        communities::pin(&self.core, self.space(), message_id, false).await
    }

    /// Turns the notifications of the community off or on. It is one setting
    /// for all its channels, the same that [`Conversation::set_muted`] of any
    /// of them changes, and goes without a network as that does. Fails with
    /// `M_FORBIDDEN` for somebody who is not a member.
    pub async fn set_muted(&self, muted: bool) -> Result<(), UsirError> {
        self.core.online.mute_community(&self.space(), muted).await
    }

    /// Sets [`MuteState::mentions`], as [`Conversation::set_mention_alerts`]
    /// of any channel does. Fails with `USIR_CLIENT_UNSUPPORTED` in an
    /// encrypted community, where there is no such choice, and with
    /// `M_FORBIDDEN` for somebody who is not a member.
    pub async fn set_mention_alerts(&self, enabled: bool) -> Result<(), UsirError> {
        self.core.online.hear_of_mentions(&self.space(), enabled).await
    }

    /// The conversation of a channel, by its key. Fails with
    /// `USIR_CLIENT_NOT_FOUND` for a channel the reconciler has not
    /// created. A channel the user is not in, or not yet, opens too: its
    /// conversation shows what the phone holds, which may be nothing.
    pub async fn open_channel(&self, key: String) -> Result<Conversation, UsirError> {
        let channel = Channel::open(self.core.clone(), self.community.clone(), key).await?;
        Ok(Conversation::new(self.core.clone(), Arc::new(channel)))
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
