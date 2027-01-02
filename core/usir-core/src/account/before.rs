// SPDX-License-Identifier: AGPL-3.0-only

//! What this phone still has of its logins before the present one.
//!
//! Every login makes another device, with stores of its own. When the user had
//! to log in again on the same phone ([`Reason::LogInAgain`]), the device from
//! before had the private keys of the account and its room keys. The new one
//! takes them over from its stores ([`Account::open_before`]), and the user
//! need not bring them; so those stores stay until that is done.
//!
//! Only when nobody else has had the account since. Somebody who takes it over
//! on another phone has the server remove this one's device. Whoever then logs
//! in here once more, be it a thief with the phone in hand, gets what any other
//! phone would get, and has to bring the keys.

use std::sync::Arc;

use usir_types::archive::codes as archive_codes;
use usir_types::matrix::Device;
use usir_types::{DeviceId, ErrorKind, Result, UsirError};

use super::file::{AccountFile, DeviceEntry, Entry};
use super::{Account, Inner, Reason};

#[cfg(test)]
mod tests;

/// How many of these logins are kept: so often the user would have to log in
/// again before this phone had a minute for it.
const KEPT: usize = 3;

impl AccountFile {
    /// The devices whose keys the next login takes over, the latest first,
    /// when this one is over for `reason` and nobody else has the account.
    pub(super) fn before_the_next(&self, reason: Option<Reason>) -> Vec<DeviceEntry> {
        let Some(entry) = &self.account else {
            return Vec::new();
        };
        let last = match reason {
            Some(Reason::LogInAgain) => entry.device.as_ref(),
            // It never was the phone of the account, which those before it may
            // have been.
            Some(Reason::TakeoverEnded) => None,
            _ => return Vec::new(),
        };
        let last = last.map(|device| DeviceEntry {
            takeover: None,
            deletion: None,
            ..device.clone()
        });
        last.into_iter().chain(entry.before.clone()).take(KEPT).collect()
    }

    /// Whether this phone, which is taking the account over, has keys from
    /// before for it, and does not know yet whether there is another phone.
    pub(super) fn may_be_alone(&self) -> bool {
        let has_before = self.account.as_ref().is_some_and(|entry| !entry.before.is_empty());
        has_before && self.takeover().is_some_and(|takeover| !takeover.is_alone)
    }

    /// Now it does: the server has the devices `listed`. `is_alone`: none of
    /// them is another phone's.
    pub(super) fn note_listed(&mut self, listed: &[DeviceId], is_alone: bool) {
        if let Some(entry) = &mut self.account {
            entry.check_before(listed, is_alone, &self.devices);
        }
        if let Some(takeover) = self.device_mut().and_then(|device| device.takeover.as_mut()) {
            takeover.is_alone = is_alone;
        }
    }
}

impl Entry {
    /// The server has the devices `listed`. `is_alone`: none of them is another
    /// phone's. Nothing is taken over when there is one, nor when the server
    /// does not have the device any more that this phone was before: then
    /// somebody has removed it. `own` are those of this phone that it may have;
    /// one that this phone itself has logged out is not among them.
    pub(super) fn check_before(&mut self, listed: &[DeviceId], is_alone: bool, own: &[DeviceId]) {
        let last = self.before.first().map(|device| &device.id);
        let is_removed = last.is_some_and(|last| own.contains(last) && !listed.contains(last));
        if is_removed || !is_alone {
            self.before.clear();
        }
    }

    /// Those that `device`, which this phone is, has to take keys over from.
    fn before(&self, device: &DeviceId) -> &[DeviceEntry] {
        // Until the server has said so, another phone may have the account.
        let has_the_account = |device: &DeviceEntry| device.takeover.as_ref().is_none_or(|takeover| takeover.is_alone);
        let present = self.device.as_ref().filter(|present| present.id == *device);
        match present.is_some_and(has_the_account) {
            true => &self.before,
            false => &[],
        }
    }
}

impl Account {
    /// The devices that this phone was before `device`, which it is now, as
    /// long as that has not taken everything over from them
    /// ([`Self::forget_before`]). The latest comes first.
    pub(crate) async fn devices_before(&self, device: &DeviceId) -> Result<Vec<DeviceId>> {
        let held = self.inner.hold().await?;
        let entry = held.as_ref().and_then(|file| file.account.as_ref());
        let before = entry.map_or(&[][..], |entry| entry.before(device));
        Ok(before.iter().map(|before| before.id.clone()).collect())
    }

    /// The device `before`, one of [`Self::devices_before`], for the keys in
    /// its stores: the server takes nothing from it any more. Nobody encrypts
    /// with it again.
    ///
    /// `None` when nobody can open its stores any more. Fails when that may
    /// work later.
    pub(crate) async fn open_before(&self, before: &DeviceId) -> Result<Option<Device>> {
        let inner = &self.inner;
        // Nobody removes the stores meanwhile.
        let held = inner.hold().await?;
        let account = held.as_ref().and_then(|file| file.account.as_ref());
        let entry = account.and_then(|account| Some((account, account.before.iter().find(|d| d.id == *before)?)));
        let Some((account, entry)) = entry else {
            return Ok(None);
        };
        if !inner.is_let_go() {
            let message = "somebody still uses the login from before";
            return Err(UsirError::new(ErrorKind::Unavailable, archive_codes::BUSY, message));
        }
        let login = inner.open_device(&account.server, entry).await?;
        Ok(login.map(|login| login.device))
    }

    /// The present device has all that it can get from `before`, whose stores
    /// go.
    pub(crate) async fn forget_before(&self, before: &DeviceId) -> Result<()> {
        let (inner, before) = (Arc::clone(&self.inner), before.clone());
        self.run(async move { inner.forget_before(&before).await }).await?
    }
}

impl Inner {
    async fn forget_before(self: &Arc<Self>, before: &DeviceId) -> Result<()> {
        let mut held = self.hold().await?;
        let Some(mut file) = held.clone() else { return Ok(()) };
        if let Some(entry) = &mut file.account {
            entry.before.retain(|device| device.id != *before);
        }
        self.commit(&mut held, file).await?;
        drop(held);
        self.sweep_soon();
        Ok(())
    }
}
