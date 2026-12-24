// SPDX-License-Identifier: AGPL-3.0-only

//! Logging another device out (C1 `SecurityApi::remove_device`), once the
//! user has shown again that the account is theirs.

use async_trait::async_trait;
use usir_types::crypto::ReauthCredential;
use usir_types::matrix::{DeviceRemoval, MatrixGateway};
use usir_types::server_api::ReauthScope;
use usir_types::{DeviceId, Result, UsirError};

use super::Logins;
use crate::account::{Login, Phase};
use crate::reauth::{Operation, Reauth};

#[cfg(test)]
mod tests;

impl Logins {
    /// Logs out `device`, another one of the account, after the second
    /// verification that this gives; `None` when that is done, because the
    /// account is a key identity, whose key signs.
    ///
    /// Fails with `USIR_CLIENT_NOT_FOUND` when no such device is logged in,
    /// with `USIR_CLIENT_INVALID_INPUT` for this phone, and with
    /// `USIR_CLIENT_NO_SESSION` while another phone has the account.
    pub async fn remove_device(&self, device: &DeviceId) -> Result<Option<Reauth>> {
        let state = self.account().state();
        let login = state.login.filter(|_| state.phase == Phase::SignedIn);
        let login = login.ok_or_else(UsirError::no_session)?;
        if *device == login.device_id {
            return Err(UsirError::invalid_input("this phone logs itself out"));
        }
        let matrix = &*login.device.matrix;
        // The server does not say it: it asks for the verification first.
        if !is_logged_in(matrix, device).await? {
            return Err(UsirError::not_found("no such device is logged in to the account"));
        }
        let uia_session = match matrix.remove_device(device).await? {
            DeviceRemoval::Done => return Ok(None),
            DeviceRemoval::NeedsReauth { uia_session } => uia_session,
        };
        let device = device.clone();
        self.confirm(Removal {
            login,
            device,
            uia_session,
        })
        .await
    }
}

async fn is_logged_in(matrix: &dyn MatrixGateway, device: &DeviceId) -> Result<bool> {
    let devices = matrix.logged_in_devices().await?;
    Ok(devices.iter().any(|other| other.device_id == *device))
}

struct Removal {
    login: Login,
    device: DeviceId,
    /// What the server wants the verification for: it counts for this device
    /// only.
    uia_session: String,
}

#[async_trait]
impl Operation for Removal {
    fn scope(&self) -> ReauthScope {
        ReauthScope::MatrixUia {
            session: self.uia_session.clone(),
        }
    }

    async fn run(&self, credential: &ReauthCredential) -> Result<()> {
        let matrix = &*self.login.device.matrix;
        let answer = matrix
            .finish_device_removal(&self.device, &self.uia_session, credential)
            .await;
        match answer {
            // The answer may have got lost on its way.
            Err(_) if matches!(is_logged_in(matrix, &self.device).await, Ok(false)) => Ok(()),
            answer => answer,
        }
    }
}
