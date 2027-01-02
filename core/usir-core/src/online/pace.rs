// SPDX-License-Identifier: AGPL-3.0-only

//! When to do what is done now and then, such as once a day, sooner again
//! after a failure, and at once when there is a reason to. All of it goes by
//! [`Clock::uptime`](usir_types::Clock::uptime): the user can set the time of
//! day back by a year, and it would not be time for as long.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, watch};
use usir_security::provider::SetUp;
use usir_types::archive::codes::STORAGE_FULL;
use usir_types::{Result, UsirError};

use super::security::Asked;
use super::set_up::Contact;
use super::standing::Questions;

/// How long until the next time.
const AGAIN: Duration = Duration::from_secs(24 * 60 * 60);

/// The wait after the first failure in a row; every further one doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(60);

/// The longest of these waits.
const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);

/// What a login remembers of what it does now and then, for whatever works for
/// it next. Each time that the user puts the phone away for more than a
/// moment, iOS suspends the app, and when they are back all of that is made
/// anew: no reason to ask the server once more for what it has just said.
///
/// Each part belongs to one task, which keeps it for as long as it goes on.
/// The next one waits for that.
#[derive(Clone, Default)]
pub(super) struct Rounds {
    /// The contact with the server so far.
    pub(super) contact: watch::Sender<Contact>,
    /// When to ask the server about itself.
    pub(super) own_server: Arc<Mutex<Duration>>,
    /// What it was asked about the standing of the account.
    pub(super) standing: Arc<Mutex<Questions>>,
    /// When to settle the profile of the account with it.
    pub(super) profile: Arc<Mutex<Duration>>,
    /// When to look whether there is something to set up, and how far that was
    /// the last time.
    pub(super) setting_up: Arc<Mutex<Pace>>,
    pub(super) set_up: watch::Sender<Option<SetUp>>,
    /// What it was asked about the safety of the account.
    pub(super) security: Arc<Mutex<Asked>>,
    /// Whether the account has an identity that this phone does not hold, as
    /// far as the server was asked.
    pub(super) is_elsewhere: Arc<Mutex<Option<bool>>>,
}

/// When it is time: at first it is, and by [`Self::done`] not before a day is
/// over.
#[derive(Default)]
pub(super) struct Pace {
    due: Duration,
    /// How many failed in a row.
    failures: u32,
    /// The last one failed, and that may be over once the user is back.
    is_waiting: bool,
    /// The contact at which it was done the last time.
    last: Contact,
}

impl Pace {
    /// Whether it is time at `contact`, and it is `now`.
    pub(super) fn is_due(&self, now: Duration, contact: Contact) -> bool {
        let is_back = self.is_waiting && contact.returns != self.last.returns;
        self.due <= now || is_back || contact.changes != self.last.changes
    }

    /// It was done at `contact`, or has failed, and it is `now`.
    pub(super) fn done<T>(&mut self, outcome: &Result<T>, now: Duration, contact: Contact) {
        let pause = match outcome {
            // A user who makes space on the phone comes back from elsewhere.
            Err(e) if e.is_retryable() || e.code == STORAGE_FULL => {
                let wait = FIRST_WAIT.saturating_mul(1 << self.failures.min(16)).min(LONGEST_WAIT);
                self.failures += 1;
                // A server that asks for more time needs it whoever is back.
                self.is_waiting = e.retry_after_ms.is_none();
                wait.max(Duration::from_millis(e.retry_after_ms.unwrap_or_default()))
            }
            Err(_) => {
                self.is_waiting = false;
                AGAIN
            }
            Ok(_) => {
                (self.failures, self.is_waiting) = (0, false);
                AGAIN
            }
        };
        (self.due, self.last) = (now.saturating_add(pause), contact);
    }

    /// Until what has just failed with `error` is done, something does not
    /// work: it is time again soon, however often it has failed. A server that
    /// asks for more time gets it.
    pub(super) fn hurry(&mut self, error: &UsirError, now: Duration) {
        if error.retry_after_ms.is_none() {
            self.due = self.due.min(now.saturating_add(FIRST_WAIT));
        }
    }
}

#[cfg(test)]
mod tests {
    use usir_types::ErrorKind;

    use super::*;

