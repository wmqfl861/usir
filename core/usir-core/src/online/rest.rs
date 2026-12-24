// SPDX-License-Identifier: AGPL-3.0-only

//! Everything rests while the messages of the account go to another phone
//! ([`Rest`]), so that none is sent or taken in here that the other phone
//! does not get. And it rests while the system keeps the app suspended
//! ([`Online::rest_in_background`]).

use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::watch;
use usir_security::migration::Rest;
use usir_types::{LifecycleState, Result, UsirError};

use super::Online;
use super::signals::Stand;

/// How long whatever goes on may go on after the app has left the screen.
/// Sending something is over by then, and who comes back within that time
/// finds everything as it was. iOS gives an app about half a minute.
const GOES_ON: Duration = Duration::from_secs(15);

/// How long the SDK takes to give back the locks by which it tells processes
/// apart, which it notes in its stores. It looks every 50 ms whether one is
/// still in use.
const LOCKS_GIVEN_BACK: Duration = Duration::from_millis(200);

pub(super) struct Resting {
    wanted: watch::Sender<bool>,
    at_rest: watch::Receiver<Option<Stand>>,
}

impl Resting {
    /// It, and where the sync loop says why nothing is going on, or that
    /// something is. Nothing is as long as nobody is logged in.
    pub(super) fn new() -> (Self, watch::Sender<Option<Stand>>) {
        let (says, at_rest) = watch::channel(Some(Stand::Over));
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
        let stopped = self.at_rest.clone().wait_for(Option::is_some).await.map(drop);
        stopped.map_err(|_| UsirError::closed("the app is closing"))
    }

    async fn go_on(&self) {
        self.wanted.send_replace(false);
    }
}

impl Online {
    /// Has everything rest before the system suspends the app, which has
    /// left the screen: some seconds later nothing goes on any more, and
    /// nothing is written until the app is in front again. For iOS, which
    /// ends an app that it suspends in the middle of a write.
    ///
    /// Answers once the system may suspend the app. When that is in front, or
    /// comes back meanwhile, there is nothing to wait for.
    pub async fn rest_in_background(&self) {
        let mut lifecycle = self.host.lifecycle();
        let rests = async {
            self.clock.sleep(GOES_ON).await;
            self.host.suspend();
            let mut at_rest = self.resting.at_rest.clone();
            let _ = at_rest
                .wait_for(|why| matches!(why, Some(Stand::Over | Stand::Suspended)))
                .await;
            self.clock.sleep(LOCKS_GIVEN_BACK).await;
        };
        tokio::select! {
            biased;
            _ = lifecycle.wait_for(|state| *state == LifecycleState::Foreground) => {}
            () = rests => {}
        }
    }
}
