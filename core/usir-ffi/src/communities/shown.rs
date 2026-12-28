// SPDX-License-Identifier: AGPL-3.0-only

//! What C1 shows of what the community engine computes.

use usir_community::events::{self, JoinLimit, Listing, RejectReason};
use usir_community::view::{self, CommunityBlock, Hint, Inviter, SettingsView, SinceJoinedReason};
use usir_community::{
    Action, ChannelAccess, ChannelKind, CommunityState, Effect, FileUploaders, FileUsage, HistoryAccess, MemberAction,
    Role, Waiting,
};
use usir_core::online::QuietRooms;
use usir_security::links::Site;
use usir_types::{JoinMode, Timestamp, UserId};

use super::mute_of;
use crate::api::community as c1;

/// Makes values of C1 out of those of the engine that have the same names.
macro_rules! same_names {
    ($($from:ty => $to:ty { $($name:ident),+ $(,)? })+) => {$(
        impl From<$from> for $to {
            fn from(value: $from) -> Self {
                match value {
                    $(<$from>::$name => Self::$name,)+
                }
            }
        }
    )+};
}

pub(crate) use same_names;

same_names! {
    JoinMode => c1::JoinMode { Open, Approval, Invite }
    c1::JoinMode => JoinMode { Open, Approval, Invite }
    Effect => c1::ChangeEffect { Applied, Unconfirmed }
    Role => c1::CommunityRole { Member, Admin, Owner }
    ChannelKind => c1::ChannelKind { Announcement, Files, Chat }
    FileUploaders => c1::FileUploaders { Admins, Members }
    c1::FileUploaders => FileUploaders { Admins, Members }
    JoinLimit => c1::JoinLimit { Members, JoinedCommunities }
    CommunityBlock => c1::CommunityBlock { CommunityHere, ServerHere, ServerThere }
    SinceJoinedReason => c1::SinceJoinedReason { HistoryOff, WithoutHistoryKeys }
    RejectReason => c1::RejectReason {
        InvalidFormat, InsufficientPower, InvalidMuteTarget, LimitExceeded, UnsupportedChange, Other,
    }
    MemberAction => c1::MemberAction { Remove, Ban, Mute, Unmute, MakeAdmin, RevokeAdmin, TransferTo }
    Action => c1::CommunityAction {
        ManageAdmins, ManageChannels, ChangeJoinMode, ChangeRetention, ChangeHistoryVisibility, ChangeFileUploaders,
        EditProfile, EditListing, EditJoinQuestion, Transfer, Dissolve, ReviewApplications, Invite, CompleteInvites,
        ManageBans, MuteAll, PostAnnouncement, ManageFiles, UploadFile, PostInChat, SetCommunityProfile, Report, Leave,
    }
}

impl From<view::CommunityView> for c1::CommunityView {
    fn from(view: view::CommunityView) -> Self {
        let mute = mute_of(&view, &QuietRooms::default());
        let community = view.community;
        let link = || Site::OFFICIAL.community_link(&community.server_name, community.space_id.as_str());
        Self {
            community_id: community.id(),
            link: link().ok().filter(|_| view.state == CommunityState::Member),
            server_name: community.server_name,
            name: view.name,
            avatar: view.avatar,
            description: view.description,
            state: view.state.into(),
            invited_by: view.invited_by.map(Into::into),
            since_ms: view.since.map(Timestamp::as_millis),
            reason: view.reason,
            dissolves_at_ms: view.dissolves.map(Timestamp::as_millis),
            role: view.role.into(),
            nickname: view.nickname,
            own_avatar: view.own_avatar,
            join_mode: view.join_mode.map(Into::into),
            settings: view.settings.map(Into::into),
            channels: view.channels.into_iter().map(Into::into).collect(),
            // The archive counts them: see [`super::unread`].
            unread: 0,
            // It also knows whether the user has muted it.
            mute,
            actions: view.actions.into_iter().map(Into::into).collect(),
            applications: view.applications,
            hints: view.hints.into_iter().filter_map(hint).collect(),
        }
    }
}

impl From<CommunityState> for c1::CommunityState {
    fn from(state: CommunityState) -> Self {
        match state {
            CommunityState::Member => Self::Member,
            CommunityState::Invited => Self::Invited,
            CommunityState::Applied => Self::Applied,
            CommunityState::Rejected => Self::Rejected,
            CommunityState::Left => Self::Left,
            CommunityState::JoinUndone { limit, max } => Self::JoinUndone {
                limit: limit.map(Into::into),
                max,
            },
            CommunityState::Removed { by_operator } => Self::Removed { by_operator },
            CommunityState::Banned { by_operator } => Self::Banned { by_operator },
            CommunityState::Blocked { block } => Self::Blocked { block: block.into() },
            CommunityState::Dissolved { at } => Self::Dissolved {
                at_ms: at.map(Timestamp::as_millis),
            },
        }
    }
}

impl From<Inviter> for c1::CommunityInviter {
    fn from(inviter: Inviter) -> Self {
        Self {
            handle: inviter.handle,
            display_name: inviter.display_name,
        }
    }
}

impl From<SettingsView> for c1::CommunitySettings {
    fn from(settings: SettingsView) -> Self {
        Self {
            retention_days: settings.retention_days,
            history_visible: settings.history_visible,
            file_uploaders: settings.file_uploaders.into(),
            join_question: settings.join_question,
            listing: settings.listing.map(Into::into),
        }
    }
}