    const MINUTE: u64 = 60;
    const DAY: u64 = 24 * 60 * MINUTE;

    const NOW: Duration = Duration::from_secs(1);

    /// How many seconds it waits after each of `outcomes`.
    fn waits(outcomes: impl IntoIterator<Item = Result<()>>) -> Vec<u64> {
        let here = Contact::default();
        let mut pace = Pace::default();
        assert!(pace.is_due(NOW, here));
        let wait = |outcome| {
            pace.done(&outcome, NOW, here);
            let wait = pace.due - NOW;
            let just_before = pace.due - Duration::from_millis(1);
            assert!(!pace.is_due(just_before, here) && pace.is_due(pace.due, here));
            wait.as_secs()
        };
        outcomes.into_iter().map(wait).collect()
    }

    fn fails(kind: ErrorKind) -> UsirError {
        UsirError::new(kind, "M_UNKNOWN", "a failure")
    }

    #[test]
    fn it_is_time_once_a_day() {
        assert_eq!(waits([Ok(()), Ok(()), Err(fails(ErrorKind::Internal))]), [DAY; 3]);
    }

    #[test]
    fn failures_are_tried_again_ever_later() {
        let failure = || Err(fails(ErrorKind::Network));
        let mut waited: Vec<_> = [1, 2, 4, 8, 16, 32, 60, 60].map(|minutes| minutes * MINUTE).into();
        waited.extend([DAY, MINUTE]);
        let outcomes = (0..8).map(|_| failure()).chain([Ok(()), failure()]);
        assert_eq!(waits(outcomes), waited);
        // However many there are.
        assert_eq!(waits((0..100).map(|_| failure())).last(), Some(&(60 * MINUTE)));
    }

    #[test]
    fn the_server_says_how_long_to_leave_it_alone() {
        let asks = |seconds: u64| UsirError {
            retry_after_ms: Some(seconds * 1000),
            ..fails(ErrorKind::RateLimited)
        };
        assert_eq!(waits([Err(asks(5)), Err(asks(7200))]), [MINUTE, 7200]);
    }

    /// What keeps something from working until it is done is tried again soon,
    /// also when it only seems to fail again.
    #[test]
    fn what_is_urgent_does_not_wait_long() {
        let here = Contact::default();
        let mut pace = Pace::default();
        let mut wait = |kind, retry_after_ms| {
            let error = UsirError {
                retry_after_ms,
                ..fails(kind)
            };
            pace.done::<()>(&Err(error.clone()), NOW, here);
            pace.hurry(&error, NOW);
            (pace.due - NOW).as_secs()
        };
        for kind in [ErrorKind::Network, ErrorKind::Network, ErrorKind::Internal] {
            assert_eq!(wait(kind, None), MINUTE);
        }
        assert_eq!(wait(ErrorKind::RateLimited, Some(7_200_000)), 7200);
    }

    /// Whether it is time at once when the user is back, and when something
    /// about the devices or the keys has changed.
    fn reasons(outcome: Result<()>) -> (bool, bool) {
        let here = Contact {
            times: 3,
            changes: 2,
            returns: 1,
            at_keys: 0,
        };
        let mut pace = Pace::default();
        pace.done(&outcome, NOW, here);
        assert!(!pace.is_due(NOW, Contact { times: 4, ..here }));
        let is_reason = |contact| pace.is_due(NOW, contact);
        (
            is_reason(Contact { returns: 2, ..here }),
            is_reason(Contact { changes: 3, ..here }),
        )
    }

    #[test]
    fn who_comes_back_does_not_wait_for_what_has_failed() {
        assert_eq!(reasons(Ok(())), (false, true));
        assert_eq!(reasons(Err(fails(ErrorKind::Unavailable))), (true, true));
        let full = UsirError::new(ErrorKind::Conflict, STORAGE_FULL, "no space on the phone");
        assert_eq!(reasons(Err(full)), (true, true));
        // This would only fail again.
        assert_eq!(reasons(Err(fails(ErrorKind::Internal))), (false, true));
        let not_yet = UsirError {
            retry_after_ms: Some(1),
            ..fails(ErrorKind::RateLimited)
        };
        assert_eq!(reasons(Err(not_yet)), (false, true));
    }
}
