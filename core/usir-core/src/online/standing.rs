// SPDX-License-Identifier: AGPL-3.0-only

//! Whether the operator of the server has suspended the account
//! ([`State::suspension`](crate::account::State::suspension)). Nothing tells
//! the phone: it asks every few minutes while the app is in front, and at once
//! when the server has refused something for that. When a suspension begins
//! or ends, what works for the account is made anew
//! ([`Modules::suspended`](super::Modules::suspended)).
//!
//! The same answer says when they last decided about a report of the user's
//! ([`Modules::report_decided`](super::Modules::report_decided)).

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use usir_types::clock::timeout;
use usir_types::{Clock, Timestamp};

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

/// Asks the server of `login` when it is time to, each time that it turns out
/// to be there, and tells `account`, and `decided` when the operator last
/// decided about a report.
pub(super) async fn keep_up(
    login: Login,
    account: Account,
    decided: watch::Sender<Option<Timestamp>>,
    mut contact: watch::Receiver<Contact>,
    clock: Arc<dyn Clock>,
) {
    let mut doubts = account.doubts();
    // When it last asked at all, and when a refusal last made it ask.
    let (mut asked, mut doubted) = (None, None);
    let (mut has_answered, mut in_doubt) = (false, false);
    loop {
        tokio::select! {
            changed = contact.changed() => if changed.is_err() {
                return;
            },
            Ok(()) = doubts.changed() => in_doubt = true,
        }
        let (last, pause) = match (in_doubt, has_answered) {
            (true, _) => (doubted, PAUSE_IN_DOUBT),
            (false, false) => (asked, PAUSE_IN_DOUBT),
            (false, true) => (asked, PAUSE),
        };
        // After the clock was set back nobody can tell how long ago it was.
        let waited = last.and_then(|last| clock.now().checked_duration_since(last));
        if waited.is_some_and(|waited| waited < pause) {
            continue;
        }
        let answer = timeout(&*clock, LIMIT, login.server.standing()).await;
        asked = Some(clock.now());
        if in_doubt {
            doubted = asked;
        }
        match answer {
            Ok(Ok(standing)) => {
                (has_answered, in_doubt) = (true, false);
                decided.send_replace(standing.report_decided);
                account.set_suspension(&login.device_id, standing.suspension).await;
            }
            Ok(Err(e)) => account.refused(&login.device_id, &e).await,
            Err(_) => {}
        }
    }
}
