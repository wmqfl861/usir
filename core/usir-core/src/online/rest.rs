// SPDX-License-Identifier: AGPL-3.0-only

//! Everything rests while somebody else sees to what the modules go by, one
//! at a time ([`Resting::rest`]): while a backup is taken in, or while the
//! messages of the account go to another phone ([`Rest`]), so that none is
//! sent or taken in here that the other phone does not get. And it rests
//! while the system keeps the app suspended ([`Online::rest_in_background`]).

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::{Mutex, OwnedMutexGuard, watch};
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
    pub(super) at_rest: watch::Receiver<Option<Stand>>,
    /// Whoever has everything rest holds this.
    turn: Arc<Mutex<()>>,
    writing: Writing,
}

/// Held by whoever writes to the archive and to the stores of the SDK while
/// everything rests, and by the sync loop while the system keeps the app
/// suspended.
pub(super) type Writing = Arc<Mutex<()>>;

impl Resting {
    /// It, and where the sync loop says why nothing is going on, or that
    /// something is. Nothing is as long as nobody is logged in.
    pub(super) fn new() -> (Self, watch::Sender<Option<Stand>>) {
        let (says, at_rest) = watch::channel(Some(Stand::Over));
        let resting = Self {
            wanted: watch::Sender::new(false),
            at_rest,
            turn: Arc::default(),
            writing: Arc::default(),
        };
        (resting, says)
    }

    /// Follows whether everything is to rest.
    pub(super) fn is_wanted(&self) -> watch::Receiver<bool> {
        self.wanted.subscribe()
    }

    pub(super) fn writing(&self) -> Writing {
        self.writing.clone()
    }

    /// Stops the syncs and the modules, and waits until nothing goes on any
    /// more. They go on when what this gives is dropped. Somebody else for
    /// whom everything rests comes first. Fails when the app closes.
    pub(super) async fn rest(self: &Arc<Self>) -> Result<Rests> {
        let turn = self.turn.clone().lock_owned().await;
        self.wanted.send_replace(true);
        // Whoever does not wait any longer lets everything go on as well.
        let rests = Rests {
            resting: self.clone(),
            _turn: turn,
        };
        let stopped = self.at_rest.clone().wait_for(Option::is_some).await.map(drop);
        stopped.map_err(|_| UsirError::closed("the app is closing"))?;
        Ok(rests)
    }
}

/// Everything rests for as long as somebody has this.
pub(super) struct Rests {
    resting: Arc<Resting>,
    /// Goes last: then the next one may want everything to rest.
    _turn: OwnedMutexGuard<()>,
}

impl Rests {
    /// To be held while something is written to the archive or to the stores
    /// of the SDK. There is none while the system keeps the app suspended, and
    /// it is not suspended before this is dropped: so not for long.
    pub(super) async fn may_write(&self) -> OwnedMutexGuard<()> {
        self.resting.writing().lock_owned().await
    }
}

impl Drop for Rests {
    fn drop(&mut self) {
        self.resting.wanted.send_replace(false);
    }
}

/// Has everything rest while the account goes to another phone.
struct Stops {
    resting: Arc<Resting>,
    rests: Mutex<Option<Rests>>,
}

#[async_trait]
impl Rest for Stops {
    async fn stop(&self) -> Result<()> {
        let mut rests = self.rests.lock().await;
        if rests.is_none() {
            *rests = Some(self.resting.rest().await?);
        }
        Ok(())
    }

    async fn go_on(&self) {
        *self.rests.lock().await = None;
    }
}

impl Online {
    /// Stops the syncs and the modules, and starts them again, at the latest
    /// when it is dropped.
    pub fn rest(&self) -> Arc<dyn Rest> {
        Arc::new(Stops {
            resting: self.resting.clone(),
            rests: Mutex::default(),
        })
    }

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
