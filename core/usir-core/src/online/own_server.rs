// SPDX-License-Identifier: AGPL-3.0-only

//! What the account's server says about itself: how long it keeps messages,
//! whether it has a relay, what its operator announces. This phone remembers
//! it for when the server does not answer, and asks again every few minutes
//! while the app is in front.

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use futures::future::ready;
use futures::stream::{BoxStream, once, unfold};
use tokio::sync::watch;
use usir_store::SqlArchive;
use usir_types::archive::Mutation;
use usir_types::clock::timeout;
use usir_types::server_api::ServerInfo;
use usir_types::{Archive, Clock, Result, UsirError};

use super::Online;
use super::present::{Present, changes_only};
use super::set_up::Contact;
use crate::account::{Account, Login};

/// Where it is in the archive.
const MODULE: &str = "server";
const KEY: &str = "info";

/// The least time from one question to the next.
const PAUSE: Duration = Duration::from_secs(5 * 60);

/// How long the server has to answer.
const LIMIT: Duration = Duration::from_secs(10);

impl Online {
    /// What the account's server says about itself: what this phone last
    /// heard of it first, then every change; `None` without an account, or
    /// before it has heard anything.
    pub fn server_info(&self) -> BoxStream<'static, Option<ServerInfo>> {
        changes_only(self.follow(|present| match present {
            Present::AtWork(modules) => values(modules.server_info),
            Present::Kept(kept) => once(async move { last_known(&kept.archive).await }).boxed(),
            Present::Nothing => once(ready(None)).boxed(),
        }))
    }
}

/// What it says now, and whenever that changes.
fn values<T: Clone + Send + Sync + 'static>(mut says: watch::Receiver<T>) -> BoxStream<'static, T> {
    says.mark_changed();
    let next = |mut says: watch::Receiver<T>| async {
        says.changed().await.ok()?;
        let now = says.borrow_and_update().clone();
        Some((now, says))
    };
    unfold(says, next).boxed()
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
    account: Account,
    clock: Arc<dyn Clock>,
) {
    let mut due = clock.now();
    while contact.changed().await.is_ok() {
        if clock.now() < due {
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
        due = clock.now().saturating_add(PAUSE);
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
