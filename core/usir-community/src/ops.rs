// SPDX-License-Identifier: AGPL-3.0-only

//! Management operations: the app writes the desired state into the space,
//! then reads from the reconciler's result whether it took effect.
//!
//! The reconciler goes by the space's current state. A pass checks the
//! desired-state events there that it has not checked yet, writes the
//! accepted content back over a rejected one, applies the rest to every
//! channel and at last writes its status: the newest desired-state event it
//! has seen (`processed_event_id`) and those rejected, with why. So the
//! space's current state is what is in effect once the status is there.
//! It also writes the list of admins without a new owner who is on it.
//!
//! The newest event a status names need not be this device's: another admin
//! may have written after it, and what the reconciler wrote back counts as
//! well. [`Changes`] therefore keeps the desired-state events in the order
//! the syncs brought them, from the first change of this device on that
//! still waits.

use futures::channel::oneshot;
use serde_json::Value;
use usir_types::{EventId, Timestamp};

use crate::events::{self, RejectReason, Status};
use crate::view::StateEntry;

/// The most rejections a status names, the newest (C4).
const MAX_REJECTED: usize = 20;

/// How long this device looks out for the outcome of a change.
pub const LOOK_OUT_FOR: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// What became of a change this device wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// In effect, unless somebody changed it again since.
    Applied,
    /// Did not take effect.
    Rejected {
        /// Why.
        reason: RejectReason,
    },
}

/// A change that did not take effect and that nobody waits for any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unheard {
    /// The event type that was written.
    pub event_type: String,
    /// Why it did not take effect.
    pub reason: RejectReason,
}

/// A state event this device wrote.
#[derive(Debug)]
struct Written {
    id: EventId,
    event_type: String,
    state_key: String,
    content: Value,
    at: Timestamp,
    /// A sync brought it.
    synced: bool,
    /// A sync brought it or, in its place, another one of its type and
    /// state key: what the gateway has is as new.
    caught_up: bool,
    /// Who waits for the outcome.
    waiting: Vec<oneshot::Sender<Outcome>>,
}

impl Written {
    fn is(&self, event_type: &str, state_key: &str) -> bool {
        self.event_type == event_type && self.state_key == state_key
    }
}

/// A desired-state event a sync brought.
#[derive(Debug)]
struct Synced {
    id: EventId,
    event_type: String,
    state_key: String,
    /// The reconciler wrote it: accepted content over a rejected event.
    written_back: bool,
}

/// The state events this device wrote into one space whose outcome it does
/// not know yet.
#[derive(Debug, Default)]
pub struct Changes {
    written: Vec<Written>,
    synced: Vec<Synced>,
}

impl Changes {
    /// This device wrote the state event `id`. The outcome comes once the
    /// syncs brought it, or never.
    pub fn wrote(
        &mut self,
        id: EventId,
        event_type: &str,
        state_key: &str,
        content: Value,
        now: Timestamp,
    ) -> oneshot::Receiver<Outcome> {
        let (outcome, waiter) = oneshot::channel();
        self.written.push(Written {
            id,
            event_type: event_type.to_owned(),
            state_key: state_key.to_owned(),
            content,
            at: now,
            synced: false,
            caught_up: false,
            waiting: vec![outcome],
        });
        waiter
    }

    /// Waits as well for the outcome of what this device wrote last for
    /// this type and state key; `None` once that is known.
    pub fn wait_too(&mut self, event_type: &str, state_key: &str) -> Option<oneshot::Receiver<Outcome>> {
        let last = self.written.iter_mut().rfind(|w| w.is(event_type, state_key))?;
        let (outcome, waiter) = oneshot::channel();
        last.waiting.push(outcome);
        Some(waiter)
    }

    /// The content this device wrote last for this type and state key, until
    /// a sync brings it: what the gateway has is older. After a gap in the
    /// timeline a sync brings only the newest event, somebody else's in its
    /// place, and that one counts then.
    pub fn unsynced(&self, event_type: &str, state_key: &str) -> Option<&Value> {
        let last = self.written.iter().rfind(|w| w.is(event_type, state_key))?;
        (!last.caught_up).then_some(&last.content)
    }

