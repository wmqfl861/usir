// SPDX-License-Identifier: AGPL-3.0-only

//! Time.
//!
//! Every module reads the time and waits only through [`Clock`]; clippy
//! rejects `Instant::now`, `SystemTime::now` and tokio's timers everywhere
//! else (`core/clippy.toml`). Tests use `usir_testkit::clock::ManualClock`,
//! so timeouts and retries never wait for real. The one real implementation
//! is `usir_core::SystemClock`.

use std::fmt;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::future::{Either, select};

use crate::Timestamp;
use crate::error::{ErrorKind, UsirError, codes};

/// Wall-clock time and waiting.
#[async_trait]
pub trait Clock: Send + Sync {
    /// The current time. The user can set it at any moment, forward and back.
    fn now(&self) -> Timestamp;

    /// How long the device has been running, in milliseconds like the time,
    /// and also while it slept. Nobody can set that, so it says how much time
    /// has passed since something else happened while the same app was open.
    ///
    /// Goes by [`Self::now`] unless a clock knows better.
    fn uptime(&self) -> Duration {
        self.now().saturating_duration_since(Timestamp::UNIX_EPOCH)
    }

    /// Completes once `duration` has passed on this clock.
    async fn sleep(&self, duration: Duration);
}

/// Says what time it is on the server of the account, as far as this phone
/// knows ([`ServerApi::server_time`]).
///
/// [`ServerApi::server_time`]: crate::server_api::ServerApi::server_time
pub type ServerTime = Arc<dyn Fn() -> Option<Timestamp> + Send + Sync>;

/// What time it is, by the two clocks that a phone knows. What two phones
/// tell each other about the time goes by both: their users can have set
/// their clocks wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    /// By the clock of the phone.
    pub phone: Timestamp,
    /// By the one of its account's server, once that has said so.
    pub server: Option<Timestamp>,
}

impl Moment {
    /// The time on the server; until it has said that, what the phone shows.
    /// How long a server keeps something goes by its own clock.
    pub fn on_server(&self) -> Timestamp {
        self.server.unwrap_or(self.phone)
    }
}

impl From<Timestamp> for Moment {
    /// By the clock of a phone that knows no other.
    fn from(phone: Timestamp) -> Self {
        Self { phone, server: None }
    }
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
    fn a_server_that_said_nothing_yet_has_the_time_of_the_phone() {
        let [phone, server] = [5_000, 9_000].map(Timestamp::from_millis);
        assert_eq!(Moment::from(phone).on_server(), phone);
        let server = Some(server);
        assert_eq!(Some(Moment { phone, server }.on_server()), server);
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
