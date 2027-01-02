// SPDX-License-Identifier: AGPL-3.0-only

//! The sync loop for one login.

use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use usir_media::Expected;
use usir_types::archive::codes::{BUSY, STORAGE_FULL};
use usir_types::clock::timeout;
use usir_types::error::codes::CERTIFICATE_DATE;
use usir_types::matrix::SyncItem;
use usir_types::matrix::codes::STORES_DAMAGED;
use usir_types::{DeviceId, ErrorKind, Result, Rng, UsirError};

use super::announced::Told;
use super::modules::AtWork;
use super::new_phone::Lookout;
use super::pace::Rounds;
use super::signals::{Session, Signals, Stand};
use super::unstored::Unstored;
use super::{Connection, Work};
use crate::account::Login;

/// How long the server waits for news before it answers that there are none.
const NEWS_WITHIN: Duration = Duration::from_secs(30);

/// The longest wait after the first failure in a row; every further one
/// doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest of them all: the user is looking at the app.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// The longest while the phone has no space. Looking for some costs nothing,
/// and the user may be making room.
const LONGEST_WAIT_FOR_SPACE: Duration = Duration::from_secs(4);

/// The longest that a server is left alone when it asks for that.
const LONGEST_ASKED_WAIT: Duration = Duration::from_secs(600);

/// How long to catch up with the server before everything rests.
const CATCH_UP: Duration = Duration::from_secs(10);

/// How long a sync may go on after everything is over. Once all of its answer
/// is there it stores that, which takes a moment, and asks for what it needs
/// after that, which without a network takes up to a minute. By then whoever
/// opens the app again in this process has long stopped waiting.
const ENDS_WITHIN: Duration = Duration::from_secs(8);

/// How long the modules have for what the syncs have brought before others
/// take their place.
const SETTLED_WITHIN: Duration = Duration::from_secs(5);

/// How long after the app has left the screen the log of the archive is
/// emptied.
const TIDY_AFTER: Duration = Duration::from_secs(15);

/// How far the syncs for a login have come.
pub(super) struct Course {
    /// Everything is here up to the last sync, so that the next one waits for
    /// news.
    up_to_date: bool,
    /// How many failed in a row. One that asks for what is there does not end
    /// the row: a server that breaks every connection still answers those.
    failures: u32,
    lookout: Lookout,
    /// What they have brought and the modules have not stored yet.
    pub(super) unstored: Arc<Unstored>,
    /// What notifications told of before the app got it.
    told: Told,
    /// How many times in a row the direct chats could not be read.
    pub(super) unread: u32,
    /// The files of messages that are to come.
    pub(super) expected: Expected,
    /// What the modules do now and then. Those that take the place of others
    /// because the system had suspended the app go on with it. With any other
    /// reason they begin anew: it may have to do with any of that.
    pub(super) rounds: Rounds,
}

impl Course {
    pub(super) fn new(session: &Session, told: Told) -> Self {
        let matrix = session.login.device.matrix.clone();
        Self {
            up_to_date: false,
            failures: 0,
            lookout: Lookout::default(),
            unstored: Arc::new(Unstored::new(matrix, told.clone())),
            told,
            unread: 0,
            expected: Expected::default(),
            rounds: Rounds::default(),
        }
    }

    /// Whether everything is here up to now. Nobody knows that after a change
    /// of the phone.
    pub(super) fn is_up_to_date(&self, signals: &Signals) -> bool {
        self.up_to_date && !signals.has_changed()
    }
}

impl Work {
    /// Goes on with the syncs for `login`, and gives `at_work` what they
    /// bring, until the login is over, the app closes, everything is to rest
    /// or `at_work` has to be made anew.
    pub(super) async fn sync_for(&mut self, login: &Login, course: &mut Course, at_work: &mut AtWork) {
        let device = &login.device_id;
        let Course {
            up_to_date,
            failures,
            lookout,
            unstored,
            told,
            rounds,
            ..
        } = course;
        loop {
            if at_work.is_over() {
                *rounds = Rounds::default();
                return self.settle(at_work, SETTLED_WITHIN).await;
            }
            let changed = self.signals.take_change();
            if changed {
                if *up_to_date {
                    // Also what a notification told of just now, while the app
                    // got it by itself.
                    unstored.have_brought(told.now().await).await;
                }
                (*up_to_date, *failures) = (false, 0);
            }
            match self.signals.stand(device) {
                Stand::Over => return,
                Stand::Suspended => return self.settle(at_work, SETTLED_WITHIN).await,
                Stand::Resting => return self.catch_up(login, at_work).await,
                Stand::Ready => {}
                stand => {
                    self.show(stand.connection());
                    self.wait_for_change(device, at_work).await;
                    continue;
                }
            }
            if changed {
                self.account.wake();
                lookout.look_soon();
                at_work.phone_is_back();
            }
            if !*up_to_date && *failures == 0 {
                self.show(Connection::Connecting);
            }

            // The server has these already. More may come while it answers.
            let told_before = told.now().await;
            let (sent_at, started) = (self.clock.now(), self.clock.uptime());
            let news_within = if *up_to_date { NEWS_WITHIN } else { Duration::ZERO };
            let synced = self.sync(login, news_within, at_work).await;
            match &synced {
                Ok(_) => self.account.is_served(device, sent_at).await,
                Err(e) => self.account.refused(device, e).await,
            }
            let disturbed = self.signals.has_changed() || self.signals.stand(device) == Stand::Over;
            match synced {
                Ok(items) => {
                    if items.contains(&SyncItem::OwnDevices) {
                        lookout.look_soon();
                    }
                    at_work.take(items);
                    if !disturbed {
                        if *up_to_date {
                            *failures = 0;
                        }
                        *up_to_date = true;
                        self.show(Connection::Connected);
                        unstored.have_brought(told_before).await;
                        self.look_for_new_phone(login, lookout).await;
                        at_work.connected();
                    }
                }
                // After a change of the phone a failure says nothing, and
                // neither does it when somebody else ended the sync.
                Err(e) if disturbed || e.kind == ErrorKind::Cancelled => {}
                Err(e) => {
                    if e.code == STORES_DAMAGED {
                        // Ends this login, and another one goes on.
                        self.account.mend(device);
                    }
                    let connected = std::mem::take(up_to_date);
                    *failures += 1;
                    self.show(match (e.code.as_str(), e.kind) {
                        (CERTIFICATE_DATE, _) => Connection::WrongDate,
                        (STORAGE_FULL, _) => Connection::StorageFull,
                        // Somebody else is at the stores of this phone.
                        (BUSY, _) => Connection::Connecting,
                        (_, ErrorKind::Network | ErrorKind::Unavailable) if !connected => Connection::ServerUnreachable,
                        _ => Connection::Connecting,
                    });
                    let longest = match e.code == STORAGE_FULL {
                        true => LONGEST_WAIT_FOR_SPACE,
                        false => LONGEST_WAIT,
                    };
                    // A connection that broke while it waited for news is
                    // tried again at once.
                    let since = match *failures {
                        1 => self.clock.uptime().saturating_sub(started),
                        _ => Duration::ZERO,
                    };
                    let wait = wait_after(*failures, longest, &*self.rng).saturating_sub(since);
                    tokio::select! {
                        () = self.clock.sleep(wait.max(asked_wait(&e))) => {}
                        _ = self.signals.change(device) => {}
                    }
                }
            }
        }
    }

