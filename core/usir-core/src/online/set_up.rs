// SPDX-License-Identifier: AGPL-3.0-only

//! What this phone does for the encryption of the account without the user
//! ([`DeviceIdentity::set_up_with`]). Until that is done nobody can tell this
//! phone from one that somebody else has logged in: other accounts send it
//! nothing encrypted.
//!
//! It also goes on with replacing the key of a key identity, which the user has
//! begun (`replacement.rs`), once the server has been told: until everything is
//! made anew, nothing encrypted goes out.
//!
//! When the user had to log in again on this phone, it takes the keys of the
//! account over from the login before ([`Account::devices_before`]).

use std::sync::Arc;

use tokio::sync::watch;
use usir_security::provider::{DeviceIdentity, Replacement, SetUp};
use usir_types::{Clock, Result};

use super::modules::Turn;
use super::pace::Rounds;
use super::security::SecurityKeeper;
use crate::account::{Account, Login};

/// What those who wait for the server go by.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Contact {
    /// How many times the server was there, and everything up to then here,
    /// since there is what works for the login now.
    pub(super) times: u64,
    /// How many times devices of the account had come or gone by then, or the
    /// user had changed something about its keys.
    pub(super) changes: u64,
    /// How many times the user had come back to the app by then, or the phone
    /// had got another network: what failed before may work now.
    pub(super) returns: u64,
    /// How often the user is at the keys of the account just now ([`AtKeys`]).
    pub(super) at_keys: u32,
}

/// While this is there, the user is bringing the keys of the account to this
/// phone, or replacing them, and waits for it. This phone leaves them alone
/// until then: it would do the same at the same time. Afterwards it sets itself
/// up with what it has got, whichever way that has ended.
pub(super) struct AtKeys(watch::Sender<Contact>);

impl AtKeys {
    pub(super) fn new(contact: &watch::Sender<Contact>) -> Self {
        contact.send_modify(|contact| contact.at_keys += 1);
        Self(contact.clone())
    }
}

impl Drop for AtKeys {
    fn drop(&mut self) {
        self.0.send_modify(|contact| {
            contact.at_keys -= 1;
            contact.changes += 1;
        });
    }
}

/// While this is there, something goes on for the user that may change the
/// keys of the account. Once that is over this phone sets up what follows from
/// it. That it has failed says nothing, for some of it may have worked, and
/// neither does it that nobody knows how it ended: when the system suspends the
/// app, it is cut off in the middle.
pub(super) struct KeysMayChange {
    contact: watch::Sender<Contact>,
    security: Arc<SecurityKeeper>,
    may_have: bool,
}

impl KeysMayChange {
    pub(super) fn new(contact: &watch::Sender<Contact>, security: &Arc<SecurityKeeper>) -> Self {
        Self {
            contact: contact.clone(),
            security: security.clone(),
            may_have: true,
        }
    }

    /// It is over, and how safe the account is says so at once.
    pub(super) async fn end(self) {
        let security = self.security.clone();
        drop(self);
        security.look().await;
    }

    /// It has not changed any.
    pub(super) fn did_not(mut self) {
        self.may_have = false;
    }
}

impl Drop for KeysMayChange {
    fn drop(&mut self) {
        if self.may_have {
            self.contact.send_modify(|contact| contact.changes += 1);
        }
    }
}

/// Has `identity` set up what it can, once this phone has the account and the
/// server is there: then, once a day, and after a change of the account's
/// devices or keys. After a failure it tries again soon, and at once when the
/// user is back: some of it needs a phone that is unlocked. Not during
/// [`AtKeys`], for which it stops at once, nor while another phone is taking the
/// account over, for that one does it then. But as long as it
/// [is shutting somebody out](is_shutting_out) it goes on, for they may be on
/// that phone, and does not wait long after any failure. Tells `rounds` how
/// far it is.
pub(super) async fn keep_set_up(
    identity: Arc<DeviceIdentity>,
    login: Login,
    turn: Turn,
    mut contact: watch::Receiver<Contact>,
    rounds: Rounds,
    account: Account,
    clock: Arc<dyn Clock>,
) {
    if !turn.clone().comes().await {
        return;
    }
    let mut pace = rounds.setting_up.lock().await;
    while contact.changed().await.is_ok() {
        let now = *contact.borrow_and_update();
        if now.times == 0 || now.at_keys > 0 || !pace.is_due(clock.uptime(), now) {
            continue;
        }
        if turn.ends() && !is_shutting_out(&identity).await {
            continue;
        }
        let mut user = contact.clone();
        let done = tokio::select! {
            biased;
            _ = user.wait_for(|contact| contact.at_keys > 0) => continue,
            done = set_up(&identity, &login, &account, &rounds.set_up) => done,
        };
        pace.done(&done, clock.uptime(), now);
        if let Err(e) = &done {
            account.refused(&login.device_id, e).await;
            if is_shutting_out(&identity).await {
                pace.hurry(e, clock.uptime());
            }
        }
    }
}

/// Has `identity` set up what it can, with the keys that the phone still has
/// from the logins before `login`. Tells `says` how far it is.
async fn set_up(
    identity: &DeviceIdentity,
    login: &Login,
    account: &Account,
    says: &watch::Sender<Option<SetUp>>,
) -> Result<()> {
    let mut before = Vec::new();
    for id in account.devices_before(&login.device_id).await? {
        let device = account.open_before(&id).await?;
        let has_no_more = match &device {
            Some(device) => identity.take_private_keys_of(device).await?,
            None => true,
        };
        before.push((id, device, has_no_more));
    }
    let set_up = identity.set_up_with(&*login.server, &|_| {}).await?;
    // For who waits for that. The room keys of a long history take a while.
    says.send_replace(Some(set_up));
    for (id, device, has_no_more) in before {
        if let Some(device) = device {
            identity.take_room_keys_of(&device).await?;
        }
        // Once this phone holds the identity of the account, no other one is
        // needed any more.
        if has_no_more || set_up != SetUp::NotHeld {
            account.forget_before(&id).await?;
        }
    }
    Ok(())
}

/// Whether the user has given the account a new key or a new encryption
/// identity, and this phone is not done with it. Until then whoever has those
/// from before can still do something with them.
async fn is_shutting_out(identity: &DeviceIdentity) -> bool {
    matches!(identity.replacement().await, Ok(Replacement::UnderWay))
        || matches!(identity.is_half_reset().await, Ok(true))
}
