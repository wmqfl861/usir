// SPDX-License-Identifier: AGPL-3.0-only

//! The takeover of the account from another phone, on the new one: it holds
//! for as long as this phone says every now and then that it is still at it,
//! and ends when the user has what they want from the old one.

use std::sync::Arc;
use std::time::Duration;

use usir_types::clock::timeout;
use usir_types::error::codes;
use usir_types::error_codes::USIR_AUTH_TAKEOVER_NOT_FOUND;
use usir_types::{DeviceId, ErrorKind, Result, UsirError};

use super::{Inner, Login, Phase, State};

/// How long this phone waits at most before it asks for more time again. The
/// server gives ten minutes, unless its operator has set less.
const ASK_EVERY: Duration = Duration::from_secs(150);

/// How long it waits after a failure.
const ASK_AGAIN: Duration = Duration::from_secs(15);

/// How long the user waits, step by step, for the server to log out whoever
/// has lost.
const LOGGING_OUT: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];

impl State {
    /// Whether this phone is taking the account over as `device`.
    fn is_taking_over_as(&self, device: &DeviceId) -> bool {
        self.phase == Phase::TakeoverPending && self.is_logged_in_as(device)
    }
}

impl Login {
    /// Whether it is the only one of the account, whose devices are `listed`,
    /// apart from `own_devices`, which are earlier logins of this phone.
    pub(super) fn is_alone(&self, listed: &[DeviceId], own_devices: &[DeviceId]) -> bool {
        let mut listed = listed.iter();
        listed.all(|device| *device == self.device_id || own_devices.contains(device))
    }
}

impl Inner {
    /// The devices of the account of `login`, as its server lists them.
    pub(super) async fn listed(&self, login: &Login) -> Result<Vec<DeviceId>> {
        let devices = login.device.matrix.logged_in_devices().await?;
        Ok(devices.into_iter().map(|device| device.device_id).collect())
    }

    /// Keeps the takeover that is under way, if there is one, from running
    /// out, until it has ended one way or the other. `knows_others`: another
    /// phone does have the account. Without that this asks once more.
    pub(super) fn hold_takeover(self: &Arc<Self>, mut knows_others: bool) {
        let mut states = self.state.subscribe();
        let now = states.borrow_and_update().clone();
        let (Phase::TakeoverPending, Some(login)) = (now.phase, now.login) else {
            return;
        };
        let (clock, awake) = (Arc::clone(&self.clock), Arc::clone(&self.awake));
        // Holds nothing of the account while it waits.
        let inner = Arc::downgrade(self);
        self.runtime.spawn(async move {
            while let Some(inner) = inner.upgrade() {
                let wait = tokio::select! {
                    biased;
                    wait = inner.ask_for_time(&login, &mut knows_others) => wait,
                    // Whoever has ended it waits until this lets go of the login.
                    _ = states.wait_for(|state| !state.is_taking_over_as(&login.device_id)) => None,
                };
                drop(inner);
                let Some(wait) = wait else { return };
                let woken = async {
                    tokio::select! {
                        _ = states.wait_for(|state| !state.is_taking_over_as(&login.device_id)) => {}
                        () = awake.notified() => {}
                    }
                };
                let _ = timeout(&*clock, wait, woken).await;
                if !states.borrow().is_taking_over_as(&login.device_id) {
                    return;
                }
            }
        });
    }

    /// Tells the server that this phone is still at it, and answers when to
    /// do so again; `None` when the takeover is over.
    async fn ask_for_time(self: &Arc<Self>, login: &Login, knows_others: &mut bool) -> Option<Duration> {
        if !*knows_others {
            let own_devices = self.file.lock().await.as_ref().map(|file| file.devices.clone());
            let own_devices = own_devices.unwrap_or_default();
            match self.listed(login).await {
                Ok(listed) if login.is_alone(&listed, &own_devices) => {
                    self.is_known_to_be_alone(login, &listed).await;
                    if login.server.complete_takeover().await.is_ok() {
                        self.takeover_is_done(login).await;
                        return None;
                    }
                }
                Ok(_) => *knows_others = true,
                Err(_) => {}
            }
        }
        match login.server.keep_takeover().await {
            Ok(takeover) => Some((takeover.valid_for / 4).clamp(ASK_AGAIN, ASK_EVERY)),
            Err(e) if is_over(&e) => match self.takeover_is_over(login).await {
                Ok(Some(_)) => None,
                Ok(None) | Err(_) => Some(ASK_AGAIN),
            },
            Err(e) => Some(e.retry_after_ms.map_or(ASK_AGAIN, Duration::from_millis)),
        }
    }

