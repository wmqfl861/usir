// SPDX-License-Identifier: AGPL-3.0-only

//! The communities as C1 shows them ([`crate::api::communities`],
//! [`crate::api::community`], [`crate::api::directory`]): what the community
//! engine and the account's server say of them, and what the user has the
//! engine do.

mod files;
mod invites;
mod live;
pub(crate) mod notices;
mod pictures;
mod pinned;
pub(crate) mod reports;
mod shown;
#[cfg(test)]
mod tests;
mod unread;

use usir_community::{Change, Effect, Picture, Update};
use usir_core::online::InUse;
use usir_types::media::InCommunity;
use usir_types::{CommunityRef, Timestamp, UserId, UsirError, server_api};

pub(crate) use self::files::GroupFiles;
pub(crate) use self::invites::{Batches, Told, start as invites};
pub(crate) use self::live::{applications, banned, known, list, members, view, waiting, watch_server};
pub(crate) use self::pinned::{pin, pinned};
pub(crate) use self::shown::same_names;
pub(crate) use self::unread::mute_of;
use crate::api::{communities, community, directory};
use crate::core::Core;

/// The community that the app names by `id`, which it has from the core.
pub(crate) fn named(id: &str) -> Result<CommunityRef, UsirError> {
    CommunityRef::from_id(id).ok_or_else(|| UsirError::invalid_input("not the ID of a community"))
}

/// Has the engine do something for the user.
pub(crate) async fn ask<T, F>(core: &Core, call: impl FnOnce(InUse) -> F + Send) -> Result<T, UsirError>
where
    F: Future<Output = Result<T, UsirError>> + Send,
{
    core.online
        .with(|modules| async move { call(modules.communities.engine().await).await })
        .await
}

/// The same for a call that says what it changed: once this is done, the app
/// has it.
pub(crate) async fn act<T, F>(core: &Core, call: impl FnOnce(InUse) -> F + Send) -> Result<T, UsirError>
where
    T: Send,
    F: Future<Output = Result<(T, Vec<Update>), UsirError>> + Send,
{
    let work = core.online.with(|modules| async move {
        let communities = modules.communities;
        let (done, updates) = call(communities.engine().await).await?;
        communities.show(updates).await;
        Ok(done)
    });
    work.await
}

impl From<communities::NewCommunity> for server_api::NewCommunity {
    fn from(new: communities::NewCommunity) -> Self {
        Self {
            name: new.name,
            description: new.description,
            avatar: None,
            join_mode: new.join_mode.into(),
            retention_days: new.retention_days,
        }
    }
}

/// Changes the community as the user asks for.
pub(crate) async fn change(
    core: &Core,
    community: &CommunityRef,
    asked: community::CommunityChange,
) -> Result<Effect, UsirError> {
    let picture = match &asked {
        community::CommunityChange::Picture { path: Some(path) } => {
            Some(pictures::upload(core, community, InCommunity::Picture, path).await?)
        }
        _ => None,
    };
    let (space, change) = (&community.space_id, for_engine(asked, picture));
    ask(core, |engine| async move { engine.change(space, change).await }).await
}

/// Shows the user in the community with the picture in the file at `path`,
/// or for `None` as everywhere else.
pub(crate) async fn set_avatar(core: &Core, community: &CommunityRef, path: Option<&str>) -> Result<(), UsirError> {
    let picture = match path {
        Some(path) => Some(pictures::upload(core, community, InCommunity::MemberPicture, path).await?),
        None => None,
    };
    let (space, picture) = (&community.space_id, picture.as_ref());
    act(core, |engine| async move {
        Ok(((), engine.set_avatar(space, picture).await?))
    })
    .await
}

/// What the engine makes of a change. A new picture is on the server by then.
fn for_engine(asked: community::CommunityChange, picture: Option<Picture>) -> Change {
    use community::CommunityChange as Asked;
    match asked {
        Asked::Name { name } => Change::Name(name),
        Asked::Description { description } => Change::Description(description),
        Asked::Picture { .. } => Change::Avatar(picture),
        Asked::JoinMode { join_mode } => Change::JoinMode(join_mode.into()),
        Asked::Retention { days } => Change::Retention { days },
        Asked::HistoryVisible { visible } => Change::HistoryVisible(visible),
        Asked::FileUploaders { uploaders } => Change::FileUploaders(uploaders.into()),
        Asked::AddChannel { name } => Change::AddChannel { name },
        Asked::RenameChannel { key, name } => Change::RenameChannel { key, name },
        Asked::MoveChannel { key, position } => Change::MoveChannel {
            key,
            position: position as usize,
        },
        Asked::RemoveChannel { key } => Change::RemoveChannel { key },
        Asked::MakeAdmin { user_id } => Change::MakeAdmin(UserId::new(user_id)),
        Asked::RevokeAdmin { user_id } => Change::RevokeAdmin(UserId::new(user_id)),
        Asked::TransferTo { user_id } => Change::TransferTo(UserId::new(user_id)),
        Asked::Mute { user_id, until_ms } => Change::Mute {
            user: UserId::new(user_id),
            until: Timestamp::from_millis(until_ms),
        },
        Asked::Unmute { user_id } => Change::Unmute(UserId::new(user_id)),
        Asked::MuteAll { muted } => Change::MuteAll(muted),
        Asked::List { category, tags, lang } => Change::List { category, tags, lang },
        Asked::Unlist => Change::Unlist,
        Asked::JoinQuestion { question } => Change::JoinQuestion(question),
        Asked::Dissolve => Change::Dissolve,
    }
}

