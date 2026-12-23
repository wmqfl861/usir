// SPDX-License-Identifier: AGPL-3.0-only

//! The sync loop for one login.

use std::time::Duration;

use usir_types::matrix::SyncItem;
use usir_types::{ErrorKind, Result, Rng, UsirError};

use super::new_phone::Lookout;
use super::signals::Stand;
use super::{Connection, Work};
use crate::account::Login;

/// How long the server waits for news before it answers that there are none.
const NEWS_WITHIN: Duration = Duration::from_secs(30);

/// The longest wait after the first failure in a row; every further one
/// doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest of them all: the user is looking at the app.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// The longest that a server is left alone when it asks for that.
const LONGEST_ASKED_WAIT: Duration = Duration::from_secs(600);

impl Work {
    /// Syncs for `login` until that is over or the app closes.
    pub(super) async fn sync_for(&mut self, login: &Login) {
        let device = &login.device_id;
        // Whether everything is here up to the last sync, so that the next
        // one waits for news.
        let mut up_to_date = false;
        // In a row, a sync that asked for what is there not counted: a server
        // that breaks every connection still answers those.
        let mut failures = 0;
        let mut lookout = Lookout::new(self.clock.now());
        loop {
            let changed = self.signals.take_change();
            if changed {
                (up_to_date, failures) = (false, 0);
            }
            match self.signals.stand(device) {
                Stand::Over => return,
                Stand::Ready => {}
                stand => {
                    self.show(stand.connection());
                    self.signals.change(device).await;
                    continue;
                }
            }
            if changed {
                self.account.wake();
                lookout.look_at(self.clock.now());
            }
            if !up_to_date && failures == 0 {
                self.show(Connection::Connecting);
            }

            let started = self.clock.now();
            let news_within = if up_to_date { NEWS_WITHIN } else { Duration::ZERO };
            let synced = self.sync(login, news_within).await;
            if let Err(e) = &synced {
                self.account.refused(device, e).await;
            }
            let disturbed = self.signals.has_changed() || self.signals.stand(device) == Stand::Over;
            match synced {
                Ok(items) => {
                    if items.contains(&SyncItem::OwnDevices) {
                        lookout.look_at(self.clock.now());
                    }
                    if !disturbed {
                        if up_to_date {
                            failures = 0;
                        }
                        up_to_date = true;
                        self.show(Connection::Connected);
                        self.look_for_new_phone(login, &mut lookout).await;
                    }
                }
                // After a change of the phone a failure says nothing, and
                // neither does it when somebody else ended the sync.
                Err(e) if disturbed || e.kind == ErrorKind::Cancelled => {}
                Err(e) => {
                    let connected = std::mem::take(&mut up_to_date);
                    failures += 1;
                    self.show(match e.kind {
                        ErrorKind::Network | ErrorKind::Unavailable if !connected => Connection::ServerUnreachable,
                        _ => Connection::Connecting,
                    });
                    // A connection that broke while it waited for news is
                    // tried again at once.
                    let since = match failures {
                        1 => self.clock.now().saturating_duration_since(started),
                        _ => Duration::ZERO,
                    };
                    let wait = wait_after(failures, &*self.rng).saturating_sub(since);
                    tokio::select! {
                        () = self.clock.sleep(wait.max(asked_wait(&e))) => {}
                        () = self.signals.change(device) => {}
                    }
                }
            }
        }
    }

    /// One sync. When the phone changes meanwhile it need not go on for that:
    /// what the server has not answered yet is asked for again.
    async fn sync(&mut self, login: &Login, news_within: Duration) -> Result<Vec<SyncItem>> {
        let (matrix, device) = (&login.device.matrix, &login.device_id);
        let mut syncing = matrix.sync_once(news_within);
        loop {
            tokio::select! {
                biased;
                synced = &mut syncing => return synced,
                () = self.signals.change(device) => {
                    matrix.interrupt_sync();
                    let stand = self.signals.stand(device);
                    if stand == Stand::Over {
                        return syncing.await;
                    }
                    self.show(stand.connection());
                }
            }
        }
    }
}

/// How long to wait after `failures` failures in a row, at least one. Between
/// half and all of the time, so that the phones that a server has lost do not
/// all come back at once.
fn wait_after(failures: u32, rng: &dyn Rng) -> Duration {
    let longest = FIRST_WAIT.saturating_mul(1 << (failures - 1).min(16)).min(LONGEST_WAIT);
    let mut part = [0];
    rng.fill_bytes(&mut part);
    longest / 2 + longest / 2 * u32::from(part[0]) / 255
}

/// How long the server that refused a request asks to be left alone.
fn asked_wait(refusal: &UsirError) -> Duration {
    let asked = Duration::from_millis(refusal.retry_after_ms.unwrap_or_default());
    asked.min(LONGEST_ASKED_WAIT)
}
