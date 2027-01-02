// SPDX-License-Identifier: AGPL-3.0-only

//! [`stay_connected`]: how the phone hears of a message when no push service
//! reaches it. The user turns this on, on Android; from then on the phone keeps
//! a connection to the account's homeserver while the app is closed
//! (docs/adr/0027).
//!
//! The phone sleeps nearly all of that time. The system wakes it for the
//! answer of the server, for another network and for an alarm. How it does so
//! is behind [`Phone`], and what it tells is in [`Told`]; here is when.
//!
//! A connection can die without a word, and then a phone that sleeps would
//! wait for ever. So the server answers every question after [`QUESTION`],
//! also when it has nothing to say, and when it has not by then, the question
//! is asked anew over another connection. What came in the meantime is late,
//! but not lost.

use std::pin::pin;
use std::time::Duration;

use futures::future::{Either, select};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use usir_types::push::{Arrived, Watch};
use usir_types::{Clock, DeviceId, ErrorKind, Result, Rng, Timestamp, UsirError};

/// How long the server may wait with its answer. Mobile networks, such as the
/// largest in China, forget a connection that is silent for five minutes.
const QUESTION: Duration = Duration::from_secs(270);

/// How much longer the answer may be on its way.
const LATE: Duration = Duration::from_secs(30);

/// How long the phone stays awake for a question to leave.
const LEAVES_WITHIN: Duration = Duration::from_secs(2);

/// The longest wait after the first failure in a row; every further one
/// doubles it, up to [`LONGEST_WAIT`].
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(300);

/// The longest that a server is left alone when it asks for that.
const LONGEST_ASKED_WAIT: Duration = Duration::from_secs(600);

/// A question that was out for this long shows that the connection was good and
/// that the server had little to say.
const A_WHILE: Duration = Duration::from_secs(60);

/// An answer that comes sooner and brings no notice, as when people join a
/// community, is an idle one. After so many of them in a row the phone rests
/// before it asks again, longer each time and up to [`LONGEST_REST`]: a busy
/// room is not to keep it awake.
const FREE_ANSWERS: u32 = 5;
const LONGEST_REST: Duration = Duration::from_secs(30);

/// What the phone's system does for [`stay_connected`].
pub trait Phone {
    /// Keeps the phone awake until [`Self::may_sleep`]. No single step takes
    /// longer than a minute, so whoever hears nothing for that long can take
    /// it back. The alarm is off.
    fn stay_awake(&self);

    /// Lets the phone sleep until the network has something for it, or until
    /// the alarm after `alarm`, if there is one. That one goes into
    /// [`Told::alarms`].
    fn may_sleep(&self, alarm: Option<Duration>);

    /// Shows a notice of what has arrived, as for a push.
    fn notify(&self, arrived: &Arrived);

    /// Keeps `mark`, in place of the one before, for the next
    /// [`stay_connected`]: the system can end the app at any moment.
    fn remember(&self, mark: &str);
}

/// What the phone's system has told until now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// Whether there is a network.
    pub is_online: bool,
    /// How many networks there have been: a connection does not outlive its
    /// own.
    pub networks: u32,
    /// How many alarms have gone off.
    pub alarms: u32,
    /// How many times the user has left the app. From then on they hear of
    /// messages only from here.
    pub leaves: u32,
}

/// Asks `server` over and over for `device`, and shows notices of what has
/// arrived since `mark` ([`Phone::remember`]), until the sender of `told` is
/// gone. Without a mark of the same device it begins with what comes from now
/// on.
///
/// Fails when the server does not take the login any more. No other failure
/// ends it.
pub async fn stay_connected(
    server: &mut dyn Watch,
    phone: &dyn Phone,
    told: watch::Receiver<Told>,
    device: &DeviceId,
    mark: Option<&str>,
    clock: &dyn Clock,
    rng: &dyn Rng,
) -> Result<()> {
    let mark = mark.and_then(|mark| serde_json::from_str::<Mark>(mark).ok());
    let connection = Connection {
        server,
        phone,
        told,
        device,
        last: mark.filter(|mark| mark.device == *device).map(|mark| mark.last),
        clock,
        rng,
    };
    connection.stay().await
}

/// How far the user knows what has arrived.
#[derive(Serialize, Deserialize)]
struct Mark {
    /// Another login is about another account, or came much later.
    device: DeviceId,
    last: Arrived,
}

struct Connection<'a> {
    server: &'a mut dyn Watch,
    phone: &'a dyn Phone,
    told: watch::Receiver<Told>,
    device: &'a DeviceId,
    /// The newest that the user knows of.
    last: Option<Arrived>,
    clock: &'a dyn Clock,
    rng: &'a dyn Rng,
}

