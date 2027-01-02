// SPDX-License-Identifier: AGPL-3.0-only

//! Whether the operator of the server has suspended the account
//! ([`State::suspension`](crate::account::State::suspension)). Nothing tells
//! the phone: it asks every few minutes while the app is in front, and at once
//! when the server has refused something for that. When a suspension begins
//! or ends, what works for the account is made anew
//! ([`Modules::suspended`](super::Modules::suspended)).
//!
//! The same answer says when they last decided about a report of the user's
//! ([`State::report_decided`](crate::account::State::report_decided)).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use usir_types::Clock;
use usir_types::clock::timeout;

use super::pace::Rounds;
use super::set_up::Contact;
use crate::account::{Account, Login};

/// The least time from one question to the next.
const PAUSE: Duration = Duration::from_secs(5 * 60);

/// The same as long as the server has not answered, and from one question that
/// a refusal has caused to the next: whoever is refused something wants to
/// know why at once, but a server that says one thing and does another is not
/// asked each time.
const PAUSE_IN_DOUBT: Duration = Duration::from_secs(60);

/// How long the server has to answer.
const LIMIT: Duration = Duration::from_secs(10);

/// What the server was asked about it.
#[derive(Default)]
pub(super) struct Questions {
    /// When it was last asked at all, and when a refusal last was the reason.
    asked: Option<Duration>,
    doubted: Option<Duration>,
    /// It has answered since the login, or the app was opened.
    has_answered: bool,
    /// It has refused something for a suspension, and did not say more yet.
    in_doubt: bool,
    /// The refusals up to now.
    doubts: Option<watch::Receiver<u64>>,
}

/// Asks the server of `login` when it is time to, each time that it turns out
/// to be there, and tells `account`.
pub(super) async fn keep_up(
    login: Login,
    account: Account,
    mut contact: watch::Receiver<Contact>,
    rounds: Rounds,
    clock: Arc<dyn Clock>,
) {
    let mut questions = rounds.standing.lock().await;
    let Questions {
        asked,
        doubted,
        has_answered,
        in_doubt,
        doubts,
    } = &mut *questions;
    let doubts = doubts.get_or_insert_with(|| account.doubts());
    loop {
        tokio::select! {
            changed = contact.changed() => if changed.is_err() {
                return;
            },
            Ok(()) = doubts.changed() => *in_doubt = true,
        }
        let (last, pause) = match (*in_doubt, *has_answered) {
            (true, _) => (*doubted, PAUSE_IN_DOUBT),
            (false, false) => (*asked, PAUSE_IN_DOUBT),
            (false, true) => (*asked, PAUSE),
        };
        if last.is_some_and(|last| clock.uptime() < last.saturating_add(pause)) {
            continue;
        }
        let answer = timeout(&*clock, LIMIT, login.server.standing()).await;
        let was_in_doubt = *in_doubt;
        match answer {
            Ok(Ok(standing)) => {
                account.set_standing(&login.device_id, standing).await;
                (*has_answered, *in_doubt) = (true, false);
            }
            Ok(Err(e)) => account.refused(&login.device_id, &e).await,
            Err(_) => {}
        }
        // Not before: whoever is cut off has to ask again.
        *asked = Some(clock.uptime());
        if was_in_doubt {
            *doubted = *asked;
        }
    }
}
