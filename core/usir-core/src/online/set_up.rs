// SPDX-License-Identifier: AGPL-3.0-only

//! What this phone does for the encryption of the account without the user
//! ([`DeviceIdentity::set_up`]). Until that is done nobody can tell this phone
//! from one that somebody else has logged in: other accounts send it nothing
//! encrypted.

use std::sync::Arc;

use tokio::sync::watch;
use usir_security::provider::{DeviceIdentity, SetUp};
use usir_types::Clock;

use super::modules::Turn;
use super::pace::Pace;
use crate::account::Account;

/// What those who wait for the server go by.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Contact {
    /// How many times the server was there, and everything up to then here.
    pub(super) times: u64,
    /// How many times devices of the account had come or gone by then, or the
    /// user had changed something about its keys.
    pub(super) changes: u64,
    /// How many times the user had come back to the app by then, or the phone
    /// had got another network: what failed before may work now.
    pub(super) returns: u64,
    /// How often the user is just bringing the keys of the account to this
    /// phone ([`Restoring`]).
    pub(super) restores: u32,
}

/// While this is there, the user is bringing the keys of the account to this
/// phone, which leaves them alone until then: it would fetch the room keys at
/// the same time. Afterwards it sets itself up with what it has got, whichever
/// way that has ended.
pub(super) struct Restoring(watch::Sender<Contact>);

impl Restoring {
    pub(super) fn new(contact: &watch::Sender<Contact>) -> Self {
        contact.send_modify(|contact| contact.restores += 1);
        Self(contact.clone())
    }
}

impl Drop for Restoring {
    fn drop(&mut self) {
        self.0.send_modify(|contact| {
            contact.restores -= 1;
            contact.changes += 1;
        });
    }
}

/// Has `identity` set up what it can, once this phone has the account and the
/// server is there: then, once a day, and after a change of the account's
/// devices or keys. After a failure it tries again soon, and at once when the
/// user is back: some of it needs a phone that is unlocked. Not while another
/// phone is taking the account over, for that one does it then, nor during
/// [`Restoring`]. Tells `says` how far it is.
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
    let mut pace = Pace::new(clock.now(), *contact.borrow());
    while contact.changed().await.is_ok() {
        let now = *contact.borrow_and_update();
        if now.times == 0 || now.restores > 0 || !pace.is_due(clock.now(), now) || turn.ends() {
            continue;
        }
        let done = identity.set_up().await;
        match &done {
            Ok(set_up) => {
                says.send_replace(Some(*set_up));
            }
            Err(e) => account.refused(turn.device(), e).await,
        }
        pace.done(&done, clock.now(), now);
    }
}
