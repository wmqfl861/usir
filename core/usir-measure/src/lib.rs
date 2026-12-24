// SPDX-License-Identifier: AGPL-3.0-only

//! What the measuring app (WP9) measures on real phones: the way from a
//! network to the server ([`connection`], docs/verification/03), an archive
//! with years of messages ([`archive`], docs/verification/08), how two phones
//! connect directly ([`direct`], docs/verification/02) and which notices come,
//! and when ([`notices`], docs/verification/12). For what needs a server the
//! phone gets an account of its own ([`phone`]).
//!
//! The app reaches it through C1's `DiagnosticsApi` and writes the results
//! down as the JSON lines that `tests/e2e/wp1/mainland_probe.py report` sums
//! up. None of them holds an address, an account or any content.

pub mod archive;
pub mod connection;
pub mod direct;
pub mod notices;
pub mod phone;
mod stun;

use std::time::{Duration, Instant};

use usir_types::{Clock, Timestamp, UsirError};

/// A step that was measured.
#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    /// Its name, the same everywhere.
    pub step: &'static str,
    /// How long it took, in milliseconds. For a step that failed, how long
    /// that took.
    pub ms: f64,
    /// When it ended.
    pub at: Timestamp,
    /// The kind of address, where a step runs once for each.
    pub family: Option<Family>,
    /// What went wrong, one of a few fixed words, `None` when it worked.
    pub error: Option<String>,
}

impl Measurement {
    /// `step` took this long and has just ended.
    fn took(step: &'static str, time: Duration, clock: &dyn Clock) -> Self {
        Self {
            step,
            ms: time.as_secs_f64() * 1000.0,
            at: clock.now(),
            family: None,
            error: None,
        }
    }
}

/// The kinds of internet addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Four bytes.
    Ipv4,
    /// Sixteen bytes.
    Ipv6,
}

/// Where the results go, each as soon as it is there.
pub type Record<'a> = &'a mut (dyn FnMut(Measurement) + Send);

/// An error that a result names in one word.
trait Word {
    fn word(&self) -> String;
}

impl Word for UsirError {
    fn word(&self) -> String {
        self.code.clone()
    }
}

/// Times `action` and records it as `step`.
#[allow(clippy::disallowed_methods, reason = "it measures real time")]
async fn timed<T, E: Word>(
    clock: &dyn Clock,
    record: Record<'_>,
    step: &'static str,
    family: Option<Family>,
    action: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    let begin = Instant::now();
    let outcome = action.await;
    record(Measurement {
        family,
        error: outcome.as_ref().err().map(Word::word),
        ..Measurement::took(step, begin.elapsed(), clock)
    });
    outcome
}
