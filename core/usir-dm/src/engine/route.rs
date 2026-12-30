// SPDX-License-Identifier: AGPL-3.0-only

//! Which way a file goes to the peer, and how large it can be there.
//!
//! A direct channel has no limit. Of the relays the smaller limit counts, and
//! the server has its own. The user hears of it before they send one.

use usir_types::content::SaidFile;
use usir_types::{ConversationId, ErrorKind, ErrorParams, Result, UsirError};

use super::Reply;
use super::messages::may_use_server;
use super::progress::Progress;
use super::state::Core;
use crate::codes;
use crate::delivery::Path;

/// How a file would go to the peer if the user sent it now
/// ([`Engine::file_route`](super::Engine::file_route)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileRoute {
    /// The way; `None` when it would wait on this phone.
    pub path: Option<Path>,
    /// How many bytes it can have; `None` when that does not matter, or when
    /// nobody has said it yet.
    pub limit: Option<u64>,
}

/// Somebody who waits for a [`FileRoute`].
pub(super) type Asks = (ConversationId, Reply<FileRoute>);

impl Core {
    /// Answers those who want to know how a file would go, once this phone
    /// can tell.
    pub fn show_routes(&mut self) {
        for (id, reply) in std::mem::take(&mut self.asks) {
            match self.route(&id) {
                // Nobody waits any more when the caller gave up.
                Some(route) => drop(reply.send(Ok(route))),
                None => self.asks.push((id, reply)),
            }
        }
    }

    /// How a file would go in a chat; `None` while a channel may be up in a
    /// moment.
    fn route(&self, id: &ConversationId) -> Option<FileRoute> {
        let (Some(chat), Some(line)) = (self.chats.get(id), self.lines.get(id)) else {
            return Some(FileRoute::default());
        };
        let server = || (self.deps.server_file_limit)();
        let through_server = || FileRoute {
            path: Some(Path::Server),
            limit: server(),
        };
        match (line.channel(), self.obstacle(chat, None)) {
            (Some(Path::Relayed), obstacle) => {
                let limit = line.file_limit()?;
                match (limit, obstacle) {
                    // They take messages only.
                    (0, None) => Some(through_server()),
                    // What they do not take goes there.
                    (_, None) => Some(FileRoute {
                        path: Some(Path::Relayed),
                        limit: server().map(|server| server.max(limit)),
                    }),
                    (_, Some(_)) => Some(FileRoute {
                        path: Some(Path::Relayed),
                        limit: Some(limit),
                    }),
                }
            }
            (Some(path), _) => Some(FileRoute {
                path: Some(path),
                limit: None,
            }),
            (None, None) => Some(through_server()),
            (None, Some(Progress::Leaving)) => None,
            (None, Some(_)) => Some(FileRoute {
                path: None,
                limit: self.file_limit(id, None),
            }),
        }
    }

    /// How large a file can be that goes through the relays of both sides:
    /// the smaller of what the two allow. `peer` is what the peer's phone
    /// said, if there is a channel or was one; a side without a relay has no
    /// say.
    pub fn relay_file_limit(&self, peer: Option<u64>) -> Option<u64> {
        let own = (self.deps.relay_file_limit)();
        own.into_iter().chain(peer).min()
    }

    /// Fails when a message has a file that is too large for the only way
    /// that there is.
    pub fn check_file_sizes(&self, id: &ConversationId, files: &[SaidFile]) -> Result<()> {
        let largest = files.iter().map(|file| file.size).max();
        match largest.zip(self.file_limit(id, None)) {
            Some((largest, limit)) if largest > limit => Err(too_large(limit)),
            _ => Ok(()),
        }
    }

    /// How large the files can be that go to the peer now, whichever way; `None`
    /// while there is no limit, or may be none. `exception` is what the user
    /// said to a message that would go through the server.
    pub fn file_limit(&self, id: &ConversationId, exception: Option<bool>) -> Option<u64> {
        let (line, chat) = (self.lines.get(id)?, self.chats.get(id)?);
        let is_relayed = match line.channel() {
            Some(path) => path == Path::Relayed,
            None => chat.hides_ip(),
        };
        if !is_relayed {
            return None;
        }
        let relays = self.relay_limit_of(id);
        if !may_use_server(chat, exception) {
            return relays;
        }
        let server = (self.deps.server_file_limit)()?;
        Some(server.max(relays.unwrap_or_default()))
    }

    /// How large a file can be that goes through the relays in a chat, as far
    /// as this phone has heard.
    pub fn relay_limit_of(&self, id: &ConversationId) -> Option<u64> {
        let connection = self.connections.get(id);
        self.relay_file_limit(connection.and_then(|connection| connection.relay_file_limit()))
    }
}

/// A file is larger than `limit`, and nothing that there is takes that.
pub(super) fn too_large(limit: u64) -> UsirError {
    let message = "the file is too large for every way that there is now";
    UsirError::new(ErrorKind::Conflict, codes::FILE_TOO_LARGE, message).with_params(ErrorParams {
        max_bytes: i64::try_from(limit).ok(),
        ..ErrorParams::default()
    })
}
