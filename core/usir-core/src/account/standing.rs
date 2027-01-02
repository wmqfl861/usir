// SPDX-License-Identifier: AGPL-3.0-only

//! What the operator of the server has done to the account, and when they last
//! decided about something that its user reported. The server says so when it
//! is asked. This phone remembers the first: the app says the same at its next
//! start, and sends nothing that waits before the server is there.
//!
//! The login goes on all the same, so this is no [`Phase`](super::Phase) of
//! its own. Whoever acts for the user has to look: the server refuses what
//! reaches it, and not what goes from phone to phone.

use tokio::sync::watch;
use usir_store::SqlArchive;
use usir_types::archive::Mutation;
use usir_types::server_api::{Standing, Suspension};
use usir_types::{Archive, DeviceId, Result, UsirError};

use super::Account;

/// Where it is in the archive.
const MODULE: &str = "server";
const KEY: &str = "suspension";

/// What the server last said to this phone about the account in `archive`.
pub(super) async fn last_known(archive: &SqlArchive) -> Option<Suspension> {
    let kept = archive.record(MODULE, KEY).await.ok()??;
    // Another version of the app may have written it.
    serde_json::from_slice(&kept).ok()
}

async fn keep(archive: &SqlArchive, suspension: Option<&Suspension>) -> Result<()> {
    let value = suspension.map(serde_json::to_vec).transpose();
    let kept = Mutation::SetRecord {
        module: MODULE.to_owned(),
        key: KEY.to_owned(),
        value: value.map_err(|_| UsirError::internal("a suspension is always JSON"))?,
    };
    archive.commit(vec![kept]).await.map(drop)
}

impl Account {
    /// The server says to `device` how the account stands with its operator.
    /// Nothing happens unless this phone is logged in as that device.
    pub(crate) async fn set_standing(&self, device: &DeviceId, standing: Standing) {
        let Ok(_held) = self.inner.hold().await else { return };
        let now = self.state();
        let Some(archive) = now.archive.as_ref().filter(|_| now.is_logged_in_as(device)) else {
            return;
        };
        let Standing {
            suspension,
            report_decided,
        } = standing;
        if now.suspension != suspension {
            // When that fails, the next start hears it from the server again.
            let _ = keep(archive, suspension.as_ref()).await;
        } else if now.report_decided == report_decided {
            return;
        }
        self.inner.state.send_modify(|now| {
            now.suspension = suspension;
            now.report_decided = report_decided;
        });
    }

    /// Follows how often the server has refused something because its operator
    /// suspended the account, while this phone did not know that.
    pub(crate) fn doubts(&self) -> watch::Receiver<u64> {
        self.inner.doubts.subscribe()
    }

    /// The server has refused a request of `device` for that.
    pub(crate) fn is_in_doubt(&self, device: &DeviceId) {
        let is_news = {
            let now = self.inner.state.borrow();
            now.is_logged_in_as(device) && now.suspension.is_none()
        };
        if is_news {
            self.inner.doubts.send_modify(|doubts| *doubts += 1);
        }
    }
}