    /// Takes in a state event of the space as a sync brings it, `by_service`
    /// when the service account sent it, and settles what `status`, the
    /// space's newest, decides. Gives the rejections that nobody waits for
    /// any more.
    pub fn take_in(
        &mut self,
        entry: &StateEntry,
        by_service: bool,
        status: Option<&Status>,
        now: Timestamp,
    ) -> Vec<Unheard> {
        self.written.retain(|w| w.at.saturating_add(LOOK_OUT_FOR) > now);
        if self.written.is_empty() {
            self.synced.clear();
            return Vec::new();
        }
        if let Some(id) = &entry.event_id {
            // An earlier one of this device does not stand for its later
            // ones.
            let up_to = self.written.iter().position(|w| &w.id == id);
            for (at, w) in self.written.iter_mut().enumerate() {
                w.synced |= &w.id == id;
                w.caught_up |= w.is(&entry.event_type, &entry.state_key) && up_to.is_none_or(|up_to| at <= up_to);
            }
            if events::DESIRED.contains(&entry.event_type.as_str()) {
                self.synced.push(Synced {
                    id: id.clone(),
                    event_type: entry.event_type.clone(),
                    state_key: entry.state_key.clone(),
                    written_back: by_service,
                });
            }
        }
        self.settle(status)
    }

    /// Settles what `status` decides; see [`Self::take_in`].
    pub fn settle(&mut self, status: Option<&Status>) -> Vec<Unheard> {
        let mut unheard = Vec::new();
        let mut waiting = Vec::new();
        for w in std::mem::take(&mut self.written) {
            let Some(outcome) = self.outcome(&w, status) else {
                waiting.push(w);
                continue;
            };
            let heard = w.waiting.into_iter().filter_map(|w| w.send(outcome).ok()).count();
            if let Outcome::Rejected { reason } = outcome
                && heard == 0
            {
                unheard.push(Unheard {
                    event_type: w.event_type,
                    reason,
                });
            }
        }
        self.written = waiting;
        if self.written.is_empty() {
            self.synced.clear();
        }
        unheard
    }