impl From<Listing> for c1::DirectoryListing {
    fn from(listing: Listing) -> Self {
        Self {
            listed: listing.listed,
            category: listing.category,
            tags: listing.tags,
            lang: listing.lang,
        }
    }
}

impl From<view::ChannelView> for c1::ChannelView {
    fn from(channel: view::ChannelView) -> Self {
        Self {
            key: channel.key,
            name: channel.name,
            kind: channel.kind.into(),
            order: channel.order,
            room_id: channel.room.map(|room| room.into_string()),
            access: channel.access.into(),
            unread: 0,
        }
    }
}

impl From<ChannelAccess> for c1::ChannelAccess {
    fn from(access: ChannelAccess) -> Self {
        match access {
            ChannelAccess::Joined { history } => Self::Joined {
                history: match history {
                    HistoryAccess::Full => c1::HistoryAccess::Full,
                    HistoryAccess::SinceJoined { joined_at, reason } => c1::HistoryAccess::SinceJoined {
                        joined_at_ms: joined_at.map(Timestamp::as_millis),
                        reason: reason.into(),
                    },
                },
            },
            ChannelAccess::Invited => Self::Invited,
            ChannelAccess::Waiting { waiting } => Self::Waiting {
                wait: match waiting {
                    Waiting::Chat { fallback_at } => c1::ChannelWait::Chat {
                        fallback_at_ms: fallback_at.as_millis(),
                    },
                    Waiting::ForAdmin => c1::ChannelWait::ForAdmin,
                },
            },
            ChannelAccess::NotJoined => Self::NotJoined,
        }
    }
}

fn hint(hint: Hint) -> Option<c1::CommunityHint> {
    use c1::CommunityHint as Shown;
    Some(match hint {
        Hint::ServerUnreachable => Shown::ServerUnreachable,
        Hint::Retention { days } => Shown::Retention { days },
        Hint::Encryption { encrypted } => Shown::Encryption { encrypted },
        Hint::HistoryOffForNewMembers => Shown::HistoryOffForNewMembers,
        Hint::MutedAll => Shown::MutedAll,
        Hint::Muted { until } => Shown::Muted {
            until_ms: until.as_millis(),
        },
        Hint::MembersWaiting { count } => Shown::MembersWaiting { count },
        Hint::ChangeRejected { event_type, reason } => Shown::ChangeRejected {
            about: part(&event_type)?,
            reason: reason.into(),
        },
        Hint::ServiceDevice => Shown::ServiceDevice,
        Hint::Outsiders { user_ids } => Shown::Outsiders {
            user_ids: user_ids.into_iter().map(UserId::into_string).collect(),
        },
    })
}

/// The part of a community that this event of its space says.
fn part(event_type: &str) -> Option<c1::CommunityPart> {
    Some(match event_type {
        events::SETTINGS => c1::CommunityPart::Settings,
        events::ROLES => c1::CommunityPart::Admins,
        events::CHANNELS => c1::CommunityPart::Channels,
        events::MUTE => c1::CommunityPart::Mute,
        events::MUTE_ALL => c1::CommunityPart::MuteAll,
        events::LISTING => c1::CommunityPart::Listing,
        events::JOIN_QUESTION => c1::CommunityPart::JoinQuestion,
        events::DISSOLVED => c1::CommunityPart::Dissolution,
        _ => return None,
    })
}

impl From<view::MemberEntry> for c1::MemberEntry {
    fn from(member: view::MemberEntry) -> Self {
        Self {
            handle: member.handle,
            user_id: member.user_id.map(|user| user.into_string()),
            is_me: member.is_me,
            invited: member.invited,
            display_name: member.display_name,
            avatar: member.avatar,
            role: member.role.into(),
            muted_until_ms: member.muted_until.map(Timestamp::as_millis),
            actions: member.actions.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<view::Application> for c1::JoinApplication {
    fn from(application: view::Application) -> Self {
        Self {
            user_id: application.user_id.into_string(),
            display_name: application.display_name,
            answer: application.answer,
            applied_at_ms: application.since.map(Timestamp::as_millis),
        }
    }
}

impl From<view::WaitingMember> for c1::WaitingMember {
    fn from(member: view::WaitingMember) -> Self {
        Self {
            user_id: member.user_id.into_string(),
            display_name: member.display_name,
            since_ms: member.since.as_millis(),
            channels: member.channels,
            continued_here: member.continued_here,
            identity_changed: member.identity_changed,
        }
    }
}

impl From<view::BannedAccount> for c1::BannedAccount {
    fn from(account: view::BannedAccount) -> Self {
        Self {
            user_id: account.user_id.into_string(),
            display_name: account.display_name,
            banned_at_ms: account.since.map(Timestamp::as_millis),
            reason: account.reason,
            banned_by: account.by.map(|by| by.into_string()),
        }
    }
}

impl From<FileUsage> for c1::MemberFileUsage {
    fn from(usage: FileUsage) -> Self {
        Self {
            handle: usage.handle,
            user_id: usage.user_id.into_string(),
            display_name: usage.display_name,
            used_bytes: usage.used,
        }
    }
}
