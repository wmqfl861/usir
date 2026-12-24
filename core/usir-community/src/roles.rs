// SPDX-License-Identifier: AGPL-3.0-only

//! Who may do what in a community: the entry points the app offers.
//!
//! The server enforces the same rules (power levels and WP2's reconciler);
//! these decide only which actions the app shows. Admins approve, invite,
//! remove, ban and mute ordinary members, lift bans, post announcements, mute
//! everyone and manage group files. Only the owner appoints admins, manages
//! channels, changes the join mode, retention, history, who uploads group
//! files, profile, listing and join question, transfers and dissolves. Admins
//! cannot remove, ban or mute the owner or other admins; only ordinary
//! members can be muted at all (an owner who wants to mute an admin revokes
//! the admin first).
//!
//! While the operator of the community's server is closing it, all that is
//! left is to leave, to report and, for the owner, to dissolve it at once.

use serde::{Deserialize, Serialize};
use usir_types::JoinMode;

use crate::events::FileUploaders;

/// A member's role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// An ordinary member.
    Member,
    /// An admin.
    Admin,
    /// The owner.
    Owner,
}

impl Role {
    /// The owner or an admin.
    pub fn is_admin(self) -> bool {
        self >= Self::Admin
    }
}

/// Actions on the community as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Appoint and revoke admins.
    ManageAdmins,
    /// Create, rename, reorder and delete channels.
    ManageChannels,
    /// Change how people join.
    ChangeJoinMode,
    /// Change the retention of chat channel messages.
    ChangeRetention,
    /// Turn on or off whether new members see chat history from before they
    /// joined.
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
    /// Send the channel invitations a new member still waits for.
    CompleteInvites,
    /// See who is banned, and lift bans.
    ManageBans,
    /// Mute everyone, or lift it.
    MuteAll,
    /// Post in the announcements channel; pin announcements.
    PostAnnouncement,
    /// Delete any group file and see each member's usage.
    ManageFiles,
    /// Upload a group file.
    UploadFile,
    /// Post in chat channels.
    PostInChat,
    /// Set one's nickname and picture in this community.
    SetCommunityProfile,
    /// Report a member or a message to the admins.
    Report,
    /// Leave the community.
    Leave,
}

impl Action {
    /// Every action, for listing what a role may do.
    pub const ALL: [Self; 23] = [
        Self::ManageAdmins,
        Self::ManageChannels,
        Self::ChangeJoinMode,
        Self::ChangeRetention,
        Self::ChangeHistoryVisibility,
        Self::ChangeFileUploaders,
        Self::EditProfile,
        Self::EditListing,
        Self::EditJoinQuestion,
        Self::Transfer,
        Self::Dissolve,
        Self::ReviewApplications,
        Self::Invite,
        Self::CompleteInvites,
        Self::ManageBans,
        Self::MuteAll,
        Self::PostAnnouncement,
        Self::ManageFiles,
        Self::UploadFile,
        Self::PostInChat,
        Self::SetCommunityProfile,
        Self::Report,
        Self::Leave,
    ];
}

/// Actions on one member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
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
    /// Make the owner.
    TransferTo,
}

impl MemberAction {
    /// Every action, for listing what one member may do to another.
    pub const ALL: [Self; 7] = [
        Self::Remove,
        Self::Ban,
        Self::Mute,
        Self::Unmute,
        Self::MakeAdmin,
        Self::RevokeAdmin,
        Self::TransferTo,
    ];
}

/// What the community allows at the moment, beyond the roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Situation {
    /// The join mode.
    pub join_mode: JoinMode,
    /// Who may upload group files.
    pub file_uploaders: FileUploaders,
    /// Everyone is muted (the owner and admins still post).
    pub mute_all: bool,
    /// The current user is muted.
    pub muted: bool,
    /// The community is dissolved: nothing is possible any more.
    pub dissolved: bool,
    /// The operator of its server is closing it, which they can still take
    /// back.
    pub frozen: bool,
}