    fn outcome(&self, w: &Written, status: Option<&Status>) -> Option<Outcome> {
        if !events::DESIRED.contains(&w.event_type.as_str()) {
            // The reconciler has no say in it.
            return w.synced.then_some(Outcome::Applied);
        }
        let status = status?;
        let rejected = |id: &EventId| status.rejected.iter().find(|r| &r.event_id == id).map(|r| r.reason);
        if let Some(reason) = rejected(&w.id) {
            return Some(Outcome::Rejected { reason });
        }
        let processed = status.processed_event_id.as_ref()?;
        if processed == &w.id {
            return Some(Outcome::Applied);
        }
        let position = |id: &EventId| self.synced.iter().position(|s| &s.id == id);
        let mine = position(&w.id)?;
        let newest = position(processed).filter(|p| *p > mine)?;
        // Another event may have taken its place before the reconciler
        // looked; that one then has the change in it, or undid it, and is
        // rejected with it.
        let mut last = &w.id;
        let mut written_back = false;
        for s in &self.synced[mine + 1..=newest] {
            if w.is(&s.event_type, &s.state_key) {
                written_back = s.written_back;
                if !s.written_back {
                    last = &s.id;
                }
            }
        }
        Some(match rejected(last) {
            Some(reason) => Outcome::Rejected { reason },
            // Rejected longer ago than the status names. Unless it is full
            // it names every rejection: then the service account wrote for
            // another reason, to take a new owner off the list of admins.
            None if written_back && status.rejected.len() >= MAX_REJECTED => Outcome::Rejected {
                reason: RejectReason::Other,
            },
            None => Outcome::Applied,
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use usir_types::UserId;

    use super::*;
    use crate::events::{MUTE, MUTE_ALL, ROLES, Rejected, SETTINGS, STATUS};

    const NOW: Timestamp = Timestamp::from_millis(1_000);

    fn id(s: &str) -> EventId {
        EventId::new(s)
    }

    fn entry(event_type: &str, state_key: &str, event_id: &str) -> StateEntry {
        StateEntry {
            event_type: event_type.into(),
            state_key: state_key.into(),
            sender: UserId::new("@anyone:hs1.usir.test"),
            event_id: Some(id(event_id)),
            ts: None,
            content: json!({}),
            replaced: None,
        }
    }

    fn status(processed: &str, rejected: &[(&str, RejectReason)]) -> Status {
        Status {
            processed_event_id: Some(id(processed)),
            rejected: rejected
                .iter()
                .map(|(event_id, reason)| Rejected {
                    event_id: id(event_id),
                    event_type: SETTINGS.into(),
                    state_key: None,
                    reason: *reason,
                })
                .collect(),
            ..Status::default()
        }
    }

    /// One space with the changes of this device, and the syncs.
    #[derive(Default)]
    struct Space {
        changes: Changes,
        status: Option<Status>,
    }

    impl Space {
        fn wrote(&mut self, event_type: &str, event_id: &str) -> oneshot::Receiver<Outcome> {
            self.changes.wrote(id(event_id), event_type, "", json!({}), NOW)
        }

        fn sync(&mut self, event_type: &str, event_id: &str) -> Vec<Unheard> {
            self.changes
                .take_in(&entry(event_type, "", event_id), false, self.status.as_ref(), NOW)
        }

        fn write_back(&mut self, event_type: &str, event_id: &str) -> Vec<Unheard> {
            self.changes
                .take_in(&entry(event_type, "", event_id), true, self.status.as_ref(), NOW)
        }

        fn report(&mut self, processed: &str, rejected: &[(&str, RejectReason)]) -> Vec<Unheard> {
            self.status = Some(status(processed, rejected));
            self.changes
                .take_in(&entry(STATUS, "", "$status"), true, self.status.as_ref(), NOW)
        }
    }

    fn pending(waiter: &mut oneshot::Receiver<Outcome>) -> bool {
        waiter.try_recv().unwrap().is_none()
    }

    fn outcome(waiter: &mut oneshot::Receiver<Outcome>) -> Outcome {
        waiter.try_recv().unwrap().expect("settled")
    }

    #[test]
    fn a_change_waits_until_the_reconciler_gets_there() {
        let mut space = Space::default();
        space.report("$0", &[]);
        let mut mine = space.wrote(SETTINGS, "$2");
        // Another admin was first.
        space.sync(MUTE_ALL, "$1");
        space.sync(SETTINGS, "$2");
        space.report("$1", &[]);
        assert!(pending(&mut mine));
        space.report("$2", &[]);
        assert_eq!(outcome(&mut mine), Outcome::Applied);
        assert!(space.changes.written.is_empty() && space.changes.synced.is_empty());
    }

    #[test]
    fn a_later_event_of_somebody_else_tells_as_well() {
        let mut space = Space::default();
        let mut mine = space.wrote(SETTINGS, "$1");
        space.sync(SETTINGS, "$1");
        space.sync(MUTE_ALL, "$2");
        space.report("$2", &[]);
        assert_eq!(outcome(&mut mine), Outcome::Applied);

        // So does what the reconciler wrote back over a mute of somebody
        // else that it rejected.
        let mut mine = space.wrote(SETTINGS, "$3");
        space.sync(MUTE, "$bad");
        space.sync(SETTINGS, "$3");
        space.write_back(MUTE, "$back");
        space.report("$back", &[("$bad", RejectReason::InvalidMuteTarget)]);
        assert_eq!(outcome(&mut mine), Outcome::Applied);

        // And a later change of the same setting counts as applied and
        // then changed again.
        let mut mine = space.wrote(SETTINGS, "$4");
        space.sync(SETTINGS, "$4");
        space.sync(SETTINGS, "$5");
        space.report("$5", &[]);
        assert_eq!(outcome(&mut mine), Outcome::Applied);
    }

    #[test]
    fn a_rejected_change_has_its_reason() {
        let mut space = Space::default();
        let mut mine = space.wrote(SETTINGS, "$1");
        space.sync(SETTINGS, "$1");
        space.write_back(SETTINGS, "$back");
        assert!(pending(&mut mine), "the reason comes with the status");
        let unheard = space.report("$1", &[("$1", RejectReason::UnsupportedChange)]);
        assert_eq!(
            outcome(&mut mine),
            Outcome::Rejected {
                reason: RejectReason::UnsupportedChange
            }
        );
        assert_eq!(unheard, [], "somebody waited for it");
    }

    #[test]
    fn a_change_that_another_one_replaced_goes_with_it() {
        // Two changes at once: the reconciler sees only the second, which
        // has the first in it, and rejects it.
        let mut space = Space::default();
        let mut first = space.wrote(SETTINGS, "$1");
        let mut second = space.wrote(SETTINGS, "$2");
        space.sync(SETTINGS, "$1");
        space.sync(SETTINGS, "$2");
        space.write_back(SETTINGS, "$back");
        space.report("$back", &[("$2", RejectReason::LimitExceeded)]);
        let rejected = Outcome::Rejected {
            reason: RejectReason::LimitExceeded,
        };
        assert_eq!(outcome(&mut first), rejected);
        assert_eq!(outcome(&mut second), rejected);
    }

    #[test]
    fn written_back_without_a_reason_is_rejected_if_the_list_is_full() {
        let others: Vec<_> = (0..20).map(|n| format!("$other{n}")).collect();
        let others: Vec<_> = others
            .iter()
            .map(|event_id| (event_id.as_str(), RejectReason::InvalidFormat))
            .collect();
        for (rejected, expected) in [
            // It fell off the list.
            (
                &others[..],
                Outcome::Rejected {
                    reason: RejectReason::Other,
                },
            ),
            // The service account wrote over it for another reason.
            (&others[1..], Outcome::Applied),
        ] {
            let mut space = Space::default();
            let mut mine = space.wrote(ROLES, "$1");
            space.sync(ROLES, "$1");
            space.write_back(ROLES, "$back");
            space.report("$back", rejected);
            assert_eq!(outcome(&mut mine), expected);
        }
    }

    #[test]
    fn a_rejection_nobody_waits_for_is_unheard() {
        let mut space = Space::default();
        drop(space.wrote(SETTINGS, "$1"));
        drop(space.wrote(MUTE_ALL, "$2"));
        space.sync(SETTINGS, "$1");
        space.sync(MUTE_ALL, "$2");
        assert_eq!(
            space.report("$2", &[("$1", RejectReason::UnsupportedChange)]),
            [Unheard {
                event_type: SETTINGS.into(),
                reason: RejectReason::UnsupportedChange
            }]
        );
    }

    #[test]
    fn the_name_is_settled_once_it_is_synced() {
        let mut space = Space::default();
        let mut mine = space.wrote("m.room.name", "$1");
        space.report("$0", &[]);
        assert!(pending(&mut mine));
        space.sync("m.room.name", "$other");
        assert!(pending(&mut mine));
        space.sync("m.room.name", "$1");
        assert_eq!(outcome(&mut mine), Outcome::Applied);
    }

    #[test]
    fn the_next_change_builds_on_what_no_sync_brought_yet() {
        let mut changes = Changes::default();
        assert_eq!(changes.unsynced(SETTINGS, ""), None);
        let _first = changes.wrote(id("$1"), SETTINGS, "", json!(1), NOW);
        let _second = changes.wrote(id("$2"), SETTINGS, "", json!(2), NOW);
        let _mute = changes.wrote(id("$3"), MUTE, "bob:hs1.usir.test", json!(3), NOW);
        assert_eq!(changes.unsynced(SETTINGS, ""), Some(&json!(2)));
        assert_eq!(changes.unsynced(MUTE, ""), None);
        let _ = changes.take_in(&entry(SETTINGS, "", "$1"), false, None, NOW);
        assert_eq!(changes.unsynced(SETTINGS, ""), Some(&json!(2)));
        let _ = changes.take_in(&entry(SETTINGS, "", "$2"), false, None, NOW);
        assert_eq!(changes.unsynced(SETTINGS, ""), None, "the gateway has it now");
        assert_eq!(changes.unsynced(MUTE, "bob:hs1.usir.test"), Some(&json!(3)));
    }

    #[test]
    fn after_a_gap_in_the_timeline_the_newest_event_counts() {
        let mut changes = Changes::default();
        let _mine = changes.wrote(id("$1"), SETTINGS, "", json!(1), NOW);
        let _ = changes.take_in(&entry(MUTE_ALL, "", "$2"), false, None, NOW);
        assert_eq!(changes.unsynced(SETTINGS, ""), Some(&json!(1)));
        // Another device of the owner wrote later, and the sync leaves out
        // what came between.
        let _ = changes.take_in(&entry(SETTINGS, "", "$9"), false, None, NOW);
        assert_eq!(changes.unsynced(SETTINGS, ""), None);
        assert!(!changes.written[0].synced);

        // The same with two changes of this device: the later one is
        // settled, and the earlier one does not come back in its place.
        let mut changes = Changes::default();
        let _first = changes.wrote(id("$1"), SETTINGS, "", json!(1), NOW);
        let mut second = changes.wrote(id("$2"), SETTINGS, "", json!(2), NOW);
        let _ = changes.take_in(&entry(SETTINGS, "", "$2"), false, Some(&status("$2", &[])), NOW);
        assert_eq!(outcome(&mut second), Outcome::Applied);
        assert_eq!(changes.unsynced(SETTINGS, ""), None);
    }

    #[test]
    fn everybody_who_waits_for_a_change_hears_of_it() {
        let mut space = Space::default();
        assert!(space.changes.wait_too(SETTINGS, "").is_none());
        drop(space.wrote(SETTINGS, "$1"));
        let mut again = space.changes.wait_too(SETTINGS, "").unwrap();
        assert!(space.changes.wait_too(MUTE_ALL, "").is_none());
        space.sync(SETTINGS, "$1");
        let unheard = space.report("$1", &[("$1", RejectReason::LimitExceeded)]);
        assert_eq!(
            outcome(&mut again),
            Outcome::Rejected {
                reason: RejectReason::LimitExceeded
            }
        );
        assert_eq!(unheard, [], "one of them still waited");

        // Of two changes of the same setting the later one counts.
        let _first = space.wrote(SETTINGS, "$2");
        let _second = space.wrote(SETTINGS, "$3");
        let mut again = space.changes.wait_too(SETTINGS, "").unwrap();
        space.sync(SETTINGS, "$2");
        space.report("$2", &[]);
        assert!(pending(&mut again));
        space.sync(SETTINGS, "$3");
        space.report("$3", &[]);
        assert_eq!(outcome(&mut again), Outcome::Applied);
    }

    #[test]
    fn a_mute_of_somebody_else_says_nothing_about_this_one() {
        let mut space = Space::default();
        let mut mute = |event_id: &str, user: &str| space.changes.wrote(id(event_id), MUTE, user, json!({}), NOW);
        let (mut bob, mut carol) = (mute("$1", "bob:hs1.usir.test"), mute("$2", "carol:hs1.usir.test"));
        for (event_id, user, by_service) in [
            ("$1", "bob:hs1.usir.test", false),
            ("$2", "carol:hs1.usir.test", false),
            ("$back", "carol:hs1.usir.test", true),
        ] {
            let _ = space
                .changes
                .take_in(&entry(MUTE, user, event_id), by_service, None, NOW);
        }
        space.report("$back", &[("$2", RejectReason::InvalidMuteTarget)]);
        assert_eq!(outcome(&mut bob), Outcome::Applied);
        assert_eq!(
            outcome(&mut carol),
            Outcome::Rejected {
                reason: RejectReason::InvalidMuteTarget
            }
        );
    }

    #[test]
    fn the_device_looks_out_for_a_while_only() {
        let mut space = Space::default();
        let mut mine = space.wrote(SETTINGS, "$1");
        let last = NOW.saturating_add(LOOK_OUT_FOR - std::time::Duration::from_millis(1));
        space.changes.take_in(&entry(SETTINGS, "", "$1"), false, None, last);
        assert!(pending(&mut mine));
        let later = NOW.saturating_add(LOOK_OUT_FOR);
        space.changes.take_in(&entry(MUTE_ALL, "", "$2"), false, None, later);
        assert!(mine.try_recv().is_err(), "given up");
        assert!(space.changes.synced.is_empty());
    }
}
