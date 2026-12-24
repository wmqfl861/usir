// SPDX-License-Identifier: AGPL-3.0-only

//! What this phone does for the encryption of the account without the user
//! ([`DeviceIdentity::set_up`]). Until that is done nobody can tell this phone
//! from one that somebody else has logged in: other accounts send it nothing
//! encrypted.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::watch;
use usir_security::provider::{DeviceIdentity, SetUp};
use usir_types::Clock;

use super::modules::Turn;
use crate::account::Account;

/// How long until it looks again whether everything is still there.
const AGAIN: Duration = Duration::from_secs(24 * 60 * 60);

/// The wait after the first failure in a row; every further one doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(60);

/// The longest of these waits.
const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);

/// What those who wait for the server go by.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Contact {
    /// How many times the server was there, and everything up to then here.
    pub(super) times: u64,
    /// How many times devices of the account had come or gone by then, or the
    /// user had changed something about its keys.
    pub(super) changes: u64,
}

/// Has `identity` set up what it can, once this phone has the account and the
/// server is there: then, once a day, and after a change of the account's
/// devices or keys. Not while another phone is taking the account over, for
/// that one does it then. Tells `says` how far it is.
pub(super) async fn keep_set_up(
    identity: Arc<DeviceIdentity>,
    turn: Turn,
    mut contact: watch::Receiver<Contact>,
    says: watch::Sender<Option<SetUp>>,
    account: Account,
    clock: Arc<dyn Clock>,
) {
    if !turn.clone().comes().await {
        return;
    }
    let (mut due, mut failures) = (clock.now(), 0);
    let mut changes = contact.borrow().changes;
    while contact.changed().await.is_ok() {
        let now = contact.borrow_and_update().changes;
        if now == changes && clock.now() < due || turn.ends() {
            continue;
        }
        changes = now;
        let pause = match identity.set_up().await {
            Ok(set_up) => {
                says.send_replace(Some(set_up));
                failures = 0;
                AGAIN
            }
            Err(e) => {
                account.refused(turn.device(), &e).await;
                if e.is_retryable() {
                    let wait = FIRST_WAIT.saturating_mul(1 << failures.min(16)).min(LONGEST_WAIT);
                    failures += 1;
                    wait.max(Duration::from_millis(e.retry_after_ms.unwrap_or_default()))
                } else {
                    AGAIN
                }
            }
        };
        due = clock.now().saturating_add(pause);
    }
}
