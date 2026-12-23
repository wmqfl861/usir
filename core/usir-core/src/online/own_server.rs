// SPDX-License-Identifier: AGPL-3.0-only

//! What the account's server says about itself: how long it keeps messages,
//! whether it has a relay, what its operator announces. This phone remembers
//! it for when the server does not answer, and asks again every hour.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Notify, watch};
use usir_store::SqlArchive;
use usir_types::archive::Mutation;
use usir_types::clock::timeout;
use usir_types::server_api::ServerInfo;
use usir_types::{Archive, Clock, Result, UsirError};

use crate::account::{Account, Login};

/// Where it is in the archive.
const MODULE: &str = "server";
const KEY: &str = "info";

/// How long it holds.
const FRESH_FOR: Duration = Duration::from_secs(60 * 60);

/// How long until the server is asked again when it did not say.
const ASK_AGAIN: Duration = Duration::from_secs(5 * 60);

/// How long the server has to answer.
const LIMIT: Duration = Duration::from_secs(10);

/// What this phone last heard from the server of the account in `archive`.
pub(super) async fn last_known(archive: &SqlArchive) -> Option<ServerInfo> {
    let kept = archive.record(MODULE, KEY).await.ok()??;
    // Another version of the app may have written it.
    serde_json::from_slice(&kept).ok()
}

/// Asks the server of `login` when it is time to, each time that it turns out
/// to be `there`, and tells `says`.
pub(super) async fn keep_up(
    login: Login,
    archive: Arc<SqlArchive>,
    says: watch::Sender<Option<ServerInfo>>,
    there: Arc<Notify>,
    account: Account,
    clock: Arc<dyn Clock>,
) {
    let mut due = clock.now();
    loop {
        there.notified().await;
        if clock.now() < due {
            continue;
        }
        let asked = timeout(&*clock, LIMIT, login.server.server_info()).await;
        let fresh_for = match asked {
            Ok(Ok(info)) => {
                let is_news = says.borrow().as_ref() != Some(&info);
                if is_news {
                    // When that fails, the next start does not know it yet.
                    let _ = keep(&archive, &info).await;
                    says.send_replace(Some(info));
                }
                FRESH_FOR
            }
            Ok(Err(e)) => {
                account.refused(&login.device_id, &e).await;
                ASK_AGAIN
            }
            Err(_) => ASK_AGAIN,
        };
        due = clock.now().saturating_add(fresh_for);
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
