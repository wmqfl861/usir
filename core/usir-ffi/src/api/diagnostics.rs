// SPDX-License-Identifier: AGPL-3.0-only

//! [`DiagnosticsApi`]: what the measuring pages of test builds measure on
//! real phones. No result holds an address, an account or the content of a
//! message.
//!
//! The way to a server, the archive and direct connections are measured by a
//! [`MeasurementTask`]. Which notices come takes a day or two, and the app is
//! closed meanwhile: see [`DiagnosticsApi::start_notice_test`]. Only one thing
//! runs at a time: another fails with `USIR_DIAGNOSTICS_BUSY` (`Conflict`).
//! What needs a server has an account of its own
//! ([`DiagnosticsApi::prepare_test_account`]).
//! The app writes the results down as the JSON lines of
//! `tests/e2e/wp1/mainland_probe.py`, which sums them up.
//!
//! WP9 defines them. How two phones connect, and what of that is timed, comes
//! from WP5.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use flutter_rust_bridge::frb;
use usir_measure::Family;
use usir_measure::connection::Server;
use usir_measure::direct::Network;
use usir_measure::notices::Way;
use usir_measure::phone::{Phone, Progress};
use usir_types::{UserId, UsirError};

use crate::api::task::{TaskHandle, TaskProgress};
use crate::core::Core;
use crate::frb_generated::StreamSink;
use crate::measure::{self, MadeUp, Results};

/// The error codes of this module, with those of [`usir_measure::phone`] and
/// [`usir_measure::direct`].
pub(crate) mod codes {
    /// Another measurement is running.
    pub(crate) const BUSY: &str = "USIR_DIAGNOSTICS_BUSY";
    /// The app has to start once more first.
    pub(crate) const RESTART_NEEDED: &str = "USIR_DIAGNOSTICS_RESTART_NEEDED";
}

/// One step that was measured.
#[derive(Clone, Debug, PartialEq)]
pub struct Measurement {
    /// The round it belongs to, from 1.
    pub round: u32,
    /// The step, a fixed name such as `tls`, `archive_open`, `p2p_direct` or
    /// `notice_google`.
    pub step: String,
    /// How long it took, in milliseconds; when it failed, how long that took.
    pub ms: f64,
    /// When it ended, milliseconds since the Unix epoch.
    pub ended_at_ms: i64,
    /// `ipv4` or `ipv6`, for the steps that run once for each.
    pub family: Option<String>,
    /// What went wrong, in one word, `None` when it worked. For the steps of a
    /// connection `dns`, `timeout`, `refused`, `reset`, `closed`, `tls`,
    /// `certificate`, `unreachable`, `http_` and the status, `answer` when
    /// something else than the server answered, or `other`; for the others an
    /// error code.
    pub error: Option<String>,
}

/// Where the measurement of the archive stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveMeasurement {
    /// There is no archive for it: [`DiagnosticsApi::fill_archive`] makes one.
    None,
    /// The archive is there. The user closes the app and opens it again.
    RestartNeeded,
    /// The archive is there, from before the app started:
    /// [`DiagnosticsApi::measure_archive`] goes on.
    Ready,
}

/// The network that a phone is in, as its tester describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestNetwork {
    /// Such as `移动-5G-广州`. Of the other phone's the first 40 characters.
    pub name: String,
    /// Whether it is in mainland China.
    pub in_mainland: bool,
}

/// How a phone hears of messages while a test of the notices goes on. The
/// app chooses it, as always (`app/lib/platform/push.dart`), and says here
/// what the results are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTestWay {
    /// Apple's push service.
    Apple,
    /// Google's.
    Google,
    /// The user's UnifiedPush distributor.
    UnifiedPush,
    /// The app stays connected to the server.
    OwnConnection,
}

