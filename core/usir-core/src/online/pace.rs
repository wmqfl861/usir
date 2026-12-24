// SPDX-License-Identifier: AGPL-3.0-only

//! How often to do what is done once a day, and sooner again after a failure.

use std::time::Duration;

use usir_types::{Result, Timestamp};

/// How long until the next time.
const AGAIN: Duration = Duration::from_secs(24 * 60 * 60);

/// The wait after the first failure in a row; every further one doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(60);

/// The longest of these waits.
const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);

/// When it is time.
pub(super) struct Pace {
    due: Timestamp,
    /// How many failed in a row.
    failures: u32,
}

impl Pace {
    /// It is time `now`, for the first time.
    pub(super) fn new(now: Timestamp) -> Self {
        Self { due: now, failures: 0 }
    }

    pub(super) fn is_due(&self, now: Timestamp) -> bool {
        self.due <= now
    }

    /// It was done, or has failed, and it is `now`.
    pub(super) fn done<T>(&mut self, outcome: &Result<T>, now: Timestamp) {
        let pause = match outcome {
            Err(e) if e.is_retryable() => {
                let wait = FIRST_WAIT.saturating_mul(1 << self.failures.min(16)).min(LONGEST_WAIT);
                self.failures += 1;
                wait.max(Duration::from_millis(e.retry_after_ms.unwrap_or_default()))
            }
            Err(_) => AGAIN,
            Ok(_) => {
                self.failures = 0;
                AGAIN
            }
        };
        self.due = now.saturating_add(pause);
    }
}

#[cfg(test)]
mod tests {
    use usir_types::{ErrorKind, UsirError};

    use super::*;

    const MINUTE: u64 = 60;
    const DAY: u64 = 24 * 60 * MINUTE;

    /// How many seconds it waits after each of `outcomes`.
    fn waits(outcomes: impl IntoIterator<Item = Result<()>>) -> Vec<u64> {
        let now = Timestamp::from_millis(1_000);
        let mut pace = Pace::new(now);
        assert!(pace.is_due(now));
        let wait = |outcome| {
            pace.done(&outcome, now);
            let wait = pace.due.saturating_duration_since(now);
            let just_before = now.saturating_add(wait - Duration::from_millis(1));
            assert!(!pace.is_due(just_before) && pace.is_due(pace.due));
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
}