/// What `community` shows to somebody who is not in it.
pub(crate) fn preview(community: &CommunityRef, shown: server_api::CommunityPreview) -> communities::CommunityPreview {
    communities::CommunityPreview {
        community_id: community.id(),
        server_name: community.server_name.clone(),
        name: shown.name,
        avatar: shown.avatar,
        member_count: shown.member_count,
        max_members: shown.max_members,
        join_mode: shown.join_mode.into(),
        join_question: shown.join_question,
        dissolves_at_ms: shown.dissolves.map(Timestamp::as_millis),
    }
}

impl From<server_api::DirectoryCategory> for directory::DirectoryCategory {
    fn from(category: server_api::DirectoryCategory) -> Self {
        let names = category.names.into_iter();
        Self {
            key: category.key,
            names: names
                .map(|(lang, name)| directory::CategoryName { lang, name })
                .collect(),
        }
    }
}

impl From<directory::DirectoryQuery> for server_api::DirectoryQuery {
    fn from(query: directory::DirectoryQuery) -> Self {
        Self {
            text: query.text,
            category: query.category,
            tag: query.tag,
            language: query.lang,
            cursor: query.cursor,
        }
    }
}

impl From<server_api::DirectoryPage> for directory::DirectoryPage {
    fn from(page: server_api::DirectoryPage) -> Self {
        Self {
            items: page.items.into_iter().map(Into::into).collect(),
            next_cursor: page.next_cursor,
        }
    }
}

impl From<server_api::Closing> for community::CommunityClosing {
    fn from(closing: server_api::Closing) -> Self {
        Self {
            since_ms: closing.since.as_millis(),
            reason: closing.reason.map(Into::into),
            message: closing.message,
        }
    }
}

impl From<server_api::ListingStatus> for community::ListingStatus {
    fn from(status: server_api::ListingStatus) -> Self {
        Self {
            state: status.state.into(),
            since_ms: status.since.map(Timestamp::as_millis),
            answered_at_ms: status.answered.map(Timestamp::as_millis),
            removal: status.removal.map(Into::into),
            directory: status.directory,
        }
    }
}

impl From<server_api::Removal> for community::ListingRemoval {
    fn from(removal: server_api::Removal) -> Self {
        Self {
            removed_at_ms: removal.at.as_millis(),
            reason: removal.reason.map(Into::into),
            message: removal.message,
        }
    }
}

impl From<server_api::ListingState> for community::ListingState {
    fn from(state: server_api::ListingState) -> Self {
        match state {
            server_api::ListingState::NotListed => Self::NotListed,
            server_api::ListingState::Waiting => Self::Waiting,
            server_api::ListingState::NoAnswer => Self::NoAnswer,
            server_api::ListingState::Taken => Self::Taken,
            server_api::ListingState::Unreachable => Self::Unreachable,
            server_api::ListingState::Refused(refusal) => Self::Refused { reason: refusal.into() },
        }
    }
}

impl From<server_api::ListingRefusal> for community::ListingRefusal {
    fn from(refusal: server_api::ListingRefusal) -> Self {
        match refusal {
            server_api::ListingRefusal::Removed => Self::CommunityRemoved,
            server_api::ListingRefusal::ServerRefused => Self::ServerRefused,
            server_api::ListingRefusal::InviteOnly => Self::InviteOnly,
            server_api::ListingRefusal::Other => Self::Other,
        }
    }
}

impl From<server_api::CommunityCard> for directory::DirectoryCard {
    fn from(card: server_api::CommunityCard) -> Self {
        Self {
            community_id: card.community.id(),
            server_name: card.community.server_name,
            name: card.name,
            description: card.description,
            avatar: card.avatar,
            category: card.category,
            tags: card.tags,
            lang: card.language,
            join_mode: card.join_mode.into(),
            member_count: card.member_count,
            updated_at_ms: card.updated.as_millis(),
        }
    }
}
