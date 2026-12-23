// SPDX-License-Identifier: AGPL-3.0-only

//! The puzzle of a server, solved ahead of time while the user types
//! (C1 `AuthApi::prepare_human_check`). At most one at a time: whoever needs
//! the answer waits for the one that is being solved.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::watch;
use usir_types::clock::timeout;
use usir_types::error::codes as error_codes;
use usir_types::server_api::{ChallengeAnswer, LoginMethod, codes as server_codes};
use usir_types::{Clock, ErrorKind, Result, ServerApi, Timestamp, UsirError};

use crate::puzzle;

/// How long this phone works on a puzzle at most. The usual ones take a
/// second; a server that asks for more than this only wants to wear the
/// phone's battery out, whatever time it gives for the answer.
const LIMIT: Duration = Duration::from_secs(180);

/// A puzzle that is being solved, or has been. A clone is the same one, and
/// it goes on when nobody has it any more.
#[derive(Clone)]
pub struct HumanCheck(Arc<Check>);

struct Check {
    server: String,
    method: LoginMethod,
    /// From then on the server does not take the answer.
    until: Timestamp,
    average_tries: u64,
    tries: Arc<AtomicU64>,
    /// The first one counts.
    outcome: watch::Sender<Option<Result<ChallengeAnswer>>>,
}

impl Check {
    fn end(&self, outcome: Result<ChallengeAnswer>) {
        self.outcome.send_if_modified(|now| {
            let is_first = now.is_none();
            if is_first {
                *now = Some(outcome);
            }
            is_first
        });
    }
}

impl HumanCheck {
    /// Gets a puzzle of `server` for `method`, and starts to solve it on the
    /// current tokio runtime.
    pub(super) async fn start(server: &dyn ServerApi, method: LoginMethod, clock: &Arc<dyn Clock>) -> Result<Self> {
        let asked = clock.now();
        let challenge = server.challenge(method).await?;
        let check = Arc::new(Check {
            server: server.address().name.clone(),
            method,
            until: asked.saturating_add(challenge.valid_for),
            average_tries: 1 << challenge.difficulty.min(63),
            tries: Arc::default(),
            outcome: watch::Sender::new(None),
        });
        let (solving, clock) = (Arc::clone(&check), Arc::clone(clock));
        tokio::spawn(async move {
            let limit = LIMIT.min(challenge.valid_for);
            let mut stopped = solving.outcome.subscribe();
            tokio::select! {
                solved = timeout(&*clock, limit, puzzle::solve(&challenge, &solving.tries)) => {
                    solving.end(solved.unwrap_or_else(|_| Err(too_hard())));
                }
                _ = stopped.wait_for(Option::is_some) => {}
            }
        });
        Ok(Self(check))
    }

    /// Whether this one does for `method` of `server` at the time `now`.
    pub(super) fn is_for(&self, server: &str, method: LoginMethod, now: Timestamp) -> bool {
        let failed = matches!(&*self.0.outcome.borrow(), Some(Err(_)));
        self.0.server == server && self.0.method == method && now < self.0.until && !failed
    }

    pub(super) fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// How many tries it takes on average.
    pub fn average_tries(&self) -> u64 {
        self.0.average_tries
    }

    /// How many tries it has taken so far.
    pub fn tries(&self) -> u64 {
        self.0.tries.load(Ordering::Relaxed)
    }

    /// Waits until it is solved. Fails with
    /// [`SERVER_UNSUPPORTED`](server_codes::SERVER_UNSUPPORTED) when that
    /// takes longer than a phone should spend on it, and with `Cancelled`
    /// after [`Self::stop`].
    pub async fn solved(&self) -> Result<()> {
        self.answer().await.map(|_| ())
    }

    pub(super) async fn answer(&self) -> Result<ChallengeAnswer> {
        let mut outcome = self.0.outcome.subscribe();
        // The sender is in here, so this ends only with an outcome.
        match outcome.wait_for(Option::is_some).await.as_deref() {
            Ok(Some(outcome)) => outcome.clone(),
            _ => Err(UsirError::internal("nobody solves the puzzle")),
        }
    }

    /// Stops solving it. Nothing happens once it is solved.
    pub fn stop(&self) {
        self.0.end(Err(cancelled()));
    }
}

fn too_hard() -> UsirError {
    UsirError::new(
        ErrorKind::Unsupported,
        server_codes::SERVER_UNSUPPORTED,
        "the server's puzzle takes too long",
    )
}

fn cancelled() -> UsirError {
    UsirError::new(
        ErrorKind::Cancelled,
        error_codes::CANCELLED,
        "the puzzle is not needed any more",
    )
}
