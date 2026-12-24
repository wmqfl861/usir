// SPDX-License-Identifier: AGPL-3.0-only

//! What the operator of a server has done to an account (C3,
//! `getAccountStanding` of `client-governance.yaml`).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{ReportReason, Timestamp};

/// The most characters of [`Suspension::message`].
pub const MAX_SUSPENSION_MESSAGE: usize = 1000;

/// The operator of its server has suspended an account. Its owner can still
/// log in, read, leave, take their own messages back and delete the account.
/// Everything else that would reach somebody the server refuses with
/// `M_USER_SUSPENDED`. What goes from phone to phone it cannot refuse: that
/// the app leaves alone by itself.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suspension {
    /// Since when.
    pub since: Timestamp,
    /// The end of the appeal period: before it the operator cannot delete the
    /// account.
    pub appeal_until: Timestamp,
    /// The rule that the account broke. `None` when the operator named none.
    pub reason: Option<ReportReason>,
    /// What the operator wrote to the owner: plain text of at most
    /// [`MAX_SUSPENSION_MESSAGE`] characters, with line breaks. `None` when
    /// they wrote nothing.
    pub message: Option<String>,
}

impl fmt::Debug for Suspension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Suspension(<hidden>)")
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The phone keeps it like this, and another version of the app reads it.
    #[test]
    fn it_is_kept_as_it_is() {
        let full = Suspension {
            since: Timestamp::from_millis(1),
            appeal_until: Timestamp::from_millis(2),
            reason: Some(ReportReason::Scam),
            message: Some("s3cret\nwords".to_owned()),
        };
        let kept = json!({ "since": 1, "appeal_until": 2, "reason": "scam", "message": "s3cret\nwords" });
        assert_eq!(serde_json::to_value(&full).unwrap(), kept);
        assert_eq!(serde_json::from_value::<Suspension>(kept).unwrap(), full);
        assert!(!format!("{full:?}").contains("s3cret"));

        let bare = json!({ "since": 1, "appeal_until": 2, "reason": null, "message": null });
        let bare = serde_json::from_value::<Suspension>(bare).unwrap();
        assert_eq!((bare.reason, bare.message), (None, None));
    }
}
