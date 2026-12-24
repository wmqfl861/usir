// SPDX-License-Identifier: AGPL-3.0-only

//! The login passphrase of an account that logs in with codes (C1
//! `AuthApi::set_login_guard`). The first one takes nothing more than this
//! login; to change it or to take it away, the user verifies once more.

use std::sync::Arc;

use async_trait::async_trait;
use usir_types::crypto::ReauthCredential;
use usir_types::error_codes::USIR_AUTH_REAUTH_INVALID;
use usir_types::server_api::{LoginGuard, ReauthScope};
use usir_types::{DeviceId, Result, ServerApi, UsirError};
use zeroize::Zeroizing;

use super::Logins;
use crate::account::{Account, Login};
use crate::reauth::{Operation, Reauth};

#[cfg(test)]
mod tests;

impl Logins {
    /// The login passphrase of the account, as the server has it now.
    pub async fn login_guard(&self) -> Result<LoginGuard> {
        self.own_server()?.login_guard().await
    }

    /// Sets the login passphrase; `None`: that is done. When there is one
    /// already, this gives the second verification, after which the new one
    /// takes its place.
    ///
    /// Fails with `M_WEAK_PASSWORD`, either way before the user has to do
    /// anything else, and with `M_FORBIDDEN` for an account that cannot have
    /// one.
    pub async fn set_login_guard(&self, passphrase: Zeroizing<String>) -> Result<Option<Reauth>> {
        let server = self.own_server()?;
        // Whether there is one the server says last of all, once the
        // passphrase is good enough.
        match server.set(&passphrase, None).await {
            Err(error) if error.code == USIR_AUTH_REAUTH_INVALID => {
                let passphrase = Some(passphrase);
                self.confirm(Change { server, passphrase }).await
            }
            done => done.map(|()| None),
        }
    }

    /// Takes the login passphrase away, after the second verification that
    /// this gives; `None` when there is none.
    pub async fn remove_login_guard(&self) -> Result<Option<Reauth>> {
        let server = self.own_server()?;
        if !server.login_guard().await?.enabled {
            return Ok(None);
        }
        let passphrase = None;
        self.confirm(Change { server, passphrase }).await
    }

    fn own_server(&self) -> Result<OwnServer> {
        let account = self.account().clone();
        let login = account.state().login.ok_or_else(UsirError::no_session)?;
        let Login { server, device_id, .. } = login;
        Ok(OwnServer {
            account,
            server,
            device_id,
        })
    }
}

/// The server of the account, for the login that this phone has now. It does
/// not hold on to that login, whose databases would stay open for as long as
/// the app keeps the second verification.
struct OwnServer {
    account: Account,
    server: Arc<dyn ServerApi>,
    device_id: DeviceId,
}

impl OwnServer {
    async fn login_guard(&self) -> Result<LoginGuard> {
        let answer = self.server.login_guard().await;
        self.heard(answer).await
    }

    async fn set(&self, passphrase: &str, credential: Option<&ReauthCredential>) -> Result<()> {
        let answer = self.server.set_login_guard(passphrase, credential).await;
        self.heard(answer).await
    }

    async fn remove(&self, credential: &ReauthCredential) -> Result<()> {
        let answer = self.server.remove_login_guard(credential).await;
        self.heard(answer).await
    }

    /// When the server says that this login is over, it is here as well.
    async fn heard<T>(&self, answer: Result<T>) -> Result<T> {
        if let Err(refusal) = &answer {
            self.account.refused(&self.device_id, refusal).await;
        }
        answer
    }
}

/// The login passphrase gives way to another one, or to none.
struct Change {
    server: OwnServer,
    passphrase: Option<Zeroizing<String>>,
}

#[async_trait]
impl Operation for Change {
    fn scope(&self) -> ReauthScope {
        ReauthScope::LoginGuard
    }

    /// When the answer to a change gets lost, the user verifies once more and
    /// sets it again: whether it is theirs that the server has, it does not
    /// tell.
    async fn run(&self, credential: &ReauthCredential) -> Result<()> {
        match &self.passphrase {
            Some(passphrase) => self.server.set(passphrase, Some(credential)).await,
            None => self.server.remove(credential).await,
        }
    }
}