impl Connection<'_> {
    async fn stay(mut self) -> Result<()> {
        // Both in a row.
        let (mut failures, mut idle) = (0u32, 0u32);
        let (mut networks, mut leaves) = (0, 0);
        // Whether the server has said that there is something, and has not been
        // asked yet what it is.
        let mut has_news = false;
        loop {
            self.phone.stay_awake();
            let told = *self.told.borrow_and_update();
            if self.told.has_changed().is_err() {
                return Ok(());
            }
            if !told.is_online {
                self.phone.may_sleep(None);
                // When it fails, this is over, as above.
                let _ = self.told.changed().await;
                continue;
            }
            if told.networks != networks {
                (networks, failures) = (told.networks, 0);
            }
            // The server also answers to what the user does in the app, such as
            // writing. That says nothing about how busy it is without them.
            if told.leaves != leaves {
                (leaves, idle) = (told.leaves, 0);
            }

            let asked = self.clock.uptime();
            let mut outcome = Ok(0);
            if !has_news {
                let Some(answer) = self.ask().await else { continue };
                has_news = answer.is_ok();
                outcome = answer.map(|()| 0);
            }
            let was_quiet = self.clock.uptime().saturating_sub(asked) >= A_WHILE;
            if has_news {
                outcome = self.look().await;
                has_news = outcome.is_err();
            }
            let wait = match outcome {
                Ok(found) => {
                    failures = 0;
                    idle = if found == 0 && !was_quiet { idle + 1 } else { 0 };
                    self.wait_after(idle.saturating_sub(FREE_ANSWERS), LONGEST_REST)
                }
                Err(e) if e.kind == ErrorKind::Unauthorized => return Err(e),
                Err(e) => {
                    failures = if was_quiet { 1 } else { failures + 1 };
                    let asked = Duration::from_millis(e.retry_after_ms.unwrap_or_default());
                    self.wait_after(failures, LONGEST_WAIT)
                        .max(asked.min(LONGEST_ASKED_WAIT))
                }
            };
            self.rest(wait).await;
        }
    }

    /// Waits for the server to answer while the phone sleeps. `None` when the
    /// phone's system has something to tell before: then the question would be
    /// for nothing.
    async fn ask(&mut self) -> Option<Result<()>> {
        let news = pin!(self.told.changed());
        let first = select(self.server.wait(QUESTION), news);
        let first = match select(first, self.clock.sleep(LEAVES_WITHIN)).await {
            Either::Left((first, _)) => first,
            Either::Right(((), first)) => {
                self.phone.may_sleep(Some(QUESTION + LATE));
                first.await
            }
        };
        // In this moment only the network keeps the phone awake.
        self.phone.stay_awake();
        match first {
            Either::Left((answer, _)) => Some(answer),
            Either::Right(_) => None,
        }
    }

    /// Shows notices of what has arrived, the oldest first. Answers how much
    /// it was.
    async fn look(&mut self) -> Result<usize> {
        let arrived = self.server.arrived(self.last.as_ref()).await?;
        if self.last.is_none() {
            let newest = arrived.into_iter().next();
            self.is_known(newest.unwrap_or_else(nothing_yet))?;
            return Ok(0);
        }
        let found = arrived.len();
        for arrived in arrived.into_iter().rev() {
            // Each may take a while, and the app may be ended at any moment.
            self.phone.stay_awake();
            self.phone.notify(&arrived);
            self.is_known(arrived)?;
        }
        Ok(found)
    }

    fn is_known(&mut self, last: Arrived) -> Result<()> {
        let device = self.device.clone();
        let mark = Mark { device, last };
        let text = serde_json::to_string(&mark).map_err(|_| UsirError::internal("write a mark"))?;
        self.phone.remember(&text);
        self.last = Some(mark.last);
        Ok(())
    }

    /// Does nothing for this long, unless the phone's system has something to
    /// tell.
    async fn rest(&mut self, wait: Duration) {
        if wait > LEAVES_WITHIN {
            self.phone.may_sleep(Some(wait));
        }
        let news = pin!(self.told.changed());
        select(news, self.clock.sleep(wait)).await;
    }

    /// How long to wait after so many failures in a row, or idle answers.
    /// Between half and all of the time, so that the phones that a server has
    /// lost do not all come back at once.
    fn wait_after(&self, times: u32, longest: Duration) -> Duration {
        let Some(doubled) = times.checked_sub(1) else {
            return Duration::ZERO;
        };
        let wait = FIRST_WAIT.saturating_mul(1 << doubled.min(16)).min(longest);
        wait.mul_f64(0.5 + self.rng.next_f64() / 2.0)
    }
}

/// Before the first notice that an account ever gets.
fn nothing_yet() -> Arrived {
    Arrived {
        room_id: "".into(),
        event_id: "".into(),
        at: Timestamp::UNIX_EPOCH,
    }
}
