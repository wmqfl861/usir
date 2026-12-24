// SPDX-License-Identifier: AGPL-3.0-only

//! What the engine has the modules of the account's server do (C3): create
//! communities, count how much space the files of each member take, try
//! whether another server answers, and tell what has become of a community
//! that the account is out of although nobody said how.

use std::cmp::Reverse;

use usir_types::error_codes::{
    USIR_COMMUNITY_DISSOLVED, USIR_GOVERNANCE_COMMUNITY_BLOCKED, USIR_GOVERNANCE_SERVER_BLOCKED,
};
use usir_types::server_api::NewCommunity;

use super::manage::{Permission, description, text};
use super::*;
use crate::events::Blocked;
use crate::view::Ended;

/// How long [`Engine::create`] waits for the server at most, besides the
/// time that its answers take.
pub(super) const CREATED_WITHIN: Duration = Duration::from_secs(30);

/// How often it asks again when it could not reach the server.
const UNREACHED: u64 = 2;

/// A community that the user set out to create.
pub(super) struct Creation {
    /// What they want.
    new: NewCommunity,
    /// What the server knows it by.
    request_id: String,
}

/// How often this device asked in vain about a community that is over, or may
/// be.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Asked {
    failed: u32,
    /// When to ask again; `None`: right away.
    pub(super) again_at: Option<Timestamp>,
}

impl Asked {
    /// Nobody answered at `now`.
    pub(super) fn put_off(&mut self, now: Timestamp) {
        self.failed = self.failed.saturating_add(1);
        self.again_at = Some(now.saturating_add(backoff(self.failed)));
    }
}

/// How much space the files of an account take in a community.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileUsage {
    /// An opaque handle of the account, as in [`MemberEntry::handle`]; also
    /// of somebody who is no longer in the community.
    pub handle: String,
    /// The account, for the owner and the admins to see.
    pub user_id: UserId,
    /// The nickname in the community, if this device knows it.
    pub display_name: Option<String>,
    /// In bytes.
    pub used: u64,
}

impl Engine {
    /// Creates a community on the account's server, with the account as its
    /// owner, and follows it.
    ///
    /// Without an answer nobody knows whether the server has created it. So
    /// after an error that may pass (`is_retryable`), which comes once the
    /// app has asked for a while, the same call goes on where this one
    /// stopped: it never makes a second community, until the engine starts
    /// anew or something else was to be created. A community that the server
    /// did create comes with a sync all the same.
    ///
    /// Fails with `InvalidInput` for a name or description out of bounds,
    /// and as [`ServerApi::create_community`] does.
    pub async fn create(&self, new: NewCommunity) -> Result<(CommunityRef, Vec<Update>)> {
        let new = NewCommunity {
            name: text(&new.name, events::MAX_NAME)?.to_owned(),
            // For the server a blank one is none.
            description: Some(description(new.description.as_deref())?.to_owned()),
            ..new
        };
        let mut creation = self.creation.lock().await;
        let mut community = self.ask_to_create(&mut creation, &new).await?;
        if self.is_over(&community.space_id) {
            // An earlier call made it, and it was dissolved since.
            *creation = None;
            community = self.ask_to_create(&mut creation, &new).await?;
        }
        let _op = self.ops.lock().await;
        let updates = self.enter(community.clone()).await?;
        *creation = None;
        Ok((community, updates))
    }

    /// Asks the server for the community `new`, by the same number until it
    /// has created that or refused to.
    async fn ask_to_create(&self, creation: &mut Option<Creation>, new: &NewCommunity) -> Result<CommunityRef> {
        let request_id = match creation {
            Some(creation) if creation.new == *new => creation.request_id.clone(),
            _ => {
                let request_id = self.new_handle();
                *creation = Some(Creation {
                    new: new.clone(),
                    request_id: request_id.clone(),
                });
                request_id
            }
        };
        let until = self.clock.now().saturating_add(CREATED_WITHIN);
        let mut unreached = 0;
        loop {
            let error = match self.server.create_community(new, &request_id).await {
                Ok(community) => return Ok(community),
                Err(error) => error,
            };
            let wait = match error.kind {
                // It is at it, or at another one of the account.
                ErrorKind::RateLimited => error
                    .retry_after_ms
                    .map_or(Duration::from_secs(1), Duration::from_millis),
                ErrorKind::Network | ErrorKind::Unavailable => {
                    unreached += 1;
                    if unreached > UNREACHED {
                        return Err(error);
                    }
                    Duration::from_secs(unreached)
                }
                _ => {
                    *creation = None;
                    return Err(error);
                }
            };
            if self.clock.now().saturating_add(wait) > until {
                return Err(error);
            }
            self.clock.sleep(wait).await;
        }
    }

