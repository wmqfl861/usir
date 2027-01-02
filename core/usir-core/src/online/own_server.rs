// SPDX-License-Identifier: AGPL-3.0-only

//! What the account's server says about itself: how long it keeps messages,
//! whether it has a relay, what its operator announces, and which of that the
//! user has seen. This phone remembers it for when the server does not answer,
//! and asks again every few minutes while the app is in front.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::future::ready;
use futures::stream::{BoxStream, once};
use tokio::sync::watch;
use usir_store::SqlArchive;
use usir_types::archive::Mutation;
use usir_types::clock::timeout;
use usir_types::server_api::{Announcement, ServerInfo};
use usir_types::{Archive, Clock, Result, UsirError};

use super::Online;
use super::pace::Rounds;
use super::present::{Present, changes_only, together, values};
use super::set_up::Contact;
use super::settings::{Seen, all_seen};
use crate::account::{Account, Login};

/// Where it is in the archive.
const MODULE: &str = "server";
const KEY: &str = "info";

/// The least time from one question to the next.
const PAUSE: Duration = Duration::from_secs(5 * 60);

/// How long the server has to answer.
const LIMIT: Duration = Duration::from_secs(10);

/// What the account's server says about itself, and what of it is news to the
/// user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnServer {
    /// What the server says.
    pub info: ServerInfo,
    seen: Seen,
}

impl OwnServer {
    /// Whether the user has not seen `announcement` as it is now
    /// ([`Online::mark_seen`]).
    pub fn is_unread(&self, announcement: &Announcement) -> bool {
        self.seen.get(&announcement.id) != Some(&announcement.updated)
    }
}

impl Online {
    /// What the account's server says about itself: what this phone last
    /// heard of it first, then every change; `None` without an account, or
    /// before it has heard anything.
    pub fn server_info(&self) -> BoxStream<'static, Option<OwnServer>> {
        changes_only(self.follow(|present| {
            let Some(archive) = present.archive().cloned() else {
                return once(ready(None)).boxed();
            };
            let seen = all_seen(&archive);
            let says = match present {
                Present::AtWork(modules) => values(modules.server_info),
                Present::Kept(_) | Present::Nothing => once(async move { last_known(&archive).await }).boxed(),
            };
            together(says, seen)
                .map(|(info, seen)| info.map(|info| OwnServer { info, seen }))
                .boxed()
        }))
    }
}

/// What this phone last heard from the server of the account in `archive`.
pub(super) async fn last_known(archive: &SqlArchive) -> Option<ServerInfo> {
    let kept = archive.record(MODULE, KEY).await.ok()??;
    // Another version of the app may have written it.
    serde_json::from_slice(&kept).ok()
}

/// Asks the server of `login` when it is time to, each time that it turns out
/// to be there, and tells `says`.
pub(super) async fn keep_up(
    login: Login,
    archive: Arc<SqlArchive>,
    says: watch::Sender<Option<ServerInfo>>,
    mut contact: watch::Receiver<Contact>,
    rounds: Rounds,
    account: Account,
    clock: Arc<dyn Clock>,
) {
    let mut due = rounds.own_server.lock().await;
    while contact.changed().await.is_ok() {
        if clock.uptime() < *due {
            continue;
        }
        match timeout(&*clock, LIMIT, login.server.server_info()).await {
            Ok(Ok(info)) => {
                let is_news = says.borrow().as_ref() != Some(&info);
                if is_news {
                    // When that fails, the next start does not know it yet.
                    let _ = keep(&archive, &info).await;
                    says.send_replace(Some(info));
                }
            }
            Ok(Err(e)) => account.refused(&login.device_id, &e).await,
            Err(_) => {}
        }
        *due = clock.uptime().saturating_add(PAUSE);
    }
}

async fn keep(archive: &SqlArchive, info: &ServerInfo) -> Result<()> {
    let value = serde_json::to_vec(info).map_err(|_| UsirError::internal("what a server says is always JSON"))?;
    let kept = Mutation::SetRecord {
        module: MODULE.to_owned(),
        key: KEY.to_owned(),
        value: Some(value),
    };
    archive.commit(vec![kept]).await.map(drop)
}
