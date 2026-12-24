// SPDX-License-Identifier: AGPL-3.0-only

//! Deleting the account, for good (C1 `AuthApi::delete_account`), once the
//! user has shown again that it is theirs.

use async_trait::async_trait;
use usir_types::crypto::ReauthCredential;
use usir_types::error::codes::M_USER_DEACTIVATED;
use usir_types::server_api::ReauthScope;
use usir_types::{Result, UsirError};

use super::Logins;
use crate::account::{Account, Phase};
use crate::reauth::{Operation, Reauth};

#[cfg(test)]
mod tests;

impl Logins {
    /// Deletes the account on its server, after the second verification that
    /// this gives; `None` when that is done, because the account is a key
    /// identity, whose key signs. `keep_messages` is about this phone, as in
    /// [`Account::log_out`].
    ///
    /// Fails with `USIR_AUTH_OWNS_COMMUNITIES` while the account owns one,
    /// and with `USIR_CLIENT_NO_SESSION` while another phone has it.
    pub async fn delete_account(&self, keep_messages: bool) -> Result<Option<Reauth>> {
        let account = self.account().clone();
        if account.state().phase != Phase::SignedIn {
            return Err(UsirError::no_session());
        }
        let deletion = Deletion { account, keep_messages };
        match self.confirm(deletion).await {
            // An earlier request has done it, and its answer got lost.
            Err(refusal) if refusal.code == M_USER_DEACTIVATED => {
                self.account().log_out(keep_messages).await?;
                Ok(None)
            }
            confirmed => confirmed,
        }
    }
}

struct Deletion {
    account: Account,
    keep_messages: bool,
}

#[async_trait]
impl Operation for Deletion {
    fn scope(&self) -> ReauthScope {
        ReauthScope::Deactivate
    }

    async fn run(&self, credential: &ReauthCredential) -> Result<()> {
        self.account.delete(credential, self.keep_messages).await
    }
}
