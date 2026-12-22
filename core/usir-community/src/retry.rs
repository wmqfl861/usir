// SPDX-License-Identifier: AGPL-3.0-only

//! Waiting out the two refusals that the app's community steps meet in normal
//! operation (issue #76, measured by WP2 in verification 04).
//!
//! 1. A member on another server joins a channel by the restricted rule right
//!    after joining the space. Their join of the space is an event of their
//!    own server and reaches the community's server through federation; until
//!    it does, the community's server refuses the channel join with 403, which
//!    the Matrix gateway reports as [`RESTRICTED_JOIN_DENIED`] (C2). The app
//!    waits half a second and tries again, up to 20 times, which covered every
//!    case WP2 measured, and does not report this as a failure. Other
//!    refusals keep the server's code, such as `M_FORBIDDEN` for a ban, and
//!    are final.
//! 2. Approving one member sends an invitation to the space and to every
//!    channel (31 with 30 channels), and the new member accepts as many; they
//!    all count against the account's rate limits. On 429 the app waits for
//!    `retry_after_ms` and goes on, telling the approver the invitations are
//!    still going out.

use std::future::Future;
use std::time::Duration;

use usir_types::matrix::codes::RESTRICTED_JOIN_DENIED;
use usir_types::{Clock, ErrorKind, Result, UsirError};

/// How long to wait and how often to try again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Tries after a [`RESTRICTED_JOIN_DENIED`] while the space join travels
    /// to the community's server. Zero for steps where a 403 is final.
    pub forbidden_retries: u32,
    /// The wait before each of those tries.
    pub forbidden_wait: Duration,
    /// Tries after a 429.
    pub rate_limited_retries: u32,
    /// The wait after a 429 without `retry_after_ms`.
    pub rate_limited_wait: Duration,
    /// The longest wait the app accepts from `retry_after_ms`.
    pub max_wait: Duration,
}

impl RetryPolicy {
    /// Joining a channel by the restricted rule after joining its space.
    pub const RESTRICTED_JOIN: Self = Self {
        forbidden_retries: 20,
        forbidden_wait: Duration::from_millis(500),
        rate_limited_retries: 60,
        rate_limited_wait: Duration::from_secs(1),
        max_wait: Duration::from_secs(60),
    };

    /// Sending or accepting invitations: a 403 is final.
    pub const INVITATIONS: Self = Self {
        forbidden_retries: 0,
        forbidden_wait: Duration::ZERO,
        rate_limited_retries: 60,
        rate_limited_wait: Duration::from_secs(1),
        max_wait: Duration::from_secs(60),
    };
}

/// What the waiting took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetryStats {
    /// [`RESTRICTED_JOIN_DENIED`] answers before the step went through.
    pub forbidden: u32,
    /// 429 answers before the step went through.
    pub rate_limited: u32,
    /// Time spent waiting.
    pub waited: Duration,
}

/// What to do after `error`: how long to wait before the next try, which
/// `stats` then counts, or `None` to give up.
pub(crate) fn wait_after(policy: &RetryPolicy, stats: &mut RetryStats, error: &UsirError) -> Option<Duration> {
    let wait = match error.kind {
        ErrorKind::Forbidden if error.code == RESTRICTED_JOIN_DENIED && stats.forbidden < policy.forbidden_retries => {
            stats.forbidden += 1;
            policy.forbidden_wait
        }
        ErrorKind::RateLimited if stats.rate_limited < policy.rate_limited_retries => {
            stats.rate_limited += 1;
            error
                .retry_after_ms
                .map(Duration::from_millis)
                .unwrap_or(policy.rate_limited_wait)
                .min(policy.max_wait)
        }
        _ => return None,
    };
    stats.waited += wait;
    Some(wait)
}

