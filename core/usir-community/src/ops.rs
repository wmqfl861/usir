// SPDX-License-Identifier: AGPL-3.0-only

//! Management operations: the app writes the desired state into the space,
//! then reads from the reconciler's result whether it took effect.
//!
//! The reconciler processes desired-state events in order and names the
//! newest one it has checked (`processed_event_id`). A rejected event is
//! listed with its reason, and the reconciler writes the accepted content
//! back over it, so the space's current state is what is in effect.

use serde::{Deserialize, Serialize};
use usir_types::EventId;

use crate::events::{RejectReason, Status};

/// What became of a desired-state event the app wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind")]
pub enum Outcome {
    /// The reconciler has not checked it yet.
    Pending,
    /// In effect.
    Applied,
    /// Did not take effect.
    Rejected {
        /// Why.
        reason: RejectReason,
    },
}

/// What became of `written`. `order`: the desired-state events members wrote
/// into the space, in timeline order as the app synced them, without the
/// service account's write-backs; `current`: the event now in the space's
/// state for the same type and state key.
pub fn outcome(written: &EventId, status: &Status, order: &[EventId], current: Option<&EventId>) -> Outcome {
    if let Some(rejected) = status.rejected.iter().find(|r| &r.event_id == written) {
        return Outcome::Rejected {
            reason: rejected.reason,
        };
    }
    let position = |id: &EventId| order.iter().position(|e| e == id);
    let processed = match (&status.processed_event_id, position(written)) {
        (Some(p), _) if p == written => true,
        (Some(p), Some(mine)) => position(p).is_some_and(|theirs| theirs > mine),
        _ => false,
    };
    if !processed {
        return Outcome::Pending;
    }
    // Checked: in effect unless something else, the reconciler's write-back
    // included, replaced it. A later write by someone else counts as applied
    // and then changed again.
    match current {
        Some(now) if now != written && position(now).is_none_or(|p| position(written).is_some_and(|m| p < m)) => {
            Outcome::Rejected {
                reason: RejectReason::Other,
            }
        }
        _ => Outcome::Applied,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::Rejected;

    fn id(s: &str) -> EventId {
        EventId::new(s)
    }

    fn status(processed: &str) -> Status {
        Status {
            processed_event_id: Some(id(processed)),
            ..Status::default()
        }
    }

    #[test]
    fn pending_until_the_reconciler_gets_there() {
        let order = [id("$1"), id("$2"), id("$3")];
        assert_eq!(
            outcome(&id("$2"), &status("$1"), &order, Some(&id("$2"))),
            Outcome::Pending
        );
        assert_eq!(
            outcome(&id("$2"), &status("$2"), &order, Some(&id("$2"))),
            Outcome::Applied
        );
        assert_eq!(
            outcome(&id("$2"), &status("$3"), &order, Some(&id("$2"))),
            Outcome::Applied
        );
        // A later change by someone else does not make ours a failure.
        assert_eq!(
            outcome(&id("$2"), &status("$3"), &order, Some(&id("$3"))),
            Outcome::Applied
        );
    }

    #[test]
    fn rejected_with_the_reason() {
        let order = [id("$1"), id("$2")];
        let mut s = status("$2");
        s.rejected.push(Rejected {
            event_id: id("$2"),
            event_type: crate::events::MUTE.into(),
            state_key: Some("a:hs1.usir.test".into()),
            reason: RejectReason::InvalidMuteTarget,
        });
        assert_eq!(
            outcome(&id("$2"), &s, &order, Some(&id("$wb"))),
            Outcome::Rejected {
                reason: RejectReason::InvalidMuteTarget
            }
        );
    }

    #[test]
    fn written_back_without_a_listed_reason_is_rejected() {
        // The rejection fell off the list of 20, but the reconciler's
        // write-back (not in the desired-state order) replaced ours.
        let order = [id("$1"), id("$2")];
        assert_eq!(
            outcome(&id("$2"), &status("$2"), &order, Some(&id("$writeback"))),
            Outcome::Rejected {
                reason: RejectReason::Other
            }
        );
    }
}