/// Whether `role` may take `action` now.
pub fn allowed(role: Role, action: Action, now: &Situation) -> bool {
    let stays = matches!(action, Action::Leave | Action::Report | Action::Dissolve);
    if now.dissolved || (now.frozen && !stays) {
        return false;
    }
    match action {
        Action::ManageAdmins
        | Action::ManageChannels
        | Action::ChangeJoinMode
        | Action::ChangeRetention
        | Action::ChangeHistoryVisibility
        | Action::ChangeFileUploaders
        | Action::EditProfile
        | Action::EditJoinQuestion
        | Action::Transfer
        | Action::Dissolve => role == Role::Owner,
        // Invite-only communities are not in the directory.
        Action::EditListing => role == Role::Owner && now.join_mode != JoinMode::Invite,
        Action::ReviewApplications => role.is_admin() && now.join_mode == JoinMode::Approval,
        Action::Invite
        | Action::CompleteInvites
        | Action::ManageBans
        | Action::MuteAll
        | Action::PostAnnouncement
        | Action::ManageFiles => role.is_admin(),
        Action::UploadFile => {
            role.is_admin() || (now.file_uploaders == FileUploaders::Members && !now.muted && !now.mute_all)
        }
        Action::PostInChat => role.is_admin() || (!now.muted && !now.mute_all),
        Action::SetCommunityProfile | Action::Report => true,
        // The owner hands the community over or dissolves it first.
        Action::Leave => role != Role::Owner,
    }
}

