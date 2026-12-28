// SPDX-License-Identifier: AGPL-3.0-only

//! Communities (WP6).
//!
//! The view of a community from the community events in its space and the
//! reconciliation results of the server: communities, channels, members and
//! roles, and which actions the current user may take ([`view`]). Around it,
//! the rules the app follows in encrypted communities: who invites whom to
//! which channel and in what order, which invitations the app accepts on its
//! own, and the 24-hour fallback of chat channels ([`invites`]); waiting out
//! refusals that are part of normal operation ([`retry`], issue #76) over a
//! batch of joins or invitations ([`flows`]); and whether a management change
//! took effect ([`ops`]). [`engine`] puts these together on the Matrix
//! gateway (C2): it follows the account's communities, joins and applies,
//! accepts the invitations the rules allow, checks who somebody is before it
//! approves or invites them with the history of each channel, goes on with
//! the invitations it started, and keeps the views current. It also carries
//! the members' reports to the owner and the admins. [`codes`] are the errors
//! that only this crate gives.
//!
//! Verification 05 (`docs/verification/05-encrypted-history-sharing.md`)
//! measured the history sharing these rules rely on.
//!
//! Like every module it depends only on `usir-types`; `usir-core` assembles it.

pub mod codes;
pub mod engine;
pub mod events;
pub mod flows;
pub mod invites;
pub mod ops;
pub mod retry;
pub mod roles;
pub mod view;

pub use engine::{
    AnnouncementState, ByOperator, Change, DirectContacts, Effect, Engine, FileUsage, Forgetting, KeptCommunities,
    KeptCommunity, Parts, REPORT_SEEN_TO_FOR, ReceivedReport, Registered, ReportDelivery, ReportTarget, SentReport,
    SentReportState, Update,
};
pub use events::{ChannelKind, ChannelSpec, FileUploaders, Picture, Report, ReportedMessage, Settings, Status};
pub use flows::{Joined, Progress, Sent, join_channels, send_invites};
pub use invites::{InviteDecision, ListedChannel, Membership, PlannedInvite, Waiting};
pub use roles::{Action, MemberAction, Role};
pub use view::{
    Application, BannedAccount, ChannelAccess, ChannelView, CommunityState, CommunityView, HistoryAccess, MemberEntry,
    SettingsView, SpaceState, WaitingMember,
};
