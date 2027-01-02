// SPDX-License-Identifier: AGPL-3.0-only

//! The phone's storage has gone bad where the stores of its device are, and a
//! sync finds that out ([`Account::mend`]). At a start [`Inner::open_device`]
//! does the same.

use std::sync::{Arc, PoisonError};
use std::time::Duration;

use usir_types::DeviceId;

use super::places::{Kind, Place};
use super::{Account, Inner, Reason, State};

/// How long until the stores are mended once more. Everything comes from the
/// server each time, and a storage that goes on failing does not get better.
const AGAIN_AFTER: Duration = Duration::from_secs(10 * 60);

/// How long whoever still has the login may take to let go of it. Nobody waits
/// for that, and a request of theirs ends after a minute.
const LETS_GO: Duration = Duration::from_secs(2 * 60);

impl Account {
    /// A part of the stores of `device` cannot be read any more
    /// ([`STORES_DAMAGED`](usir_types::matrix::codes::STORES_DAMAGED)). If
    /// this phone is logged in as that, the device goes on without what the
    /// server can give once more
    /// ([`Devices::mend`](usir_types::matrix::Devices::mend)), and nobody has
    /// to do anything. When it cannot go on, the user has to log in again
    /// ([`Reason::LogInAgain`]).
    ///
    /// Runs in the background. Whoever uses the login loses it for a moment.
    pub(crate) fn mend(&self, device: &DeviceId) {
        let (inner, device) = (Arc::clone(&self.inner), device.clone());
        self.inner.runtime.spawn(async move { inner.mend(&device).await });
    }
}

impl Inner {
    /// See [`Account::mend`].
    async fn mend(self: Arc<Self>, device: &DeviceId) {
        let Ok(held) = self.hold().await else { return };
        let account = held.as_ref().and_then(|file| file.account.as_ref());
        let Some((account, entry)) = account.and_then(|account| Some((account, account.device.as_ref()?))) else {
            return;
        };
        let mut now = self.state.borrow().clone();
        if !now.is_logged_in_as(device) || !self.may_mend() {
            return;
        }
        let login = now.login.take();
        let without = now.clone().read_only(Reason::LogInAgain);
        self.state.send_replace(State {
            before_repair: Some(Arc::new(now.clone())),
            ..without.clone()
        });
        self.unless_closing(self.let_go(None, login, LETS_GO)).await;
        let stores = self.places.dir(&Place::new(Kind::Device, &entry.stores));
        let is_mended = self.is_let_go() && self.devices.mend(&stores).await.is_ok();
        let login = match is_mended {
            true => self.open_device(&account.server, entry).await.ok().flatten(),
            false => None,
        };
        // Not written down: the next start tries again.
        self.state.send_replace(match login {
            None => without,
            login => State { login, ..now },
        });
    }

    /// Whether the last time is long ago. If so, this is the last time.
    fn may_mend(&self) -> bool {
        let now = self.clock.uptime();
        let mut mended = self.mended.lock().unwrap_or_else(PoisonError::into_inner);
        let may = mended.is_none_or(|then| now >= then + AGAIN_AFTER);
        if may {
            *mended = Some(now);
        }
        may
    }
}
