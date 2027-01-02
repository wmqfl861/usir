// SPDX-License-Identifier: AGPL-3.0-only

//! What the operator has done to the account, or to a community or a message
//! of it, and those of the directory to a community, as
//! `client-governance.yaml` has it.

use serde::Deserialize;
use usir_types::server_api::ServerAddress;
use usir_types::server_api::standing::{Closing, Deletion, MAX_OPERATOR_MESSAGE, Removal, Standing, Suspension};
use usir_types::{ReportReason, Result, Timestamp};

use super::{Answer, Wire, plain};

/// `AccountStanding`.
#[derive(Deserialize)]
pub(crate) struct AccountStanding {
    suspension: Option<Suspended>,
    /// Servers from before 0.14.0 have none.
    report_decided_ts: Option<i64>,
}

/// `Suspension`.
#[derive(Deserialize)]
struct Suspended {
    since_ts: i64,
    appeal_until_ts: i64,
    reason: Option<ReportReason>,
    message: Option<String>,
}

impl Wire<Standing> for AccountStanding {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<Standing> {
        Ok(Standing {
            suspension: self.suspension.map(|suspended| Suspension {
                since: Timestamp::said_by_server(suspended.since_ts),
                appeal_until: Timestamp::said_by_server(suspended.appeal_until_ts),
                reason: suspended.reason,
                message: words(suspended.message),
            }),
            report_decided: self.report_decided_ts.map(Timestamp::said_by_server),
        })
    }
}

/// The answer of `getCommunityClosure`.
#[derive(Deserialize)]
pub(crate) struct Closed {
    closure: Closure,
}

/// `CommunityClosure`. When the community will be dissolved is also in its
/// space, from where the app has it.
#[derive(Deserialize)]
struct Closure {
    closed_ts: i64,
    reason: Option<ReportReason>,
    message: Option<String>,
}

impl Wire<Closing> for Closed {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<Closing> {
        Ok(Closing {
            since: Timestamp::said_by_server(self.closure.closed_ts),
            reason: self.closure.reason,
            message: words(self.closure.message),
        })
    }
}

/// `Removal` of `directory.yaml`, in `DirectoryListing`.
#[derive(Deserialize)]
pub(super) struct Removed {
    removed_ts: i64,
    reason: Option<ReportReason>,
    message: Option<String>,
}

impl From<Removed> for Removal {
    fn from(removed: Removed) -> Self {
        Self {
            at: Timestamp::said_by_server(removed.removed_ts),
            reason: removed.reason,
            message: words(removed.message),
        }
    }
}

/// The answer of `getMessageDeletion`.
#[derive(Deserialize)]
pub(crate) struct Deleted {
    deletion: MessageDeletion,
}

/// `MessageDeletion`.
#[derive(Deserialize)]
struct MessageDeletion {
    deleted_ts: i64,
    reason: Option<ReportReason>,
    message: Option<String>,
}

impl Wire<Deletion> for Deleted {
    fn check(self, _: &Answer, _: &ServerAddress) -> Result<Deletion> {
        Ok(Deletion {
            at: Timestamp::said_by_server(self.deletion.deleted_ts),
            reason: self.deletion.reason,
            message: words(self.deletion.message),
        })
    }
}

/// `OperatorMessage`: the app shows it as it is, so it gets no more than C3
/// allows.
fn words(message: Option<String>) -> Option<String> {
    let message = plain(&message?, MAX_OPERATOR_MESSAGE, |c| c == '\n' || c == '\t');
    Some(message).filter(|message| !message.trim().is_empty())
}