/// How far a test of the notices is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTest {
    /// There is none.
    None,
    /// The account for the tests is logged in, so that the phone can register
    /// for the way that the tester wants.
    Prepared,
    /// The messages come, or all have come, and nobody has ended it yet.
    Started {
        /// How the phone hears of the messages.
        way: NoticeTestWay,
        /// How many there will be.
        messages: u32,
        /// When it is over, milliseconds since the Unix epoch: the last one
        /// has come by then, or counts as lost.
        until_ms: i64,
    },
}

/// A running measurement, a task of `crate::api::task` that also gives its
/// results one by one.
#[frb(opaque)]
pub struct MeasurementTask {
    task: TaskHandle,
    results: Arc<Results>,
}

impl MeasurementTask {
    pub(crate) fn new(task: TaskHandle, results: Arc<Results>) -> Self {
        Self { task, results }
    }

    #[cfg(test)]
    pub(crate) fn results_so_far(&self) -> Vec<Measurement> {
        self.results.so_far()
    }

    /// Every result so far, then each new one until the task ends, when the
    /// stream closes. They stay available after that.
    pub fn results(&self, sink: StreamSink<Measurement>) -> Result<(), UsirError> {
        self.results.subscribe(sink);
        Ok(())
    }

    /// How far it is: the latest progress first, then every update until the
    /// task ends. `stage` is the step that ended last, and while an archive is
    /// filled `fill`. `done` and `total` count rounds of a connection, messages
    /// of an archive that is filled, and results of one that is measured,
    /// without a total.
    pub fn progress(&self, sink: StreamSink<TaskProgress>) -> Result<(), UsirError> {
        self.task.progress(sink)
    }

    /// Asks it to stop; it then ends with `ErrorKind::Cancelled`. The results
    /// so far count.
    pub async fn cancel(&self) -> Result<(), UsirError> {
        self.task.cancel().await
    }

    /// Waits until it ends.
    pub async fn wait(&self) -> Result<(), UsirError> {
        self.task.wait().await
    }
}

/// See the module documentation. Obtained from [`crate::api::app::UsirApp`].
#[frb(opaque)]
pub struct DiagnosticsApi {
    core: Arc<Core>,
}

impl DiagnosticsApi {
    pub(crate) fn new(core: Arc<Core>) -> Self {
        Self { core }
    }

    /// Measures the way from the phone's network to the server at `server`, an
    /// `https://` address with a name, in `rounds` rounds that begin `gap_s`
    /// seconds apart. Needs no account. A step that fails is a result, not an
    /// error of the task. Fails with `InvalidInput` for another address.
    pub async fn measure_connection(
        &self,
        server: String,
        rounds: u32,
        gap_s: u32,
    ) -> Result<MeasurementTask, UsirError> {
        let gap = Duration::from_secs(gap_s.into());
        self.core.measurements.connection(Server::new(&server)?, rounds, gap)
    }

    /// Where the measurement of the archive stands.
    pub async fn archive_measurement(&self) -> Result<ArchiveMeasurement, UsirError> {
        Ok(self.core.measurements.state(&self.made_up()))
    }

    /// Fills an archive with `messages` made-up messages and takes in some
    /// more one by one, the first half of measuring an archive. A million need
    /// 1.4 GB and some minutes. The archive is not the user's: it has its own
    /// directory and key, and the user's stays closed. It ends with
    /// `USIR_ARCHIVE_STORAGE_FULL` when the phone has too little space. After an
    /// error or a cancel nothing is left.
    pub async fn fill_archive(&self, messages: u32) -> Result<MeasurementTask, UsirError> {
        self.core.measurements.fill(self.made_up(), messages)
    }

    /// The second half: opens the archive as an app that has just started, and
    /// does what a user does. Nothing is left of the archive afterwards, also
    /// after an error or a cancel. Fails with `USIR_DIAGNOSTICS_RESTART_NEEDED`
    /// (`Conflict`) when the archive was filled since the app started, and with
    /// `USIR_CLIENT_NOT_FOUND` when there is none.
    pub async fn measure_archive(&self) -> Result<MeasurementTask, UsirError> {
        self.core.measurements.look(self.made_up())
    }