    /// See [`super::Account::complete_takeover`].
    pub(super) async fn complete_takeover(self: Arc<Self>) -> Result<()> {
        let now = self.state.borrow().clone();
        let login = match (now.phase, now.login) {
            (Phase::SignedIn, _) => return Ok(()),
            (Phase::TakeoverPending, Some(login)) => login,
            _ => return Err(no_takeover()),
        };
        let completed = match login.server.complete_takeover().await {
            Ok(()) => self.takeover_is_done(&login).await,
            Err(e) if is_over(&e) => self.when_takeover_is_over(&login).await?,
            Err(e) => return Err(e),
        };
        completed.then_some(()).ok_or_else(no_takeover)
    }

    /// [`Self::takeover_is_over`], once that is settled.
    async fn when_takeover_is_over(self: &Arc<Self>, login: &Login) -> Result<bool> {
        for wait in LOGGING_OUT {
            if let Some(done) = self.takeover_is_over(login).await? {
                return Ok(done);
            }
            self.clock.sleep(wait).await;
            let now = self.state.borrow().clone();
            if !now.is_taking_over_as(&login.device_id) {
                return Ok(now.is_logged_in_as(&login.device_id));
            }
        }
        Err(UsirError::new(
            ErrorKind::Unavailable,
            codes::TIMEOUT,
            "the server has not logged out whoever has lost yet",
        ))
    }

    /// The server says that this phone is not taking the account over any
    /// more. Either a word that it is done has arrived, whose answer was lost
    /// or is still on its way, or the takeover has come to nothing. Answers
    /// whether the account is on this phone; `None` when that is not settled
    /// yet: the server ends a takeover first and then logs out whoever has
    /// lost, and as long as this phone and another one are there, that can be
    /// either.
    async fn takeover_is_over(self: &Arc<Self>, login: &Login) -> Result<Option<bool>> {
        match self.listed(login).await {
            Ok(listed) if login.is_alone(&listed, &[]) => return Ok(Some(self.takeover_is_done(login).await)),
            Ok(_) => return Ok(None),
            Err(e) if e.is_login_over() => {}
            Err(e) => return Err(e),
        }
        let mut held = self.hold().await?;
        let now = self.state.borrow().clone();
        if now.is_taking_over_as(&login.device_id) {
            self.end_takeover(&mut held, now).await;
        }
        Ok(Some(false))
    }

    /// Writes down that no other phone has the account which `login` is taking
    /// over: the devices of it are `listed`.
    async fn is_known_to_be_alone(&self, login: &Login, listed: &[DeviceId]) {
        let Ok(mut held) = self.hold().await else { return };
        if !self.state.borrow().is_taking_over_as(&login.device_id) {
            return;
        }
        let Some(mut file) = held.clone() else { return };
        let own_devices = file.devices.clone();
        if let Some(entry) = &mut file.account {
            entry.check_before(listed, &own_devices);
        }
        if let Some(takeover) = file.device_mut().and_then(|device| device.takeover.as_mut()) {
            takeover.is_alone = true;
        }
        // When this fails, the keys from before stay where they are.
        let _ = self.commit(&mut held, file).await;
    }

    /// The account is on this phone, and on no other. Answers `false` when
    /// the user has given it up here meanwhile.
    async fn takeover_is_done(self: &Arc<Self>, login: &Login) -> bool {
        let Ok(mut held) = self.hold().await else { return false };
        let now = self.state.borrow().clone();
        if now.is_taking_over_as(&login.device_id) {
            if let Some(mut file) = held.clone() {
                let is_alone = file.takeover().is_some_and(|takeover| takeover.is_alone);
                if let Some(entry) = file.account.as_mut().filter(|_| !is_alone) {
                    // Another phone had it.
                    entry.before.clear();
                }
                if let Some(device) = file.device_mut() {
                    device.takeover = None;
                }
                file.devices.retain(|device| *device == login.device_id);
                // When this fails, the next start finds it out once more.
                if self.commit(&mut held, file).await.is_ok() {
                    self.sweep_soon();
                }
            }
            let phase = Phase::SignedIn;
            self.state.send_replace(State { phase, ..now });
        }
        self.state.borrow().is_logged_in_as(&login.device_id)
    }
}

/// Whether the server says that there is no takeover of this phone.
fn is_over(error: &UsirError) -> bool {
    error.code == USIR_AUTH_TAKEOVER_NOT_FOUND || error.is_login_over()
}

fn no_takeover() -> UsirError {
    UsirError::new(
        ErrorKind::NotFound,
        USIR_AUTH_TAKEOVER_NOT_FOUND,
        "this phone is not taking the account over",
    )
}
