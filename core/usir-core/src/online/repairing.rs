// SPDX-License-Identifier: AGPL-3.0-only

//! Saving what can still be read of a damaged archive, while everything else
//! rests. How, `account/repair.rs` says.

use usir_types::error::codes;
use usir_types::{ErrorKind, LifecycleState, Result, UsirError};

use super::Online;

impl Online {
    /// Saves what can still be read of the account's archive
    /// ([`Account::repair_archive`](crate::Account::repair_archive)): when it
    /// cannot be opened because it is damaged, and when some of it could not
    /// be read ([`State::is_damaged`](crate::account::State::is_damaged)).
    /// `progress` hears how much of it is done, and stops it with an error.
    ///
    /// Whoever else has everything rest comes first. It goes on to its end
    /// when nobody waits for it any more. When the system suspends the app it
    /// stops, with `USIR_CLIENT_TIMEOUT`: the next time begins anew.
    ///
    /// What this gives does not keep the app open.
    pub fn repair_archive<P>(&self, progress: P) -> impl Future<Output = Result<()>> + Send + use<P>
    where
        P: Fn(u64, u64) -> Result<()> + Send + 'static,
    {
        let (resting, account) = (self.resting.clone(), self.account.clone());
        let (lifecycle, open) = (self.host.lifecycle(), self.open.subscribe());
        let progress = move |done, all| {
            if !*open.borrow() {
                return Err(UsirError::closed("the app is closing"));
            }
            if *lifecycle.borrow() == LifecycleState::Suspending {
                let why = "the system suspends the app";
                return Err(UsirError::new(ErrorKind::Unavailable, codes::TIMEOUT, why));
            }
            progress(done, all)
        };
        async move {
            let rests = resting.rest().await?;
            let repair = tokio::spawn(async move {
                // The system suspends the app only once this is over.
                let _writing = rests.may_write().await;
                account.repair_archive(progress).await
            });
            repair
                .await
                .unwrap_or_else(|_| Err(UsirError::internal("the repair of the archive stopped")))
        }
    }
}
