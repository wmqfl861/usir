// SPDX-License-Identifier: AGPL-3.0-only

//! The error codes of this crate, besides those of every module
//! (`usir_types::error::codes`): client codes, which no server sends.

/// The account is a member of the community already (`Conflict`).
pub const ALREADY_MEMBER: &str = "USIR_COMMUNITY_ALREADY_MEMBER";

/// The account is banned from the community: it can be invited once the ban
/// is lifted (`Conflict`).
pub const BANNED: &str = "USIR_COMMUNITY_BANNED";

/// A channel's room has not reached this device yet (`NotFound`), so it
/// cannot send channel invitations there. The owner may plan invitations
/// right after creating the community, before a sync brings the channel
/// rooms. The batch looks again as a sync may land, rather than wait out the
/// backoff a stop of the member's own would earn.
pub const CHANNEL_NOT_HERE: &str = "USIR_COMMUNITY_CHANNEL_NOT_HERE";

/// The account has no encryption identity yet, so nothing can be handed to
/// it (`Conflict`). Its app sets one up when the user logs in.
pub const IDENTITY_NOT_SET_UP: &str = "USIR_COMMUNITY_IDENTITY_NOT_SET_UP";

/// The account's encryption identity is another one than before (`Conflict`):
/// the user reset it, or a server put itself in their place. Ask the user;
/// after [`Engine::confirm_identity`](crate::Engine::confirm_identity) the
/// same call goes on.
pub const IDENTITY_CHANGED: &str = "USIR_COMMUNITY_IDENTITY_CHANGED";

/// This device has lost who its private chat with the account was with
/// (`Conflict`), so it cannot tell whether the account's encryption identity
/// is still the same. Ask the user as for [`IDENTITY_CHANGED`], but do not
/// say that it changed.
pub const IDENTITY_NO_RECORD: &str = "USIR_COMMUNITY_IDENTITY_NO_RECORD";

/// A key identity that has not declared its encryption identity, so only
/// the servers vouch for it (`Conflict`). It passes once it has, or once the
/// user verified it in person.
pub const IDENTITY_UNPROVEN: &str = "USIR_COMMUNITY_IDENTITY_UNPROVEN";

/// A key identity that seems to be renewing its encryption identity: its
/// declaration still names the one of before (`Unavailable`). Try again a
/// minute later; if it still does, that is an [`IDENTITY_WARNING`].
pub const IDENTITY_UPDATING: &str = "USIR_COMMUNITY_IDENTITY_UPDATING";

/// A key identity whose declaration does not hold: somebody may be posing
/// as it (`Conflict`). It passes only after the user verified it in person.
pub const IDENTITY_WARNING: &str = "USIR_COMMUNITY_IDENTITY_WARNING";

/// As many announcements are pinned as can be
/// ([`MAX_PINNED`](crate::engine::MAX_PINNED)), so one of them has to go
/// first (`Conflict`).
pub const TOO_MANY_PINNED: &str = "USIR_COMMUNITY_TOO_MANY_PINNED";

/// Nobody would get the report: only the reported member, or only the user,
/// runs the community (`Conflict`). The operators of servers take reports,
/// too.
pub const REPORT_NO_RECIPIENT: &str = "USIR_COMMUNITY_REPORT_NO_RECIPIENT";

/// The account sent as many reports in the community as it can within a day
/// ([`REPORTS_PER_DAY`](crate::engine::REPORTS_PER_DAY); `RateLimited`).
pub const TOO_MANY_REPORTS: &str = "USIR_COMMUNITY_TOO_MANY_REPORTS";