    /// Deletes the archive of [`Self::fill_archive`] without measuring it.
    pub async fn discard_archive(&self) -> Result<(), UsirError> {
        self.core.measurements.discard(&self.made_up()).await
    }

    /// Makes an account on the server called `server`, for the tests only, and
    /// logs in to it; does nothing when it is logged in. `invite_code` for a
    /// server that asks for one. Takes seconds.
    ///
    /// Fails with `USIR_DIAGNOSTICS_ACCOUNT_IN_USE` (`Conflict`) when
    /// somebody uses this app: a test never touches their account. Otherwise
    /// fails as `AuthApi::register_key_identity`.
    pub async fn prepare_test_account(&self, server: String, invite_code: Option<String>) -> Result<(), UsirError> {
        let phone = self.phone();
        let prepare = phone.prepare(&server, invite_code.as_deref());
        self.core.measurements.alone(prepare).await
    }

    /// The ID of the account that [`Self::prepare_test_account`] made, while it
    /// is logged in. The tester with the other phone needs it for
    /// [`Self::measure_direct`].
    pub async fn test_account(&self) -> Result<Option<String>, UsirError> {
        Ok(self.phone().user().map(UserId::into_string))
    }

    /// Ends the tests: the account of [`Self::prepare_test_account`] logs out,
    /// and nothing of it stays on the phone, nor of a test of the notices. The
    /// app takes the results first.
    pub async fn end_test_account(&self) -> Result<(), UsirError> {
        self.core.measurements.alone(self.phone().end()).await
    }

    /// Waits for other phones that measure how they connect to this one
    /// ([`Self::measure_direct`]), and connects to each that asks, until it is
    /// cancelled. They hear `network`, this phone's, and its addresses. It has
    /// no results; `done` of its progress counts the connections that came up.
    ///
    /// The app has to stay in front. Fails with `USIR_CLIENT_NO_SESSION` before
    /// [`Self::prepare_test_account`].
    pub async fn wait_for_phones(&self, network: TestNetwork) -> Result<MeasurementTask, UsirError> {
        self.require_test_account()?;
        self.core.measurements.answer(self.core.clone(), network.into())
    }

    /// Asks the phone with the account `user_id`, which is waiting
    /// ([`Self::wait_for_phones`]), which network it is in. Fails with
    /// `USIR_DIAGNOSTICS_NOBODY_THERE` (`Unavailable`) when it does not answer
    /// within half a minute, and with `USIR_CLIENT_NO_SESSION` before
    /// [`Self::prepare_test_account`].
    pub async fn meet_phone(&self, user_id: String) -> Result<TestNetwork, UsirError> {
        self.require_test_account()?;
        let meet = measure::meet(&self.core, user_id.into());
        self.core.measurements.alone(meet).await.map(Into::into)
    }

    /// Connects to the phone with the account `user_id`, which is waiting, as
    /// direct chats do, `rounds` times one after the other. The steps are in
    /// `core/usir-measure/src/direct.rs`; a connection that fails is a result,
    /// not an error of the task. The task ends with
    /// `USIR_DIAGNOSTICS_NOBODY_THERE` (`Unavailable`) when the other phone does
    /// not answer any more. Fails with `USIR_CLIENT_NO_SESSION` before
    /// [`Self::prepare_test_account`].
    pub async fn measure_direct(&self, user_id: String, rounds: u32) -> Result<MeasurementTask, UsirError> {
        self.require_test_account()?;
        self.core.measurements.direct(self.core.clone(), user_id.into(), rounds)
    }

    /// How far the test of the notices is: whether they come while nobody
    /// looks at the phone, and how late.
    pub async fn notice_test(&self) -> Result<NoticeTest, UsirError> {
        Ok(match self.phone().notices() {
            Progress::None => NoticeTest::None,
            Progress::Prepared => NoticeTest::Prepared,
            Progress::Started(plan) => NoticeTest::Started {
                way: plan.way.into(),
                messages: plan.messages,
                until_ms: plan.until.as_millis(),
            },
        })
    }

