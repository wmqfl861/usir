// SPDX-License-Identifier: AGPL-3.0-only

//! Noticing that another phone is taking the account over: the app says so on
//! every page, because it may be somebody else.

use std::time::Duration;

use usir_types::Result;
use usir_types::clock::timeout;

use super::Work;
use crate::account::{Login, NewPhone, Phase};

/// How long the server has to answer. Until then no news come in.
const LIMIT: Duration = Duration::from_secs(10);

/// How long after the time of a takeover to ask whether it has run out: the
/// server looks for those every thirty seconds.
const GRACE: Duration = Duration::from_secs(30);

/// When to ask the server, by [`Clock::uptime`](usir_types::Clock::uptime).
pub(super) struct Lookout {
    /// `None` for not before something happens.
    due: Option<Duration>,
}

impl Default for Lookout {
    /// At the next opportunity.
    fn default() -> Self {
        Self {
            due: Some(Duration::ZERO),
        }
    }
}

impl Lookout {
    /// Something may have happened: asks at the next opportunity.
    pub(super) fn look_soon(&mut self) {
        self.due = Some(Duration::ZERO);
    }
}

impl Work {
    /// Asks the server, when it is time to, which phone is taking the account
    /// over from this one, and tells the account. Asks again after the next
    /// sync when that did not work, or was not finished before a change of
    /// the phone.
    pub(super) async fn look_for_new_phone(&mut self, login: &Login, lookout: &mut Lookout) {
        let now = self.clock.uptime();
        let is_due = lookout.due.is_some_and(|due| due <= now);
        // While this phone is the new one there is no other.
        if !is_due || self.account.state().phase != Phase::SignedIn {
            return;
        }
        let device = &login.device_id;
        let asked = tokio::select! {
            asked = timeout(&*self.clock, LIMIT, new_phone(login)) => asked,
            () = self.signals.change(device) => return,
        };
        match asked {
            Ok(Ok(found)) => {
                let (phone, valid_for) = found.unzip();
                lookout.due = valid_for.map(|valid_for| now.saturating_add(valid_for).saturating_add(GRACE));
                self.account.set_new_phone(device, phone).await;
            }
            Ok(Err(e)) => {
                if !e.is_retryable() {
                    lookout.due = None;
                }
                self.account.refused(device, &e).await;
            }
            Err(_) => {}
        }
    }
}

/// The phone that is taking the account of `login` over from it, and how long
/// it has.
async fn new_phone(login: &Login) -> Result<Option<(NewPhone, Duration)>> {
    let takeover = login.server.takeover().await?;
    let Some(takeover) = takeover.filter(|takeover| takeover.new_device != login.device_id) else {
        return Ok(None);
    };
    // Without its name it is still to be shown.
    let devices = login.device.matrix.logged_in_devices().await.unwrap_or_default();
    let new = devices
        .into_iter()
        .find(|device| device.device_id == takeover.new_device);
    let phone = NewPhone {
        device_id: takeover.new_device,
        name: new.and_then(|device| device.display_name),
    };
    Ok(Some((phone, takeover.valid_for)))
}