/// Whether `actor` may take `action` on `target`. `same_server`: the target's
/// account is on the community's server (a new owner must be). `stopped`:
/// the community is dissolved, or being closed.
pub fn allowed_on(actor: Role, target: Role, action: MemberAction, same_server: bool, stopped: bool) -> bool {
    if stopped {
        return false;
    }
    match action {
        // Admins cannot touch the owner or other admins; the owner can
        // remove or ban an admin.
        MemberAction::Remove | MemberAction::Ban => match actor {
            Role::Owner => target != Role::Owner,
            Role::Admin => target == Role::Member,
            Role::Member => false,
        },
        // Only ordinary members can be muted, by the owner or an admin.
        MemberAction::Mute | MemberAction::Unmute => actor.is_admin() && target == Role::Member,
        MemberAction::MakeAdmin => actor == Role::Owner && target == Role::Member,
        MemberAction::RevokeAdmin => actor == Role::Owner && target == Role::Admin,
        MemberAction::TransferTo => actor == Role::Owner && target != Role::Owner && same_server,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn situation() -> Situation {
        Situation {
            join_mode: JoinMode::Approval,
            file_uploaders: FileUploaders::Members,
            mute_all: false,
            muted: false,
            dissolved: false,
            frozen: false,
        }
    }

    #[test]
    fn owner_only_actions() {
        let now = situation();
        for action in [
            Action::ManageAdmins,
            Action::ManageChannels,
            Action::ChangeJoinMode,
            Action::ChangeRetention,
            Action::ChangeHistoryVisibility,
            Action::ChangeFileUploaders,
            Action::EditProfile,
            Action::EditListing,
            Action::EditJoinQuestion,
            Action::Transfer,
            Action::Dissolve,
        ] {
            assert!(allowed(Role::Owner, action, &now), "{action:?}");
            assert!(!allowed(Role::Admin, action, &now), "{action:?}");
            assert!(!allowed(Role::Member, action, &now), "{action:?}");
        }
    }

    #[test]
    fn admin_actions() {
        let now = situation();
        for action in [
            Action::ReviewApplications,
            Action::Invite,
            Action::CompleteInvites,
            Action::ManageBans,
            Action::MuteAll,
            Action::PostAnnouncement,
            Action::ManageFiles,
        ] {
            assert!(allowed(Role::Owner, action, &now), "{action:?}");
            assert!(allowed(Role::Admin, action, &now), "{action:?}");
            assert!(!allowed(Role::Member, action, &now), "{action:?}");
        }
        let open = Situation {
            join_mode: JoinMode::Open,
            ..now
        };
        assert!(!allowed(Role::Admin, Action::ReviewApplications, &open));
        let invite_only = Situation {
            join_mode: JoinMode::Invite,
            ..now
        };
        assert!(!allowed(Role::Owner, Action::EditListing, &invite_only));
    }

    #[test]
    fn muting_and_uploads() {
        let now = situation();
        assert!(allowed(Role::Member, Action::PostInChat, &now));
        assert!(allowed(Role::Member, Action::UploadFile, &now));
        let muted = Situation { muted: true, ..now };
        assert!(!allowed(Role::Member, Action::PostInChat, &muted));
        assert!(!allowed(Role::Member, Action::UploadFile, &muted));
        let all = Situation { mute_all: true, ..now };
        assert!(!allowed(Role::Member, Action::PostInChat, &all));
        assert!(allowed(Role::Admin, Action::PostInChat, &all));
        assert!(allowed(Role::Owner, Action::PostInChat, &all));
        let admins_upload = Situation {
            file_uploaders: FileUploaders::Admins,
            ..now
        };
        assert!(!allowed(Role::Member, Action::UploadFile, &admins_upload));
        assert!(allowed(Role::Admin, Action::UploadFile, &admins_upload));
    }

    #[test]
    fn the_owner_cannot_leave_and_nothing_works_once_dissolved() {
        let now = situation();
        assert!(!allowed(Role::Owner, Action::Leave, &now));
        assert!(allowed(Role::Admin, Action::Leave, &now));
        let gone = Situation { dissolved: true, ..now };
        for action in Action::ALL {
            assert!(!allowed(Role::Owner, action, &gone), "{action:?}");
        }
    }

    #[test]
    fn little_is_left_to_do_while_a_community_is_being_closed() {
        let frozen = Situation {
            frozen: true,
            ..situation()
        };
        let left = |role| Action::ALL.into_iter().filter(move |a| allowed(role, *a, &frozen));
        assert!(left(Role::Owner).eq([Action::Dissolve, Action::Report]));
        assert!(left(Role::Admin).eq([Action::Report, Action::Leave]));
        assert!(left(Role::Member).eq([Action::Report, Action::Leave]));
        // The owner dissolved it at once.
        let gone = Situation {
            dissolved: true,
            ..frozen
        };
        for role in [Role::Member, Role::Admin, Role::Owner] {
            assert!(!Action::ALL.into_iter().any(|action| allowed(role, action, &gone)));
        }
    }

    #[test]
    fn admins_cannot_touch_the_owner_or_each_other() {
        for action in [
            MemberAction::Remove,
            MemberAction::Ban,
            MemberAction::Mute,
            MemberAction::Unmute,
        ] {
            assert!(allowed_on(Role::Admin, Role::Member, action, true, false), "{action:?}");
            assert!(!allowed_on(Role::Admin, Role::Admin, action, true, false), "{action:?}");
            assert!(!allowed_on(Role::Admin, Role::Owner, action, true, false), "{action:?}");
            assert!(
                !allowed_on(Role::Member, Role::Member, action, true, false),
                "{action:?}"
            );
        }
        // The owner removes and bans admins, but mutes only ordinary members.
        assert!(allowed_on(Role::Owner, Role::Admin, MemberAction::Remove, true, false));
        assert!(allowed_on(Role::Owner, Role::Admin, MemberAction::Ban, true, false));
        assert!(!allowed_on(Role::Owner, Role::Admin, MemberAction::Mute, true, false));
        assert!(allowed_on(Role::Owner, Role::Member, MemberAction::Mute, true, false));
    }

    #[test]
    fn appointing_and_transferring() {
        assert!(allowed_on(
            Role::Owner,
            Role::Member,
            MemberAction::MakeAdmin,
            false,
            false
        ));
        assert!(!allowed_on(
            Role::Admin,
            Role::Member,
            MemberAction::MakeAdmin,
            true,
            false
        ));
        assert!(allowed_on(
            Role::Owner,
            Role::Admin,
            MemberAction::RevokeAdmin,
            true,
            false
        ));
        assert!(!allowed_on(
            Role::Owner,
            Role::Member,
            MemberAction::RevokeAdmin,
            true,
            false
        ));
        assert!(allowed_on(
            Role::Owner,
            Role::Admin,
            MemberAction::TransferTo,
            true,
            false
        ));
        assert!(allowed_on(
            Role::Owner,
            Role::Member,
            MemberAction::TransferTo,
            true,
            false
        ));
        // The community stays on its server, so the new owner must be there.
        assert!(!allowed_on(
            Role::Owner,
            Role::Member,
            MemberAction::TransferTo,
            false,
            false
        ));
        assert!(!allowed_on(
            Role::Admin,
            Role::Member,
            MemberAction::TransferTo,
            true,
            false
        ));
        assert!(!allowed_on(Role::Owner, Role::Member, MemberAction::Remove, true, true));
    }
}