    /// Has the server send this phone `messages` messages, at most 100, the
    /// first one in a minute and the others by chance over the next `minutes`:
    /// another account, made for this, leaves them there. The tester closes the
    /// app and uses the phone as always (`PushApi`). The phone writes down when
    /// it hears of each. Takes the place of a test that was not ended.
    ///
    /// Fails with `USIR_CLIENT_INVALID_INPUT` for more than 100 messages, with
    /// `USIR_CLIENT_NO_SESSION` before [`Self::prepare_test_account`], and with
    /// `USIR_DIAGNOSTICS_NOTHING_LATER` (`Unsupported`) when the server does
    /// not send messages at a later time: the operator has to allow that
    /// (`max_event_delay_duration` of Synapse).
    pub async fn start_notice_test(
        &self,
        way: NoticeTestWay,
        messages: u32,
        minutes: u32,
        invite_code: Option<String>,
    ) -> Result<(), UsirError> {
        let (phone, time) = (self.phone(), Duration::from_secs(u64::from(minutes) * 60));
        let start = phone.start_notices(way.into(), messages, time, invite_code.as_deref());
        self.core.measurements.alone(start).await
    }

    /// How the messages have come until now, the oldest first: how long after
    /// the server had sent it the phone heard of each. One that it has not
    /// heard of after 15 minutes has the error `missing`; those that may still
    /// come are left out. Asks the server. Fails with
    /// `USIR_CLIENT_NOT_FOUND` before [`Self::start_notice_test`].
    pub async fn measure_notices(&self) -> Result<Vec<Measurement>, UsirError> {
        let results = self.core.measurements.alone(self.phone().measure_notices()).await?;
        let results = results.into_iter().enumerate();
        Ok(results
            .map(|(index, result)| Measurement::of(index as u32 + 1, result))
            .collect())
    }

    /// The other tests touch no other account.
    fn require_test_account(&self) -> Result<(), UsirError> {
        self.phone().user().map(drop).ok_or_else(UsirError::no_session)
    }

    fn phone(&self) -> Phone<'_> {
        let core = &*self.core;
        Phone {
            data_dir: Path::new(&core.host.data_dir),
            account: &core.account,
            logins: &core.logins,
            online: &core.online,
            secrets: &core.secrets,
            clock: &*core.clock,
        }
    }

    fn made_up(&self) -> MadeUp {
        MadeUp::new(Path::new(&self.core.host.data_dir), self.core.secrets.clone())
    }
}

impl Measurement {
    pub(crate) fn of(round: u32, result: usir_measure::Measurement) -> Self {
        Self {
            round,
            step: result.step.to_owned(),
            ms: result.ms,
            ended_at_ms: result.at.as_millis(),
            family: result.family.map(|family| match family {
                Family::Ipv4 => "ipv4".to_owned(),
                Family::Ipv6 => "ipv6".to_owned(),
            }),
            error: result.error,
        }
    }
}

impl From<TestNetwork> for Network {
    fn from(network: TestNetwork) -> Self {
        Self {
            name: network.name,
            in_mainland: network.in_mainland,
        }
    }
}

impl From<Network> for TestNetwork {
    fn from(network: Network) -> Self {
        Self {
            name: network.name,
            in_mainland: network.in_mainland,
        }
    }
}

impl From<NoticeTestWay> for Way {
    fn from(way: NoticeTestWay) -> Self {
        match way {
            NoticeTestWay::Apple => Self::Apple,
            NoticeTestWay::Google => Self::Google,
            NoticeTestWay::UnifiedPush => Self::UnifiedPush,
            NoticeTestWay::OwnConnection => Self::OwnConnection,
        }
    }
}

impl From<Way> for NoticeTestWay {
    fn from(way: Way) -> Self {
        match way {
            Way::Apple => Self::Apple,
            Way::Google => Self::Google,
            Way::UnifiedPush => Self::UnifiedPush,
            Way::OwnConnection => Self::OwnConnection,
        }
    }
}
