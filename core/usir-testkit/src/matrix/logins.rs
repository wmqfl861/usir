// SPDX-License-Identifier: AGPL-3.0-only

//! Who may log in to a [`FakeMatrix`], and which device has to go: the part
//! that the U社 server modules have a say in. For `crate::server_api`,
//! which decides it as they do.

use std::num::NonZeroU32;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use usir_types::ErrorParams;

use super::*;

/// An unused login token.
pub(super) struct Grant {
    pub(super) user: UserId,
    pub(super) device: DeviceId,
    /// Logging in takes the account over from the device it is on. Not so
    /// for [`FakeMatrix::login_token`], as for the development login.
    pub(super) takes_over: bool,
}

/// What an access token is for.
pub(super) struct Login {
    pub(super) user: UserId,
    pub(super) device: DeviceId,
    /// The token has ended, and the device is still there.
    pub(super) expired: bool,
}

/// The way to the server. Only logging in and out, the list of the devices,
/// syncs and what they left out, messages and their deletion, the questions
/// for the members of a room, for an identity, for what a profile says and for
/// a secret of the app, the room keys of the key backup, the files of
/// messages, and the server modules go by it.
#[derive(Default)]
pub(super) struct Network {
    down: bool,
    wrong_date: bool,
    /// How many requests get their answer before one does not.
    lose_answer_after: Option<u32>,
    /// How many get theirs before the server is gone.
    down_after: Option<u32>,
    pub(super) slow_to_log_in: bool,
    /// How many requests have gone to the server, whether it was there or not.
    asked: AtomicU64,
}

impl Network {
    /// A request goes to the server.
    pub(super) fn reach(&self) -> Result<()> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.is_there()
    }

    /// Whether one that is under way still gets an answer.
    pub(super) fn is_there(&self) -> Result<()> {
        match (self.down, self.wrong_date) {
            (true, _) => Err(UsirError::network("the server cannot be reached")),
            (_, true) => Err(UsirError::certificate_date("the certificate is not good at this time")),
            _ => Ok(()),
        }
    }

    /// The server's answer comes back, if the way is still there.
    pub(super) fn bring_answer(&mut self) -> Result<()> {
        self.is_there()?;
        let left = self.lose_answer_after.take();
        if left == Some(0) {
            return Err(UsirError::network("the answer was lost"));
        }
        self.lose_answer_after = left.map(|left| left - 1);
        self.down_after = self.down_after.map(|left| left - 1);
        if self.down_after == Some(0) {
            (self.down, self.down_after) = (true, None);
        }
        Ok(())
    }
}

/// A takeover that is under way.
#[derive(Clone)]
pub(crate) struct PendingTakeover {
    /// The device that takes the account over.
    pub(crate) new_device: DeviceId,
    /// When the new device is logged out, unless it says before that it is
    /// still at it.
    pub(crate) deadline: Timestamp,
}

/// How long a takeover waits for a word of the new device
/// (`auth.takeover_idle_minutes`).
const TAKEOVER_IDLE: Duration = Duration::from_secs(10 * 60);

impl Server {
    /// The device of `grant` is about to log in: a takeover begins when the
    /// account has another one. A takeover that yet another device had begun
    /// is over either way, and so is that device.
    pub(super) fn begin_takeover(&mut self, grant: &Grant) {
        if !grant.takes_over {
            return;
        }
        let replaced = self.takeovers.remove(&grant.user);
        if let Some(replaced) = replaced {
            self.log_out(&grant.user, |device| *device == replaced.new_device);
        }
        if self.has_devices(&grant.user) {
            let takeover = PendingTakeover {
                new_device: grant.device.clone(),
                deadline: self.clock.now().saturating_add(TAKEOVER_IDLE),
            };
            self.takeovers.insert(grant.user.clone(), takeover);
        }
    }

    /// Ends the takeovers of new devices that have not been heard of for too
    /// long: the accounts stay on their old devices. Answers whether there
    /// were any.
    pub(super) fn end_overdue_takeovers(&mut self) -> bool {
        if self.takeovers.is_empty() {
            return false;
        }
        let now = self.clock.now();
        let overdue: Vec<_> = self
            .takeovers
            .iter()
            .filter(|(_, takeover)| takeover.deadline <= now)
            .map(|(user, takeover)| (user.clone(), takeover.new_device.clone()))
            .collect();
        for (user, new_device) in &overdue {
            self.log_out(user, |device| device == new_device);
        }
        !overdue.is_empty()
    }

    fn has_devices(&self, user: &UserId) -> bool {
        self.accounts
            .get(user)
            .is_some_and(|account| !account.devices.is_empty())
    }

    /// Logs out the devices of `user` that `over` picks: they are gone, and
    /// with them their access tokens, their registrations for push and a
    /// takeover that one of them was at.
    pub(super) fn log_out(&mut self, user: &UserId, over: impl Fn(&DeviceId) -> bool) {
        if let Some(account) = self.accounts.get_mut(user) {
            for (device_id, mut device) in account.devices.extract_if(.., |device, _| over(device)) {
                device.is_out = true;
                account.earlier_devices.insert(device_id, device);
            }
            account.pushers.retain(|(device, _)| !over(device));
        }
        self.takeovers
            .retain(|of, takeover| of != user || !over(&takeover.new_device));
        self.access_tokens
            .retain(|_, login| login.user != *user || !over(&login.device));
    }

