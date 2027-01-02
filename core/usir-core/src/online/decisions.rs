// SPDX-License-Identifier: AGPL-3.0-only

//! That the operator of the account's server has decided about something that
//! the user reported. The server says when that was last each time that the
//! phone asks how the account stands ([`standing`](super::standing)), and this
//! phone remembers up to which decision the user has seen what came of it.

use std::future::ready;
use std::sync::Arc;

use futures::StreamExt;
use futures::stream::{BoxStream, once};
use serde_json::json;
use usir_store::SqlArchive;
use usir_types::{Archive, Result, Timestamp};

use super::Online;
use super::present::{Present, changes_only, together, values};
use super::settings::{set, setting, whenever_set};

/// The time of the latest decision that the user has seen.
const SEEN: &str = "device.read_report_decision";

impl Online {
    /// When the operator of the account's server last decided about a report
    /// of the user's, until the user has seen it ([`Self::mark_decided_seen`]):
    /// how it is now, then every change. `None` before the server has said
    /// so, and without a login, when nobody could look at what came of it.
    /// Stays as it is when what works for the account is made anew, as on an
    /// iPhone each time that the user comes back to the app.
    pub fn unseen_decision(&self) -> BoxStream<'static, Option<Timestamp>> {
        let account = self.account.states();
        changes_only(self.follow(move |present| {
            let Present::AtWork(modules) = present else {
                return once(ready(None)).boxed();
            };
            let decided = values(account.clone()).map(|now| now.report_decided);
            let seen = whenever_set(&modules.archive, &[SEEN], seen);
            together(decided.boxed(), seen)
                .map(|(decided, seen)| decided.filter(|at| seen.is_none_or(|seen| seen < *at)))
                .boxed()
        }))
    }

    /// The user has seen what came of their reports up to the decision `at`.
    /// Fails as [`Self::with`] does, and when the archive does.
    pub async fn mark_decided_seen(&self, at: Timestamp) -> Result<()> {
        let _marking = self.marking.lock().await;
        let mark = |modules: super::Modules| async move {
            if seen(modules.archive.clone()).await.is_some_and(|seen| at <= seen) {
                return Ok(());
            }
            modules.archive.commit(vec![set(SEEN, json!(at))]).await.map(drop)
        };
        self.with(mark).await
    }
}

async fn seen(archive: Arc<SqlArchive>) -> Option<Timestamp> {
    setting(&*archive, SEEN).await
}
