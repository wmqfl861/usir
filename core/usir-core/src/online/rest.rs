// SPDX-License-Identifier: AGPL-3.0-only

//! Everything rests while the messages of the account go to another phone
//! ([`Rest`]), so that none is sent or taken in here that the other phone
//! does not get.

use async_trait::async_trait;
use tokio::sync::watch;
use usir_security::migration::Rest;
use usir_types::{Result, UsirError};

pub(super) struct Resting {
    wanted: watch::Sender<bool>,
    at_rest: watch::Receiver<bool>,
}

impl Resting {
    /// It, and where the sync loop says whether everything rests: it does as
    /// long as nobody is logged in.
    pub(super) fn new() -> (Self, watch::Sender<bool>) {
        let (says, at_rest) = watch::channel(true);
        let wanted = watch::Sender::new(false);
        (Self { wanted, at_rest }, says)
    }

    /// Follows whether everything is to rest.
    pub(super) fn is_wanted(&self) -> watch::Receiver<bool> {
        self.wanted.subscribe()
    }
}

#[async_trait]
impl Rest for Resting {
    async fn stop(&self) -> Result<()> {
        self.wanted.send_replace(true);
        let stopped = self.at_rest.clone().wait_for(|rests| *rests).await.map(drop);
        stopped.map_err(|_| UsirError::closed("the app is closing"))
    }

    async fn go_on(&self) {
        self.wanted.send_replace(false);
    }
}
