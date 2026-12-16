// SPDX-License-Identifier: AGPL-3.0-only

//! Time.
//!
//! Every module reads the time and waits only through [`Clock`]; clippy
//! rejects `Instant::now`, `SystemTime::now` and tokio's timers everywhere
//! else (`core/clippy.toml`). Tests use `usir_testkit::clock::ManualClock`,
//! so timeouts and retries never wait for real. The one real implementation
//! is `usir_core::SystemClock`.
//!
//! Still to add by WP3 when needed: a monotonic reading for measuring
//! durations across wall-clock changes.

use std::fmt;
use std::future::Future;
use std::pin::pin;
use std::time::Duration;

use async_trait::async_trait;
use futures::future::{Either, select};

use crate::Timestamp;
use crate::error::{ErrorKind, UsirError, codes};

/// Wall-clock time and waiting.
#[async_trait]
pub trait Clock: Send + Sync {
    /// The current time.
    fn now(&self) -> Timestamp;

    /// Completes once `duration` has passed on this clock.
    async fn sleep(&self, duration: Duration);
}

/// The future did not complete in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Elapsed;

impl fmt::Display for Elapsed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("timed out")
    }
}

impl std::error::Error for Elapsed {}

impl From<Elapsed> for UsirError {
    fn from(_: Elapsed) -> Self {
        UsirError::new(ErrorKind::Network, codes::TIMEOUT, "timed out")
    }
}

/// Runs `future` until it completes or `duration` passes on `clock`.
pub async fn timeout<F: Future>(clock: &dyn Clock, duration: Duration, future: F) -> Result<F::Output, Elapsed> {
    let future = pin!(future);
    match select(future, clock.sleep(duration)).await {
        Either::Left((output, _)) => Ok(output),
        Either::Right(((), _)) => Err(Elapsed),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    /// Sleeps finish at once and move the clock forward.
    struct Instant(AtomicI64);

    #[async_trait]
    impl Clock for Instant {
        fn now(&self) -> Timestamp {
            Timestamp::from_millis(self.0.load(Ordering::SeqCst))
        }

        async fn sleep(&self, duration: Duration) {
            self.0.fetch_add(duration.as_millis() as i64, Ordering::SeqCst);
        }
    }

    #[test]
    fn timeout_returns_output_or_elapsed() {
        let clock = Instant(AtomicI64::new(0));
        let ready = futures::executor::block_on(timeout(&clock, Duration::from_secs(1), async { 7 }));
        assert_eq!(ready, Ok(7));

        let never = futures::executor::block_on(timeout(
            &clock,
            Duration::from_secs(1),
            futures::future::pending::<()>(),
        ));
        assert_eq!(never, Err(Elapsed));
        assert_eq!(clock.now(), Timestamp::from_millis(1_000));

        let err = UsirError::from(Elapsed);
        assert_eq!(err.code, codes::TIMEOUT);
        assert!(err.is_retryable());
    }
}
