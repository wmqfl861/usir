// SPDX-License-Identifier: AGPL-3.0-only

//! The pictures of communities and of the user in them, which come from a
//! file of the app.

use std::path::Path;

use usir_community::{Action, Picture};
use usir_media::codes::EMPTY;
use usir_types::error::codes::INVALID_INPUT;
use usir_types::media::{InCommunity, MediaUse};
use usir_types::{CommunityRef, ErrorKind, UsirError};

use crate::core::Core;

/// The file is no picture, or of a kind that the core library does not read.
const UNSUPPORTED: &str = "USIR_COMMUNITY_PICTURE_UNSUPPORTED";

/// Puts the picture in the file at `path` on the account's server, which
/// `community` is to show as `shown`. Fails before that when the user may not
/// have it do so.
pub(crate) async fn upload(
    core: &Core,
    community: &CommunityRef,
    shown: InCommunity,
    path: &str,
) -> Result<Picture, UsirError> {
    let action = match shown {
        InCommunity::Picture => Action::EditProfile,
        _ => Action::SetCommunityProfile,
    };
    let used_for = MediaUse::Community(community.clone(), shown);
    let upload = core.online.with(|modules| async move {
        let engine = modules.communities.engine();
        engine.await.check_allowed(&community.space_id, action)?;
        modules.media.upload_avatar(Path::new(path), &used_for).await
    });
    let avatar = upload.await.map_err(|error| match &*error.code {
        INVALID_INPUT | EMPTY => UsirError::new(ErrorKind::InvalidInput, UNSUPPORTED, error.message),
        _ => error,
    })?;
    Ok(Picture {
        uri: avatar.uri,
        claim_id: avatar.claim_id,
    })
}