    /// The account and the device that `access_token` lets in.
    pub(super) fn device_of(&self, access_token: &str) -> Result<(UserId, DeviceId)> {
        match self.access_tokens.get(access_token) {
            None => Err(unknown_token()),
            Some(login) if login.expired => Err(unknown_token().with_params(ErrorParams {
                soft_logout: Some(true),
                ..ErrorParams::default()
            })),
            Some(login) => Ok((login.user.clone(), login.device.clone())),
        }
    }
}

impl FakeMatrix {
    /// The name of the server.
    pub fn server_name(&self) -> String {
        self.lock().name.clone()
    }

    pub(crate) fn clock(&self) -> Arc<dyn Clock> {
        Arc::clone(&self.lock().clock)
    }

    /// A number that this server has not used yet, to make things up from.
    pub(crate) fn next_number(&self) -> u64 {
        self.lock().next()
    }

    /// A login token for `user` as a login of the server modules gives it
    /// out, creating the account if needed; and whether the account has a
    /// device that the new one would take it over from.
    pub(crate) fn grant_login(&self, user: &UserId) -> (FakeLogin, bool) {
        let mut server = self.lock();
        let takes_over = server.has_devices(user);
        (server.new_login(user, true), takes_over)
    }

    /// The login tokens of `user` that nobody has used stop working.
    pub(crate) fn forget_logins(&self, user: &UserId) {
        self.lock().login_tokens.retain(|_, grant| grant.user != *user);
    }

    /// Has the server do `request`, as far as the network lets it.
    pub(crate) fn over_network<T>(&self, request: impl FnOnce() -> Result<T>) -> Result<T> {
        self.lock().network.reach()?;
        let answer = request();
        self.lock().network.bring_answer()?;
        answer
    }

    /// See [`crate::server_api::FakeServer::set_reachable`].
    pub(crate) fn set_reachable(&self, reachable: bool) {
        self.lock().network.down = !reachable;
    }

    /// See [`crate::server_api::FakeServer::requests`].
    pub(crate) fn requests(&self) -> u64 {
        self.lock().network.asked.load(Ordering::Relaxed)
    }

    /// See [`crate::server_api::FakeServer::set_wrong_date`].
    pub(crate) fn set_wrong_date(&self, wrong: bool) {
        self.lock().network.wrong_date = wrong;
    }

    /// See [`crate::server_api::FakeServer::set_slow_to_log_in`].
    pub(crate) fn set_slow_to_log_in(&self, slow: bool) {
        self.lock().network.slow_to_log_in = slow;
    }

    /// See [`crate::server_api::FakeServer::lose_answer_after`].
    pub(crate) fn lose_answer_after(&self, answered: u32) {
        self.lock().network.lose_answer_after = Some(answered);
    }

    /// See [`crate::server_api::FakeServer::set_unreachable_after`].
    pub(crate) fn set_unreachable_after(&self, answered: NonZeroU32) {
        self.lock().network.down_after = Some(answered.get());
    }

    /// The device that `access_token` belongs to.
    pub(crate) fn device_of(&self, access_token: &str) -> Result<(UserId, DeviceId)> {
        self.lock().device_of(access_token)
    }

    /// Test control: the operator has every device of `user` log in again
    /// (`logout-all` in `server/deploy/`). What they are logged in with has
    /// ended, and the devices are still there.
    pub fn expire_logins(&self, user: &UserId) {
        let server = &mut *self.lock();
        let logins = server.access_tokens.values_mut();
        for login in logins.filter(|login| login.user == *user) {
            login.expired = true;
            let account = server.accounts.get_mut(user);
            if let Some(device) = account.and_then(|account| account.devices.get_mut(&login.device)) {
                device.is_out = true;
            }
        }
    }

    pub(crate) fn takeover(&self, user: &UserId) -> Option<PendingTakeover> {
        self.lock().takeovers.get(user).cloned()
    }

    /// Gives `device` more time, if it is taking the account over.
    pub(crate) fn keep_takeover(&self, user: &UserId, device: &DeviceId) -> Option<PendingTakeover> {
        let mut server = self.lock();
        let deadline = server.clock.now().saturating_add(TAKEOVER_IDLE);
        let takeover = server.takeovers.get_mut(user)?;
        (takeover.new_device == *device).then(|| {
            takeover.deadline = deadline;
            takeover.clone()
        })
    }

    /// The takeover is over, and every device is still there.
    pub(crate) fn end_takeover(&self, user: &UserId) {
        self.lock().takeovers.remove(user);
    }

    /// Leaves the account to `device` alone, which ends every takeover.
    pub(crate) fn leave_account_to(&self, user: &UserId, device: &DeviceId) {
        let mut server = self.lock();
        server.takeovers.remove(user);
        server.log_out(user, |other| other != device);
    }

    /// The account is deleted: it has no device and is in no room any more.
    pub(crate) fn delete_account(&self, user: &UserId) {
        let mut server = self.lock();
        server.takeovers.remove(user);
        server.login_tokens.retain(|_, grant| grant.user != *user);
        server.log_out(user, |_| true);
        let rooms: Vec<_> = server.rooms.keys().cloned().collect();
        for room in rooms {
            if let Ok(Some(Membership::Join | Membership::Invite | Membership::Knock)) = server.membership(&room, user)
            {
                server
                    .set_membership(&room, user, user, Membership::Leave)
                    .expect("everybody may leave");
            }
        }
    }
}
