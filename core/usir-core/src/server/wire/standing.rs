// SPDX-License-Identifier: AGPL-3.0-only

//! What the operator has done to the account, as `client-governance.yaml`
//! has it.

use serde::Deserialize;
use usir_types::server_api::ServerAddress;
use usir_types::server_api::standing::{MAX_SUSPENSION_MESSAGE, Suspension};
use usir_types::{ReportReason, Result, Timestamp};

use super::{Answer, Wire, plain};

/// `AccountStanding`.
#[derive(Deserialize)]
pub(crate) struct Standing {
    suspension: Option<Suspended>,
}

/// `Suspension`.
#[derive(Deserialize)]
struct Suspended {
    since_ts: i64,
    appeal_until_ts: i64,
    reason: Option<ReportReason>,
    message: Option<String>,
}

impl Wire<Option<Suspension>> for Standing {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<Option<Suspension>> {
        Ok(self.suspension.map(|suspended| {
            // The app shows it as it is, so it gets no more than C3 allows.
            let message = suspended.message.unwrap_or_default();
            let message = plain(&message, MAX_SUSPENSION_MESSAGE, |c| c == '\n' || c == '\t');
            Suspension {
                since: Timestamp::said_by_server(suspended.since_ts),
                appeal_until: Timestamp::said_by_server(suspended.appeal_until_ts),
                reason: suspended.reason,
                message: Some(message).filter(|message| !message.trim().is_empty()),
            }
        }))
    }
}