/// Runs `step` until it succeeds, waiting on `clock` as `policy` says.
/// Gives the last error once the policy runs out.
pub async fn with_retries<T, F, Fut>(clock: &dyn Clock, policy: &RetryPolicy, mut step: F) -> Result<(T, RetryStats)>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T>>,
{
    let mut stats = RetryStats::default();
    loop {
        match step().await {
            Ok(value) => return Ok((value, stats)),
            Err(error) => {
                let Some(wait) = wait_after(policy, &mut stats, &error) else {
                    return Err(error);
                };
                clock.sleep(wait).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use futures::FutureExt;
    use usir_testkit::clock::ManualClock;
    use usir_types::error::codes;

    use super::*;

    fn forbidden() -> UsirError {
        UsirError::new(
            ErrorKind::Forbidden,
            RESTRICTED_JOIN_DENIED,
            "join: the account is in none of the rooms the join rule names",
        )
    }

    fn banned() -> UsirError {
        UsirError::new(ErrorKind::Forbidden, codes::M_FORBIDDEN, "join: HTTP 403 M_FORBIDDEN")
    }

    fn limited(ms: Option<u64>) -> UsirError {
        let e = UsirError::new(ErrorKind::RateLimited, codes::M_LIMIT_EXCEEDED, "HTTP 429");
        match ms {
            Some(ms) => e.with_retry_after_ms(ms),
            None => e,
        }
    }

    /// Drives `future` with the manual clock until it completes.
    async fn drive<T>(clock: &ManualClock, future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        loop {
            if let Some(out) = (&mut future).now_or_never() {
                return out;
            }
            clock.advance_to_next();
        }
    }

    #[tokio::test]
    async fn a_too_early_join_is_tried_again() {
        let clock = ManualClock::default();
        let calls = Arc::new(AtomicU32::new(0));
        let start = clock.now();
        let step = || {
            let calls = calls.clone();
            async move {
                if calls.fetch_add(1, Ordering::SeqCst) < 3 {
                    Err(forbidden())
                } else {
                    Ok("joined")
                }
            }
        };
        let (value, stats) = drive(&clock, with_retries(&clock, &RetryPolicy::RESTRICTED_JOIN, step))
            .await
            .unwrap();
        assert_eq!(value, "joined");
        assert_eq!(stats.forbidden, 3);
        assert_eq!(
            clock.now().saturating_duration_since(start),
            Duration::from_millis(1500)
        );
    }

    #[tokio::test]
    async fn a_join_refused_21_times_fails() {
        let clock = ManualClock::default();
        let calls = Arc::new(AtomicU32::new(0));
        let step = || {
            let calls = calls.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Err::<(), _>(forbidden())
            }
        };
        let error = drive(&clock, with_retries(&clock, &RetryPolicy::RESTRICTED_JOIN, step))
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Forbidden);
        assert_eq!(calls.load(Ordering::SeqCst), 21);
    }

    #[tokio::test]
    async fn invitations_wait_as_the_server_says() {
        let clock = ManualClock::default();
        let calls = Arc::new(AtomicU32::new(0));
        let start = clock.now();
        let step = || {
            let calls = calls.clone();
            async move {
                match calls.fetch_add(1, Ordering::SeqCst) {
                    0 => Err(limited(Some(2500))),
                    1 => Err(limited(None)),
                    2 => Err(limited(Some(3_600_000))),
                    _ => Ok(()),
                }
            }
        };
        let (_, stats) = drive(&clock, with_retries(&clock, &RetryPolicy::INVITATIONS, step))
            .await
            .unwrap();
        assert_eq!(stats.rate_limited, 3);
        // An hour is capped at a minute: the approver keeps seeing progress.
        assert_eq!(stats.waited, Duration::from_millis(2500 + 1000 + 60_000));
        assert_eq!(clock.now().saturating_duration_since(start), stats.waited);
    }

    #[test]
    fn the_waits_run_out() {
        let policy = RetryPolicy::INVITATIONS;
        let mut stats = RetryStats::default();
        let limited = limited(Some(700));
        for n in 1..=policy.rate_limited_retries {
            assert_eq!(
                wait_after(&policy, &mut stats, &limited),
                Some(Duration::from_millis(700))
            );
            assert_eq!(stats.rate_limited, n);
        }
        let before = stats;
        assert_eq!(wait_after(&policy, &mut stats, &limited), None);
        // Giving up counts nothing.
        assert_eq!(stats, before);
    }

    #[tokio::test]
    async fn a_403_on_an_invitation_is_final() {
        let clock = ManualClock::default();
        let step = || async { Err::<(), _>(banned()) };
        let error = drive(&clock, with_retries(&clock, &RetryPolicy::INVITATIONS, step))
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Forbidden);
    }

    #[tokio::test]
    async fn a_ban_is_not_waited_out() {
        let clock = ManualClock::default();
        let calls = Arc::new(AtomicU32::new(0));
        let step = || {
            let calls = calls.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Err::<(), _>(banned())
            }
        };
        let error = drive(&clock, with_retries(&clock, &RetryPolicy::RESTRICTED_JOIN, step))
            .await
            .unwrap_err();
        assert_eq!(error.code, codes::M_FORBIDDEN);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn other_errors_are_not_retried() {
        let clock = ManualClock::default();
        let calls = Arc::new(AtomicU32::new(0));
        let step = || {
            let calls = calls.clone();
            async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Err::<(), _>(UsirError::not_found("no such room"))
            }
        };
        let error = drive(&clock, with_retries(&clock, &RetryPolicy::RESTRICTED_JOIN, step))
            .await
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotFound);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
