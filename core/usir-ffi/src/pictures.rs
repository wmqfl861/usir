// SPDX-License-Identifier: AGPL-3.0-only

//! The small pictures that the app shows in its pages and lists. Those that
//! are not on this phone [`Media`] brings. Also what is wrong with those that
//! the user gives an account or a community.

use std::future::ready;

use futures::{FutureExt, StreamExt};
use tokio::sync::watch;
use usir_core::online::{Connection, Modules, Present};
use usir_media::codes::EMPTY;
use usir_media::{Media, here};
use usir_types::archive::Archive;
use usir_types::error::codes::INVALID_INPUT;
use usir_types::media::MediaUri;
use usir_types::{ConversationId, ErrorKind, MessageId, UsirError};

use crate::core::Core;

/// Which one.
#[derive(Clone)]
pub(crate) enum Small {
    /// That of an account or of a community, by its address.
    Avatar(MediaUri),
    /// The small version of the image of a message.
    Image(ConversationId, MessageId),
}

impl Small {
    /// The one that is on this phone.
    async fn here(&self, archive: &dyn Archive) -> Result<Option<Vec<u8>>, UsirError> {
        match self {
            Self::Avatar(uri) => here::avatar(archive, uri).await,
            Self::Image(conversation, message) => here::small(archive, conversation, message).await,
        }
    }

    async fn from(&self, media: &Media) -> Result<Vec<u8>, UsirError> {
        match self {
            Self::Avatar(uri) => media.avatar(uri).await,
            Self::Image(conversation, message) => media.small(conversation, message).await,
        }
    }
}

/// The bytes of a small picture. When the server cannot be reached this waits
/// until it can: the app says so, and nobody can do anything about the picture
/// until then.
pub(crate) async fn small(core: &Core, picture: Small) -> Result<Vec<u8>, UsirError> {
    let account = core.account.states();
    let connection = core.online.connection();
    let mut answers = core.online.follow(move |present| {
        let (picture, connection) = (picture.clone(), connection.clone());
        let is_logged_in = account.borrow().login.is_some();
        let answer = async move {
            let archive = match present {
                Present::AtWork(Modules { media, .. }) => {
                    return Some(brought(&media, connection, &picture).await);
                }
                Present::Kept(kept) => kept.archive,
                Present::Nothing => return Some(Err(UsirError::no_session())),
            };
            match picture.here(&*archive).await {
                // Everything only rests: it comes once that is over.
                Ok(None) if is_logged_in => None,
                here => Some(here.and_then(|here| here.ok_or_else(UsirError::no_session))),
            }
        };
        answer.into_stream().filter_map(ready)
    });
    answers.next().await.unwrap_or_else(|| Err(closes()))
}

/// The picture, from the server where it is not here.
async fn brought(
    media: &Media,
    mut connection: watch::Receiver<Connection>,
    picture: &Small,
) -> Result<Vec<u8>, UsirError> {
    let is_there = |connection: &Connection| *connection == Connection::Connected;
    loop {
        match picture.from(media).await {
            Err(error) if error.is_retryable() && !is_there(&connection.borrow()) => {
                connection.wait_for(is_there).await.map_err(|_| closes())?;
            }
            answer => return answer,
        }
    }
}

/// Gives what [`Media::upload_avatar`] fails with for a file that it cannot
/// read as a picture the `code` that the app knows for that.
pub(crate) fn unsupported(code: &'static str) -> impl FnOnce(UsirError) -> UsirError {
    move |error| match &*error.code {
        INVALID_INPUT | EMPTY => UsirError::new(ErrorKind::InvalidInput, code, error.message),
        _ => error,
    }
}

fn closes() -> UsirError {
    UsirError::closed("the app is closing")
}
