// SPDX-License-Identifier: AGPL-3.0-only

//! The devices that are logged in to the account (C1 `AccountDevice`): the
//! server says which there are, and this phone checks which of them the
//! encryption identity of the account has signed.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use usir_types::{DeviceId, MasterKey, Result, Timestamp};

use super::{Modules, Online};

/// A device that is logged in to the account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountDevice {
    /// The device.
    pub device_id: DeviceId,
    /// The name it gave itself, if any. It proves nothing.
    pub name: Option<String>,
    /// It is this phone.
    pub is_this_phone: bool,
    /// It is the phone that is taking the account over right now.
    pub is_taking_over: bool,
    /// The encryption identity of the account has signed it.
    pub is_verified: bool,
    /// When the server last heard from it, if it says so.
    pub last_seen: Option<Timestamp>,
}

impl Online {
    /// The devices that are logged in to the account, this phone first, then
    /// the one that the server heard from last. Fails as [`Self::with`].
    pub async fn devices(&self) -> Result<Vec<AccountDevice>> {
        self.with(devices).await
    }
}

async fn devices(modules: Modules) -> Result<Vec<AccountDevice>> {
    let login = &modules.login;
    let matrix = &login.device.matrix;
    let (listed, known, identity, takeover) = futures::try_join!(
        matrix.logged_in_devices(),
        matrix.devices(&modules.user_id),
        identity(&modules),
        login.server.takeover(),
    )?;
    let new_phone = takeover.map(|takeover| takeover.new_device);
    let verified: BTreeSet<_> = known
        .into_iter()
        .filter(|device| identity.is_some() && device.signed_by == identity)
        .map(|device| device.device_id)
        .collect();
    let mut devices: Vec<_> = listed
        .into_iter()
        .map(|device| AccountDevice {
            is_this_phone: device.device_id == login.device_id,
            is_taking_over: new_phone.as_ref() == Some(&device.device_id),
            is_verified: verified.contains(&device.device_id),
            name: device.display_name.filter(|name| !name.trim().is_empty()),
            last_seen: device.last_seen,
            device_id: device.device_id,
        })
        .collect();
    // One that the server has not heard from comes last.
    devices.sort_by_key(|device| (!device.is_this_phone, Reverse(device.last_seen)));
    Ok(devices)
}

/// The master key of the identity that is the account's, as far as this phone
/// knows. The server may show another one by now, so it is only asked by a
/// new phone, which has never held one and can go by nothing else.
async fn identity(modules: &Modules) -> Result<Option<MasterKey>> {
    let crypto = &modules.login.device.crypto;
    match crypto.last_held_master_key().await? {
        Some(held) => Ok(Some(held)),
        None => Ok(crypto.own_cross_signing().await?.master_key),
    }
}
