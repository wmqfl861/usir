// SPDX-License-Identifier: AGPL-3.0-only

//! What the sync loop goes by besides the server's answers: the account, the
//! phone, whether everything is to rest, and whether the app is closing.

use std::sync::Arc;

use tokio::sync::watch;
use usir_store::SqlArchive;
use usir_types::{DeviceId, LifecycleState, NetworkState, UserId};

use super::Connection;
use super::rest::Resting;
use crate::account::{Account, Login, State};
use crate::host::Host;

/// A login of the account on this phone.
#[derive(Clone)]
pub(super) struct Session {
    pub(super) user_id: UserId,
    pub(super) login: Login,
    pub(super) archive: Arc<SqlArchive>,
}

impl Session {
    pub(super) fn of(state: &State) -> Option<Self> {
        Some(Self {
            user_id: state.account.as_ref()?.user_id.clone(),
            login: state.login.clone()?,
            archive: state.archive.clone()?,
        })
    }
}

/// Whether there is anything to ask the server for a login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stand {
    /// The login is over, or the app closes.
    Over,
    /// The system is suspending the app.
    Suspended,
    /// Everything is to rest.
    Resting,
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
            Self::Suspended | Self::Resting | Self::Background | Self::Ready => Connection::Connecting,
        }
    }
}

#[derive(Clone)]
pub(super) struct Signals {
    account: watch::Receiver<State>,
    lifecycle: watch::Receiver<LifecycleState>,
    network: watch::Receiver<NetworkState>,
    /// For how many everything is to rest.
    rest_for: watch::Receiver<usize>,
    /// Whether the app is open.
    open: watch::Receiver<bool>,
    /// [`Self::change`] has seen one.
    changed: bool,
}

impl Signals {
    pub(super) fn new(account: &Account, host: &Host, open: &watch::Sender<bool>, resting: &Resting) -> Self {
        Self {
            account: account.states(),
            lifecycle: host.lifecycle(),
            network: host.network(),
            rest_for: resting.wanted(),
            open: open.subscribe(),
            changed: false,
        }
    }

    /// The login of the account, once it has one; `None` when the app closes.
    pub(super) async fn login(&mut self) -> Option<Session> {
        tokio::select! {
            biased;
            _ = self.open.wait_for(|open| !open) => None,
            state = self.account.wait_for(|state| Session::of(state).is_some()) => Session::of(&*state.ok()?),
        }
    }

    /// Waits until the login of `device` is over or the app closes.
    pub(super) async fn over(&mut self, device: &DeviceId) {
        tokio::select! {
            _ = self.open.wait_for(|open| !open) => {}
            _ = self.account.wait_for(|state| !state.is_logged_in_as(device)) => {}
        }
    }

    /// How it stands with the login of `device` right now.
    pub(super) fn stand(&self, device: &DeviceId) -> Stand {
        let lifecycle = *self.lifecycle.borrow();
        if !*self.open.borrow() || !self.account.borrow().is_logged_in_as(device) {
            Stand::Over
        } else if lifecycle == LifecycleState::Suspending {
            Stand::Suspended
        } else if *self.rest_for.borrow() > 0 {
            Stand::Resting
        } else if !self.has_network() {
            Stand::NoNetwork
        } else if lifecycle == LifecycleState::Background {
            Stand::Background
        } else {
            Stand::Ready
        }
    }

    /// Whether the app is not closing.
    pub(super) fn is_open(&self) -> bool {
        *self.open.borrow()
    }

    /// Whether the app is in front.
    pub(super) fn is_in_front(&self) -> bool {
        *self.lifecycle.borrow() == LifecycleState::Foreground
    }

    pub(super) fn has_network(&self) -> bool {
        self.network.borrow().is_online()
    }

    /// Waits until that can be something else. Going away and coming back is
    /// a change as well: the connections from before may be gone. Returns
    /// whether the phone has another network now, or none: then they are.
    pub(super) async fn change(&mut self, device: &DeviceId) -> bool {
        let is_network = tokio::select! {
            _ = self.open.wait_for(|open| !open) => false,
            _ = self.account.wait_for(|state| !state.is_logged_in_as(device)) => false,
            Ok(()) = self.lifecycle.changed() => false,
            Ok(()) = self.network.changed() => true,
            Ok(()) = self.rest_for.changed() => false,
        };
        self.changed = true;
        is_network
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