    /// Waits as long as there is nothing to ask the server. Once the app has
    /// been away for a while, what was deleted goes from the archive's file
    /// as well, and a log that gets damaged takes nothing with it any more.
    async fn wait_for_change(&mut self, device: &DeviceId, at_work: &AtWork) {
        let is_away = !self.signals.is_in_front();
        let archive = &at_work.modules().archive;
        let tidy = async {
            if is_away {
                self.clock.sleep(TIDY_AFTER).await;
                // The next time makes up for a failure.
                let _ = archive.settle().await;
            }
            pending().await
        };
        tokio::select! {
            _ = self.signals.change(device) => {}
            () = tidy => {}
        }
    }

    /// Asks for what is there a last time, before everything rests.
    async fn catch_up(&mut self, login: &Login, at_work: &mut AtWork) {
        let until = self.clock.uptime().saturating_add(CATCH_UP);
        if self.signals.has_network() {
            let matrix = &login.device.matrix;
            let mut syncing = matrix.sync_once(Duration::ZERO);
            let synced = tokio::select! {
                biased;
                synced = &mut syncing => synced,
                () = self.clock.sleep(CATCH_UP) => {
                    matrix.break_off_sync();
                    syncing.await
                }
            };
            if let Ok(items) = synced {
                at_work.take(items);
            }
        }
        let left = until.saturating_sub(self.clock.uptime());
        self.settle(at_work, left).await;
    }

    /// Lets `at_work` finish what the syncs have brought, for a while.
    async fn settle(&self, at_work: &mut AtWork, within: Duration) {
        let _ = timeout(&*self.clock, within, at_work.settled()).await;
    }

    /// One sync. When the phone changes meanwhile it need not go on for that,
    /// and neither when `at_work` is over: what the server has not answered
    /// yet is asked for again.
    ///
    /// When the user only leaves the app, an answer that comes may come to its
    /// end. Over a slow network the next one would take as long again. But the
    /// rest of it never comes when the network is gone, and nobody waits for
    /// it when everything is to rest or to end.
    async fn sync(&mut self, login: &Login, news_within: Duration, at_work: &AtWork) -> Result<Vec<SyncItem>> {
        let (matrix, device) = (&login.device.matrix, &login.device_id);
        let mut syncing = matrix.sync_once(news_within);
        loop {
            tokio::select! {
                biased;
                synced = &mut syncing => return synced,
                has_other_network = self.signals.change(device) => {
                    let stand = self.signals.stand(device);
                    match stand {
                        Stand::Ready | Stand::Background if !has_other_network => matrix.interrupt_sync(),
                        _ => matrix.break_off_sync(),
                    }
                    if stand == Stand::Over {
                        // What nobody gets comes again after the next start.
                        let ended = timeout(&*self.clock, ENDS_WITHIN, syncing).await;
                        return ended.unwrap_or_else(|_| Err(UsirError::closed("the sync did not end")));
                    }
                    self.show(stand.connection());
                }
                () = at_work.other_standing() => {
                    matrix.interrupt_sync();
                    return syncing.await;
                }
            }
        }
    }
}

/// How long to wait after `failures` failures in a row, at least one, and
/// never longer than `longest`. Between half and all of the time, so that the
/// phones that a server has lost do not all come back at once.
fn wait_after(failures: u32, longest: Duration, rng: &dyn Rng) -> Duration {
    let longest = FIRST_WAIT.saturating_mul(1 << (failures - 1).min(16)).min(longest);
    let mut part = [0];
    rng.fill_bytes(&mut part);
    longest / 2 + longest / 2 * u32::from(part[0]) / 255
}

/// How long the server that refused a request asks to be left alone.
fn asked_wait(refusal: &UsirError) -> Duration {
    let asked = Duration::from_millis(refusal.retry_after_ms.unwrap_or_default());
    asked.min(LONGEST_ASKED_WAIT)
}
