// SPDX-License-Identifier: AGPL-3.0-only

//! What the sync loop goes by besides the server's answers: the account, the
//! phone, and whether the app is closing.

use tokio::sync::watch;
use usir_types::{DeviceId, LifecycleState, NetworkState};

use super::Connection;
use crate::account::{Account, Login, State};
use crate::host::Host;

/// Whether there is anything to ask the server for a login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stand {
    /// The login is over, or the app closes.
    Over,
    /// The phone has no network.
    NoNetwork,
    /// Nobody is looking at the app.
    Background,
    /// Yes.
    Ready,
}

impl Stand {
    /// What there is to show for it, before the server has answered.
    pub(super) fn connection(self) -> Connection {
        match self {
            Self::Over => Connection::Idle,
            Self::NoNetwork => Connection::NoNetwork,
            Self::Background | Self::Ready => Connection::Connecting,
        }
    }
}

pub(super) struct Signals {
    account: watch::Receiver<State>,
    lifecycle: watch::Receiver<LifecycleState>,
    network: watch::Receiver<NetworkState>,
    /// Whether the app is open.
    open: watch::Receiver<bool>,
    /// [`Self::change`] has seen one.
    changed: bool,
}

impl Signals {
    pub(super) fn new(account: &Account, host: &Host, open: &watch::Sender<bool>) -> Self {
        Self {
            account: account.states(),
            lifecycle: host.lifecycle(),
            network: host.network(),
            open: open.subscribe(),
            changed: false,
        }
    }

    /// The login of the account, once it has one; `None` when the app closes.
    pub(super) async fn login(&mut self) -> Option<Login> {
        tokio::select! {
            biased;
            _ = self.open.wait_for(|open| !open) => None,
            state = self.account.wait_for(|state| state.login.is_some()) => state.ok()?.login.clone(),
        }
    }

    /// How it stands with the login of `device` right now.
    pub(super) fn stand(&self, device: &DeviceId) -> Stand {
        if !*self.open.borrow() || !self.account.borrow().is_logged_in_as(device) {
            Stand::Over
        } else if !self.network.borrow().is_online() {
            Stand::NoNetwork
        } else if *self.lifecycle.borrow() == LifecycleState::Background {
            Stand::Background
        } else {
            Stand::Ready
        }
    }

    /// Waits until that can be something else. Going away and coming back is
    /// a change as well: the connections from before may be gone.
    pub(super) async fn change(&mut self, device: &DeviceId) {
        tokio::select! {
            _ = self.open.wait_for(|open| !open) => {}
            _ = self.account.wait_for(|state| !state.is_logged_in_as(device)) => {}
            Ok(()) = self.lifecycle.changed() => {}
            Ok(()) = self.network.changed() => {}
        }
        self.changed = true;
    }

    /// Whether there was a change since [`Self::take_change`].
    pub(super) fn has_changed(&self) -> bool {
        let phone = [self.lifecycle.has_changed(), self.network.has_changed()];
        self.changed || phone.iter().any(|changed| matches!(changed, Ok(true)))
    }

    /// The same, for the last time.
    pub(super) fn take_change(&mut self) -> bool {
        let changed = self.has_changed();
        self.changed = false;
        self.lifecycle.mark_unchanged();
        self.network.mark_unchanged();
        changed
    }
}
