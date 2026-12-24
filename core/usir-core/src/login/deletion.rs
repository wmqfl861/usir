// SPDX-License-Identifier: AGPL-3.0-only

//! Deleting the account, for good (C1 `AuthApi::delete_account`), once the
//! user has shown again that it is theirs.

use async_trait::async_trait;
use usir_types::crypto::ReauthCredential;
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
    /// identity, whose key signs, or because an earlier deletion has worked
    /// whose answer got lost. `keep_messages` is about this phone, as in
    /// [`Account::log_out`].
    ///
    /// Fails with `USIR_AUTH_OWNS_COMMUNITIES` while the account owns one,
    /// and with `USIR_CLIENT_NO_SESSION` while another phone has it.
    pub async fn delete_account(&self, keep_messages: bool) -> Result<Option<Reauth>> {
        let account = self.account().clone();
        if account.was_deleted(keep_messages).await? {
            return Ok(None);
        }
        if account.state().phase != Phase::SignedIn {
            return Err(UsirError::no_session());
        }
        self.confirm(Deletion { account, keep_messages }).await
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
