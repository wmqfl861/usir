// SPDX-License-Identifier: AGPL-3.0-only

//! What a [`FakeServer`] says about the files that its [`FakeMatrix`] keeps.
//! Those that a test puts into a community count as well.

use usir_types::media::{InCommunity, MediaClaim, MediaDeclaration, MediaUri, MediaUse};
use usir_types::server_api::{CommunityFile, CommunityMedia, MediaUsage, MemberUsage, Usage};
use usir_types::{CommunityRef, EventId, RoomId};

use super::communities::is_room;
use super::*;
use crate::matrix::{FileLimits, FileRequest};

/// How many files the server gives in one page.
const MEDIA_PAGE: usize = 100;

impl Default for FileLimits {
    fn default() -> Self {
        Self {
            account: 2 << 30,
            community: 10 << 30,
        }
    }
}

impl FakeServer {
    /// Test control: `file` is one of the files of the community whose space
    /// is `space`, though nobody can have it.
    pub fn add_file(&self, space: &RoomId, file: CommunityFile) {
        self.matrix.add_file(space, file);
    }

    /// Test control: how many bytes the files of each account and of each
    /// community may take.
    pub fn set_file_limits(&self, account: u64, community: u64) {
        self.lock().file_limits = FileLimits { account, community };
    }
}

impl FakeServerApi {
    pub(super) fn declare(&self, declaration: &MediaDeclaration) -> Result<MediaClaim> {
        let request = FileRequest::Declare(declaration.clone());
        self.server.matrix.note_file_request(request);
        self.as_account(|state, _, user, _| {
            let is_a_community = match &declaration.used_for {
                MediaUse::Community(community, _) => is_room(&community.space_id),
                MediaUse::DirectChat | MediaUse::Profile => true,
            };
            let media_type = declaration.media_type.as_deref().unwrap_or_default();
            if !is_a_community || declaration.size == 0 || media_type.chars().count() > 255 {
                return Err(invalid_param());
            }
            let largest = state.info.limits.file_bytes.unwrap_or(LARGEST_FILE);
            self.server
                .matrix
                .declare_file(user, declaration, largest, state.file_limits)
        })
    }

    pub(super) fn confirm(&self, claim_id: &str, shown_by: Option<(&RoomId, &EventId)>) -> Result<()> {
        let event = shown_by.map(|(_, event)| event.clone());
        let request = FileRequest::Confirm(claim_id.to_owned(), event);
        self.server.matrix.note_file_request(request);
        self.as_account(|_, _, user, _| self.server.matrix.confirm_file(user, claim_id, shown_by))
    }

    pub(super) fn release(&self, claim_id: &str) -> Result<()> {
        let request = FileRequest::Release(claim_id.to_owned());
        self.server.matrix.note_file_request(request);
        self.as_account(|_, _, user, _| self.server.matrix.release_file(user, claim_id))
    }

    pub(super) fn usage(&self, community: Option<&CommunityRef>) -> Result<MediaUsage> {
        self.as_account(|state, _, user, _| {
            if community.is_some_and(|community| !is_room(&community.space_id)) {
                return Err(invalid_param());
            }
            let there = |community: &CommunityRef| {
                let files = self.server.matrix.files_in(&community.space_id);
                files.values().map(|file| file.size).sum()
            };
            Ok(MediaUsage {
                account: Usage {
                    used: self.server.matrix.file_space_of(user),
                    limit: state.file_limits.account,
                },
                community: community.map(|community| Usage {
                    used: there(community),
                    limit: state.file_limits.community,
                }),
            })
        })
    }

    pub(super) fn media(&self, community: &CommunityRef, cursor: Option<&str>) -> Result<CommunityMedia> {
        self.as_account(|_, _, user, _| {
            if !is_room(&community.space_id) {
                return Err(invalid_param());
            }
            let known = self.server.matrix.community(&community.space_id);
            if !known.is_some_and(|known| known.is_managed_by(user)) {
                return Err(answer(403, M_FORBIDDEN, json!({})));
            }
            let files = self.server.matrix.files_in(&community.space_id);
            let mut members: BTreeMap<UserId, u64> = BTreeMap::new();
            for file in files.values() {
                *members.entry(file.user_id.clone()).or_default() += file.size;
            }
            let mut rest = files
                .into_iter()
                .filter(|(id, _)| cursor.is_none_or(|cursor| id.as_str() > cursor));
            let page: Vec<CommunityFile> = rest.by_ref().take(MEDIA_PAGE).map(|(_, file)| file).collect();
            let last = page.last().map(|file| file.claim_id.clone());
            Ok(CommunityMedia {
                next_cursor: rest.next().and(last),
                files: page,
                members: members
                    .into_iter()
                    .map(|(user_id, used)| MemberUsage { user_id, used })
                    .collect(),
            })
        })
    }
}

/// A file of `user` with `size` bytes, for [`FakeServer::add_file`]:
/// `name` tells it from the others of the community, and gives the order of
/// the list. It is in the channel `channel_key` with a message.
///
/// # Panics
///
/// Panics when `name` cannot be in the address of a file.
pub fn file_of(user: &UserId, name: &str, channel_key: &str, size: u64, uploaded: Timestamp) -> CommunityFile {
    CommunityFile {
        claim_id: name.to_owned(),
        uri: MediaUri::parse(&format!("mxc://{}/{name}", user.server_name().unwrap_or("a.server")))
            .expect("the address of a file"),
        used_for: InCommunity::Channel(channel_key.to_owned()),
        size,
        user_id: user.clone(),
        uploaded,
        event_id: Some(EventId::new(format!("${name}"))),
    }
}
