// SPDX-License-Identifier: AGPL-3.0-only

//! What the operator of a server has done to an account, to a community or to
//! a message, or those of the directory to a community, and what they say
//! about it to its owner (C3, `getAccountStanding`, `getCommunityClosure`,
//! `getMessageDeletion` and `getDirectoryListing` of
//! `client-governance.yaml`). And that they have decided about a report of
//! the account's.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{ReportReason, Timestamp};

/// The most characters of what an operator writes to an owner:
/// [`Suspension::message`], [`Closing::message`], [`Removal::message`] and
/// [`Deletion::message`].
pub const MAX_OPERATOR_MESSAGE: usize = 1000;

/// What the operator of its server has done that concerns an account.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    /// What they say about suspending it. `None` while it is in good standing.
    pub suspension: Option<Suspension>,
    /// When they last decided about a report that the account handed in: the
    /// latest time of a [`ReportDecision`](super::ReportDecision) in
    /// [`ServerApi::own_reports`](super::ServerApi::own_reports). `None` while
    /// there is none.
    pub report_decided: Option<Timestamp>,
}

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
    /// [`MAX_OPERATOR_MESSAGE`] characters, with line breaks. `None` when
    /// they wrote nothing.
    pub message: Option<String>,
}

impl fmt::Debug for Suspension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Suspension(<hidden>)")
    }
}

/// The operator of its server is closing a community: what they tell its
/// owner. That they are, and when it will be dissolved, everybody in it has
/// from its space (`org.usir.community.frozen`).
#[derive(Clone, PartialEq, Eq)]
pub struct Closing {
    /// Since when.
    pub since: Timestamp,
    /// The rule that the community broke. `None` when the operator named
    /// none.
    pub reason: Option<ReportReason>,
    /// What the operator wrote to the owner, like [`Suspension::message`].
    pub message: Option<String>,
}

impl fmt::Debug for Closing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Closing(<hidden>)")
    }
}

/// The operators of the directory removed a community from it: what they tell
/// its owner, with [`crate::server_api::ListingStatus`].
#[derive(Clone, PartialEq, Eq)]
pub struct Removal {
    /// When they did.
    pub at: Timestamp,
    /// The rule that the community broke. `None` when they named none.
    pub reason: Option<ReportReason>,
    /// What they wrote to the owner, like [`Suspension::message`].
    pub message: Option<String>,
}

impl fmt::Debug for Removal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Removal(<hidden>)")
    }
}

/// The operator of the server of a community deleted a message in one of its
/// channels: what they tell whoever sent it. That they deleted it, everybody
/// in the channel has from the deletion itself.
#[derive(Clone, PartialEq, Eq)]
pub struct Deletion {
    /// When they did.
    pub at: Timestamp,
    /// The rule that the message broke. `None` when the operator named none.
    pub reason: Option<ReportReason>,
    /// What the operator wrote to the sender, like [`Suspension::message`].
    pub message: Option<String>,
}

impl fmt::Debug for Deletion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Deletion(<hidden>)")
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

    #[test]
    fn the_words_about_a_community_or_a_message_do_not_get_into_a_log() {
        let (at, reason) = (Timestamp::from_millis(1), Some(ReportReason::Scam));
        let message = Some("s3cret words".to_owned());
        let closing = Closing {
            since: at,
            reason,
            message: message.clone(),
        };
        assert_eq!(format!("{closing:?}"), "Closing(<hidden>)");
        let removal = Removal {
            at,
            reason,
            message: message.clone(),
        };
        assert_eq!(format!("{removal:?}"), "Removal(<hidden>)");
        let deletion = Deletion { at, reason, message };
        assert_eq!(format!("{deletion:?}"), "Deletion(<hidden>)");
    }
}
