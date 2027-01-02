// SPDX-License-Identifier: AGPL-3.0-only

//! Starting over with a new encryption identity (C1
//! `SecurityApi::reset_identity`), once the user has shown again that the
//! account is theirs.

use async_trait::async_trait;
use usir_security::provider::{PendingReset, ResetStarted};
use usir_types::crypto::ReauthCredential;
use usir_types::server_api::ReauthScope;
use usir_types::{Result, UsirError};

use super::Online;
use super::present::Calls;
use super::restoring::synced;
use crate::account::is_key_identity;
use crate::login::Logins;
use crate::reauth::{Operation, Reauth};

impl Online {
    /// Gives the account a new encryption identity, as
    /// [`DeviceIdentity::start_reset`] does with `secret`, after the second
    /// verification that this gives with `logins`, those of the same phone.
    /// `None` when that is done: the key of a key identity has signed for it,
    /// or it only finished what was left of an earlier one. A phone that has
    /// only just logged in waits for its first sync when there are messages to
    /// bring along.
    ///
    /// Fails as that does, as [`Logins::confirm`] and as [`Self::with`], and
    /// with `M_USER_SUSPENDED` for a key identity while the account is
    /// suspended. Its contacts take the new identity for its own only by what
    /// it declares in its profile, and that the server refuses then.
    ///
    /// [`DeviceIdentity::start_reset`]: usir_security::provider::DeviceIdentity::start_reset
    pub async fn reset_identity(&self, logins: &Logins, secret: Option<&str>) -> Result<Option<Reauth>> {
        let calls = self.calls();
        let connection = self.connection();
        let started = calls.clone().with(|modules| async move {
            if modules.suspended && is_key_identity(&modules.user_id) {
                return Err(UsirError::suspended());
            }
            let changing = modules.keys_may_change();
            let started = synced(connection, || modules.identity.start_reset(secret)).await;
            match &started {
                // Nothing has changed until the user is verified.
                Ok(ResetStarted::NeedsReauth(_)) => changing.did_not(),
                _ => changing.is_over().await,
            }
            started
        });
        match started.await? {
            ResetStarted::Done => Ok(None),
            ResetStarted::NeedsReauth(pending) => logins.confirm(Reset { calls, pending }).await,
        }
    }
}

/// The rest of it.
struct Reset {
    calls: Calls,
    pending: PendingReset,
}

#[async_trait]
impl Operation for Reset {
    fn scope(&self) -> ReauthScope {
        ReauthScope::MatrixUia {
            session: self.pending.uia_session.clone(),
        }
    }

    /// What works for the account may be another one than at the start: the
    /// user has left the app to read the code.
    async fn run(&self, credential: &ReauthCredential) -> Result<()> {
        let finish = self.calls.clone().with(|modules| async move {
            let changing = modules.keys_may_change();
            let finished = modules.identity.finish_reset(&self.pending, credential).await;
            changing.is_over().await;
            finished
        });
        finish.await
    }
}
