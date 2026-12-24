// SPDX-License-Identifier: AGPL-3.0-only

//! Starting over with a new encryption identity (C1
//! `SecurityApi::reset_identity`), once the user has shown again that the
//! account is theirs.

use async_trait::async_trait;
use usir_security::provider::{PendingReset, ResetStarted};
use usir_types::Result;
use usir_types::crypto::ReauthCredential;
use usir_types::server_api::ReauthScope;

use super::Online;
use super::present::Calls;
use crate::login::Logins;
use crate::reauth::{Operation, Reauth};

impl Online {
    /// Gives the account a new encryption identity, as
    /// [`DeviceIdentity::start_reset`] does with `secret`, after the second
    /// verification that this gives with `logins`, those of the same phone.
    /// `None` when that is done: the key of a key identity has signed for it,
    /// or it only finished what was left of an earlier one.
    ///
    /// Fails as that does, as [`Logins::confirm`] and as [`Self::with`].
    ///
    /// [`DeviceIdentity::start_reset`]: usir_security::provider::DeviceIdentity::start_reset
    pub async fn reset_identity(&self, logins: &Logins, secret: Option<&str>) -> Result<Option<Reauth>> {
        let calls = self.calls();
        let started = calls.clone().with(|modules| async move {
            let started = modules.identity.start_reset(secret).await;
            // Nothing has changed until the user is verified.
            if !matches!(started, Ok(ResetStarted::NeedsReauth(_))) {
                modules.keys_may_have_changed().await;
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
            let finished = modules.identity.finish_reset(&self.pending, credential).await;
            modules.keys_may_have_changed().await;
            finished
        });
        finish.await
    }
}