    /// The account was in the community, and is not any more or it was
    /// dissolved.
    fn is_over(&self, space: &RoomId) -> bool {
        self.lock().followed.get(space).is_some_and(|f| {
            let own = f.space.membership_of(&self.me);
            f.space.dissolved.is_some() || matches!(own, Some(Membership::Leave | Membership::Ban))
        })
    }

    /// How much space the files of each member take in one community, the
    /// most first, without those who have none. The account's server knows
    /// the files of its own accounts, and no others. For the owner and the
    /// admins, else `M_FORBIDDEN`.
    pub async fn file_usage(&self, space: &RoomId) -> Result<Vec<FileUsage>> {
        self.may(space, &Permission::Community(Action::ManageFiles))?;
        let community = self.community(space).ok_or_else(not_followed)?;
        // Every page has all of them.
        let mut members = self.server.community_media(&community, None).await?.members;
        members.retain(|member| member.used > 0);
        members.sort_by_key(|member| Reverse(member.used));
        let usage = members.into_iter().filter_map(|member| {
            let who = self.sender(space, &member.user_id)?;
            Some(FileUsage {
                handle: who.handle,
                user_id: member.user_id,
                display_name: who.display_name,
                used: member.used,
            })
        });
        Ok(usage.collect())
    }

    /// Asks the account's server whether that of a community answers, which
    /// the view gives a hint about. For the time that the user looks at the
    /// community, about once a minute: the servers try no more often, and
    /// the answer can take as long as such a try. A community of the
    /// account's own server, and one that the account is not in, needs none.
    pub async fn check_server(&self, space: &RoomId) -> Result<Vec<Update>> {
        let server = {
            let inner = self.lock();
            let there = inner.followed.get(space).filter(|f| f.remote(&self.me));
            there
                .filter(|_| inner.joined(space, &self.me))
                .map(|f| f.community.server_name.clone())
        };
        let Some(server) = server else {
            return Ok(Vec::new());
        };
        let answer = self.server.server_reachability(&server).await?;
        Ok(self.set_server_reachable(&server, answer.reachable))
    }

    /// Asks what has become of a community that the account is out of while
    /// nobody said how ([`SpaceState::explain`]), of one at a call. The
    /// server of the community may take its time, and nothing else waits for
    /// it.
    pub(super) async fn explain_an_end(&self, now: Timestamp) -> Result<Vec<Update>> {
        let community = {
            let inner = self.lock();
            let due = |f: &&Followed| f.explain_at(&self.me).is_some_and(|at| at <= now);
            inner.followed.values().find(due).map(|f| f.community.clone())
        };
        let Some(community) = community else {
            return Ok(Vec::new());
        };
        let space = &community.space_id;
        let ended = match self.what_became_of(&community).await {
            Ok(ended) => ended,
            Err(error) if error.is_login_over() => return Err(error),
            Err(_) => {
                if let Some(f) = self.lock().followed.get_mut(space) {
                    f.asked.put_off(self.clock.now());
                }
                return Ok(Vec::new());
            }
        };
        let _op = self.ops.lock().await;
        if let Some(f) = self.lock().followed.get_mut(space) {
            f.asked = Asked::default();
            f.space.explain(&self.me, ended);
        }
        self.persist(space).await?;
        Ok(vec![Update::Changed(space.clone())])
    }

    /// What has become of `community`, for an account that is not in it:
    /// [`Ended::Left`] when it is still there, `None` when nobody knows it.
    /// Fails when nobody answers, or the login is over, which says nothing
    /// about the community.
    pub(super) async fn what_became_of(&self, community: &CommunityRef) -> Result<Option<Ended>> {
        let error = match self.server.preview_community(community).await {
            Ok(_) => return Ok(Some(Ended::Left)),
            Err(error) => error,
        };
        if error.kind.is_retryable() || error.is_login_over() {
            return Err(error);
        }
        Ok(match error.code.as_str() {
            USIR_COMMUNITY_DISSOLVED => Some(Ended::Dissolved),
            USIR_GOVERNANCE_SERVER_BLOCKED => Some(Ended::Blocked(Blocked::Server)),
            USIR_GOVERNANCE_COMMUNITY_BLOCKED => Some(Ended::Blocked(Blocked::Community)),
            _ => None,
        })
    }
}
